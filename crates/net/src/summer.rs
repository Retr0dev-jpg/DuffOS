//! Summer time: when the clocks of a country are put forward, and when back.
//!
//! A country says it in words such as "the last Sunday of March, at two in the
//! morning", and a year later the same words mean another day. [`Summer`] holds
//! such words as numbers, and says for any year at which second of universal
//! time the clocks change.
//!
//! These are the rules that hold at the end of 2026. Which country goes by which
//! is in [`crate::places`]. A country that changes its mind has the wrong time
//! here until there is a new version of the system: before that, a zone without
//! summer time can be set by hand.

use crate::time::{Date, Zone, days_from_date};

const SECONDS_OF_A_DAY: i64 = 86_400;

/// The days of the week as [`Change`] counts them.
const SUNDAY: i64 = 0;
const THURSDAY: i64 = 4;
const FRIDAY: i64 = 5;

/// Which clock the hour of a change is told by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    /// Universal time: all of Europe changes at the same moment.
    Universal,
    /// What the clocks of the place show without summer time, also where the
    /// change ends it.
    Standard,
}

/// When the clocks change, in any year.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Change {
    month: u8,
    weekday: i64,
    /// The change is on the first such weekday that is not before this day of the
    /// month. The last Sunday of March, which has 31 days, is the first from the
    /// 25th on.
    not_before: u8,
    /// Minutes from midnight of that day; negative on the evening before.
    minutes: i32,
    by: By,
}

impl Change {
    /// The moment of the change in a year, in seconds of universal time since 1970.
    const fn moment(&self, year: u16, standard: Zone) -> i64 {
        let earliest = days_from_date(year as i64, self.month as i64, self.not_before as i64);
        // The first day of 1970 was a Thursday.
        let weekday = (earliest + THURSDAY).rem_euclid(7);
        let day = earliest + (self.weekday - weekday).rem_euclid(7);
        let shown = day * SECONDS_OF_A_DAY + self.minutes as i64 * 60;
        match self.by {
            By::Universal => shown,
            By::Standard => shown - standard.seconds(),
        }
    }
}

/// The summer time of a country.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summer {
    starts: Change,
    ends: Change,
    /// How far the clocks are put forward, in minutes.
    ahead: i32,
}

const fn universal(month: u8, weekday: i64, not_before: u8, minutes: i32) -> Change {
    Change { month, weekday, not_before, minutes, by: By::Universal }
}

const fn standard(month: u8, weekday: i64, not_before: u8, minutes: i32) -> Change {
    Change { month, weekday, not_before, minutes, by: By::Standard }
}

const fn an_hour(starts: Change, ends: Change) -> Summer {
    Summer { starts, ends, ahead: 60 }
}

/// Europe, from the Azores to Kyiv, and Greenland.
pub const EUROPE: Summer = an_hour(universal(3, SUNDAY, 25, 60), universal(10, SUNDAY, 25, 60));
/// The United States, and those of their neighbours who go with them.
pub const NORTH_AMERICA: Summer = an_hour(standard(3, SUNDAY, 8, 120), standard(11, SUNDAY, 1, 60));
/// Chile: from midnight to midnight.
pub const CHILE: Summer = an_hour(standard(9, SUNDAY, 2, 0), standard(4, SUNDAY, 2, -60));
/// Egypt: to the end of the last Thursday of October.
pub const EGYPT: Summer = an_hour(standard(4, FRIDAY, 24, 0), standard(10, THURSDAY, 25, 23 * 60));
pub const LEBANON: Summer = an_hour(standard(3, SUNDAY, 25, 0), standard(10, SUNDAY, 25, -60));
/// Israel: from the Friday before the last Sunday of March.
pub const ISRAEL: Summer = an_hour(standard(3, FRIDAY, 23, 120), standard(10, SUNDAY, 25, 60));
/// The south of Australia, where the summer is around New Year.
pub const AUSTRALIA: Summer = an_hour(standard(10, SUNDAY, 1, 120), standard(4, SUNDAY, 1, 120));
/// Lord Howe Island goes with Australia, by half an hour only.
pub const LORD_HOWE: Summer = Summer {
    starts: standard(10, SUNDAY, 1, 120),
    ends: standard(4, SUNDAY, 1, 90),
    ahead: 30,
};
pub const NEW_ZEALAND: Summer = an_hour(standard(9, SUNDAY, 24, 120), standard(4, SUNDAY, 1, 120));
/// The Chatham Islands: at the same moment as New Zealand, which is a quarter to
/// three there.
pub const CHATHAM: Summer = an_hour(standard(9, SUNDAY, 24, 165), standard(4, SUNDAY, 1, 165));

impl Summer {
    /// Whether the clocks are ahead at a moment, where they show `standard`
    /// without summer time.
    fn is_on(&self, standard: Zone, utc: i64) -> bool {
        // No clock changes near New Year, so that the year of universal time is the
        // right one for every place.
        let Some(Date { year, .. }) = Date::from_seconds(utc) else {
            return false;
        };
        let (starts, ends) = (self.starts.moment(year, standard), self.ends.moment(year, standard));
        if starts < ends {
            (starts..ends).contains(&utc)
        } else {
            // South of the equator the summer goes over New Year.
            utc < ends || starts <= utc
        }
    }

    /// What the clocks of a place show at a moment (seconds since 1970, universal
    /// time) that show `standard` without summer time.
    pub fn zone_at(&self, standard: Zone, utc: i64) -> Zone {
        if self.is_on(standard, utc) { self.ahead_of(standard) } else { standard }
    }

    /// What the clocks of such a place show in summer.
    pub(crate) const fn ahead_of(&self, standard: Zone) -> Zone {
        Zone(standard.0 + self.ahead)
    }

    /// The first change after a moment, and what the clocks show from then on.
    /// `None` past the years that can be written.
    pub fn next_change(&self, standard: Zone, utc: i64) -> Option<(i64, Zone)> {
        let Date { year, .. } = Date::from_seconds(utc)?;
        let changes = [year, year + 1].into_iter().flat_map(|year| [&self.starts, &self.ends].map(|change| change.moment(year, standard)));
        let next = changes.filter(|&change| change > utc && Date::from_seconds(change).is_some()).min()?;
        Some((next, self.zone_at(standard, next)))
    }
}
