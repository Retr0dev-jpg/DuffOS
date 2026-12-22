//! What is done with the registers of a Realtek adapter, and in which order.
//!
//! It is here, and not in the driver, because no emulator has most of these
//! adapters. The kernel gives [`Chip`] the registers of a real one; the tests
//! give it a made-up one, that goes back to its settings at a reset, answers
//! after a while, and does not forgive a register that is written while it is
//! locked. That shows that the steps fit together and that every wait has an
//! end. Whether a real chip agrees is not known.

use super::{
    COUNT, Cable, Family, GATE_CLOSED, Generation, KEEP_CLOCK, LOCKED, LONGEST, LOOK, SLEEP_ON_BUS, STOP_CLOCK,
    UNLOCKED, Version, cpcr, cr, link, link_8139, mcu, rcr, reg, tcr,
};

/// How the registers of an adapter are reached, and how time passes.
pub trait Registers {
    fn read8(&self, register: usize) -> u8;
    fn read16(&self, register: usize) -> u16;
    fn read32(&self, register: usize) -> u32;
    fn write8(&self, register: usize, value: u8);
    fn write16(&self, register: usize, value: u16);
    fn write32(&self, register: usize, value: u32);
    /// Returns after this many microseconds, or a little later.
    fn pause_us(&self, microseconds: u64);
}

/// A wait: how long it takes from one look at the adapter to the next, in
/// microseconds, and how many looks there are.
struct Patience(u64, u32);

/// For a reset, 100 ms in all. The adapters need far less.
const RESET: Patience = Patience(100, 1000);
/// For what is under way to end. An adapter that does not come to rest is
/// reset all the same: there is nothing better to do with it. The first of the
/// middle generation never say that they have.
const REST: Patience = Patience(100, 42);
/// For an answer of the chip that drives the cable.
const ANSWER: Patience = Patience(25, 40);
/// The pauses that have no sign for their end: after a request to come to
/// rest, after the gate was closed, after sending and receiving were switched
/// off, and after each access to the chip that drives the cable.
const AFTER_STOP_US: u64 = 100;
const AFTER_GATE_US: u64 = 2000;
const AFTER_OFF_US: u64 = 1000;
const AFTER_ACCESS_US: u64 = 20;

/// The bit that says "write" in the registers through which others are
/// reached. Its meaning changes with the answer: a write is done when it is
/// gone, and the value that was read is there when it has come.
const ACCESS: u32 = 1 << 31;
/// In the window of the later versions the registers of the chip that drives
/// the cable are here, two bytes each.
const PHY_IN_WINDOW: u32 = 0xA400;
/// Of the registers behind the other window: how the adapter's memory for
/// frames is divided between the firmware and the driver, and the two bits of
/// it that have the driver get all of it.
const DIVISION: u32 = 0xE8DE;
const DIVISION_OF_FIRMWARE: u16 = 1 << 14;
const DIVISION_ANEW: u16 = 1 << 15;

/// A Realtek adapter, as its registers show it.
pub struct Chip<R> {
    regs: R,
    family: Family,
    generation: Generation,
}

impl<R: Registers> Chip<R> {
    pub fn new(regs: R, family: Family) -> Self {
        let mut chip = Self {
            regs,
            family,
            generation: Generation::Early,
        };
        if let Some(version) = chip.version() {
            chip.generation = version.generation();
        }
        chip
    }

    /// Which chip it is. The 8139C+ is one of a kind.
    pub fn version(&self) -> Option<Version> {
        match self.family {
            Family::Cplus8139 => None,
            Family::Fast8136 | Family::Gigabit8168 => Some(Version::of(self.regs.read32(reg::TCR))),
        }
    }

    /// The address of the adapter: after a reset the one it was made with.
    pub fn address(&self) -> [u8; 6] {
        core::array::from_fn(|index| self.regs.read8(reg::IDR0 + index))
    }

    /// Gives the adapter this address.
    pub fn set_address(&self, address: [u8; 6]) {
        let [a, b, c, d, e, f] = address;
        self.unlocked(|| {
            // Some take the address over with the second write.
            self.regs.write32(reg::IDR4, u32::from_le_bytes([e, f, 0, 0]));
            self.regs.write32(reg::IDR0, u32::from_le_bytes([a, b, c, d]));
        });
    }

    /// Takes the adapter over from whoever had it, and resets it. `false` if
    /// it does not come out of its reset.
    pub fn take_over(&self) -> bool {
        if self.generation == Generation::Late {
            self.take_from_firmware();
        }
        self.reset()
    }

    /// Stops the adapter and resets it: afterwards it interrupts for nothing
    /// and does not touch the memory. `false` if it does not come out of its
    /// reset; then it may still use the memory it was given.
    pub fn reset(&self) -> bool {
        let regs = &self.regs;
        self.silence();
        regs.write32(reg::RCR, regs.read32(reg::RCR) & !rcr::ACCEPT);
        match (self.family, self.generation) {
            (Family::Cplus8139, _) => regs.write8(reg::CR, 0),
            (_, Generation::Late) => self.close_gate(),
            (_, generation) => {
                regs.write8(reg::CR, regs.read8(reg::CR) | cr::STOP);
                regs.pause_us(AFTER_STOP_US);
                if generation == Generation::Middle {
                    self.wait(REST, || regs.read32(reg::TCR) & tcr::EMPTY != 0);
                }
            }
        }
        regs.write8(reg::CR, cr::RESET);
        if !self.wait(RESET, || regs.read8(reg::CR) & cr::RESET == 0) {
            return false;
        }
        self.silence();
        true
    }

    /// Lets nothing interrupt, and forgets what would have.
    fn silence(&self) {
        self.regs.write16(reg::IMR, 0);
        self.forget();
    }

    /// Forgets what has happened. Nothing interrupts, so nobody asks; but some
    /// adapters that ran out of descriptors receive nothing more before this
    /// was seen.
    pub fn forget(&self) {
        self.regs.write16(reg::ISR, u16::MAX);
    }

    /// Keeps what comes in outside, and waits for what is inside to be dealt
    /// with.
    fn close_gate(&self) {
        let regs = &self.regs;
        regs.write32(reg::MISC, regs.read32(reg::MISC) | GATE_CLOSED);
        regs.pause_us(AFTER_GATE_US);
        self.wait(REST, || regs.read32(reg::TCR) & tcr::EMPTY != 0);
        self.wait(REST, || regs.read8(reg::MCU) & mcu::EMPTY == mcu::EMPTY);
    }

    /// The firmware has the adapter while the computer is off, to be woken
    /// over the network, and not every one lets go of it by itself.
    fn take_from_firmware(&self) {
        let regs = &self.regs;
        self.close_gate();
        regs.write8(reg::CR, regs.read8(reg::CR) & !(cr::TRANSMIT | cr::RECEIVE));
        regs.pause_us(AFTER_OFF_US);
        regs.write8(reg::MCU, regs.read8(reg::MCU) & !mcu::FIRMWARE);
        let lists_ready = || regs.read8(reg::MCU) & mcu::LISTS_READY != 0;
        self.change_inner(DIVISION, DIVISION_OF_FIRMWARE, 0);
        self.wait(REST, lists_ready);
        self.change_inner(DIVISION, 0, DIVISION_ANEW);
        self.wait(REST, lists_ready);
    }

    /// Sees to it that the chip that drives the cable is awake and offers the
    /// other end all it can. `false` if that chip does not answer.
    pub fn wake_cable(&self) -> bool {
        self.repair_cable().is_some()
    }

    fn repair_cable(&self) -> Option<()> {
        /// The register that says which registers the others are; 0: those
        /// that all such chips have.
        const PAGE: u32 = 31;
        /// The first 8168 can wake up with something in this one that keeps
        /// them from working.
        const LEFT_OVER: u32 = 14;
        let regs = &self.regs;
        if self.generation != Generation::Early {
            regs.write8(reg::PMCH, regs.read8(reg::PMCH) | KEEP_CLOCK);
        }
        if self.family != Family::Cplus8139 && self.generation != Generation::Late {
            self.write_phy(PAGE, 0)?;
            self.write_phy(LEFT_OVER, 0)?;
        }
        let offers_1000 = match self.family {
            Family::Gigabit8168 => Some(self.read_phy(Cable::OFFERS_1000)?),
            Family::Cplus8139 | Family::Fast8136 => None,
        };
        let held = Cable {
            control: self.read_phy(Cable::CONTROL)?,
            offers: self.read_phy(Cable::OFFERS)?,
            offers_1000,
        };
        let Some(wanted) = held.repaired(self.link().0) else {
            return Some(());
        };
        self.write_phy(Cable::OFFERS, wanted.offers)?;
        if let Some(offers) = wanted.offers_1000 {
            self.write_phy(Cable::OFFERS_1000, offers)?;
        }
        self.write_phy(Cable::CONTROL, wanted.control)
    }

    /// Gives the adapter its rings, which begin at these addresses, and lets
    /// it receive and send.
    pub fn run(&self, receive: u64, transmit: u64) {
        let regs = &self.regs;
        self.unlocked(|| {
            if self.generation != Generation::Early {
                regs.write8(reg::CONFIG2, regs.read8(reg::CONFIG2) & !STOP_CLOCK);
                regs.write8(reg::CONFIG5, regs.read8(reg::CONFIG5) & !SLEEP_ON_BUS);
            }
            // First of all, for it can spoil the addresses of the rings.
            regs.write16(reg::CPCR, cpcr::on(regs.read16(reg::CPCR)));
            regs.write16(reg::RMS, LONGEST);
            for (ring, address) in [(reg::TNPDS, transmit), (reg::RDSAR, receive)] {
                self.write_address(ring, address);
            }
        });
        if self.generation != Generation::Early {
            regs.write32(reg::MISC, regs.read32(reg::MISC) & !GATE_CLOSED);
        }
        // These two are only taken by an adapter that sends and receives.
        regs.write8(reg::CR, cr::TRANSMIT | cr::RECEIVE);
        regs.write32(reg::TCR, tcr::on(regs.read32(reg::TCR)));
        regs.write32(reg::RCR, rcr::on(self.generation));
    }

    /// Whether the adapter says that it sends and receives.
    pub fn is_running(&self) -> bool {
        const BOTH: u8 = cr::TRANSMIT | cr::RECEIVE;
        self.regs.read8(reg::CR) & BOTH == BOTH
    }

    /// Has the adapter look into the transmit ring.
    pub fn look_for_frames(&self) {
        let register = match self.family {
            Family::Cplus8139 => reg::TPPOLL_8139,
            Family::Fast8136 | Family::Gigabit8168 => reg::TPPOLL,
        };
        self.regs.write8(register, LOOK);
    }

    /// The link: up or not, megabits a second, full duplex or not.
    pub fn link(&self) -> (bool, u32, bool) {
        if self.family != Family::Cplus8139 {
            return link(self.regs.read8(reg::PHY_STATUS));
        }
        let (up, speed) = link_8139(self.regs.read8(reg::MSR));
        let ends = self.read_phy(Cable::OFFERS).zip(self.read_phy(Cable::PARTNER));
        (up, speed, ends.is_some_and(|(offers, partner)| Cable::is_full_duplex(offers, partner, speed)))
    }

    /// Has the adapter write its counters to `address`, a multiple of 64.
    /// They are there when [`Chip::has_counted`] says so.
    pub fn count(&self, address: u64) {
        self.write_address(reg::TALLY, address);
        self.regs.write32(reg::TALLY, address as u32 | COUNT);
    }

    pub fn has_counted(&self) -> bool {
        self.regs.read32(reg::TALLY) & COUNT == 0
    }

    /// Looks as often as `patience` says whether something is `done`, and
    /// once more at the end.
    fn wait(&self, patience: Patience, done: impl Fn() -> bool) -> bool {
        let Patience(step_us, looks) = patience;
        for _ in 0..looks {
            if done() {
                return true;
            }
            self.regs.pause_us(step_us);
        }
        done()
    }

    /// Runs `f` while the settings can be changed.
    fn unlocked<T>(&self, f: impl FnOnce() -> T) -> T {
        self.regs.write8(reg::LOCK, UNLOCKED);
        let result = f();
        self.regs.write8(reg::LOCK, LOCKED);
        result
    }

    /// Writes an address into two registers, of which the first takes the low
    /// half. The adapter takes both when that one is written, so it is last.
    fn write_address(&self, register: usize, address: u64) {
        self.regs.write32(register + 4, (address >> 32) as u32);
        self.regs.write32(register, address as u32);
    }

    /// Changes a register behind the window of the later versions.
    fn change_inner(&self, address: u32, clear: u16, set: u16) {
        let regs = &self.regs;
        regs.write32(reg::OCPDR, address << 15);
        let value = regs.read32(reg::OCPDR) as u16 & !clear | set;
        regs.write32(reg::OCPDR, ACCESS | address << 15 | value as u32);
    }

    /// Reads a register of the chip that drives the cable. `None` if it does
    /// not answer.
    fn read_phy(&self, register: u32) -> Option<u16> {
        if self.family == Family::Cplus8139 {
            return Some(self.regs.read16(phy_8139(register)));
        }
        let (window, place) = self.phy(register);
        self.regs.write32(window, place);
        let done = self.wait(ANSWER, || self.regs.read32(window) & ACCESS != 0);
        let value = self.regs.read32(window) as u16;
        self.regs.pause_us(AFTER_ACCESS_US);
        done.then_some(value)
    }

    /// Writes a register of the chip that drives the cable. `None` if it does
    /// not answer.
    fn write_phy(&self, register: u32, value: u16) -> Option<()> {
        if self.family == Family::Cplus8139 {
            self.unlocked(|| self.regs.write16(phy_8139(register), value));
            return Some(());
        }
        let (window, place) = self.phy(register);
        self.regs.write32(window, ACCESS | place | value as u32);
        let done = self.wait(ANSWER, || self.regs.read32(window) & ACCESS == 0);
        self.regs.pause_us(AFTER_ACCESS_US);
        done.then_some(())
    }

    /// The register through which the one with this number of the chip that
    /// drives the cable is reached, and what is written there to name it.
    fn phy(&self, register: u32) -> (usize, u32) {
        match self.generation {
            Generation::Late => (reg::GPHY_OCP, (PHY_IN_WINDOW + register * 2) << 15),
            Generation::Early | Generation::Middle => (reg::PHYAR, register << 16),
        }
    }
}

/// Where the 8139 has a register of the chip that drives the cable.
const fn phy_8139(register: u32) -> usize {
    match register {
        Cable::CONTROL => reg::BMCR,
        // Between the two is what the chip can do and does.
        _ => reg::BMCR + 4 + (register - Cable::OFFERS) as usize * 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    /// Chips that differ in what has to be done, by Realtek's number.
    const CHIPS: [(Family, u32); 14] = [
        (Family::Cplus8139, 0x748),
        (Family::Fast8136, 0x340),
        (Family::Fast8136, 0x409),
        (Family::Gigabit8168, 0x380),
        (Family::Gigabit8168, 0x3C0),
        (Family::Gigabit8168, 0x281),
        (Family::Gigabit8168, 0x2C1),
        (Family::Gigabit8168, 0x2C8),
        (Family::Fast8136, 0x448),
        (Family::Gigabit8168, 0x488),
        (Family::Gigabit8168, 0x4C0),
        (Family::Fast8136, 0x509),
        (Family::Gigabit8168, 0x541),
        (Family::Gigabit8168, 0x6C0),
    ];
    const ADDRESS: [u8; 6] = [0x00, 0xE0, 0x4C, 0x12, 0x34, 0x56];
    const RECEIVE: u64 = 0x1234_5000;
    const TRANSMIT: u64 = 0x2345_6000;
    const COUNTERS: u64 = 0x3456_7000;

    /// What is wrong with a chip.
    #[derive(Clone, Copy, PartialEq)]
    enum Fault {
        None,
        StaysInReset,
        /// The part that drives the cable does not answer.
        SilentPhy,
        /// Nothing in it ever comes to rest.
        NeverRests,
    }

    /// A chip as the documents describe it. It begins as a system before may
    /// have left it: it receives, may interrupt, has other settings, its gate
    /// is closed, the firmware has it, and the part that drives the cable is
    /// asleep and offers the lowest speed.
    struct Fake {
        family: Family,
        number: u32,
        fault: Fault,
        bytes: [u8; reg::END],
        phy: [u16; 32],
        inner: BTreeMap<u32, u16>,
        now_us: u64,
        /// When the reset, the access to the part for the cable, the counting
        /// and the lists are done.
        reset_done_us: u64,
        answer: Option<(u64, u32)>,
        counted_us: u64,
        lists_ready_us: u64,
        at_rest_us: u64,
        negotiated: usize,
        looked: usize,
    }

    impl Fake {
        fn left_behind(family: Family, number: u32) -> Self {
            let mut chip = Self {
                family,
                number,
                fault: Fault::None,
                bytes: [0; reg::END],
                phy: [0; 32],
                inner: BTreeMap::from([(DIVISION, DIVISION_OF_FIRMWARE)]),
                now_us: 0,
                reset_done_us: 0,
                answer: None,
                counted_us: 0,
                lists_ready_us: u64::MAX,
                at_rest_us: u64::MAX,
                negotiated: 0,
                looked: 0,
            };
            chip.bytes[reg::CR] = cr::TRANSMIT | cr::RECEIVE;
            chip.set(reg::RCR, 4, 0x0000_070F);
            chip.set(reg::IMR, 2, 0xFFFF);
            chip.set(reg::ISR, 2, 0x0015);
            chip.set(reg::CPCR, 2, 0x2070);
            chip.set(reg::CONFIG2, 1, 0xBD);
            chip.set(reg::CONFIG5, 1, 0x43);
            chip.set(reg::MISC, 4, GATE_CLOSED | 1);
            chip.set(reg::MCU, 1, mcu::FIRMWARE as u32);
            chip.phy[Cable::CONTROL as usize] = 1 << 12 | 1 << 11;
            chip.phy[Cable::OFFERS as usize] = 0x0C61;
            chip.phy[Cable::PARTNER as usize] = 0xC5E1;
            chip.phy[31] = 5;
            chip
        }

        fn get(&self, register: usize, width: usize) -> u32 {
            (0..width).fold(0, |value, index| value | (self.bytes[register + index] as u32) << (index * 8))
        }

        fn set(&mut self, register: usize, width: usize, value: u32) {
            self.bytes[register..register + width].copy_from_slice(&value.to_le_bytes()[..width]);
        }

        fn generation(&self) -> Generation {
            match self.family {
                Family::Cplus8139 => Generation::Early,
                _ => Version::of(self.number << 20).generation(),
            }
        }

        /// Every register is touched in its own width, only where the chip
        /// has it, and not in the middle of a reset.
        fn check(&self, register: usize, width: usize) {
            let is_8139 = self.family == Family::Cplus8139;
            let generation = self.generation();
            let (expected, there) = match register {
                0..6 if width == 1 => (1, true),
                reg::IDR0 | reg::IDR4 | reg::TCR | reg::RCR => (4, true),
                reg::TALLY | reg::TNPDS | reg::RDSAR | 0x14 | 0x24 | 0xE8 => (4, true),
                reg::CR | reg::LOCK => (1, true),
                reg::IMR | reg::ISR | reg::RMS | reg::CPCR => (2, true),
                reg::MSR | reg::TPPOLL_8139 => (1, is_8139),
                0x62 | 0x66 | 0x68 if is_8139 => (2, true),
                reg::TPPOLL | reg::PHY_STATUS => (1, !is_8139),
                reg::PHYAR => (4, !is_8139 && generation != Generation::Late),
                reg::CONFIG2 | reg::CONFIG5 | reg::PMCH => (1, generation != Generation::Early),
                reg::MISC => (4, generation != Generation::Early),
                reg::MCU => (1, generation == Generation::Late),
                reg::OCPDR | reg::GPHY_OCP => (4, generation == Generation::Late),
                _ => panic!("nobody knows of a register at {register:#x}"),
            };
            assert!(there, "{:03x} has no register at {register:#x}", self.number);
            assert_eq!(width, expected, "register {register:#x}");
            assert!(self.now_us >= self.reset_done_us || register == reg::CR, "{register:#x} during the reset");
        }

        fn is_unlocked(&self) -> bool {
            self.bytes[reg::LOCK] == UNLOCKED
        }

        fn has_link(&self) -> bool {
            self.phy[Cable::CONTROL as usize] & 1 << 11 == 0 && self.negotiated > 0
        }

        fn is_at_rest(&self) -> bool {
            self.fault != Fault::NeverRests && self.now_us >= self.at_rest_us
        }

        fn read(&mut self, register: usize, width: usize) -> u32 {
            self.check(register, width);
            let held = self.get(register, width);
            match register {
                reg::CR if self.now_us < self.reset_done_us => cr::RESET as u32,
                // The first of the middle generation never say it.
                reg::TCR if self.is_at_rest() && self.number != 0x2C1 => held | self.number << 20 | tcr::EMPTY,
                reg::TCR => held | self.number << 20,
                reg::MCU => {
                    let rest = if self.is_at_rest() { mcu::EMPTY } else { 0 };
                    let lists = if self.now_us >= self.lists_ready_us { mcu::LISTS_READY } else { 0 };
                    held | (rest | lists) as u32
                }
                reg::MSR => 0xD0 | if self.has_link() { 0 } else { 1 << 2 },
                reg::PHY_STATUS if self.has_link() => match self.phy[Cable::OFFERS_1000 as usize] {
                    0 => 0x0B,
                    _ => 0x13,
                },
                0x62 if self.family == Family::Cplus8139 => self.phy[Cable::CONTROL as usize] as u32,
                0x66 => self.phy[Cable::OFFERS as usize] as u32,
                0x68 => self.phy[Cable::PARTNER as usize] as u32,
                reg::PHYAR | reg::GPHY_OCP => match self.answer {
                    Some((when, answer)) if self.now_us >= when => answer,
                    // Not yet: what was asked, as it was asked.
                    _ => held,
                },
                reg::TALLY if self.now_us >= self.counted_us => held & !COUNT,
                _ => held,
            }
        }

        fn write(&mut self, register: usize, width: usize, value: u32) {
            self.check(register, width);
            let settings = [reg::IDR0, reg::IDR4, reg::CONFIG2, reg::CONFIG5, 0x62, 0x66];
            assert!(self.is_unlocked() || !settings.contains(&register), "{register:#x} is locked");
            let is_on = self.bytes[reg::CR] & (cr::TRANSMIT | cr::RECEIVE) != 0;
            match register {
                reg::CR if value & cr::RESET as u32 != 0 => return self.reset(),
                reg::CR if value & cr::STOP as u32 != 0 => self.at_rest_us = self.now_us + 300,
                reg::TCR | reg::RCR if !is_on => return,
                reg::ISR => return self.set(register, width, self.get(register, width) & !value),
                reg::MISC if value & GATE_CLOSED != 0 => self.at_rest_us = self.now_us + 300,
                reg::CPCR => {
                    // As some chips do.
                    self.set(reg::TNPDS, 4, 0xBAD0_BAD0);
                    self.set(reg::RDSAR, 4, 0xBAD0_BAD0);
                }
                reg::TALLY if value & COUNT != 0 => self.counted_us = self.now_us + 50,
                reg::TPPOLL | reg::TPPOLL_8139 => {
                    assert_eq!(value, LOOK as u32);
                    self.looked += 1;
                }
                0x62 => self.write_phy(Cable::CONTROL, value as u16),
                0x66 => self.write_phy(Cable::OFFERS, value as u16),
                reg::PHYAR => self.access_phy(value, value >> 16 & 0x1F),
                reg::GPHY_OCP => {
                    let place = behind_window(value);
                    assert!((0xA400..0xA440).contains(&place), "{place:#x}");
                    self.access_phy(value, (place - 0xA400) / 2);
                }
                reg::OCPDR => {
                    let place = behind_window(value);
                    if value & ACCESS == 0 {
                        let held = self.inner.get(&place).copied().unwrap_or(0);
                        return self.set(register, width, held as u32);
                    }
                    self.inner.insert(place, value as u16);
                    self.lists_ready_us = self.now_us + 500;
                }
                _ => {}
            }
            self.set(register, width, value);
        }

        fn access_phy(&mut self, value: u32, register: u32) {
            assert!(self.answer.is_none_or(|(when, _)| self.now_us >= when), "the last access is not over");
            let when = if self.fault == Fault::SilentPhy { u64::MAX } else { self.now_us + 60 };
            let answer = if value & ACCESS != 0 {
                self.write_phy(register, value as u16);
                value & !ACCESS
            } else {
                assert!(self.generation() == Generation::Late || self.phy[31] == 0, "these are other registers");
                ACCESS | value & !0xFFFF | self.phy[register as usize] as u32
            };
            self.answer = Some((when, answer));
        }

        fn write_phy(&mut self, register: u32, value: u16) {
            self.phy[register as usize] = value;
            if register == Cable::CONTROL && value & 1 << 9 != 0 {
                self.negotiated += 1;
            }
        }

        /// What a reset brings back, and what it does not.
        fn reset(&mut self) {
            self.reset_done_us = if self.fault == Fault::StaysInReset { u64::MAX } else { self.now_us + 300 };
            for (register, width) in [(reg::TNPDS, 4), (reg::RDSAR, 4), (reg::CPCR, 2), (reg::RCR, 4)] {
                self.set(register, width, 0);
            }
            self.bytes[reg::CR] = 0;
            self.bytes[..6].copy_from_slice(&ADDRESS);
            // It may let interrupts through again.
            self.set(reg::IMR, 2, 0xFFFF);
            self.set(reg::ISR, 2, 0x8000);
        }

        /// Whether a frame for this computer gets into its memory.
        fn receives(&self) -> bool {
            let rings = self.get(reg::CPCR, 2);
            self.bytes[reg::CR] & cr::RECEIVE != 0
                && self.get(reg::RCR, 4) & rcr::ACCEPT == 0b1010
                && rings & 0b11 == 0b11
                && self.get(reg::RDSAR, 4) as u64 == RECEIVE
                && (self.generation() == Generation::Early || self.get(reg::MISC, 4) & GATE_CLOSED == 0)
                && (self.generation() != Generation::Late
                    || self.bytes[reg::MCU] & mcu::FIRMWARE == 0 && self.inner[&DIVISION] == DIVISION_ANEW)
        }

        fn sends(&self) -> bool {
            self.bytes[reg::CR] & cr::TRANSMIT != 0 && self.get(reg::TNPDS, 4) as u64 == TRANSMIT
        }

        fn interrupts(&self) -> bool {
            self.get(reg::IMR, 2) != 0
        }
    }

    impl Registers for RefCell<Fake> {
        fn read8(&self, register: usize) -> u8 {
            self.borrow_mut().read(register, 1) as u8
        }

        fn read16(&self, register: usize) -> u16 {
            self.borrow_mut().read(register, 2) as u16
        }

        fn read32(&self, register: usize) -> u32 {
            self.borrow_mut().read(register, 4)
        }

        fn write8(&self, register: usize, value: u8) {
            self.borrow_mut().write(register, 1, value as u32);
        }

        fn write16(&self, register: usize, value: u16) {
            self.borrow_mut().write(register, 2, value as u32);
        }

        fn write32(&self, register: usize, value: u32) {
            self.borrow_mut().write(register, 4, value);
        }

        fn pause_us(&self, microseconds: u64) {
            self.borrow_mut().now_us += microseconds;
        }
    }

    /// Which register behind a window is meant: they are two bytes wide, so
    /// the lowest bit of the place is none, and belongs to the value.
    fn behind_window(value: u32) -> u32 {
        value >> 16 << 1 & 0xFFFF
    }

    fn chip(family: Family, number: u32, fault: Fault) -> Chip<RefCell<Fake>> {
        let mut fake = Fake::left_behind(family, number);
        fake.fault = fault;
        Chip::new(RefCell::new(fake), family)
    }

    fn milliseconds(chip: &Chip<RefCell<Fake>>) -> u64 {
        chip.regs.borrow().now_us / 1000
    }

    #[test]
    fn every_chip_receives_and_sends_whatever_was_left_behind() {
        for (family, number) in CHIPS {
            let chip = chip(family, number, Fault::None);
            assert!(chip.take_over(), "{number:03x}");
            assert_eq!(chip.address(), ADDRESS);
            assert!(!chip.regs.borrow().interrupts() && !chip.is_running(), "{number:03x}");
            assert!(chip.wake_cable(), "{number:03x}");
            chip.run(RECEIVE, TRANSMIT);
            assert!(chip.is_running());
            {
                let fake = chip.regs.borrow();
                assert!(fake.receives() && fake.sends() && !fake.interrupts(), "{number:03x}");
                assert!(!fake.is_unlocked(), "{number:03x}");
                assert_eq!((fake.get(reg::RMS, 2), fake.get(reg::ISR, 2)), (1536, 0), "{number:03x}");
                // No long addresses and no marks taken out of the frames.
                assert_eq!(fake.get(reg::CPCR, 2) & 0x70, 0, "{number:03x}");
                if fake.generation() != Generation::Early {
                    let held = [reg::CONFIG2, reg::CONFIG5, reg::PMCH].map(|register| fake.bytes[register]);
                    assert_eq!(held, [0x3D, 0x42, KEEP_CLOCK], "{number:03x}");
                }
                assert_eq!(fake.phy[Cable::OFFERS as usize], 0x0DE1, "{number:03x}");
                let offers_1000 = if family == Family::Gigabit8168 { 0x0200 } else { 0 };
                assert_eq!(fake.phy[Cable::OFFERS_1000 as usize], offers_1000, "{number:03x}");
            }
            let speed = if family == Family::Gigabit8168 { 1000 } else { 100 };
            assert_eq!(chip.link(), (true, speed, true), "{number:03x}");
            chip.look_for_frames();
            assert_eq!(chip.regs.borrow().looked, 1);
            // All of it takes a moment, for the computer waits.
            assert!(milliseconds(&chip) < 20, "{number:03x}: {} ms", milliseconds(&chip));

            assert!(chip.reset(), "{number:03x}");
            let fake = chip.regs.borrow();
            assert!(!fake.receives() && !fake.sends() && !fake.interrupts(), "{number:03x}");
        }
    }

    #[test]
    fn a_cable_that_is_well_is_left_alone() {
        for (family, number) in CHIPS {
            let chip = chip(family, number, Fault::None);
            assert!(chip.take_over() && chip.wake_cable() && chip.wake_cable(), "{number:03x}");
            assert_eq!(chip.regs.borrow().negotiated, 1, "{number:03x}");
        }
    }

    #[test]
    fn no_wait_is_without_an_end() {
        for (family, number) in CHIPS {
            let stuck = chip(family, number, Fault::StaysInReset);
            assert!(!stuck.take_over(), "{number:03x}");
            assert!((100..150).contains(&milliseconds(&stuck)), "{number:03x}: {} ms", milliseconds(&stuck));

            // One that never comes to rest is started all the same.
            let restless = chip(family, number, Fault::NeverRests);
            assert!(restless.take_over() && restless.wake_cable(), "{number:03x}");
            restless.run(RECEIVE, TRANSMIT);
            assert!(restless.regs.borrow().receives(), "{number:03x}");
            assert!(milliseconds(&restless) < 50, "{number:03x}: {} ms", milliseconds(&restless));

            let silent = chip(family, number, Fault::SilentPhy);
            assert!(silent.take_over(), "{number:03x}");
            // The registers of the 8139 are its own.
            assert_eq!(silent.wake_cable(), family == Family::Cplus8139, "{number:03x}");
            assert!(milliseconds(&silent) < 50, "{number:03x}: {} ms", milliseconds(&silent));
        }
    }

    #[test]
    fn the_adapter_is_given_an_address() {
        for (family, number) in CHIPS {
            let chip = chip(family, number, Fault::None);
            assert!(chip.take_over());
            chip.set_address([0x02, 0x11, 0x22, 0x33, 0x44, 0x55]);
            assert_eq!(chip.address(), [0x02, 0x11, 0x22, 0x33, 0x44, 0x55], "{number:03x}");
            assert!(!chip.regs.borrow().is_unlocked(), "{number:03x}");
        }
    }

    #[test]
    fn the_counters_are_there_after_a_while() {
        let chip = chip(Family::Gigabit8168, 0x541, Fault::None);
        assert!(chip.take_over());
        chip.run(RECEIVE, TRANSMIT);
        chip.count(COUNTERS);
        assert_eq!(chip.regs.borrow().get(reg::TALLY, 4) as u64, COUNTERS | COUNT as u64);
        assert!(!chip.has_counted());
        chip.regs.pause_us(50);
        assert!(chip.has_counted());
    }
}
