//! How a processor rests while it has nothing to do.
//!
//! A processor without work is halted. That is the lightest way to rest (C1): it is back
//! at once, and saves the least. In the deeper ones more of it is switched off, its caches
//! in the end, and when all its cores are in one of those most of the rest as well. They
//! take longer to come back from, up to a millisecond, and going in and coming out costs
//! power, too. So one of them is worth it only for a rest that is long enough ([`choose`]).
//!
//! Which ones there are says the firmware: for each the number that the instruction `mwait`
//! is given, and how long the way back takes. It has to be one that the processor knows of
//! ([`Abilities::can`]). In the deeper ones, on some processors, the timer stands still that
//! is to end the rest, or the counter by which the clock goes. There nothing deeper than C1
//! is used.
//!
//! How long a rest will be nobody knows. It ends with the timer at the latest, but an
//! interrupt of a device may come long before. As long as many of them come, each rest was a
//! short one, and that is what the next one is expected to be ([`forecast`]).

use crate::fpu::Answer;

/// So many ways to rest are kept. More than five are not known to exist.
pub const MOST: usize = 8;

/// A rest has to be so many times as long as the way back takes.
const WORTH: u32 = 3;
/// A longer rest than this says no more about the next one than this does.
const LONG_US: u32 = 20_000;
/// The states that `cpuid` counts, C0 to C7.
const STATES: u32 = 8;

/// How a processor is sent to rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enter {
    /// With `hlt`, which every processor has.
    Halt,
    /// With `mwait`, and this number for it: four bits for the state, less one, and four for
    /// which kind of it.
    Mwait(u32),
}

/// One way to rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rest {
    pub enter: Enter,
    /// What the firmware calls it: 1 to 3, as in C1 to C3.
    pub depth: u8,
    /// How long it takes to get back to work, at worst.
    pub latency_us: u32,
}

impl Rest {
    /// The one that is always there.
    pub const HALT: Rest = Rest { enter: Enter::Halt, depth: 1, latency_us: 1 };

    const HALTED: u64 = 1 << 60;
    const WAITS: u64 = 2 << 60;
    const LONGEST_LATENCY: u32 = (1 << 24) - 1;

    /// Whether everything in the processor goes on but the work.
    pub const fn is_light(&self) -> bool {
        match self.enter {
            Enter::Halt => true,
            Enter::Mwait(number) => state_of(number) == 1,
        }
    }

    /// As one number that is never zero, so that it can be read and written in one go.
    pub fn to_bits(self) -> u64 {
        let enter = match self.enter {
            Enter::Halt => Self::HALTED,
            Enter::Mwait(number) => Self::WAITS | u64::from(number),
        };
        enter | u64::from(self.latency_us.min(Self::LONGEST_LATENCY)) << 32 | u64::from(self.depth & 7) << 56
    }

    /// The way back. `None` for a number that stands for no way to rest.
    pub fn from_bits(bits: u64) -> Option<Self> {
        let enter = match bits & (Self::HALTED | Self::WAITS) {
            Self::HALTED => Enter::Halt,
            Self::WAITS => Enter::Mwait(bits as u32),
            _ => return None,
        };
        Some(Self { enter, depth: (bits >> 56) as u8 & 7, latency_us: (bits >> 32) as u32 & Self::LONGEST_LATENCY })
    }
}

/// The state that a number for `mwait` stands for: 1 for C1. 0 is none at all.
const fn state_of(number: u32) -> u32 {
    ((number >> 4) + 1) & 0xF
}

/// What a processor says about its ways to rest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Abilities {
    /// It has `monitor` and `mwait`.
    pub mwait: bool,
    /// How many kinds of each state there are, four bits for each.
    kinds: u32,
    /// Its timer goes on however deep it rests.
    pub timer_goes_on: bool,
    /// So does its time-stamp counter, and always at the same speed.
    pub counter_goes_on: bool,
    /// It is one of a virtual machine, and says so.
    pub is_virtual: bool,
}

impl Abilities {
    /// Asks a processor through `cpuid`, which is given the two numbers of a question.
    pub fn of(cpuid: impl Fn(u32, u32) -> Answer) -> Self {
        const EXTENDED: u32 = 0x8000_0000;
        let last = cpuid(0, 0).eax;
        let last_extended = cpuid(EXTENDED, 0).eax;
        let known = |leaf: u32| if leaf <= last { cpuid(leaf, 0) } else { Answer::default() };
        let features = known(1).ecx;
        let steady = last_extended >= EXTENDED + 7 && cpuid(EXTENDED + 7, 0).edx & 1 << 8 != 0;
        let mwait = features & 1 << 3 != 0;
        let is_virtual = features & 1 << 31 != 0;
        Self {
            mwait,
            kinds: if mwait { known(5).edx } else { 0 },
            timer_goes_on: known(6).eax & 1 << 2 != 0,
            // Whoever runs virtual machines keeps the counter of theirs even, and says so for
            // no processor of an older kind.
            counter_goes_on: steady || is_virtual,
            is_virtual,
        }
    }

    /// Whether the time goes on in the deeper states.
    pub fn time_goes_on(&self) -> bool {
        self.timer_goes_on && self.counter_goes_on
    }

    /// Whether the processor can rest this way, and wakes from it in time.
    pub fn can(&self, rest: &Rest) -> bool {
        let Enter::Mwait(number) = rest.enter else { return true };
        let state = state_of(number);
        // What virtual machines say about their states is often nothing. C1 is there with the
        // instruction itself.
        let is_there = state == 1 || (1..STATES).contains(&state) && self.kinds >> (4 * state) & 0xF != 0;
        self.mwait && is_there && (rest.is_light() || self.time_goes_on())
    }
}

/// The ways to rest that there are, from the quickest to the deepest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rests([Option<Rest>; MOST]);

impl Rests {
    /// What every processor can.
    pub const HALT: Rests = Self::of_one(Rest::HALT);

    const fn of_one(rest: Rest) -> Self {
        let mut list = [None; MOST];
        list[0] = Some(rest);
        Self(list)
    }

    /// Those that the firmware names for a processor, in whatever order.
    pub fn new(named: impl IntoIterator<Item = Rest>) -> Self {
        let mut rests = Self([None; MOST]);
        for (place, rest) in rests.0.iter_mut().zip(named) {
            *place = Some(rest);
        }
        rests.in_order()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Rest> {
        self.0.iter().flatten()
    }

    /// Sorted, and with a light one at the beginning.
    fn in_order(mut self) -> Self {
        if !self.iter().any(Rest::is_light) {
            // There is always room: the last one is the least of a loss.
            self.0[MOST - 1] = Some(Rest::HALT);
        }
        // What is not there goes to the end. A light one is worth taking however short the rest is.
        self.0.sort_unstable_by_key(|rest| {
            rest.map_or((true, false, 0, 0), |rest| (false, !rest.is_light(), rest.latency_us, rest.depth))
        });
        self
    }

    /// Those of them for which `is_wanted` says yes. One is always left.
    pub fn only(mut self, is_wanted: impl Fn(&Rest) -> bool) -> Self {
        for place in &mut self.0 {
            *place = place.filter(&is_wanted);
        }
        self.in_order()
    }

    /// Those that are among the others as well. The way back takes as long as in the slower case.
    pub fn both(mut self, other: &Rests) -> Self {
        for place in &mut self.0 {
            let same = place.and_then(|rest| other.iter().find(|other| other.enter == rest.enter));
            *place = place.zip(same).map(|(rest, same)| Rest { latency_us: rest.latency_us.max(same.latency_us), ..rest });
        }
        self.in_order()
    }

    /// The numbers that stand for them, and zeros behind.
    pub fn to_bits(&self) -> [u64; MOST] {
        self.0.map(|rest| rest.map_or(0, Rest::to_bits))
    }
}

/// The best way to rest for so long, out of those that `rests` has from the quickest to the
/// deepest, each with its place: the deepest of which the way back takes no more than a third
/// of the time. The first one if there is no such.
pub fn choose(rests: impl Iterator<Item = (usize, Rest)>, expected_us: u32) -> Option<(usize, Rest)> {
    let mut best = None;
    for (place, rest) in rests {
        if best.is_none() || rest.latency_us.saturating_mul(WORTH) <= expected_us {
            best = Some((place, rest));
        }
    }
    best
}

/// How long the next rest is expected to be, when that was `before` for the last one and it
/// was `rested` in the end. A single long one is believed at once. Short ones have to follow
/// each other: between two ticks a device may have come in at any moment.
pub fn forecast(before_us: u32, rested_us: u32) -> u32 {
    rested_us.min(LONG_US).max(before_us / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn mwait(number: u32, depth: u8, latency_us: u32) -> Rest {
        Rest { enter: Enter::Mwait(number), depth, latency_us }
    }

    /// What the firmware of a laptop names.
    const LAPTOP: [Rest; 3] = [mwait(0x00, 1, 1), mwait(0x21, 2, 150), mwait(0x60, 3, 1034)];

    /// A processor whose answers are these; all others are zeros.
    fn processor(answers: &[(u32, Answer)]) -> Abilities {
        Abilities::of(|leaf, _| answers.iter().find(|(number, _)| *number == leaf).map_or(Answer::default(), |(_, answer)| *answer))
    }

    /// That of a laptop, with two kinds of C1 and one each of C2 to C7, but C6, which it says
    /// it does not have.
    fn laptop() -> Abilities {
        processor(&[
            (0, Answer { eax: 0x16, ..Answer::default() }),
            (1, Answer { ecx: 1 << 3, ..Answer::default() }),
            (5, Answer { edx: 0x1011_1120, ..Answer::default() }),
            (6, Answer { eax: 1 << 2, ..Answer::default() }),
            (0x8000_0000, Answer { eax: 0x8000_0008, ..Answer::default() }),
            (0x8000_0007, Answer { edx: 1 << 8, ..Answer::default() }),
        ])
    }

    fn numbers(rests: &Rests) -> Vec<Enter> {
        rests.iter().map(|rest| rest.enter).collect()
    }

    #[test]
    fn a_rest_is_one_number() {
        for rest in LAPTOP.into_iter().chain([Rest::HALT, mwait(u32::MAX, 7, (1 << 24) - 1)]) {
            assert_ne!(rest.to_bits(), 0);
            assert_eq!(Rest::from_bits(rest.to_bits()), Some(rest));
        }
        // One that takes for ever takes long.
        let slow = Rest::from_bits(mwait(0x10, 2, u32::MAX).to_bits()).unwrap();
        assert_eq!((slow.enter, slow.latency_us), (Enter::Mwait(0x10), (1 << 24) - 1));
        assert_eq!(Rest::from_bits(0), None);
    }

    #[test]
    fn which_state_a_number_is_for() {
        assert_eq!([0x00, 0x01, 0x10, 0x21, 0x60, 0xF0].map(state_of), [1, 1, 2, 3, 7, 0]);
        assert!(mwait(0x01, 1, 2).is_light() && !mwait(0x10, 1, 2).is_light() && Rest::HALT.is_light());
    }

    #[test]
    fn a_processor_has_to_know_the_state() {
        let laptop = laptop();
        assert!(laptop.time_goes_on());
        assert!(LAPTOP.iter().all(|rest| laptop.can(rest)));
        // It has no C6; and C0, C8 and higher are nothing that it can count.
        for number in [0x50, 0xF0, 0x70, 0x90, 0xFFFF_FFFF] {
            assert!(!laptop.can(&mwait(number, 3, 100)), "{number:#x}");
        }
        // The one of an emulator has the instruction and counts nothing.
        let emulated = processor(&[
            (0, Answer { eax: 0xD, ..Answer::default() }),
            (1, Answer { ecx: 1 << 31 | 1 << 3, ..Answer::default() }),
            (6, Answer { eax: 1 << 2, ..Answer::default() }),
        ]);
        assert!(emulated.time_goes_on());
        assert_eq!(numbers(&Rests::new(LAPTOP).only(|rest| emulated.can(rest))), [Enter::Mwait(0)]);
    }

    #[test]
    fn without_the_instruction_or_the_time_there_is_only_a_light_rest() {
        let without = Abilities { mwait: false, ..laptop() };
        assert_eq!(Rests::new(LAPTOP).only(|rest| without.can(rest)), Rests::HALT);
        for stands_still in [Abilities { timer_goes_on: false, ..laptop() }, Abilities { counter_goes_on: false, ..laptop() }] {
            assert_eq!(numbers(&Rests::new(LAPTOP).only(|rest| stands_still.can(rest))), [Enter::Mwait(0)]);
        }
        // An old one answers to nothing, and its highest answers are not its own.
        let old = processor(&[(0, Answer { eax: 2, ..Answer::default() }), (5, Answer { edx: u32::MAX, ..Answer::default() })]);
        assert_eq!(old, Abilities::default());
        assert!(old.can(&Rest::HALT));
    }

    #[test]
    fn there_is_always_a_light_one_and_it_comes_first() {
        assert_eq!(Rests::new([]), Rests::HALT);
        let deep = [LAPTOP[2], LAPTOP[1]];
        assert_eq!(numbers(&Rests::new(deep)), [Enter::Halt, Enter::Mwait(0x21), Enter::Mwait(0x60)]);
        // Even if the firmware says that it takes longer than the others.
        let slow = [LAPTOP[1], mwait(0, 1, 900)];
        assert_eq!(numbers(&Rests::new(slow)), [Enter::Mwait(0), Enter::Mwait(0x21)]);
        // And if there is no room for it.
        let many = Rests::new((1..20).map(|number| mwait(0x10 * number, 3, number)));
        assert_eq!(many.iter().count(), MOST);
        assert_eq!(many.iter().next(), Some(&Rest::HALT));
        assert_eq!(many.to_bits().iter().filter(|&&bits| bits != 0).count(), MOST);
        assert_eq!(Rests::HALT.to_bits()[1..], [0; MOST - 1]);
    }

    #[test]
    fn two_processors_use_what_both_have() {
        let other = [LAPTOP[0], mwait(0x60, 3, 2000), mwait(0x30, 2, 200)];
        let both = Rests::new(LAPTOP).both(&Rests::new(other));
        assert_eq!(both.iter().copied().collect::<Vec<_>>(), [LAPTOP[0], mwait(0x60, 3, 2000)]);
        assert_eq!(Rests::new(LAPTOP).both(&Rests::HALT), Rests::HALT);
    }

    #[test]
    fn the_deepest_that_is_worth_it() {
        let rests = Rests::new(LAPTOP);
        let chosen = |expected| choose(rests.iter().copied().enumerate(), expected).unwrap();
        assert_eq!([0, 449, 450, 3101, 3102, u32::MAX].map(|expected| chosen(expected).0), [0, 0, 1, 1, 2, 2]);
        assert_eq!(chosen(10_000), (2, LAPTOP[2]));
        // Some cannot be used on this processor: the places stay what they are.
        let some = rests.iter().copied().enumerate().filter(|(place, _)| *place != 1);
        assert_eq!(choose(some, 1_000).unwrap().0, 0);
        assert_eq!(choose(core::iter::empty(), 1_000), None);
        // One that takes for ever is never worth it.
        assert_eq!(choose([(0, LAPTOP[0]), (1, mwait(0x60, 3, u32::MAX))].into_iter(), u32::MAX - 1).unwrap().0, 0);
    }

    #[test]
    fn many_short_rests_are_followed_by_another_one() {
        let mut expected = forecast(0, 10_000);
        assert_eq!(expected, 10_000);
        // A key that is pressed in between changes little.
        expected = forecast(expected, 300);
        assert_eq!(expected, 5_000);
        assert_eq!(forecast(expected, 9_700), 9_700);
        // A network that brings something every fifth of a millisecond keeps the processor near.
        for _ in 0..8 {
            expected = forecast(expected, 200);
        }
        assert_eq!(expected, 200);
        // And a second without anything counts as two ticks, not for the next minute.
        assert_eq!(forecast(200, 1_000_000), LONG_US);
    }
}
