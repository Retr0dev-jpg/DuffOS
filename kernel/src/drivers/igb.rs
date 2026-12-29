//! Driver for Intel's Ethernet adapters with several queues: the 82576
//! (QEMU's `igb`), the 82580 and the I350 in servers, and the I210, I211,
//! I225 and I226 on the boards of many PCs.
//!
//! They are driven like the e1000 family ([`super::e1000`]), over two rings
//! ([`crate::net::rings`]), of which these adapters have a pair for each
//! queue: the first pair is used. The registers, the bits, the descriptors and
//! what is a family's own are in `duffos_kcore::igb`, where they are tested.
//!
//! **The cable** is driven by a chip of its own inside the adapter (the
//! "PHY"). A reset of the adapter does not touch it, and if it has a link
//! after the reset it is left alone. If it has none, there may be no cable,
//! or a system before this one may have put the chip to sleep, in which case
//! no cable would ever be noticed: it is reset, woken, and told to come to
//! terms with the other end. The firmware of the adapter uses the chip as
//! well, where a computer is managed over the network, so it is taken under
//! a lock. In an I210 or I211 without a memory for its settings the clock of
//! that chip can be wrong when the power comes on, which is seen to first
//! (`duffos_kcore::igb::clock`).
//!
//! **Interrupts** come by message (MSI), one for all causes: when a frame has
//! come in, and when the cable has changed ([`crate::net::interrupt`]). Where no
//! message can be sent they come by the line. The table of messages (MSI-X), with
//! one for each queue, has nothing to offer a driver that uses one. Everything is
//! masked ([`Igb::silence`]) until the adapter runs, and again when it is stopped.

use alloc::boxed::Box;

use duffos_kcore::e1000::{cause, mac_to_registers, rctl, tctl};
use duffos_kcore::igb::clock::{self, Clock, Parts};
use duffos_kcore::igb::{self as chip, Advanced, Family, Model, PhyAnswer, ctrl, reg, status, swsm};
use duffos_net::{Counters, Link, Mac};

use super::e1000::mac_in_registers;
use super::pci::{self, Device};
use crate::irq::{Kinds, Mode};
use crate::klog::{log_info, log_warn};
use crate::mm::mmio::MmioRegion;
use crate::net::adapter::{self, Adapter, Peek, Place, StartError};
use crate::net::interrupt::{self, Causes};
use crate::net::rings::{RING, RING_BYTES, Rings};
use crate::time::{self, Deadline};

/// How long the adapter may take to end what it has asked the memory for.
const REQUESTS_TIMEOUT_MS: u64 = 80;
/// The pauses around a reset: before it, and after it, until a register is
/// read again.
const BEFORE_RESET_MS: u64 = 10;
const AFTER_RESET_MS: u64 = 25;
/// How long the adapter is given to come out of a reset after that.
const RESET_TIMEOUT_MS: u64 = 100;
/// How long the adapter may take to use the rings it was given.
const RINGS_TIMEOUT_MS: u64 = 10;
/// How long it takes at the most until a link that was there before the reset
/// of the adapter is seen again.
const LINK_SEEN_MS: u64 = 20;
/// How long the firmware may keep the chip that drives the cable for itself.
const PHY_LOCK_TIMEOUT_MS: u64 = 1000;
/// How long that chip may take to be ready after its reset, and how long to
/// answer.
const PHY_TIMEOUT_MS: u64 = 100;
/// How many entries the table of group addresses has.
const GROUPS: usize = 128;

/// One adapter that runs.
struct Igb {
    regs: MmioRegion,
    model: &'static Model,
    place: Place,
    mac: Mac,
    rings: Rings<Advanced>,
    stopped: bool,
}

/// The model of the adapter at `device`, if this driver knows it.
pub fn model(device: &Device) -> Option<&'static dyn adapter::Model> {
    // The one that QEMU has is the oldest. A test build takes it for an I210,
    // so that what is done for the later ones is done at all: it heeds none
    // of the registers that it does not have.
    const TAKEN_FOR: u16 = 0x1533;
    let device_id = match device.device_id {
        0x10C9 if cfg!(feature = "force-i210") => TAKEN_FOR,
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
        let place = Place::Pci(device.location);
        let tell = || adapter::tell_registers(place, &regs, &reg::TOLD);
        let mut adapter = Igb::prepare(regs.clone(), self, place).inspect_err(|_| tell())?;
        if !adapter.run() {
            // The registers are told before the reset, which brings back what
            // they hold without a driver. And the adapter has the addresses
            // of the rings, so it has to stand still before their memory is
            // given back.
            tell();
            adapter.stop();
            return Err(StartError::Rings);
        }
        Ok(Box::new(adapter))
    }
}

/// Waits until `done` says so, `timeout_ms` at the longest.
///
/// The clock is looked at before the adapter is: if another task had the
/// processor until the time was over, there is one more look at the adapter,
/// which had all that time.
fn wait(timeout_ms: u64, done: impl Fn() -> bool) -> bool {
    let deadline = Deadline::after_ms(timeout_ms);
    loop {
        let last = deadline.expired();
        if done() {
            return true;
        }
        if last {
            return false;
        }
        time::delay_us(100);
    }
}

impl Igb {
    /// Takes over the adapter with these registers, which is `model`: resets
    /// it, reads its address, and sees to the cable. It has no rings yet.
    fn prepare(regs: MmioRegion, model: &'static Model, place: Place) -> Result<Self, StartError> {
        let family = model.family;
        // The firmware has left the address there, too.
        let left = mac_in_registers(&regs);
        if !Self::reset(&regs, family) {
            return Err(StartError::ResetTimeout);
        }
        adapter::change(&regs, family.after_reset());
        if family.clock_can_be_wrong() {
            Self::repair_clock(&regs, family, place);
        }

        let mac = mac_in_registers(&regs).or(left).ok_or(StartError::NoAddress)?;
        let (low, high) = mac_to_registers(mac.0);
        regs.write32(reg::RAL0, low);
        regs.write32(reg::RAH0, high);
        for entry in 0..GROUPS {
            regs.write32(reg::MTA + entry * 4, 0);
        }

        // The link: up, at the speed the other end offers.
        regs.write32(reg::CTRL, ctrl::on(regs.read32(reg::CTRL)));
        let has_link = || regs.read32(reg::STATUS) & status::LINK_UP != 0;
        if !wait(LINK_SEEN_MS, has_link) && !Phy::of(&regs, family).wake() {
            log_warn!(
                "Network adapter at {place} — the part of it that drives the cable could not be woken; the cable may not be noticed"
            );
        }

        let rings = Rings::new()?;
        Ok(Self {
            regs,
            model,
            place,
            mac,
            rings,
            stopped: false,
        })
    }

    /// Sees to it that the clock of the chip that drives the cable is right.
    fn repair_clock(regs: &MmioRegion, family: Family, place: Place) {
        let Place::Pci(location) = place;
        let Some(device) = pci::device_at(location) else {
            return;
        };
        let phy = Phy::of(regs, family);
        match clock::repair(&WithClock { phy, device }) {
            Clock::Well => {}
            Clock::Repaired(naps) => log_info!(
                "Network adapter at {place} — the clock of the part that drives the cable was wrong; it is right after {naps} of 5 tries"
            ),
            Clock::Wrong => log_warn!(
                "Network adapter at {place} — the clock of the part that drives the cable is wrong and stays so; the cable may not be noticed"
            ),
        }
    }

    /// Gives the adapter its rings, and lets it receive and send. `false` if
    /// it does not take the rings into use.
    fn run(&self) -> bool {
        let regs = &self.regs;
        // A ring that is in use must not be given another place.
        for control in [reg::RXDCTL, reg::TXDCTL] {
            regs.write32(control, regs.read32(control) & !chip::RING_ON);
        }
        let (receive, transmit) = (self.rings.receive_address(), self.rings.transmit_address());
        regs.write32(reg::RDBAL, receive as u32);
        regs.write32(reg::RDBAH, (receive >> 32) as u32);
        regs.write32(reg::RDLEN, RING_BYTES as u32);
        regs.write32(reg::SRRCTL, chip::RECEIVE_FORM);
        regs.write32(reg::RDH, 0);
        regs.write32(reg::RDT, 0);
        regs.write32(reg::TDBAL, transmit as u32);
        regs.write32(reg::TDBAH, (transmit >> 32) as u32);
        regs.write32(reg::TDLEN, RING_BYTES as u32);
        regs.write32(reg::TDH, 0);
        regs.write32(reg::TDT, 0);
        for control in [reg::RXDCTL, reg::TXDCTL] {
            regs.write32(control, regs.read32(control) | chip::RING_ON);
        }
        regs.write32(reg::RCTL, rctl::EN | rctl::BAM | rctl::SECRC);
        regs.write32(reg::TCTL, tctl::on(regs.read32(reg::TCTL)));
        let in_use = |control| regs.read32(control) & chip::RING_ON != 0;
        if !wait(RINGS_TIMEOUT_MS, || in_use(reg::RXDCTL) && in_use(reg::TXDCTL)) {
            return false;
        }
        // Every descriptor but the last is the adapter's to fill. It takes
        // no notice of this before it uses the ring.
        regs.write32(reg::RDT, (RING - 1) as u32);
        let _ = regs.read32(reg::MPC);
        true
    }

    /// Masks everything the adapter could interrupt for, and forgets what it
    /// would have interrupted for.
    fn silence(regs: &MmioRegion, family: Family) {
        let causes = family.causes();
        regs.write32(causes.mask, u32::MAX);
        regs.write32(reg::EIMC, u32::MAX);
        let _ = regs.read32(causes.read);
    }

    /// Silences the adapter and resets it. `false` if it did not come out of
    /// its reset; then it may still use the memory it was given.
    fn reset(regs: &MmioRegion, family: Family) -> bool {
        // No interrupts, before and after the reset, which may let some
        // through again.
        Self::silence(regs, family);
        regs.write32(reg::RCTL, 0);
        regs.write32(reg::TCTL, 0);
        // A reset in the middle of a request to the memory can leave the bus
        // waiting for the end of it. If the adapter does not come to rest it
        // is reset all the same: there is nothing better to do with it.
        regs.write32(reg::CTRL, regs.read32(reg::CTRL) | ctrl::NO_REQUESTS);
        wait(REQUESTS_TIMEOUT_MS, || regs.read32(reg::STATUS) & status::REQUESTS == 0);
        time::delay_us(BEFORE_RESET_MS * 1000);
        adapter::change(regs, family.before_reset());
        regs.write32(reg::CTRL, regs.read32(reg::CTRL) | ctrl::RST);
        time::delay_us(AFTER_RESET_MS * 1000);
        if !wait(RESET_TIMEOUT_MS, || regs.read32(reg::CTRL) & ctrl::RST == 0) {
            return false;
        }
        Self::silence(regs, family);
        true
    }
}

/// The chip inside the adapter that drives the cable.
struct Phy<'a> {
    regs: &'a MmioRegion,
    family: Family,
    /// Which of the adapters in the chip this is: each has a cable.
    port: u32,
}

impl<'a> Phy<'a> {
    fn of(regs: &'a MmioRegion, family: Family) -> Self {
        Self {
            regs,
            family,
            port: status::port(regs.read32(reg::STATUS)),
        }
    }

    /// Resets the chip, wakes it, and has it come to terms with the other end
    /// of the cable. `false` if it could not be told.
    fn wake(&self) -> bool {
        if self.regs.read32(reg::MANC) & chip::KEEP_PHY == 0 {
            let done = self.alone(|| {
                let control = self.regs.read32(reg::CTRL);
                for (value, pause_us) in [(control | ctrl::PHY_RST, 100), (control, 150)] {
                    self.regs.write32(reg::CTRL, value);
                    // Reading something sees to it that the write has
                    // arrived when the pause begins.
                    let _ = self.regs.read32(reg::STATUS);
                    time::delay_us(pause_us);
                }
            });
            if done.is_none() {
                return false;
            }
            // The firmware sets the chip up after its reset, for which it
            // must not find it taken. Not every one says when it is done.
            let (register, bit) = self.family.phy_ready(self.port);
            wait(PHY_TIMEOUT_MS, || self.regs.read32(register) & bit != 0);
        }
        let told = self.alone(|| {
            let control = self.access(self.family.phy_read(chip::PHY_CONTROL))?;
            self.access(self.family.phy_write(chip::PHY_CONTROL, chip::phy_awake(control)))
        });
        told.flatten().is_some()
    }

    /// Reads or writes a register of the chip; returns what it holds.
    fn access(&self, order: u32) -> Option<u16> {
        self.regs.write32(reg::MDIC, order);
        let deadline = Deadline::after_ms(PHY_TIMEOUT_MS);
        loop {
            time::delay_us(50);
            // As in `wait`: the clock first.
            let last = deadline.expired();
            match PhyAnswer::of(self.regs.read32(reg::MDIC)) {
                PhyAnswer::Done(value) => return Some(value),
                PhyAnswer::Nobody => return None,
                PhyAnswer::Pending if last => return None,
                PhyAnswer::Pending => {}
            }
        }
    }

    /// Runs `f` while the firmware leaves the chip alone. `None` if it does
    /// not let go of it.
    fn alone<T>(&self, f: impl FnOnce() -> T) -> Option<T> {
        let mine = chip::phy_in_use(self.port);
        let firmware = mine << chip::FIRMWARE_SHIFT;
        // The bit of the driver may be left over from a system that ended
        // without a word: there is no other driver now.
        if !self.change_users(|users| (users & firmware == 0).then_some(users | mine)) {
            return None;
        }
        let result = f();
        self.change_users(|users| Some(users & !mine));
        Some(result)
    }

    /// Changes the list of who uses what of the adapter, under the lock for
    /// it, as soon as `change` says to what. `false` if that takes too long.
    fn change_users(&self, change: impl Fn(u32) -> Option<u32>) -> bool {
        wait(PHY_LOCK_TIMEOUT_MS, || {
            // The bit stays only if the firmware does not have the lock.
            self.regs.write32(reg::SWSM, self.regs.read32(reg::SWSM) | swsm::FIRMWARE);
            let locked = self.regs.read32(reg::SWSM) & swsm::FIRMWARE != 0;
            let users = if locked { change(self.regs.read32(reg::SW_FW_SYNC)) } else { None };
            if let Some(users) = users {
                self.regs.write32(reg::SW_FW_SYNC, users);
            }
            // Reading the register has taken the lock between drivers, too.
            let open = self.regs.read32(reg::SWSM) & !(swsm::FIRMWARE | swsm::DRIVERS);
            self.regs.write32(reg::SWSM, open);
            users.is_some()
        })
    }
}

/// An adapter whose clock may be wrong.
struct WithClock<'a> {
    phy: Phy<'a>,
    device: &'a Device,
}

impl Parts for WithClock<'_> {
    fn read(&self, register: usize) -> u32 {
        self.phy.regs.read32(register)
    }

    fn write(&self, register: usize, value: u32) {
        self.phy.regs.write32(register, value);
    }

    fn read_phy(&self, register: u32) -> Option<u16> {
        self.phy.alone(|| self.phy.access(self.phy.family.phy_read(register))).flatten()
    }

    fn write_phy(&self, register: u32, value: u16) -> Option<()> {
        self.phy.alone(|| self.phy.access(self.phy.family.phy_write(register, value))).flatten().map(|_| ())
    }

    fn nap(&self) {
        self.device.sleep();
        time::delay_us(1000);
        self.device.wake();
    }
}

impl Adapter for Igb {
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
        let (up, speed, full_duplex) = self.model.family.link(self.regs.read32(reg::STATUS));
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
        let kinds = Kinds { msi_x: false, msi: true };
        let causes = Interrupts {
            regs: self.regs.clone(),
            family: self.model.family,
        };
        interrupt::begin(self.place, kinds, causes)
    }

    fn stop(&mut self) -> bool {
        if self.stopped {
            return true;
        }
        interrupt::end();
        if !Self::reset(&self.regs, self.model.family) {
            self.rings.abandon();
            return false;
        }
        self.stopped = true;
        true
    }
}

/// What the adapter interrupts for, in its registers. The causes have the bits
/// that they have in the e1000 family.
struct Interrupts {
    regs: MmioRegion,
    family: Family,
}

impl Causes for Interrupts {
    fn ask(&self, _mode: Mode) {
        let causes = self.family.causes();
        self.regs.write32(reg::EITR, chip::INTERRUPT_GAP);
        self.regs.write32(causes.let_through, cause::WANTED);
        // The task looks at the cable then, which does no harm.
        self.regs.write32(causes.ask, cause::LINK);
    }

    fn take(&self) -> bool {
        // As in the e1000 family: reading does not take them back always.
        let register = self.family.causes().read;
        let causes = self.regs.read32(register);
        self.regs.write32(register, causes);
        causes & cause::WANTED != 0
    }

    fn mask(&self) {
        Igb::silence(&self.regs, self.family);
    }
}
