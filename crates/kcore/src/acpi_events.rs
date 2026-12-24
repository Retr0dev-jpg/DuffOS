//! The events of ACPI: which registers tell of them, and what they say.
//!
//! The firmware tells of a pressed button or a battery that has changed by one
//! interrupt for all, the SCI. What has happened stands in registers of two kinds,
//! and in both there is a bit for each event in a status register, and one at the
//! same place in an enable register. The interrupt is there as long as any event
//! has both its bits set. The status goes away when a 1 is written to it.
//!
//! * The PM1 block has the events that every computer can have: the power button,
//!   the clock.
//! * General purpose events mean what the maker of the board has decided. Each has a
//!   number, and a method in the DSDT that knows what is to be done, `\_GPE._L1D`
//!   for number 0x1d. There are two blocks of them at most.
//!
//! The FADT says where the blocks are ([`crate::acpi::Fadt`]). Nothing in here
//! reads or writes a register.
//!
//! The interrupt has to go away before its handler is over, and what is to be done
//! about an event can take long. So the handler only takes away the enable bit of
//! each event that is raised, and notes it in [`Books`]. A task does the rest and
//! sets the bit again.

use core::ops::Range;

use crate::acpi::{Fadt, GenericAddress};

// ---------------------------------------------------------------------------
// The PM1 block
// ---------------------------------------------------------------------------

/// The timer has gone all the way round. The bits are the same in the status and in
/// the enable register.
pub const PM1_TIMER: u16 = 1 << 0;
/// The firmware has given back the lock in the FACS that the system waits for.
pub const PM1_GLOBAL: u16 = 1 << 5;
pub const PM1_POWER_BUTTON: u16 = 1 << 8;
pub const PM1_SLEEP_BUTTON: u16 = 1 << 9;
/// The clock has reached the time of its alarm.
pub const PM1_RTC: u16 = 1 << 10;
/// Only in the status: the computer was asleep and something has woken it.
pub const PM1_WAKE: u16 = 1 << 15;

/// Those that can interrupt. The other bits of the enable register are not for
/// the system, and stay as they are.
const PM1_CAN_INTERRUPT: u16 = PM1_TIMER | PM1_GLOBAL | PM1_POWER_BUTTON | PM1_SLEEP_BUTTON | PM1_RTC;

/// The registers of these events, 16 bits each. A machine may have two such
/// blocks. Each has some of the events then, and the bits of the others are 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pm1Block {
    pub status: GenericAddress,
    pub enable: GenericAddress,
}

impl Pm1Block {
    /// The block that begins at `registers`.
    pub const fn at(registers: GenericAddress) -> Self {
        Self {
            status: registers.behind(0, 16),
            enable: registers.behind(2, 16),
        }
    }
}

/// The events that a status register tells of and that the enable register lets
/// through. These bits, and no others, are written to the status to clear it.
pub const fn pm1_raised(status: u16, enable: u16) -> u16 {
    status & enable & PM1_CAN_INTERRUPT
}

/// What is to be written to the status register to forget everything that it says has
/// happened. The bits that are no events are not written, for one of them means
/// something else on some computers and is for nobody to clear.
pub const fn pm1_forgotten(status: u16) -> u16 {
    status & (PM1_CAN_INTERRUPT | PM1_WAKE)
}

/// What is to be written to the enable register so that `wanted` can interrupt,
/// and no other event.
pub const fn pm1_enable(enable: u16, wanted: u16) -> u16 {
    enable & !PM1_CAN_INTERRUPT | wanted & PM1_CAN_INTERRUPT
}

/// The buttons of this computer that are events of the PM1 block.
pub fn pm1_buttons(fadt: &Fadt) -> u16 {
    let power = if fadt.fixed_power_button { PM1_POWER_BUTTON } else { 0 };
    let sleep = if fadt.fixed_sleep_button { PM1_SLEEP_BUTTON } else { 0 };
    power | sleep
}

// ---------------------------------------------------------------------------
// General purpose events
// ---------------------------------------------------------------------------

/// So many numbers there are: the name of a method has two digits for one. A block
/// whose registers go on behind them has bits there that stand for nothing.
pub const GPE_NUMBERS: u16 = 0x100;

/// A block of general purpose events. Its registers are read and written byte by
/// byte: first the status of all of its events, then the enable bits of all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpeBlock {
    /// Where the block begins.
    pub registers: GenericAddress,
    /// How many bytes the status has, and the enable bits as many again.
    pub bytes: u8,
    /// The number of its first event.
    pub base: u16,
}

impl GpeBlock {
    /// The register with the status of eight events, the first of them being
    /// `base` + 8 * `byte`.
    pub const fn status(&self, byte: u8) -> GenericAddress {
        self.registers.behind(byte, 8)
    }

    /// The register that lets the same eight through.
    pub const fn enable(&self, byte: u8) -> GenericAddress {
        self.registers.behind(self.bytes.saturating_add(byte), 8)
    }

    /// The numbers of its events, all of them below [`GPE_NUMBERS`].
    pub const fn events(&self) -> Range<u16> {
        let end = self.base.saturating_add(self.bytes as u16 * 8);
        self.base..if end < GPE_NUMBERS { end } else { GPE_NUMBERS }
    }

    /// Where an event is: in which of the bytes, and its bit there. `None` if
    /// it is in another block, or in none.
    pub fn place(&self, event: u16) -> Option<(u8, u8)> {
        if !self.events().contains(&event) {
            return None;
        }
        let at = event - self.base;
        Some(((at / 8) as u8, 1 << (at % 8)))
    }
}

/// The numbers of the events that a block tells of and that are let through, the
/// lowest first and all of them below [`GPE_NUMBERS`], so that whoever notes them has
/// a place for each, whatever the registers say. `status` and `enable` are all its
/// registers of the two kinds, `base` is the number of its first event.
pub fn gpe_raised(status: &[u8], enable: &[u8], base: u16) -> impl Iterator<Item = u16> {
    let numbers = (base..GPE_NUMBERS).step_by(8);
    numbers.zip(status.iter().zip(enable)).flat_map(|(first, (status, enable))| {
        let raised = status & enable;
        let events = (0..8).filter(move |bit| raised >> bit & 1 != 0).map(move |bit| first + bit);
        events.filter(|event| *event < GPE_NUMBERS)
    })
}

// ---------------------------------------------------------------------------
// What was raised, until it is dealt with
// ---------------------------------------------------------------------------

/// The number that [`Books`] have for an event of the PM1 block, by its bit: they
/// go on behind those of the general purpose events.
pub const fn pm1_number(bit: u16) -> u16 {
    GPE_NUMBERS + bit.trailing_zeros() as u16
}

/// The bit of such an event; `None` for a general purpose event.
pub const fn pm1_bit(number: u16) -> Option<u16> {
    match number.checked_sub(GPE_NUMBERS) {
        Some(bit) if bit < 16 => Some(1 << bit),
        _ => None,
    }
}

/// Events by their numbers, those of the PM1 block included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Numbers([u64; 5]);

impl Numbers {
    fn contains(&self, number: u16) -> bool {
        self.0.get(usize::from(number / 64)).is_some_and(|word| word >> (number % 64) & 1 != 0)
    }

    /// Whether it was not there before.
    fn insert(&mut self, number: u16) -> bool {
        let was_there = self.contains(number);
        if let Some(word) = self.0.get_mut(usize::from(number / 64)) {
            *word |= 1 << (number % 64);
        }
        !was_there
    }

    fn remove(&mut self, number: u16) {
        if let Some(word) = self.0.get_mut(usize::from(number / 64)) {
            *word &= !(1 << (number % 64));
        }
    }

    /// The buttons first, for somebody waits for those, and then the lowest one.
    fn first(&self) -> Option<u16> {
        let number = |at: usize| Some(at as u16 * 64 + self.0.get(at)?.trailing_zeros() as u16);
        [4, 0, 1, 2, 3].into_iter().find(|&at| self.0[at] != 0).and_then(number)
    }
}

/// Which events somebody listens to, and what has become of those that were raised:
/// what the interrupt handler and the task behind it tell each other.
#[derive(Debug, Clone, Default)]
pub struct Books {
    listened: Numbers,
    /// Raised, and nobody has come to it yet.
    raised: Numbers,
    /// Raised, and not to be let through until it has been dealt with.
    at_work: Numbers,
    /// To be raised once more when that is over.
    again: Numbers,
}

impl Books {
    /// From here on there is somebody for this event. `false` if it is none.
    pub fn listen(&mut self, number: u16) -> bool {
        if number < GPE_NUMBERS || pm1_bit(number).is_some_and(|bit| bit & PM1_CAN_INTERRUPT != 0) {
            self.listened.insert(number);
            return true;
        }
        false
    }

    /// Nobody listens to it any more.
    pub fn ignore(&mut self, number: u16) {
        self.listened.remove(number);
        self.raised.remove(number);
        self.again.remove(number);
    }

    /// Whether it was raised and not dealt with yet.
    pub fn is_at_work(&self, number: u16) -> bool {
        self.at_work.contains(number)
    }

    /// Whether the event is to be let through now.
    pub fn is_open(&self, number: u16) -> bool {
        self.listened.contains(number) && !self.is_at_work(number)
    }

    /// The registers tell of an event. Whether that is news, and the interrupt was
    /// for us: an event that nobody listens to, or that was not to be let through,
    /// is no reason that can be done away with. If the interrupt comes again and
    /// again with nothing else to say, the line has to be given up.
    pub fn raise(&mut self, number: u16) -> bool {
        self.listened.contains(number) && self.at_work.insert(number) && self.raised.insert(number)
    }

    /// Somebody has seen that there is something to do about an event, and has made the
    /// registers forget it. Like [`Books::raise`], but if the task has come to the event
    /// already it may have looked before that, and has to come back to it.
    pub fn insist(&mut self, number: u16) -> bool {
        if self.is_at_work(number) && self.listened.contains(number) && !self.raised.contains(number) {
            self.again.insert(number);
        }
        self.raise(number)
    }

    /// The next event for the task, which says when it is [done](Self::done) with it.
    pub fn next_raised(&mut self) -> Option<u16> {
        let number = self.raised.first()?;
        self.raised.remove(number);
        Some(number)
    }

    /// The event has been dealt with. Whether it is to be let through again: not if it
    /// is raised once more at once.
    pub fn done(&mut self, number: u16) -> bool {
        self.at_work.remove(number);
        if self.again.contains(number) {
            self.again.remove(number);
            self.raise(number);
        }
        self.is_open(number)
    }
}

// ---------------------------------------------------------------------------
// Too many
// ---------------------------------------------------------------------------

/// Notices when something happens too often. An event whose method does not do
/// away with its reason comes again at once, for ever; and an interrupt that
/// nobody knows a reason for leaves no time for anything else. Whoever counts them
/// with this can switch them off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flood {
    most: u32,
    within_ms: u64,
    since: u64,
    count: u32,
}

impl Flood {
    /// It is too often when it happens `most` times within `within_ms`.
    pub const fn new(most: u32, within_ms: u64) -> Self {
        Self { most, within_ms, since: 0, count: 0 }
    }

    /// It has happened again, at `now_ms`. Whether this is too often.
    ///
    /// The time is counted from the first one, and then from the first one after it
    /// is over. So what comes nearly twice as often, for a short while, may pass.
    pub fn happened(&mut self, now_ms: u64) -> bool {
        if self.count == 0 || now_ms.saturating_sub(self.since) >= self.within_ms {
            self.since = now_ms;
            self.count = 0;
        }
        self.count = self.count.saturating_add(1);
        self.count >= self.most
    }
}

/// Why nobody listens to an event any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Annoyance {
    /// It came [`Patience::MOST`] times or more within [`Patience::WITHIN_MS`].
    TooOften,
    /// The method for it was cut off, [`Patience::CUT_OFF`] times in a row.
    NeverEnds,
}

/// How long an event is put up with. What it has the system do is not counted, only
/// how often it comes, and whether there is an end to it: a method that runs until
/// it is cut off can keep a processor busy without coming often.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Patience {
    flood: Flood,
    cut_off: u8,
}

impl Default for Patience {
    fn default() -> Self {
        Self::new()
    }
}

impl Patience {
    pub const MOST: u32 = 100;
    /// The same for the event of an embedded controller, which stands for many: each
    /// key of the keyboard for the brightness and the sound is one of them, thirty
    /// times a second for as long as it is held, and each can interrupt more than once.
    pub const MOST_OF_CONTROLLER: u32 = 1_000;
    pub const WITHIN_MS: u64 = 10_000;
    pub const CUT_OFF: u8 = 3;

    pub const fn new() -> Self {
        Self::with(Self::MOST)
    }

    /// That with an embedded controller.
    pub const fn with_controller() -> Self {
        Self::with(Self::MOST_OF_CONTROLLER)
    }

    const fn with(most: u32) -> Self {
        Self { flood: Flood::new(most, Self::WITHIN_MS), cut_off: 0 }
    }

    /// It has come again, at `now_ms`.
    pub fn came(&mut self, now_ms: u64) -> Option<Annoyance> {
        self.flood.happened(now_ms).then_some(Annoyance::TooOften)
    }

    /// What was to be done about it is done, or was cut off.
    pub fn dealt_with(&mut self, cut_off: bool) -> Option<Annoyance> {
        self.cut_off = if cut_off { self.cut_off.saturating_add(1) } else { 0 };
        (self.cut_off >= Self::CUT_OFF).then_some(Annoyance::NeverEnds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acpi::AddressSpace;

    fn port(address: u64, bit_width: u8) -> GenericAddress {
        GenericAddress { space: AddressSpace::Io, bit_width, address }
    }

    #[test]
    fn the_enable_register_is_behind_the_status() {
        let block = Pm1Block::at(port(0x600, 32));
        assert_eq!((block.status, block.enable), (port(0x600, 16), port(0x602, 16)));
        // As QEMU has them: 16 bytes at 0x620, half of them for the status.
        let block = GpeBlock { registers: port(0x620, 128), bytes: 8, base: 0 };
        assert_eq!((block.status(0), block.status(7)), (port(0x620, 8), port(0x627, 8)));
        assert_eq!((block.enable(0), block.enable(7)), (port(0x628, 8), port(0x62f, 8)));
        assert_eq!(block.events(), 0..64);
    }

    #[test]
    fn only_what_is_let_through_is_raised() {
        let all = PM1_POWER_BUTTON | PM1_TIMER | PM1_WAKE;
        assert_eq!(pm1_raised(all, PM1_POWER_BUTTON | PM1_SLEEP_BUTTON), PM1_POWER_BUTTON);
        assert_eq!(pm1_raised(all, 0), 0);
        // What a wake left behind is no event, whatever the register says.
        assert_eq!(pm1_raised(0xffff, 0xffff), 0b0000_0111_0010_0001);
        // Bits that mean something else stay as they are.
        assert_eq!(pm1_enable(0x4021, PM1_POWER_BUTTON), 0x4100);
        assert_eq!(pm1_enable(0x4100, 0xffff), 0x4721);
        // Bit 11 says on some that the button was held for too long.
        assert_eq!((pm1_forgotten(0xffff), pm1_forgotten(0x0900)), (0x8721, 0x0100));
    }

    #[test]
    fn events_have_their_places() {
        let second = GpeBlock { registers: port(0x640, 32), bytes: 2, base: 0x20 };
        assert_eq!(second.events(), 0x20..0x30);
        assert_eq!(second.place(0x20), Some((0, 0x01)));
        assert_eq!(second.place(0x2f), Some((1, 0x80)));
        assert_eq!((second.place(0x1f), second.place(0x30)), (None, None));
        for event in second.events() {
            let (byte, bit) = second.place(event).unwrap();
            let mut status = [0; 2];
            status[byte as usize] = bit;
            assert_eq!(gpe_raised(&status, &[0xff; 2], second.base).collect::<Vec<_>>(), [event]);
        }
    }

    #[test]
    fn no_event_has_a_number_of_three_digits() {
        // The largest a table can say, and one that goes over the end with half of a
        // register. All bits are 1, as where nobody is at the ports.
        for (bytes, base, end) in [(127, 255, 256), (127, 0, 256), (2, 0xec, 0xfc), (3, 0xec, 256)] {
            let wanted = base..end;
            let block = GpeBlock { registers: port(0, 0), bytes, base };
            assert_eq!(block.events(), wanted);
            let all = vec![0xff; bytes as usize];
            assert_eq!(gpe_raised(&all, &all, base).collect::<Vec<_>>(), wanted.collect::<Vec<_>>());
            assert_eq!((block.place(0x100), block.place(0x1000)), (None, None));
            // The registers are there all the same, to be switched off.
            assert_eq!(block.enable(bytes - 1), port(2 * u64::from(bytes) - 1, 8));
        }
    }

    #[test]
    fn several_events_at_once() {
        let raised = |status: &[u8], enable: &[u8], base| gpe_raised(status, enable, base).collect::<Vec<_>>();
        assert_eq!(raised(&[0b0000_0110, 0, 0x81], &[0b0000_0100, 0xff, 0xff], 0), [2, 16, 23]);
        assert_eq!(raised(&[0b0000_0110, 0, 0x81], &[0xff; 3], 0x80), [0x81, 0x82, 0x90, 0x97]);
        assert_eq!(raised(&[0xff, 0xff], &[0, 0], 0), []);
        assert_eq!(raised(&[], &[], 0), []);
        assert_eq!(raised(&[0xff; 2], &[0xff; 2], 0).len(), 16);
    }

    #[test]
    fn an_event_that_never_ends_is_put_up_with_three_times() {
        let mut patience = Patience::new();
        for _ in 0..10 {
            assert_eq!([true, true, false].map(|cut_off| patience.dealt_with(cut_off)), [None; 3]);
        }
        let answers = [true, true, true, true].map(|cut_off| patience.dealt_with(cut_off));
        assert_eq!(answers, [None, None, Some(Annoyance::NeverEnds), Some(Annoyance::NeverEnds)]);
        // That it comes too often is another matter.
        let mut patience = Patience::default();
        assert_eq!((1..=100).map(|now| patience.came(now)).filter(Option::is_some).count(), 1);
        assert_eq!(patience.came(200), Some(Annoyance::TooOften));
        assert_eq!(patience.came(20_000), None);
        // Thirty times a second, three interrupts each: somebody makes it brighter.
        let mut patience = Patience::with_controller();
        assert!((0..60_000).step_by(11).all(|now| patience.came(now).is_none()));
        let mut patience = Patience::with_controller();
        assert_eq!((0..5_000).find(|&now| patience.came(now).is_some()), Some(999));
    }

    #[test]
    fn an_event_is_noted_once_until_it_was_dealt_with() {
        let mut books = Books::default();
        assert!(books.listen(0x1d) && books.listen(0x02) && books.listen(0xff));
        assert!(books.is_open(0x1d) && !books.is_open(0x1e));
        // Nobody listens to this one.
        assert!(!books.raise(0x1e) && books.next_raised().is_none());

        assert!(books.raise(0x1d) && books.raise(0xff) && books.raise(0x02));
        // It was switched off, and is there again: that is nothing new, before the
        // task has come to it and after.
        assert!(books.is_at_work(0x1d) && !books.is_open(0x1d) && !books.raise(0x1d));
        assert_eq!([(); 4].map(|()| books.next_raised()), [Some(0x02), Some(0x1d), Some(0xff), None]);
        assert!(!books.is_open(0x1d) && !books.raise(0x1d));
        assert!(books.done(0x1d) && books.is_open(0x1d) && !books.is_at_work(0x1d));
        assert!(books.raise(0x1d));
        assert_eq!(books.next_raised(), Some(0x1d));

        // It came too often: it is not let through again, whatever comes.
        books.ignore(0x1d);
        assert!(!books.done(0x1d) && !books.is_open(0x1d) && !books.raise(0x1d));
        assert_eq!(books.next_raised(), None);
        assert!(books.done(0x02) && books.is_open(0x02));
    }

    #[test]
    fn what_is_seen_while_the_task_is_at_an_event_is_not_lost() {
        let mut books = Books::default();
        assert!(books.listen(0x17));
        // Nobody is at it: it is raised like any other.
        assert!(books.insist(0x17));
        // The task has not come to it yet, and will see everything there is.
        assert!(!books.insist(0x17));
        assert_eq!(books.next_raised(), Some(0x17));
        assert!(books.done(0x17) && books.next_raised().is_none());

        // It has looked, and is not done, when somebody else sees something.
        assert!(books.raise(0x17));
        assert_eq!(books.next_raised(), Some(0x17));
        assert!(!books.insist(0x17) && !books.insist(0x17) && books.next_raised().is_none());
        assert!(!books.done(0x17) && books.is_at_work(0x17));
        assert_eq!(books.next_raised(), Some(0x17));
        // Once, and not for ever.
        assert!(books.done(0x17) && books.next_raised().is_none());

        // Nobody listens to it any more.
        assert!(books.raise(0x17) && books.next_raised().is_some() && !books.insist(0x17));
        books.ignore(0x17);
        assert!(!books.done(0x17) && !books.insist(0x17) && books.next_raised().is_none());
        assert!(!books.insist(0x18) && !books.done(0x18) && books.next_raised().is_none());
    }

    #[test]
    fn the_buttons_are_events_too_and_go_first() {
        let power = pm1_number(PM1_POWER_BUTTON);
        assert_eq!((power, pm1_bit(power)), (0x108, Some(PM1_POWER_BUTTON)));
        assert_eq!((pm1_bit(0xff), pm1_bit(0x110), pm1_bit(u16::MAX)), (None, None, None));
        let mut books = Books::default();
        // A wake is no event, and there are no others.
        assert!(!books.listen(pm1_number(PM1_WAKE)) && !books.listen(0x110) && !books.listen(u16::MAX));
        assert!(books.listen(power) && books.listen(0) && books.listen(pm1_number(PM1_SLEEP_BUTTON)));
        assert!(books.raise(0) && books.raise(pm1_number(PM1_SLEEP_BUTTON)) && books.raise(power));
        assert_eq!([(); 4].map(|()| books.next_raised()), [Some(0x108), Some(0x109), Some(0), None]);
        // What is no event does no harm.
        assert!(!books.raise(u16::MAX) && !books.done(u16::MAX));
    }

    #[test]
    fn a_hundred_in_ten_seconds_are_too_many() {
        let often = |every_ms: u64| {
            let mut flood = Flood::new(100, 10_000);
            (1..=1_000u64).find(|number| flood.happened(number * every_ms))
        };
        // All at once, one in a millisecond, and just often enough.
        assert_eq!((often(0), often(1), often(100)), (Some(100), Some(100), Some(100)));
        // One a little slower never is, however long it goes on.
        assert_eq!(often(102), None);
        // It stays too often as long as it goes on like that.
        let mut flood = Flood::new(3, 10);
        let answers = [0, 1, 2, 3, 9, 10, 11, 30, 31, 32].map(|now| flood.happened(now));
        assert_eq!(answers, [false, false, true, true, true, false, false, false, false, true]);
        // A clock that goes back is no reason to begin again.
        let mut flood = Flood::new(2, 10);
        assert_eq!([flood.happened(50), flood.happened(40)], [false, true]);
    }
}
