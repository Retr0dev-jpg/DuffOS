//! What the clock shows, and which moment that is.
//!
//! The clock inside a computer says a date and a time of day, and not for which
//! place, nor whether summer time is in it. Most computers keep the time of the
//! place they stand in, as it was when somebody last set it: nobody puts that clock
//! forward in spring. So where the user has chosen a place, the system keeps in
//! mind what the clock of the computer is ahead of universal time ([`Clock::ahead`]),
//! reckons with that, and shows what the place has by its rules. The clock of the
//! computer itself is left alone.
//!
//! There are two exceptions. Without a place there are no rules, and the clock of
//! the computer is shown as it is. And where another system on the same computer
//! keeps that clock on the time of the place, it does so in summer too
//! ([`Clock::keeps_local`]).
//!
//! [`Keeper`] is that knowledge in the running system. It hears from several sides at
//! once, and says what of it has to be stored for the next start.

use core::fmt;

use crate::places::Place;
use crate::time::Zone;

/// What the user has chosen for the zone of the clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeZone {
    /// Whatever the clock of the computer is ahead of universal time.
    #[default]
    Automatic,
    /// So much ahead of universal time, all year round.
    Fixed(Zone),
    /// What the clocks of a place show, in summer as well.
    Place(&'static Place),
}

impl TimeZone {
    /// Reads a choice as it is written: `automatic`, `+01:00`, `Rome`.
    pub fn parse(text: &str) -> Option<TimeZone> {
        if text.trim().eq_ignore_ascii_case(AUTOMATIC) {
            return Some(TimeZone::Automatic);
        }
        Zone::parse(text).map(TimeZone::Fixed).or_else(|| Place::find(text).map(TimeZone::Place))
    }

    /// What the clocks show by this choice at a moment of universal time, given in
    /// seconds since 1970. `None` if the choice says nothing about it.
    pub fn zone_at(&self, utc: i64) -> Option<Zone> {
        match self {
            TimeZone::Automatic => None,
            TimeZone::Fixed(zone) => Some(*zone),
            TimeZone::Place(place) => Some(place.zone_at(utc)),
        }
    }
}

/// The word that leaves the choice to the system.
const AUTOMATIC: &str = "automatic";

impl fmt::Display for TimeZone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TimeZone::Automatic => f.write_str(AUTOMATIC),
            TimeZone::Fixed(zone) => zone.fmt(f),
            TimeZone::Place(place) => f.write_str(place.name()),
        }
    }
}

/// A moment, and what the clock shows then: both in seconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub utc: i64,
    pub shown: i64,
}

/// What is known about the clock of a computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    pub zone: TimeZone,
    /// Another system on the computer sees to it that the clock has the time of the
    /// place.
    pub keeps_local: bool,
    /// What the clock of the computer is ahead of universal time, if a place is
    /// chosen and anybody has found out.
    pub ahead: Option<Zone>,
}

impl Clock {
    /// What the clock of the computer stands for that shows `computer`.
    pub fn read(&self, computer: i64) -> Reading {
        match (self.zone, self.ahead) {
            (TimeZone::Place(place), Some(ahead)) if !self.keeps_local => {
                let utc = computer - ahead.seconds();
                Reading { utc, shown: utc + place.zone_at(utc).seconds() }
            }
            (TimeZone::Place(place), _) => Reading { utc: place.utc_of(computer), shown: computer },
            (TimeZone::Fixed(zone), _) => Reading { utc: computer - zone.seconds(), shown: computer },
            // Nobody can tell how far this clock is from universal time, and it is taken
            // for it.
            (TimeZone::Automatic, _) => Reading { utc: computer, shown: computer },
        }
    }

    /// Whether the system reckons with the clock of the computer, for which it has to know
    /// what that is ahead of universal time.
    pub fn is_reckoned(&self) -> bool {
        matches!(self.zone, TimeZone::Place(_)) && !self.keeps_local
    }

    /// The clock shall show `shown` while that of the computer shows `computer`: the
    /// user has said so, or has chosen another place and has not touched the clock.
    pub fn make_it_show(&mut self, shown: i64, computer: i64) {
        self.ahead = match self.zone {
            TimeZone::Place(place) if self.is_reckoned() => {
                Some(Zone(((computer - place.utc_of(shown)) / 60) as i32))
            }
            _ => None,
        };
    }

    /// Somebody who knows says that it is `utc` while the clock of the computer shows
    /// `computer`. If that is no place on earth, the clock is wrong, and nothing is
    /// learnt about it.
    pub fn learn(&mut self, computer: i64, utc: i64) {
        if self.is_reckoned()
            && let Some(ahead) = Zone::between(computer, utc)
        {
            self.ahead = Some(ahead);
        }
    }
}

/// The clock of the system that runs, which outlives a start only as far as it is stored.
///
/// Who sets the clock, who asks a time server and who changes the settings need not be
/// the same. Each change here is one step from the clock as it is at that moment to the
/// new one, for whoever has the keeper to himself: nobody comes back with a clock that he
/// has taken away before, and that somebody else has changed meanwhile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keeper {
    clock: Clock,
    /// The settings have been read.
    is_settled: bool,
    /// What the clock of the computer is ahead is not stored as it is known here.
    is_unsaved: bool,
}

impl Keeper {
    pub const fn new() -> Self {
        let clock = Clock { zone: TimeZone::Automatic, keeps_local: false, ahead: None };
        Self { clock, is_settled: false, is_unsaved: false }
    }

    pub fn clock(&self) -> Clock {
        self.clock
    }

    /// The settings were read: at the start, or since one of them was changed. `computer` is
    /// what the clock of the computer shows, and `utc` the time as a time server has said it.
    /// Another place leaves the clock as it stands, unless a time server knows better.
    pub fn settings_are(&mut self, stored: Clock, computer: Option<i64>, utc: Option<i64>) {
        let before = self.clock;
        let has_moved = core::mem::replace(&mut self.is_settled, true) && stored.zone != before.zone;
        // What is not stored yet is newer than what is.
        let ahead = if self.is_unsaved { before.ahead } else { stored.ahead };
        self.clock = Clock { ahead, ..stored };
        if let Some(computer) = computer
            && self.clock.is_reckoned()
            && (has_moved || ahead.is_none())
        {
            match utc {
                Some(utc) => self.clock.learn(computer, utc),
                None => self.clock.make_it_show(before.read(computer).shown, computer),
            }
        }
        self.is_unsaved |= self.clock.ahead.is_some() && self.clock.ahead != stored.ahead;
    }

    /// A time server says that it is `utc` while the clock of the computer shows `computer`.
    pub fn learn(&mut self, computer: i64, utc: i64) {
        self.change(|clock| clock.learn(computer, utc));
    }

    /// The user has set the clock of the computer to `shown`, which is what the clocks of
    /// the place show.
    pub fn set_by_hand(&mut self, shown: i64) {
        self.change(|clock| clock.make_it_show(shown, shown));
    }

    fn change(&mut self, change: impl FnOnce(&mut Clock)) {
        let known = self.clock.ahead;
        change(&mut self.clock);
        self.is_unsaved |= self.clock.ahead.is_some() && self.clock.ahead != known;
    }

    /// What the clock of the computer is ahead of universal time, if that has to be stored.
    pub fn to_store(&self) -> Option<Zone> {
        self.clock.ahead.filter(|_| self.is_unsaved)
    }

    /// `ahead` is stored now. Something else may have been found out since then.
    pub fn stored(&mut self, ahead: Zone) {
        if self.clock.ahead == Some(ahead) {
            self.is_unsaved = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;
    use crate::time::Date;

    const HOUR: i64 = 3600;

    fn at(year: u16, month: u8, day: u8, hour: u8) -> i64 {
        Date { year, month, day, hour, minute: 0, second: 0 }.to_seconds().unwrap()
    }

    fn place(name: &str) -> TimeZone {
        TimeZone::Place(Place::find(name).unwrap())
    }

    #[test]
    fn a_choice_in_writing() {
        assert_eq!(TimeZone::parse("Automatic"), Some(TimeZone::Automatic));
        assert_eq!(TimeZone::parse("-03:30"), Some(TimeZone::Fixed(Zone(-210))));
        assert_eq!(TimeZone::parse("rome"), Some(place("Rome")));
        assert_eq!(TimeZone::parse("Atlantis"), None);
        for zone in [TimeZone::Automatic, TimeZone::Fixed(Zone(60)), place("New York"), place("St. John's")] {
            assert_eq!(TimeZone::parse(&zone.to_string()), Some(zone), "{zone}");
        }
        // Somebody chose one of the others in the line: it is kept by the first.
        assert_eq!(place("Berlin").to_string(), "Rome");
    }

    #[test]
    fn without_a_place_the_clock_of_the_computer_is_shown_as_it_is() {
        for (zone, ahead) in [(TimeZone::Automatic, 0), (TimeZone::Fixed(Zone(60)), HOUR)] {
            let mut clock = Clock { zone, ..Clock::default() };
            for computer in [at(2027, 1, 1, 12), at(2027, 7, 1, 12)] {
                assert_eq!(clock.read(computer), Reading { utc: computer - ahead, shown: computer });
                clock.make_it_show(computer + HOUR, computer);
                clock.learn(computer, computer - 5 * HOUR);
                assert_eq!(clock.ahead, None);
            }
        }
    }

    #[test]
    fn a_clock_that_nobody_puts_forward_is_reckoned_with() {
        let mut rome = Clock { zone: place("Rome"), ..Clock::default() };
        let winter = at(2027, 3, 27, 12);
        rome.make_it_show(winter, winter);
        assert_eq!(rome.ahead, Some(Zone(60)));
        assert_eq!(rome.read(winter), Reading { utc: winter - HOUR, shown: winter });
        // The clock of the computer goes on through the night of the change. At two by it
        // the clocks of Rome go to three.
        let night = at(2027, 3, 28, 2);
        assert_eq!(rome.read(night - 1).shown, night - 1);
        assert_eq!(rome.read(night), Reading { utc: night - HOUR, shown: night + HOUR });
        // In autumn the two are together again.
        let autumn = at(2027, 10, 31, 2);
        assert_eq!(rome.read(autumn - 1).shown, autumn - 1 + HOUR);
        assert_eq!(rome.read(autumn).shown, autumn);
    }

    #[test]
    fn a_clock_that_was_set_in_summer_goes_back_in_autumn() {
        let mut rome = Clock { zone: place("Rome"), ..Clock::default() };
        let summer = at(2027, 7, 1, 12);
        rome.make_it_show(summer, summer);
        assert_eq!(rome.ahead, Some(Zone(120)));
        assert_eq!(rome.read(summer).shown, summer);
        let winter = at(2027, 12, 1, 12);
        assert_eq!(rome.read(winter).shown, winter - HOUR);
        // From then on the user sets it again: the computer's own clock has what he says.
        rome.make_it_show(winter, winter);
        assert_eq!(rome.ahead, Some(Zone(60)));
        assert_eq!(rome.read(winter).shown, winter);
    }

    #[test]
    fn another_place_leaves_the_clock_as_it_was() {
        // Chosen in winter in Rome, and in summer somebody moves.
        let mut clock = Clock { zone: place("Rome"), ahead: Some(Zone(60)), ..Clock::default() };
        let computer = at(2027, 7, 1, 12);
        let shown = clock.read(computer).shown;
        assert_eq!(shown, computer + HOUR);
        for other in ["New York", "Tunis", "Sydney", "Lord Howe Island"] {
            clock.zone = place(other);
            clock.make_it_show(shown, computer);
            assert_eq!(clock.read(computer).shown, shown, "{other}");
        }
        // Tunis knows no summer time, and still the hour is not lost.
        clock.zone = place("Tunis");
        clock.make_it_show(shown, computer);
        assert_eq!(clock.ahead, Some(Zone(0)));
    }

    #[test]
    fn a_clock_that_another_system_looks_after_is_right_as_it_is() {
        let mut clock = Clock { zone: place("Rome"), keeps_local: true, ahead: None };
        for (computer, ahead) in [(at(2027, 1, 1, 12), HOUR), (at(2027, 7, 1, 12), 2 * HOUR)] {
            clock.make_it_show(computer, computer);
            clock.learn(computer, computer - ahead);
            assert_eq!(clock.ahead, None);
            assert_eq!(clock.read(computer), Reading { utc: computer - ahead, shown: computer });
        }
    }

    #[test]
    fn the_network_says_what_the_clock_of_the_computer_stands_for() {
        let mut clock = Clock { zone: place("Rome"), ..Clock::default() };
        let utc = at(2027, 7, 1, 10);
        // It keeps universal time, as another system wants it.
        clock.learn(utc + 20, utc);
        assert_eq!(clock.ahead, Some(Zone::UTC));
        assert_eq!(clock.read(utc).shown, utc + 2 * HOUR);
        // A clock that is years off says nothing.
        clock.learn(utc - 40_000 * HOUR, utc);
        assert_eq!(clock.ahead, Some(Zone::UTC));
    }

    #[test]
    fn what_is_found_out_is_stored_once() {
        let winter = at(2027, 1, 15, 12);
        let mut keeper = Keeper::new();
        assert_eq!((keeper.clock(), keeper.to_store()), (Clock::default(), None));
        // At the start: a place is chosen, and nobody has looked at the clock of the computer.
        let rome = Clock { zone: place("Rome"), ..Clock::default() };
        keeper.settings_are(rome, Some(winter), None);
        assert_eq!(keeper.to_store(), Some(Zone(60)));
        keeper.stored(Zone(60));
        assert_eq!(keeper.to_store(), None);
        // To store it is a change of the settings, too, and nothing follows from it.
        keeper.settings_are(Clock { ahead: Some(Zone(60)), ..rome }, Some(winter), None);
        assert_eq!((keeper.clock().ahead, keeper.to_store()), (Some(Zone(60)), None));
        // The network says the same, and then something else.
        keeper.learn(winter, winter - HOUR);
        assert_eq!(keeper.to_store(), None);
        keeper.learn(winter, winter);
        assert_eq!(keeper.to_store(), Some(Zone::UTC));
        // The user sets the clock while that is written down.
        keeper.set_by_hand(winter);
        keeper.stored(Zone::UTC);
        assert_eq!(keeper.to_store(), Some(Zone(60)));
    }

    #[test]
    fn settings_that_were_read_a_moment_too_early_undo_nothing() {
        let winter = at(2027, 1, 15, 12);
        let rome = Clock { zone: place("Rome"), ahead: Some(Zone(60)), ..Clock::default() };
        let mut keeper = Keeper::new();
        keeper.settings_are(rome, Some(winter), None);
        assert_eq!(keeper.to_store(), None);
        // Somebody changes the name of the computer, say, and before the settings are read to
        // the end a time server answers.
        keeper.learn(winter, winter);
        keeper.settings_are(rome, Some(winter), Some(winter));
        assert_eq!((keeper.clock().ahead, keeper.to_store()), (Some(Zone::UTC), Some(Zone::UTC)));
        // And an answer never brings back the place from before.
        keeper.settings_are(Clock { zone: place("Sydney"), ..rome }, Some(winter), Some(winter));
        keeper.learn(winter + 20, winter);
        assert_eq!(keeper.clock().zone, place("Sydney"));
        assert_eq!(keeper.clock().read(winter).shown, winter + 11 * HOUR);
    }

    #[test]
    fn a_place_that_is_chosen_leaves_the_clock_and_the_first_reading_does_not_move_it() {
        let summer = at(2027, 7, 1, 12);
        // It was set in winter: in summer the clocks of Rome show an hour more than the
        // computer's own.
        let rome = Clock { zone: place("Rome"), ahead: Some(Zone(60)), ..Clock::default() };
        let mut keeper = Keeper::new();
        keeper.settings_are(rome, Some(summer), None);
        assert_eq!(keeper.clock().read(summer).shown, summer + HOUR);
        keeper.settings_are(Clock { zone: place("New York"), ..rome }, Some(summer), None);
        assert_eq!(keeper.clock().read(summer).shown, summer + HOUR);
        assert_eq!(keeper.to_store(), Some(Zone(-300)));
        // Without a clock in the computer there is nothing to reckon with.
        let mut keeper = Keeper::new();
        keeper.settings_are(Clock { ahead: None, ..rome }, None, None);
        assert_eq!((keeper.clock().ahead, keeper.to_store()), (None, None));
        // A zone that is no place needs nothing of all this.
        keeper.settings_are(Clock { zone: TimeZone::Fixed(Zone(60)), ..rome }, Some(summer), None);
        assert_eq!((keeper.clock().read(summer).shown, keeper.to_store()), (summer, None));
    }
}
