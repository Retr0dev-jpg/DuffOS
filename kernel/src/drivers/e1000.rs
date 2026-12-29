//! Driver for the Intel e1000 family of Ethernet adapters: the 82540EM
//! (QEMU's `e1000`), the 82545EM (VMware's `e1000`) and the 82574L
//! (`e1000e` in both), their relatives on PCI Express, and the adapters in
//! Intel's chipsets, with an 82577 to 82579 or an I217 to I219 beside them.
//!
//! An adapter interrupts when a frame has come in, and when the cable has changed.
//! That wakes the network's task, and the task looks at the receive ring
//! ([`crate::net::interrupt`]). Those on PCI Express and those in a chipset do it
//! by message (MSI), the older ones by their line. If no interrupt arrives, all of
//! them stay masked, and the task looks at the ring when the timer says a frame has
//! come (see [`crate::net`]).
//!
//! Frames are handed over in two rings ([`crate::net::rings`]). The
//! registers, the bits and the descriptors are in `duffos_kcore::e1000`,
//! where they are tested.

use alloc::boxed::Box;

use duffos_kcore::e1000::{self as chip, Eeprom, Family, Legacy, Model, cause, ctrl, rctl, reg, tctl};
use duffos_net::{Counters, Link, Mac};

use super::pci::{self, Device};
use crate::irq::{Kinds, Mode};
use crate::mm::mmio::MmioRegion;
use crate::net::adapter::{self, Adapter, Peek, Place, StartError};
use crate::net::interrupt::{self, Causes};
use crate::net::rings::{RING, RING_BYTES, Rings};
use crate::time::{self, Deadline};

/// How long the adapter is given to come out of a reset.
const RESET_TIMEOUT_MS: u64 = 100;
/// How long a word of the EEPROM may take to be read.
const EEPROM_TIMEOUT_MS: u64 = 20;

/// One adapter that runs.
pub struct E1000 {
    regs: MmioRegion,
    model: &'static Model,
    place: Place,
    mac: Mac,
    rings: Rings<Legacy>,
    stopped: bool,
}

/// The model of the adapter at `device`, if this driver knows it.
pub fn model(device: &Device) -> Option<&'static dyn adapter::Model> {
    // No emulator has an adapter of a chipset. A test build takes the
    // 82574L, their nearest relative, for one, so that what is done for them
    // alone is done at all; the 82574L has the registers and heeds none of
    // the bits that are there for faults of the others.
    const TAKEN_FOR: u16 = 0x15B8;
    let device_id = match device.device_id {
        0x10D3 if cfg!(feature = "force-pch") => TAKEN_FOR,
        device_id => device_id,
    };
    chip::model(device.vendor_id, device_id).map(|model| model as &dyn adapter::Model)
}

impl adapter::Model for Model {
    fn name(&self) -> &'static str {
        self.name
    }

    fn tried(&self) -> bool {
        self.tried
    }

    fn start(&'static self, device: &Device) -> Result<Box<dyn Adapter>, StartError> {
        let regs = adapter::registers(device, reg::END)?;
        // A known fault of the 82571 to 82574 and the 82583.
        if self.family == Family::Express {
            adapter::keep_link_awake(device);
        }
        let place = Place::Pci(device.location);
        match E1000::start(regs.clone(), self, place) {
            Ok(adapter) => Ok(Box::new(adapter)),
            Err(error) => {
                adapter::tell_registers(place, &regs, &reg::TOLD);
                Err(error)
            }
        }
    }
}

/// The address in the address registers, where a reset loads it. They are in
/// the same place in the adapters that came after this family.
pub(super) fn mac_in_registers(regs: &MmioRegion) -> Option<Mac> {
    chip::mac_from_registers(regs.read32(reg::RAL0), regs.read32(reg::RAH0)).map(Mac).filter(|mac| mac.is_unicast())
}

impl E1000 {
    /// Takes over the adapter with these registers, which is `model`: resets
    /// it, reads its address, gives it its rings, and lets it receive and
    /// send.
    fn start(regs: MmioRegion, model: &'static Model, place: Place) -> Result<Self, StartError> {
        let family = model.family;
        // The firmware has left the address there, too.
        let left = mac_in_registers(&regs);
        if !Self::reset(&regs, family) {
            return Err(StartError::ResetTimeout);
        }
        adapter::change(&regs, family.faults());

        let mac = mac_in_registers(&regs)
            .or_else(|| Self::mac_in_eeprom(&regs, family.eeprom()?))
            .or(left)
            .ok_or(StartError::NoAddress)?;
        let (low, high) = chip::mac_to_registers(mac.0);
        regs.write32(reg::RAL0, low);
        regs.write32(reg::RAH0, high);
        for entry in 0..family.groups() {
            regs.write32(reg::MTA + entry * 4, 0);
        }

        let rings = Rings::new()?;
        let (receive, transmit) = (rings.receive_address(), rings.transmit_address());
        regs.write32(reg::RDBAL, receive as u32);
        regs.write32(reg::RDBAH, (receive >> 32) as u32);
        regs.write32(reg::RDLEN, RING_BYTES as u32);
        regs.write32(reg::RDH, 0);
        regs.write32(reg::RDT, 0);
        regs.write32(reg::TDBAL, transmit as u32);
        regs.write32(reg::TDBAH, (transmit >> 32) as u32);
        regs.write32(reg::TDLEN, RING_BYTES as u32);
        regs.write32(reg::TDH, 0);
        regs.write32(reg::TDT, 0);
        adapter::change(&regs, family.rings());
        if let Some(gaps) = family.gaps() {
            regs.write32(reg::TIPG, gaps);
        }

        // The link: up, at the speed the other end offers. The chip that
        // drives the cable is left as the firmware has set it up.
        regs.write32(reg::CTRL, family.control(regs.read32(reg::CTRL)));
        regs.write32(reg::RCTL, rctl::EN | rctl::BAM | rctl::SECRC);
        // Every descriptor but the last is the adapter's to fill. It is told
        // so once it receives, which is the order that every model takes.
        regs.write32(reg::RDT, (RING - 1) as u32);
        regs.write32(reg::TCTL, tctl::on(regs.read32(reg::TCTL)));
        let _ = regs.read32(reg::MPC);

        Ok(Self {
            regs,
            model,
            place,
            mac,
            rings,
            stopped: false,
        })
    }

    /// Silences the adapter and resets it. `false` if it did not come out of
    /// its reset; then it may still use the memory it was given.
    fn reset(regs: &MmioRegion, family: Family) -> bool {
        // No interrupts, before and after the reset, which lets them all
        // through again.
        regs.write32(reg::IMC, u32::MAX);
        regs.write32(reg::RCTL, 0);
        regs.write32(reg::TCTL, 0);
        adapter::change(regs, family.faults());
        let (before_ms, after_ms) = family.reset_pauses_ms();
        time::delay_us(before_ms * 1000);
        regs.write32(reg::CTRL, regs.read32(reg::CTRL) | ctrl::RST);
        // No register is read before this pause is over.
        time::delay_us(after_ms * 1000);
        let deadline = Deadline::after_ms(RESET_TIMEOUT_MS);
        while regs.read32(reg::CTRL) & ctrl::RST != 0 {
            if deadline.expired() {
                return false;
            }
            time::delay_us(100);
        }
        regs.write32(reg::IMC, u32::MAX);
        let _ = regs.read32(reg::ICR);
        true
    }

    /// Empties the rings before the last reset of an adapter that could hang in
    /// it, if the adapter says that this has to be done.
    ///
    /// Only for rings that the driver has made. What a system before this one
    /// may have left in the adapter cannot be emptied: the memory it was in
    /// belongs to somebody else by now.
    fn empty_rings(&mut self) {
        let Place::Pci(location) = self.place;
        let not_empty = || {
            pci::device_at(location)
                .is_some_and(|device| device.own_register(chip::RING_STATUS) & chip::RINGS_NOT_EMPTY != 0)
        };
        let regs = &self.regs;
        adapter::change(regs, self.model.family.faults());
        if !not_empty() {
            return;
        }
        regs.write32(reg::TCTL, regs.read32(reg::TCTL) | tctl::EN);
        let piece = chip::piece_without_end(self.rings.transmit_address());
        regs.write32(reg::TDT, self.rings.put_by_hand(piece) as u32);
        time::delay_us(200);
        if !not_empty() {
            return;
        }
        // Then it is the other one. What it is told about the ring counts from
        // when it receives.
        let receive = regs.read32(reg::RCTL) & !rctl::EN;
        for (register, value) in [
            (reg::RCTL, receive),
            (reg::RXDCTL, chip::fetch_ahead(regs.read32(reg::RXDCTL))),
            (reg::RCTL, receive | rctl::EN),
            (reg::RCTL, receive),
        ] {
            regs.write32(register, value);
            let _ = regs.read32(reg::STATUS);
            time::delay_us(100);
        }
    }

    /// The address in the first three words of the EEPROM.
    fn mac_in_eeprom(regs: &MmioRegion, eeprom: Eeprom) -> Option<Mac> {
        let mut words = [0u16; 3];
        for (index, word) in words.iter_mut().enumerate() {
            regs.write32(reg::EERD, eeprom.read_command(index as u8));
            let deadline = Deadline::after_ms(EEPROM_TIMEOUT_MS);
            *word = loop {
                if let Some(word) = eeprom.read_result(regs.read32(reg::EERD)) {
                    break word;
                }
                if deadline.expired() {
                    return None;
                }
                time::delay_us(50);
            };
        }
        Some(Mac(chip::mac_from_eeprom(words))).filter(|mac| mac.is_unicast())
    }
}

impl Adapter for E1000 {
    fn name(&self) -> &'static str {
        self.model.name
    }

    fn place(&self) -> Place {
        self.place
    }

    fn mac(&self) -> Mac {
        self.mac
    }

    fn rings(&self) -> (usize, usize) {
        (RING, RING)
    }

    fn link(&mut self) -> Link {
        let (up, speed, full_duplex) = chip::link(self.regs.read32(reg::STATUS));
        Link { up, speed, full_duplex }
    }

    fn receive(&mut self, frame: &mut [u8]) -> Option<usize> {
        self.rings.receive(frame, |index| self.regs.write32(reg::RDT, index as u32))
    }

    fn can_transmit(&mut self) -> bool {
        self.rings.can_transmit()
    }

    fn transmit(&mut self, frame: &[u8]) -> bool {
        let Some(after) = self.rings.transmit(frame) else {
            return false;
        };
        self.regs.write32(reg::TDT, after as u32);
        true
    }

    fn hear_groups(&mut self, on: bool) {
        self.regs.write32(reg::RCTL, rctl::with_groups(self.regs.read32(reg::RCTL), on));
    }

    fn counters(&mut self) -> Counters {
        // What the adapter had no room for while nobody looked.
        self.rings.counters.dropped += self.regs.read32(reg::MPC) as u64;
        self.rings.counters
    }

    fn peek(&self) -> Peek {
        self.rings.peek()
    }

    fn interrupts(&mut self) -> Mode {
        // An adapter from before PCI Express may say that it can interrupt by
        // message as well. The drivers of other systems leave that alone.
        let by_message = self.model.family.interrupts_by_message();
        let kinds = Kinds {
            // The 82574L has a table of messages, too, and nothing to gain
            // from it: one message is enough here, and with the table it
            // counts its causes in another way.
            msi_x: by_message && cfg!(feature = "force-msi-x"),
            msi: by_message,
        };
        interrupt::begin(self.place, kinds, Interrupts(self.regs.clone()))
    }

    fn stop(&mut self) -> bool {
        if self.stopped {
            return true;
        }
        interrupt::end();
        if self.model.family.hangs_with_full_rings() {
            self.empty_rings();
        }
        if !Self::reset(&self.regs, self.model.family) {
            self.rings.abandon();
            return false;
        }
        self.stopped = true;
        true
    }
}

/// What the adapter interrupts for, in its registers.
struct Interrupts(MmioRegion);

impl Causes for Interrupts {
    fn ask(&self, mode: Mode) {
        let Self(regs) = self;
        let mut wanted = cause::WANTED;
        if mode == Mode::MsiX {
            regs.write32(reg::IVAR, chip::IVAR_ALL_FIRST);
            wanted |= cause::BY_TABLE;
        }
        regs.write32(reg::ITR, chip::INTERRUPT_GAP);
        regs.write32(reg::IMS, wanted);
        // The task looks at the cable then, which does no harm.
        regs.write32(reg::ICS, cause::LINK);
    }

    fn take(&self) -> bool {
        // Reading the causes takes them back, but not in every state of every
        // model; writing them does.
        let Self(regs) = self;
        let causes = regs.read32(reg::ICR);
        regs.write32(reg::ICR, causes);
        // The others are kept back, and are there most of the time.
        causes & (cause::WANTED | cause::BY_TABLE) != 0
    }

    fn mask(&self) {
        self.0.write32(reg::IMC, u32::MAX);
    }
}
