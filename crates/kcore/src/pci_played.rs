//! For tests alone: a PCI device that sleeps, played over one that does not.
//!
//! Most emulated devices have no states of power at all, among them the controllers for SATA and
//! USB, and in most versions of the emulator a device that has them works in the state D3 as it does
//! awake. So nothing there shows whether a driver wakes its device. A [`Sleeper`] stands between the
//! driver and the configuration space of a device and makes it what the specification says of
//! one that sleeps (PCI Bus Power Management Interface Specification, section 5.4):
//!
//! * It has the register for the state of its power, whether the device has one or not.
//! * As long as it sleeps only its configuration space answers. What is written to the command
//!   register can be read there and does nothing, so its memory does not answer.
//! * It is not to be touched for [`WAKING_MS`] after it was woken. Whoever does it reads ones.
//! * When it wakes it has forgotten what was set in it, from the addresses of its registers to its messages,
//!   unless it says that it keeps that.
//! * What is behind a bridge that sleeps cannot be seen, and takes [`BEHIND_ANSWERS_MS`] after the
//!   bridge was woken. If the bridge has forgotten what was set in it, so has everything behind it, and is awake.

use core::ops::RangeInclusive;

use crate::pci::{
    self, HEADER_BRIDGE, HEADER_MULTIFUNCTION, KEEPS_ITSELF, MSI_ENABLE, MSI_X_ENABLE, MSI_X_MASK_ALL, POWER_STATE,
    WAKING_MS, capability, reg,
};

/// How long what is behind a bridge that has just been woken takes to answer: longer than the bridge.
pub const BEHIND_ANSWERS_MS: u64 = 60;

/// Where the capability is made up in a device that has none, behind everything else it has.
const MADE_UP: u8 = 0xF0;
/// The state in which a device sleeps and still has power.
const ASLEEP: u8 = 3;
/// In the upper half of the command register: there is a list of capabilities.
const HAS_LIST: u32 = 1 << 20;

/// What becomes of something that was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reaches {
    /// Nobody hears it.
    Nobody,
    /// The device, as it was written.
    Device,
    /// The device has woken by it: what [`Sleeper::woken`] names is to be written to it, and after that
    /// what was written.
    Awake,
}

/// A device that sleeps, or that has slept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sleeper {
    /// The register for the state of its power.
    power: u8,
    /// If that is made up: where the list of the capabilities went before.
    list: Option<u8>,
    state: u8,
    /// It does not forget what was set in it.
    keeps_itself: bool,
    /// What stands in the command register while it sleeps.
    command: u16,
    /// From when on the device answers, in microseconds, and what is behind it.
    answers_from: u64,
    behind_from: u64,
    /// The buses behind it, if it is a bridge.
    behind: Option<RangeInclusive<u8>>,
}

impl Sleeper {
    /// Has the device whose configuration space `read` reads fall asleep. Nothing is to be written to it
    /// for that but zeros to its command register. `None` if there is no room for the capability it lacks.
    pub fn new(read: impl Fn(u8) -> u32 + Copy, keeps_itself: bool) -> Option<Self> {
        let (power, list) = match pci::power_control(read) {
            Some(power) => (power, None),
            None => {
                let is_free = |offset: u8| read(offset) == 0;
                let last = pci::capabilities(read).map(|entry| entry.offset).max().unwrap_or(0);
                if last >= MADE_UP || !is_free(MADE_UP) || !is_free(MADE_UP + 4) {
                    return None;
                }
                let has_list = read(reg::COMMAND) & HAS_LIST != 0;
                (MADE_UP + 4, Some(if has_list { read(reg::CAPABILITIES) as u8 } else { 0 }))
            }
        };
        let kind = (read(reg::CACHE_LINE_SIZE) >> 16) as u8 & !HEADER_MULTIFUNCTION;
        let buses = read(reg::SECONDARY_BUS & !3).to_le_bytes();
        Some(Self {
            power,
            list,
            state: ASLEEP,
            keeps_itself,
            command: read(reg::COMMAND) as u16,
            answers_from: 0,
            behind_from: u64::MAX,
            behind: (kind == HEADER_BRIDGE && buses[1] != 0).then_some(buses[1]..=buses[2]),
        })
    }

    /// Whether nobody answers on `bus` because this is the bridge to it.
    pub fn hides(&self, bus: u8, now_us: u64) -> bool {
        now_us < self.behind_from && self.behind.as_ref().is_some_and(|behind| behind.contains(&bus))
    }

    /// Whether what is behind this bridge begins anew when it wakes.
    pub fn resets(&self, bus: u8) -> bool {
        !self.keeps_itself && self.behind.as_ref().is_some_and(|behind| behind.contains(&bus))
    }

    /// What is read in the register at `offset`, if the device itself has `value` there.
    pub fn read(&self, offset: u8, value: u32, now_us: u64) -> u32 {
        if now_us < self.answers_from {
            return u32::MAX;
        }
        let state = u32::from(self.state) | if self.keeps_itself { KEEPS_ITSELF } else { 0 };
        match (offset, self.list) {
            (reg::COMMAND, list) => {
                let status = value & 0xFFFF_0000 | if list.is_some() { HAS_LIST } else { 0 };
                status | if self.state == ASLEEP { self.command.into() } else { value & 0xFFFF }
            }
            (reg::CAPABILITIES, Some(_)) => value & 0xFFFF_FF00 | u32::from(MADE_UP),
            (MADE_UP, Some(next)) => 0x0003 << 16 | u32::from(next) << 8 | u32::from(capability::POWER),
            (offset, Some(_)) if offset == self.power => state,
            (offset, None) if offset == self.power => value & !(POWER_STATE | KEEPS_ITSELF) | state,
            _ => value,
        }
    }

    /// `value` is written to the register at `offset`.
    pub fn write(&mut self, offset: u8, value: u32, now_us: u64) -> Reaches {
        if now_us < self.answers_from {
            return Reaches::Nobody;
        }
        if offset == self.power {
            let was_asleep = core::mem::replace(&mut self.state, (value & POWER_STATE) as u8) == ASLEEP;
            if was_asleep && self.state == 0 {
                self.answers_from = now_us + WAKING_MS * 1000;
                self.behind_from = now_us + BEHIND_ANSWERS_MS * 1000;
                return Reaches::Awake;
            }
            return if self.list.is_some() { Reaches::Nobody } else { Reaches::Device };
        }
        if offset == reg::COMMAND && self.state == ASLEEP {
            self.command = value as u16;
            return Reaches::Nobody;
        }
        if self.list.is_some() && (MADE_UP..self.power + 4).contains(&offset) { Reaches::Nobody } else { Reaches::Device }
    }

    /// Whether the device has the register for its power itself, so that it hears what is written there.
    pub fn has_power_itself(&self) -> bool {
        self.list.is_none()
    }

    /// The registers that say something else when the device has woken, with what stands in them then.
    pub fn woken(&self, read: impl Fn(u8) -> u32 + Copy) -> impl Iterator<Item = (u8, u32)> {
        let forgotten = (!self.keeps_itself).then(|| Self::forgotten(read));
        // What was written there while it slept counts from now on.
        let command = self.keeps_itself.then_some((reg::COMMAND, self.command.into()));
        forgotten.into_iter().flatten().chain(command)
    }

    /// The registers that say nothing any more when a device begins anew, with what stands in them then.
    pub fn forgotten(read: impl Fn(u8) -> u32 + Copy) -> impl Iterator<Item = (u8, u32)> {
        /// Those of the header. The state of the device is not among them: it shares a register
        /// with the command, and its marks are taken back by ones, not by zeros.
        const HEADER: [u8; 13] = [0x04, 0x0C, 0x10, 0x14, 0x18, 0x1C, 0x20, 0x24, 0x28, 0x2C, 0x30, 0x38, 0x3C];
        let messages = pci::capabilities(read).filter_map(move |entry| {
            let on = match entry.id {
                capability::MSI => MSI_ENABLE,
                capability::MSI_X => MSI_X_ENABLE | MSI_X_MASK_ALL,
                _ => return None,
            };
            Some((entry.offset, read(entry.offset) & !on))
        });
        HEADER.into_iter().map(|offset| (offset, 0)).chain(messages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pci::tests::recorded::{self, Space};
    use crate::pci::{capabilities, kept, power_control};
    use std::cell::RefCell;

    /// A device with a sleeper before it, as the kernel puts it there in a test build.
    struct Bus {
        space: RefCell<Space>,
        sleeper: RefCell<Sleeper>,
    }

    impl Bus {
        fn new(space: &Space) -> Self {
            Self::with(space, false)
        }

        fn with(space: &Space, keeps_itself: bool) -> Self {
            let sleeper = Sleeper::new(|offset| space[offset as usize / 4], keeps_itself).unwrap();
            let mut space = *space;
            space[1] &= 0xFFFF_0000;
            Self { space: RefCell::new(space), sleeper: RefCell::new(sleeper) }
        }

        fn itself(&self, offset: u8) -> u32 {
            self.space.borrow()[offset as usize / 4]
        }

        fn read(&self, offset: u8, now: u64) -> u32 {
            self.sleeper.borrow().read(offset, self.itself(offset), now)
        }

        fn write(&self, offset: u8, value: u32, now: u64) {
            let reaches = self.sleeper.borrow_mut().write(offset, value, now);
            let put = |offset: u8, value: u32| {
                // The states and marks of the device cannot be written.
                let fixed = match offset {
                    0x04 => 0xFFFF_0000,
                    0x0C => 0xFFFF_0000,
                    0x3C if self.itself(0x0C) >> 16 & 0x7F == 0 => 0xFFFF_FF00,
                    0x3C => 0x0000_FF00,
                    0x2C if self.itself(0x0C) >> 16 & 0x7F == 0 => u32::MAX,
                    0x1C if self.itself(0x0C) >> 16 & 0x7F == 1 => 0xFFFF_0000,
                    _ => 0,
                };
                let mut space = self.space.borrow_mut();
                let register = &mut space[offset as usize / 4];
                *register = *register & fixed | value & !fixed;
            };
            if reaches == Reaches::Awake {
                let woken: Vec<_> = self.sleeper.borrow().woken(|offset| self.itself(offset)).collect();
                woken.into_iter().for_each(|(offset, value)| put(offset, value));
            }
            let is_heard = reaches == Reaches::Device || reaches == Reaches::Awake && self.sleeper.borrow().has_power_itself();
            if is_heard {
                put(offset, value);
            }
        }
    }

    const ALL: [&Space; 7] = [
        &recorded::QEMU_XHCI,
        &recorded::NEC_XHCI,
        &recorded::E1000E,
        &recorded::E1000,
        &recorded::ICH9_AHCI,
        &recorded::NVME,
        &recorded::ROOT_PORT,
    ];

    #[test]
    fn what_is_kept_brings_back_a_device_that_has_forgotten_everything() {
        for before in ALL {
            let bus = Bus::new(before);
            let read = |offset| bus.read(offset, 0);
            let power = power_control(read).unwrap();
            assert_eq!(read(power) & POWER_STATE, 3);
            assert_eq!(read(power) & KEEPS_ITSELF, 0);
            // It says what it was set to, and does nothing of it.
            assert_eq!(read(reg::COMMAND) as u16, before[1] as u16);
            assert_eq!(bus.itself(reg::COMMAND) as u16, 0);
            let saved: Vec<_> = kept(read).map(|kept| (kept, read(kept.offset))).collect();

            bus.write(power, pci::in_power_state(read(power), 0), 0);
            // Too early: nobody is there, and what is written is gone.
            assert_eq!(bus.read(reg::VENDOR_ID, 9_999), u32::MAX);
            bus.write(reg::BAR0, 0x1234_5000, 9_999);
            let read = |offset| bus.read(offset, 10_000);
            assert_eq!(read(power) & POWER_STATE, 0);
            assert_eq!([read(reg::COMMAND) as u16 as u32, read(0x10), read(0x24)], [0; 3], "it has forgotten nothing");
            for (kept, value) in saved {
                if (read(kept.offset) ^ value) & kept.bits != 0 {
                    bus.write(kept.offset, value & kept.bits, 10_000);
                }
            }
            for offset in (0..=0xFC).step_by(4).filter(|&offset| offset != power) {
                assert_eq!(bus.itself(offset), before[offset as usize / 4], "register {offset:#x}");
            }
        }
    }

    #[test]
    fn a_device_without_states_of_power_gets_them_and_loses_nothing() {
        for space in [&recorded::QEMU_XHCI, &recorded::ICH9_AHCI, &recorded::E1000, &recorded::ROOT_PORT] {
            let bus = Bus::new(space);
            let of = |entries: &mut dyn Iterator<Item = pci::Capability>| entries.map(|entry| (entry.id, entry.offset)).collect::<Vec<_>>();
            let played = of(&mut capabilities(|offset| bus.read(offset, 0)));
            let own = of(&mut capabilities(|offset| space[offset as usize / 4]));
            assert_eq!(played, [&[(capability::POWER, MADE_UP)], &own[..]].concat());
        }
        // One that has something there.
        let mut full = recorded::ICH9_AHCI;
        full[0xF4 / 4] = 1;
        assert_eq!(Sleeper::new(|offset| full[offset as usize / 4], false), None);
    }

    #[test]
    fn what_is_set_while_a_device_sleeps_does_nothing() {
        let bus = Bus::new(&recorded::ICH9_AHCI);
        bus.write(reg::COMMAND, 0x0406, 0);
        assert_eq!(bus.read(reg::COMMAND, 0) as u16, 0x0406);
        assert_eq!(bus.itself(reg::COMMAND) as u16, 0);
        // The size of a BAR can be measured.
        bus.write(0x24, 0xFFFF_F000, 0);
        assert_eq!(bus.read(0x24, 0), 0xFFFF_F000);
        // To the state it is in already, and not awake by that.
        bus.write(MADE_UP + 4, 3, 0);
        assert_eq!(bus.read(MADE_UP + 4, 0), 3);
        assert_eq!(bus.read(0x24, 0), 0xFFFF_F000);
    }

    #[test]
    fn a_device_that_keeps_itself_wakes_as_it_was() {
        for before in ALL {
            let bus = Bus::with(before, true);
            let read = |offset| bus.read(offset, 0);
            let power = power_control(read).unwrap();
            assert_eq!(read(power) & (POWER_STATE | KEEPS_ITSELF), 3 | KEEPS_ITSELF);
            assert_eq!(bus.itself(reg::COMMAND) as u16, 0);
            bus.write(power, pci::in_power_state(read(power), 0), 0);
            for offset in (0..=0xFC).step_by(4).filter(|&offset| offset != power) {
                assert_eq!(bus.itself(offset), before[offset as usize / 4], "register {offset:#x}");
            }
        }
    }

    #[test]
    fn a_bridge_that_sleeps_hides_what_is_behind_it() {
        let bus = Bus::new(&recorded::ROOT_PORT);
        let hides = |bus_number, now| bus.sleeper.borrow().hides(bus_number, now);
        assert!([0, 2].iter().all(|&number| !hides(number, 0)));
        assert!(hides(1, 1_000_000));
        bus.write(MADE_UP + 4, 0, 1_000_000);
        assert!(hides(1, 1_059_999));
        assert!(!hides(1, 1_060_000));
        // One device that is no bridge.
        assert!(!Bus::new(&recorded::NVME).sleeper.borrow().hides(0, 0));
        // What is behind it begins anew with it, if it does.
        let resets = |space, keeps_itself, bus_number| Bus::with(space, keeps_itself).sleeper.borrow().resets(bus_number);
        assert!(resets(&recorded::ROOT_PORT, false, 1));
        assert!(!resets(&recorded::ROOT_PORT, false, 2));
        assert!(!resets(&recorded::ROOT_PORT, true, 1));
        assert!(!resets(&recorded::NVME, false, 0));
    }
}
