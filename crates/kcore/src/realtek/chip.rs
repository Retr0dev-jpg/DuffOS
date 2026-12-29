//! What is done with the registers of a Realtek adapter, and in which order.
//!
//! It is here, and not in the driver, because no emulator has most of these
//! adapters. The kernel gives [`Chip`] the registers of a real one; the tests
//! give it a made-up one, that goes back to its settings at a reset, answers
//! after a while, and does not forgive a register that is written while it is
//! locked. That shows that the steps fit together and that every wait has an
//! end. Whether a real chip agrees is not known.

use super::rtl8125::{self, Kind, Setting};
use super::{
    COUNT, Cable, Family, GATE_CLOSED, Generation, KEEP_CLOCK, LOCKED, LONGEST, LOOK, SENT_LENGTH, SLEEP_ON_BUS, SOON,
    STOP_CLOCK, UNLOCKED, Version, cause, cpcr, cr, link, link_8139, mcu, rcr, reg, tcr,
};
use crate::adapter::MIN_FRAME;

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
/// For an 8125 to take its settings over.
const SETTINGS: Patience = Patience(1000, 10);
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
const NOT_THE_FIRMWARES: Setting = Setting(DIVISION, 1 << 14, 0);
const DIVIDE_ANEW: Setting = Setting(DIVISION, 0, 1 << 15);

/// A Realtek adapter, as its registers show it.
#[derive(Clone)]
pub struct Chip<R> {
    regs: R,
    family: Family,
    /// Which chip it is. The 8139C+ is one of a kind.
    version: Option<Version>,
    generation: Generation,
    /// Which 8125 it is, if it is one.
    kind: Option<Kind>,
}

impl<R: Registers> Chip<R> {
    pub fn new(regs: R, family: Family) -> Self {
        let version = (family != Family::Cplus8139).then(|| Version::of(regs.read32(reg::TCR)));
        Self {
            regs,
            family,
            version,
            generation: version.map_or(Generation::Early, Version::generation),
            kind: version.filter(|_| family == Family::Multi8125).map(Kind::of),
        }
    }

    /// Which chip it is, unless it is an 8139C+.
    pub fn version(&self) -> Option<Version> {
        self.version
    }

    /// The least bytes a frame is sent with; a shorter one is filled up.
    pub fn shortest_frame(&self) -> usize {
        self.kind.map_or(MIN_FRAME, Kind::shortest_frame)
    }

    /// What stands where the adapter has its address, the best place first:
    /// after a reset the address it was made with.
    pub fn addresses(&self) -> impl Iterator<Item = [u8; 6]> {
        let made_with = self.kind.map(|_| rtl8125::reg::MADE_WITH);
        let places = made_with.into_iter().chain([reg::IDR0]);
        places.map(|place| core::array::from_fn(|index| self.regs.read8(place + index)))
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

    /// Lets go of the adapter: afterwards it interrupts for nothing and does
    /// not touch the memory. `false` if it does not come out of its reset;
    /// then it may still use the memory it was given.
    ///
    /// The gate for what comes in is left open. A reset does not open it, and
    /// whoever has the adapter next may not know of it.
    pub fn stop(&self) -> bool {
        let is_out = self.reset();
        if is_out {
            self.open_gate();
        }
        is_out
    }

    /// Stops the adapter and resets it. `false` if it does not come out of its
    /// reset.
    fn reset(&self) -> bool {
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
    pub fn silence(&self) {
        self.let_through(0);
        self.regs.write32(self.alarm(), 0);
        self.forget();
    }

    /// Forgets what has happened. If nothing interrupts nobody asks; but some
    /// adapters that ran out of descriptors receive nothing more before this
    /// was seen.
    pub fn forget(&self) {
        match self.kind {
            Some(_) => self.regs.write32(rtl8125::reg::ISR, u32::MAX),
            None => self.regs.write16(reg::ISR, u16::MAX),
        }
    }

    /// Whether the adapter can be had to interrupt by message (MSI).
    pub fn interrupts_by_message(&self) -> bool {
        self.version.is_some_and(Version::interrupts_by_message)
    }

    /// Has the adapter interrupt in a moment, for nothing, so that it can be
    /// seen whether its interrupts arrive.
    pub fn ask_for_interrupt(&self) {
        if self.family != Family::Cplus8139 && self.kind.is_none() {
            self.regs.write16(reg::HOLD_BACK, 0);
        }
        self.regs.write32(self.alarm(), SOON);
        self.regs.write32(reg::CLOCK, 0);
        self.let_through(cause::ALARM);
    }

    /// Has the adapter interrupt, once, when there is something for the network
    /// to look at. If there is something already, it does so at once.
    ///
    /// When this returns the adapter has got that, and all that it was told
    /// before. A write can be on its way for a while, and [`Chip::forget`] would
    /// also take the cause of a frame that comes meanwhile: whoever looks at the
    /// receive ring after this sees such a frame, for it is there before the
    /// answer to the question here.
    pub fn listen(&self) {
        self.let_through(cause::WANTED);
        match self.kind {
            Some(_) => _ = self.regs.read32(rtl8125::reg::IMR),
            None => _ = self.regs.read16(reg::IMR),
        }
    }

    /// For whoever is called when the adapter has interrupted: takes the causes
    /// from it. It does not interrupt again before [`Chip::listen`], so that
    /// frames that come one after the other have the network look at the ring,
    /// and not the processor at interrupts. `false` if it has not interrupted: what
    /// has happened that it keeps to itself may have been there for long, and
    /// something else on its line was it.
    pub fn take_causes(&self) -> bool {
        const NOBODY_THERE: u16 = u16::MAX;
        let (happened, may) = match self.kind {
            Some(_) => (self.regs.read32(rtl8125::reg::ISR) as u16, self.regs.read32(rtl8125::reg::IMR) as u16),
            None => (self.regs.read16(reg::ISR), self.regs.read16(reg::IMR)),
        };
        if happened == NOBODY_THERE || happened & may == 0 {
            return false;
        }
        self.let_through(0);
        match self.kind {
            Some(_) => self.regs.write32(rtl8125::reg::ISR, happened as u32),
            None => self.regs.write16(reg::ISR, happened),
        }
        true
    }

    /// Lets these causes interrupt, and no others.
    fn let_through(&self, causes: u16) {
        match self.kind {
            Some(_) => self.regs.write32(rtl8125::reg::IMR, causes as u32),
            None => self.regs.write16(reg::IMR, causes),
        }
    }

    /// The register that says when the clock of the adapter rings.
    fn alarm(&self) -> usize {
        match self.family {
            Family::Cplus8139 => reg::ALARM_8139,
            _ => reg::ALARM,
        }
    }

    /// Keeps what comes in outside, and waits for what is inside to be dealt
    /// with.
    fn close_gate(&self) {
        let regs = &self.regs;
        regs.write32(reg::MISC, regs.read32(reg::MISC) | GATE_CLOSED);
        regs.pause_us(AFTER_GATE_US);
        let is_later = matches!(self.kind, Some(Kind::Second | Kind::Later));
        if is_later {
            regs.write8(reg::CR, regs.read8(reg::CR) | cr::STOP);
        }
        if self.kind.is_none() {
            self.wait(REST, || regs.read32(reg::TCR) & tcr::EMPTY != 0);
        }
        self.wait(REST, || regs.read8(reg::MCU) & mcu::EMPTY == mcu::EMPTY);
        if is_later {
            self.wait(REST, || regs.read16(rtl8125::reg::REST) & rtl8125::AT_REST == rtl8125::AT_REST);
        }
    }

    /// Lets in what comes in, if the adapter has a gate for it.
    fn open_gate(&self) {
        if self.generation != Generation::Early {
            self.regs.write32(reg::MISC, self.regs.read32(reg::MISC) & !GATE_CLOSED);
        }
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
        self.change_inner(NOT_THE_FIRMWARES);
        self.wait(REST, lists_ready);
        match self.kind {
            Some(_) => rtl8125::DIVISION.into_iter().for_each(|setting| self.change_inner(setting)),
            None => self.change_inner(DIVIDE_ANEW),
        }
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
        if self.version.is_some_and(Version::cable_clock_can_stop) {
            regs.write8(reg::PMCH, regs.read8(reg::PMCH) | KEEP_CLOCK);
        }
        if self.family != Family::Cplus8139 && self.generation != Generation::Late {
            self.write_phy(PAGE, 0)?;
            self.write_phy(LEFT_OVER, 0)?;
        }
        let mut held = Cable {
            control: self.read_phy(Cable::CONTROL)?,
            offers: self.read_phy(Cable::OFFERS)?,
            offers_1000: None,
            offers_2500: None,
        };
        if matches!(self.family, Family::Gigabit8168 | Family::Multi8125) {
            held.offers_1000 = Some(self.read_phy(Cable::OFFERS_1000)?);
        }
        if self.family == Family::Multi8125 {
            held.offers_2500 = Some(self.read_phy(Cable::OFFERS_2500)?);
        }
        let Some(wanted) = held.repaired(self.link().0) else {
            return Some(());
        };
        self.write_phy(Cable::OFFERS, wanted.offers)?;
        for (register, offers) in [(Cable::OFFERS_1000, wanted.offers_1000), (Cable::OFFERS_2500, wanted.offers_2500)] {
            if let Some(offers) = offers {
                self.write_phy(register, offers)?;
            }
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
            let on = if self.kind.is_some() { cpcr::on_8125 } else { cpcr::on };
            regs.write16(reg::CPCR, on(regs.read16(reg::CPCR)));
            if let Some(kind) = self.kind {
                self.set_up_8125(kind);
            }
            regs.write16(reg::RMS, LONGEST);
            if self.kind.is_none() {
                regs.write8(reg::SENT_LENGTH, SENT_LENGTH);
            }
            for (ring, address) in [(reg::TNPDS, transmit), (reg::RDSAR, receive)] {
                self.write_address(ring, address);
            }
        });
        self.open_gate();
        // The late ones were told before the reset, and are not hurt by it.
        if self.version.is_some_and(Version::firmware_can_have_it) {
            regs.write8(reg::MCU, regs.read8(reg::MCU) & !mcu::FIRMWARE);
        }
        // These two are only taken by an adapter that sends and receives.
        regs.write8(reg::CR, cr::TRANSMIT | cr::RECEIVE);
        let (transmit, receive) = match self.kind {
            Some(kind) => (tcr::ON_8125, rcr::on_8125(kind)),
            None => (tcr::on(regs.read32(reg::TCR)), rcr::on(self.generation)),
        };
        regs.write32(reg::TCR, transmit);
        regs.write32(reg::RCR, receive);
    }

    /// Has the adapter take the frames to groups of machines from now on, whatever group it is, or leave them.
    pub fn hear_groups(&self, on: bool) {
        // The adapter takes the first half when it gets it, and both with it.
        for half in [reg::MAR4, reg::MAR0] {
            self.regs.write32(half, if on { u32::MAX } else { 0 });
        }
        self.regs.write32(reg::RCR, rcr::with_groups(self.regs.read32(reg::RCR), on));
    }

    /// Makes the settings that only an 8125 needs. They are unlocked.
    fn set_up_8125(&self, kind: Kind) {
        use rtl8125::reg;
        let regs = &self.regs;
        self.change_inner(rtl8125::STAY_AWAKE);
        regs.write8(reg::INTERRUPTS, 0);
        for register in (reg::MODERATION..kind.moderation_end()).step_by(4) {
            regs.write32(register, 0);
        }
        if kind == Kind::Second {
            regs.write16(reg::INTERRUPTS_MORE, 0);
        }
        regs.write16(reg::DOZE_AFTER, LONGEST);
        regs.write8(reg::CONFIG3, regs.read8(reg::CONFIG3) & !rtl8125::READY_FOR_OFF);
        regs.write16(reg::UNKNOWN, rtl8125::UNKNOWN_VALUE);
        regs.write32(reg::SPREAD, 0);
        regs.write16(reg::RINGS, 0);
        regs.write8(reg::CONFIG1, regs.read8(reg::CONFIG1) & !rtl8125::SLOW_DOWN);
        for setting in kind.settings() {
            self.change_inner(setting);
        }
        regs.write16(reg::QUEUES, regs.read16(reg::QUEUES) & !rtl8125::QUEUES_CLEARED);
        let (place, busy) = rtl8125::BUSY;
        self.wait(SETTINGS, || self.read_inner(place) & busy == 0);
    }

    /// Whether the adapter says that it sends and receives.
    pub fn is_running(&self) -> bool {
        const BOTH: u8 = cr::TRANSMIT | cr::RECEIVE;
        self.regs.read8(reg::CR) & BOTH == BOTH
    }

    /// Has the adapter look into the transmit ring.
    pub fn look_for_frames(&self) {
        match self.family {
            Family::Cplus8139 => self.regs.write8(reg::TPPOLL_8139, LOOK),
            Family::Fast8136 | Family::Gigabit8168 => self.regs.write8(reg::TPPOLL, LOOK),
            Family::Multi8125 => self.regs.write16(rtl8125::reg::TPPOLL, rtl8125::LOOK),
        }
    }

    /// The link: up or not, megabits a second, full duplex or not.
    pub fn link(&self) -> (bool, u32, bool) {
        match self.family {
            Family::Cplus8139 => {}
            Family::Fast8136 | Family::Gigabit8168 => return link(self.regs.read8(reg::PHY_STATUS) as u16),
            Family::Multi8125 => return link(self.regs.read16(reg::PHY_STATUS)),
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

    /// Reads a register behind the window of the later versions.
    fn read_inner(&self, place: u32) -> u16 {
        self.regs.write32(reg::OCPDR, place << 15);
        self.regs.read32(reg::OCPDR) as u16
    }

    /// Changes one.
    fn change_inner(&self, setting: Setting) {
        let Setting(place, clear, set) = setting;
        let value = self.read_inner(place) & !clear | set;
        self.regs.write32(reg::OCPDR, ACCESS | place << 15 | value as u32);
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
    const CHIPS: [(Family, u32); 19] = [
        (Family::Cplus8139, 0x748),
        (Family::Fast8136, 0x340),
        (Family::Fast8136, 0x409),
        (Family::Gigabit8168, 0x380),
        (Family::Gigabit8168, 0x3C0),
        (Family::Gigabit8168, 0x281),
        (Family::Gigabit8168, 0x2C1),
        (Family::Gigabit8168, 0x2C8),
        (Family::Fast8136, 0x440),
        (Family::Fast8136, 0x448),
        (Family::Gigabit8168, 0x488),
        (Family::Gigabit8168, 0x4C0),
        (Family::Fast8136, 0x509),
        (Family::Gigabit8168, 0x541),
        (Family::Gigabit8168, 0x6C0),
        (Family::Multi8125, 0x609),
        (Family::Multi8125, 0x641),
        (Family::Multi8125, 0x689),
        (Family::Multi8125, 0x708),
    ];
    const ADDRESS: [u8; 6] = [0x00, 0xE0, 0x4C, 0x12, 0x34, 0x56];
    /// The bit of `DIVISION` that says the firmware has the memory, and the
    /// place of the setting that says how long a transmit descriptor is.
    const FIRMWARE_HAS_IT: u16 = 1 << 14;
    const FORM: u32 = 0xEB58;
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
        bytes: Vec<u8>,
        phy: [u16; 256],
        inner: BTreeMap<u32, u16>,
        now_us: u64,
        /// When the reset, the access to the part for the cable, the counting
        /// and the lists are done.
        reset_done_us: u64,
        answer: Option<(u64, u32)>,
        counted_us: u64,
        lists_ready_us: u64,
        at_rest_us: u64,
        /// When the clock began that can interrupt.
        clock_us: u64,
        negotiated: usize,
        looked: usize,
        /// Writes that may not have arrived yet: those since the last read,
        /// which overtakes none of them.
        under_way: usize,
    }

    impl Fake {
        fn left_behind(family: Family, number: u32) -> Self {
            let mut chip = Self {
                family,
                number,
                fault: Fault::None,
                bytes: vec![0; family.registers()],
                phy: [0; 256],
                inner: BTreeMap::from([(DIVISION, FIRMWARE_HAS_IT), (FORM, 0x0003)]),
                now_us: 0,
                reset_done_us: 0,
                answer: None,
                counted_us: 0,
                lists_ready_us: u64::MAX,
                at_rest_us: u64::MAX,
                clock_us: 0,
                negotiated: 0,
                looked: 0,
                under_way: 0,
            };
            chip.bytes[reg::CR] = cr::TRANSMIT | cr::RECEIVE;
            chip.set(reg::RCR, 4, 0x0000_070F);
            chip.may_interrupt();
            chip.set(chip.alarm(), 4, 0x1000);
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

        fn is_8125(&self) -> bool {
            self.family == Family::Multi8125
        }

        fn alarm(&self) -> usize {
            if self.family == Family::Cplus8139 { 0x54 } else { 0x58 }
        }

        /// Everything may interrupt, and something has happened.
        fn may_interrupt(&mut self) {
            let (register, width) = if self.is_8125() { (rtl8125::reg::IMR, 4) } else { (reg::IMR, 2) };
            self.set(register, width, 0xFFFF);
            self.happens(0x8015);
        }

        fn happens(&mut self, causes: u32) {
            let (register, width) = if self.is_8125() { (rtl8125::reg::ISR, 4) } else { (reg::ISR, 2) };
            self.set(register, width, self.get(register, width) | causes);
        }

        /// Lets time pass. The clock that can interrupt runs 125 times in a
        /// microsecond.
        fn pass(&mut self, microseconds: u64) {
            let rang = |now_us: u64, chip: &Self| (now_us - chip.clock_us) * 125 >= chip.get(chip.alarm(), 4) as u64;
            let before = rang(self.now_us, self);
            self.now_us += microseconds;
            if self.get(self.alarm(), 4) != 0 && !before && rang(self.now_us, self) {
                self.happens(1 << 14);
            }
        }

        fn generation(&self) -> Generation {
            match self.family {
                Family::Cplus8139 => Generation::Early,
                _ => Version::of(self.number << 20).generation(),
            }
        }

        /// Whether the firmware can have the adapter for itself.
        fn has_firmware(&self) -> bool {
            self.generation() == Generation::Late || [0x2C8, 0x440, 0x488].contains(&self.number)
        }

        /// Every register is touched in its own width, only where the chip
        /// has it, and not in the middle of a reset.
        fn check(&self, register: usize, width: usize) {
            use rtl8125::reg as own;
            let is_8139 = self.family == Family::Cplus8139;
            let generation = self.generation();
            let (expected, there) = match register {
                0..6 if width == 1 => (1, true),
                // Something else in other families.
                _ if register == self.alarm() => (4, true),
                reg::HOLD_BACK if !self.is_8125() => (2, !is_8139),
                own::IMR | own::ISR | own::SPREAD | own::MODERATION..0xB00 if self.is_8125() => (4, true),
                own::TPPOLL | own::REST | own::RINGS | own::QUEUES | own::DOZE_AFTER | own::UNKNOWN => {
                    (2, self.is_8125())
                }
                own::INTERRUPTS | own::CONFIG1 | own::CONFIG3 => (1, self.is_8125()),
                own::MADE_WITH..0x19E6 => (1, self.is_8125()),
                reg::CLOCK => (4, true),
                own::INTERRUPTS_MORE => (2, self.number == 0x641),
                reg::PHY_STATUS if self.is_8125() => (2, true),
                reg::IDR0 | reg::IDR4 | reg::MAR0 | reg::MAR4 | reg::TCR | reg::RCR => (4, true),
                reg::TALLY | reg::TNPDS | reg::RDSAR | 0x14 | 0x24 | 0xE8 => (4, true),
                reg::CR | reg::LOCK => (1, true),
                reg::IMR | reg::ISR | reg::RMS | reg::CPCR => (2, true),
                reg::MSR | reg::TPPOLL_8139 => (1, is_8139),
                0x62 | 0x66 | 0x68 if is_8139 => (2, true),
                reg::TPPOLL | reg::PHY_STATUS => (1, !is_8139),
                reg::PHYAR => (4, !is_8139 && generation != Generation::Late),
                reg::CONFIG2 | reg::CONFIG5 => (1, generation != Generation::Early),
                reg::PMCH => (1, generation != Generation::Early || [0x281, 0x409].contains(&self.number)),
                reg::MISC => (4, generation != Generation::Early),
                reg::SENT_LENGTH => (1, !self.is_8125()),
                reg::MCU => (1, self.has_firmware()),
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
            self.under_way = 0;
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
                reg::PHY_STATUS if self.has_link() => {
                    match [Cable::OFFERS_2500, Cable::OFFERS_1000].map(|register| self.phy[register as usize]) {
                        [0, 0] => 0x0B,
                        [0, _] => 0x13,
                        _ => 0x0403,
                    }
                }
                // It is at rest when it was asked to be.
                rtl8125::reg::REST if self.is_at_rest() && self.bytes[reg::CR] & cr::STOP != 0 => 0x0103,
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
            self.under_way += 1;
            use rtl8125::reg as own;
            let settings =
                [reg::IDR0, reg::IDR4, reg::CONFIG2, reg::CONFIG5, own::CONFIG1, own::CONFIG3, reg::BMCR, 0x66];
            let is_locked = settings.contains(&register) && register != self.alarm() && !self.is_unlocked();
            assert!(!is_locked, "{register:#x} is locked");
            let is_on = self.bytes[reg::CR] & (cr::TRANSMIT | cr::RECEIVE) != 0;
            match register {
                reg::CR if value & cr::RESET as u32 != 0 => return self.reset(),
                reg::CR if value & cr::STOP as u32 != 0 => self.at_rest_us = self.now_us + 300,
                reg::TCR | reg::RCR if !is_on => return,
                // What is IMR in the others is ISR here.
                _ if register == if self.is_8125() { own::ISR } else { reg::ISR } => {
                    return self.set(register, width, self.get(register, width) & !value);
                }
                reg::MISC if value & GATE_CLOSED != 0 => self.at_rest_us = self.now_us + 300,
                reg::CPCR => {
                    // As some chips do.
                    self.set(reg::TNPDS, 4, 0xBAD0_BAD0);
                    self.set(reg::RDSAR, 4, 0xBAD0_BAD0);
                }
                reg::TALLY if value & COUNT != 0 => self.counted_us = self.now_us + 50,
                reg::CLOCK => self.clock_us = self.now_us,
                reg::TPPOLL | reg::TPPOLL_8139 if width == 1 => {
                    assert_eq!(value, LOOK as u32);
                    self.looked += 1;
                }
                own::TPPOLL => {
                    assert_eq!(value, rtl8125::LOOK as u32);
                    self.looked += 1;
                }
                0x62 => self.write_phy(Cable::CONTROL, value as u16),
                0x66 => self.write_phy(Cable::OFFERS, value as u16),
                reg::PHYAR => self.access_phy(value, value >> 16 & 0x1F),
                reg::GPHY_OCP => {
                    let place = behind_window(value);
                    assert!((0xA400..0xA600).contains(&place), "{place:#x}");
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
            if self.is_8125() {
                self.bytes[rtl8125::reg::MADE_WITH..][..6].copy_from_slice(&ADDRESS);
            }
            // It may let interrupts through again.
            self.may_interrupt();
        }

        /// Whether a frame for this computer gets into its memory.
        fn receives(&self) -> bool {
            let has_gate = self.generation() != Generation::Early;
            let has_window = self.generation() == Generation::Late;
            self.bytes[reg::CR] & cr::RECEIVE != 0
                && self.get(reg::RCR, 4) & rcr::ACCEPT == 0b1010
                && (self.is_8125() || self.get(reg::CPCR, 2) & 0b11 == 0b11)
                && self.get(reg::RDSAR, 4) as u64 == RECEIVE
                && !(has_gate && self.get(reg::MISC, 4) & GATE_CLOSED != 0)
                && !(self.has_firmware() && self.bytes[reg::MCU] & mcu::FIRMWARE != 0)
                && !(has_window && self.inner[&DIVISION] & FIRMWARE_HAS_IT != 0)
        }

        fn sends(&self) -> bool {
            self.bytes[reg::CR] & cr::TRANSMIT != 0
                && self.get(reg::TNPDS, 4) as u64 == TRANSMIT
                && !(self.is_8125() && self.inner[&FORM] & 1 != 0)
        }

        /// What may interrupt.
        fn may(&self) -> u32 {
            if self.is_8125() { self.get(rtl8125::reg::IMR, 4) } else { self.get(reg::IMR, 2) }
        }

        fn interrupts(&self) -> bool {
            self.may() & self.unseen() != 0
        }

        /// What has happened that nobody has seen.
        fn unseen(&self) -> u32 {
            if self.is_8125() { self.get(rtl8125::reg::ISR, 4) } else { self.get(reg::ISR, 2) }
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
            self.borrow_mut().pass(microseconds);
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
            assert!(chip.addresses().all(|address| address == ADDRESS));
            assert!(chip.regs.borrow().may() == 0 && !chip.is_running(), "{number:03x}");
            assert!(chip.wake_cable(), "{number:03x}");
            chip.run(RECEIVE, TRANSMIT);
            assert!(chip.is_running());
            {
                let fake = chip.regs.borrow();
                assert!(fake.receives() && fake.sends() && fake.may() == 0, "{number:03x}");
                assert!(!fake.is_unlocked(), "{number:03x}");
                assert_eq!((fake.get(reg::RMS, 2), fake.unseen()), (1536, 0), "{number:03x}");
                // No long addresses and no marks taken out of the frames.
                assert_eq!(fake.get(reg::CPCR, 2) & 0x70, 0, "{number:03x}");
                if fake.generation() != Generation::Early {
                    let held = [reg::CONFIG2, reg::CONFIG5].map(|register| fake.bytes[register]);
                    assert_eq!(held, [0x3D, 0x42], "{number:03x}");
                }
                // The 8139C+, the 8101E, the 8168B and C, and the 8411.
                let clock_runs = [0x748, 0x340, 0x380, 0x3C0, 0x488].contains(&number);
                assert_eq!(fake.bytes[reg::PMCH], if clock_runs { 0 } else { KEEP_CLOCK }, "{number:03x}");
                let sent_length = if family == Family::Multi8125 { 0 } else { 16 };
                assert_eq!(fake.bytes[reg::SENT_LENGTH], sent_length, "{number:03x}");
                assert_eq!(fake.phy[Cable::OFFERS as usize], 0x0DE1, "{number:03x}");
                let offers = [Cable::OFFERS_1000, Cable::OFFERS_2500].map(|register| fake.phy[register as usize]);
                let expected = match family {
                    Family::Cplus8139 | Family::Fast8136 => [0, 0],
                    Family::Gigabit8168 => [0x0200, 0],
                    Family::Multi8125 => [0x0200, 0x0080],
                };
                assert_eq!(offers, expected, "{number:03x}");
            }
            let speed = match family {
                Family::Cplus8139 | Family::Fast8136 => 100,
                Family::Gigabit8168 => 1000,
                Family::Multi8125 => 2500,
            };
            assert_eq!(chip.link(), (true, speed, true), "{number:03x}");
            chip.look_for_frames();
            assert_eq!(chip.regs.borrow().looked, 1);
            // All of it takes a moment, for the computer waits.
            assert!(milliseconds(&chip) < 20, "{number:03x}: {} ms", milliseconds(&chip));

            assert!(chip.stop(), "{number:03x}");
            let fake = chip.regs.borrow();
            assert!(!fake.receives() && !fake.sends() && fake.may() == 0, "{number:03x}");
            // The next system may not know that there is a gate.
            assert!(fake.generation() == Generation::Early || fake.get(reg::MISC, 4) == 1, "{number:03x}");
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
    fn an_adapter_interrupts_once_until_somebody_has_looked() {
        for (family, number) in CHIPS {
            let chip = chip(family, number, Fault::None);
            assert!(chip.take_over());
            chip.run(RECEIVE, TRANSMIT);
            assert!(!chip.take_causes(), "{number:03x}");
            // The first one is asked for, and comes from the clock.
            let holds_back = matches!(family, Family::Fast8136 | Family::Gigabit8168);
            if holds_back {
                chip.regs.borrow_mut().set(0xE2, 2, 0x5151);
            }
            chip.ask_for_interrupt();
            assert!(!holds_back || chip.regs.borrow().get(0xE2, 2) == 0, "{number:03x}");
            chip.regs.borrow_mut().happens(0x0001);
            assert!(!chip.regs.borrow().interrupts(), "{number:03x}");
            chip.regs.pause_us(1000);
            assert!(chip.regs.borrow().interrupts(), "{number:03x}");
            assert!(chip.take_causes(), "{number:03x}");
            assert_eq!((chip.regs.borrow().may(), chip.regs.borrow().unseen()), (0, 0), "{number:03x}");
            // Whatever happens now waits until somebody listens.
            chip.regs.borrow_mut().happens(0x0025);
            assert!(!chip.regs.borrow().interrupts(), "{number:03x}");
            // If something else on its line interrupts meanwhile, it was not this one.
            assert!(!chip.take_causes(), "{number:03x}");
            assert_eq!(chip.regs.borrow().unseen(), 0x0025, "{number:03x}");
            chip.listen();
            assert_eq!(chip.regs.borrow().under_way, 0, "{number:03x}");
            assert!(chip.regs.borrow().interrupts(), "{number:03x}");
            assert!(chip.take_causes() && !chip.regs.borrow().interrupts(), "{number:03x}");
            assert!(!chip.take_causes(), "{number:03x}");
            // Nobody asked for the clock any more, nor that there is no
            // descriptor.
            chip.listen();
            chip.regs.borrow_mut().happens(0x4050);
            assert!(!chip.regs.borrow().interrupts(), "{number:03x}");
            // At the end nothing does, and the clock does not ring.
            chip.ask_for_interrupt();
            assert!(chip.stop());
            chip.regs.borrow_mut().set(if family == Family::Multi8125 { 0x3C } else { 0x3E }, 2, 0);
            chip.regs.pause_us(1000);
            assert_eq!((chip.regs.borrow().may(), chip.regs.borrow().unseen()), (0, 0), "{number:03x}");
        }
    }

    #[test]
    fn nobody_interrupts_who_is_not_there() {
        // All ones is what a register says of an adapter that is gone.
        let chip = chip(Family::Gigabit8168, 0x541, Fault::None);
        chip.regs.borrow_mut().set(reg::ISR, 2, 0xFFFF);
        assert!(!chip.take_causes());
    }

    #[test]
    fn the_oldest_ones_are_not_trusted_with_messages() {
        for (family, number) in CHIPS {
            let trusted = chip(family, number, Fault::None).interrupts_by_message();
            assert_eq!(trusted, ![0x748, 0x340, 0x380].contains(&number), "{number:03x}");
        }
        for number in [0x240, 0x249, 0x308, 0x348, 0x34C, 0x384, 0x388] {
            assert!(!Version::of(number << 20).interrupts_by_message(), "{number:03x}");
        }
    }

    #[test]
    fn the_adapter_is_given_an_address() {
        for (family, number) in CHIPS {
            let chip = chip(family, number, Fault::None);
            assert!(chip.take_over());
            chip.set_address([0x02, 0x11, 0x22, 0x33, 0x44, 0x55]);
            // The place where nobody writes has the old one still.
            let addresses: Vec<_> = chip.addresses().collect();
            let made_with = if family == Family::Multi8125 { &[ADDRESS][..] } else { &[] };
            assert_eq!(addresses, [made_with, &[[0x02, 0x11, 0x22, 0x33, 0x44, 0x55]]].concat(), "{number:03x}");
            assert!(!chip.regs.borrow().is_unlocked(), "{number:03x}");
        }
    }

    #[test]
    fn an_adapter_hears_groups_if_it_is_told_to() {
        for (family, number) in CHIPS {
            let chip = chip(family, number, Fault::None);
            assert!(chip.take_over() && chip.wake_cable());
            chip.run(RECEIVE, TRANSMIT);
            let held = chip.regs.borrow().get(reg::RCR, 4);
            for on in [true, false] {
                chip.hear_groups(on);
                let fake = chip.regs.borrow();
                assert_eq!(fake.get(reg::RCR, 4), if on { held | 1 << 2 } else { held }, "{number:03x}");
                let groups = [reg::MAR0, reg::MAR4].map(|register| fake.get(register, 4));
                assert_eq!(groups, [if on { u32::MAX } else { 0 }; 2], "{number:03x}");
            }
            assert!(chip.regs.borrow().receives());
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

    #[test]
    fn an_8125_is_told_what_only_it_needs() {
        for (number, own, moderated_to) in [
            (0x609, [0x0300, 0x0020], 0xB00),
            (0x641, [0x0200, 0x0000], 0xA80),
            (0x689, [0x0300, 0x0020], 0xB00),
        ] {
            let chip = chip(Family::Multi8125, number, Fault::None);
            // Interrupts are held back, and every setting has another value.
            for register in (0xA00..0xB00).step_by(4) {
                chip.regs.borrow_mut().set(register, 4, 0x0101_0101);
            }
            let kind = Kind::of(Version::of(number << 20));
            for Setting(place, ..) in kind.settings() {
                chip.regs.borrow_mut().inner.insert(place, 0x5AA5);
            }
            assert!(chip.take_over());
            chip.run(RECEIVE, TRANSMIT);
            let fake = chip.regs.borrow();
            assert!(fake.receives() && fake.sends(), "{number:03x}");
            let held_back = (0xA00..0xB00).step_by(4).find(|&register| fake.get(register, 4) != 0);
            assert_eq!(held_back.unwrap_or(0xB00), moderated_to, "{number:03x}");
            for setting in kind.settings() {
                let Setting(place, clear, set) = setting;
                // One goes up and down again.
                if place != 0xEB54 {
                    assert_eq!(fake.inner[&place], 0x5AA5 & !clear | set, "{number:03x}: {place:04x}");
                }
            }
            assert_eq!(fake.inner[&0xEB54], 0x5AA4);
            assert_eq!([fake.inner[&0xE614] & 0x0700, fake.inner[&0xE63E] & 0x0C30], own, "{number:03x}");
            assert_eq!(fake.inner[&0xC0AA], 0x07D0);
        }
    }

    #[test]
    fn no_datagram_is_too_short_for_an_8125() {
        for (family, number) in CHIPS {
            // By IPv4 and by IPv6, whose headers have 20 and 40 bytes: the
            // first two kinds want 47 bytes after that.
            let enough = if [0x609, 0x641].contains(&number) { 14 + 40 + 47 } else { 60 };
            let shortest = chip(family, number, Fault::None).shortest_frame();
            assert_eq!(shortest, enough, "{number:03x}");
        }
    }

    #[test]
    fn no_setting_is_where_none_can_be() {
        for kind in [Kind::First, Kind::Second, Kind::Later] {
            let settings: Vec<Setting> = kind.settings().chain(rtl8125::DIVISION).collect();
            for (index, &Setting(place, clear, set)) in settings.iter().enumerate() {
                assert!(place.is_multiple_of(2) && (0xC000..0xF000).contains(&place), "{place:04x}");
                assert!(clear | set != 0, "{place:04x}");
                // Only the bit that goes up and down is there twice.
                let before = settings[..index].iter().filter(|other| other.0 == place).count();
                assert_eq!(before, (place == 0xEB54 && set == 0) as usize, "{place:04x}");
            }
        }
    }
}
