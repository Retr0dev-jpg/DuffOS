//! Dates and seconds, and the zone a clock stands for.
//!
//! A time server says the time as seconds since the start of 1970, in UTC.
//! The clock of a computer says a date and a time of day, usually of the
//! place the computer stands in. Where nobody has said which place that is,
//! what the clock of the computer is ahead of UTC, to the quarter of an hour,
//! is taken for the zone. What the places have, and when it changes there, is
//! in [`crate::places`] and [`crate::summer`].

use core::fmt;

/// A date and a time of day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// The number of the day `year-month-day`, counted from 1970-01-01, by the
/// calendar in use today. Works for every year that can be written.
pub(crate) const fn days_from_date(year: i64, month: i64, day: i64) -> i64 {
    // The year begins in March here, so that the day a leap year adds is
    // its last one.
    let year = if month <= 2 { year - 1 } else { year };
    let era = (if year >= 0 { year } else { year - 399 }) / 400;
    let year_of_era = year - era * 400;
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The other way: year, month and day of a day counted from 1970-01-01.
const fn date_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = (if days >= 0 { days } else { days - 146_096 }) / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 { month_from_march + 3 } else { month_from_march - 9 };
    let year = year_of_era + era * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

/// How many days a month has.
const fn days_in(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) {
                29
            } else {
                28
            }
        }
    }
}

impl Date {
    /// Whether this is a date there is, and a time of day there is.
    pub const fn is_valid(&self) -> bool {
        self.year >= 1601
            && self.month >= 1
            && self.month <= 12
            && self.day >= 1
            && self.day <= days_in(self.year, self.month)
            && self.hour < 24
            && self.minute < 60
            && self.second < 60
    }

    /// The seconds from the start of 1970 to this moment, taking the date
    /// for one without a zone. `None` for a date there is not.
    pub const fn to_seconds(&self) -> Option<i64> {
        if !self.is_valid() {
            return None;
        }
        let days = days_from_date(self.year as i64, self.month as i64, self.day as i64);
        Some(days * 86_400 + self.hour as i64 * 3600 + self.minute as i64 * 60 + self.second as i64)
    }

    /// The date and time of day that many seconds after the start of 1970.
    /// `None` outside the years 1601 to 9999.
    pub const fn from_seconds(seconds: i64) -> Option<Date> {
        let days = seconds.div_euclid(86_400);
        let of_day = seconds.rem_euclid(86_400);
        let (year, month, day) = date_from_days(days);
        if year < 1601 || year > 9999 {
            return None;
        }
        Some(Date {
            year: year as u16,
            month: month as u8,
            day: day as u8,
            hour: (of_day / 3600) as u8,
            minute: (of_day % 3600 / 60) as u8,
            second: (of_day % 60) as u8,
        })
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// What a clock is ahead of UTC, in minutes; behind, if negative.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Zone(pub i32);

impl Zone {
    pub const UTC: Zone = Zone(0);
    /// No place on earth is further behind UTC than this, or further ahead.
    const FURTHEST_BEHIND: i32 = -12 * 60;
    const FURTHEST_AHEAD: i32 = 14 * 60;

    /// Reads a zone as it is written: `+01:00`, `-03:30`, `+2`, `0`.
    pub fn parse(text: &str) -> Option<Zone> {
        let text = text.trim();
        let (sign, rest) = match text.as_bytes().first()? {
            b'+' => (1, &text[1..]),
            b'-' => (-1, &text[1..]),
            _ => (1, text),
        };
        let (hours, minutes) = rest.split_once(':').unwrap_or((rest, "0"));
        let digits = |part: &str| !part.is_empty() && part.len() <= 2 && part.bytes().all(|byte| byte.is_ascii_digit());
        if !digits(hours) || !digits(minutes) {
            return None;
        }
        let (hours, minutes): (i32, i32) = (hours.parse().ok()?, minutes.parse().ok()?);
        let zone = sign * (hours * 60 + minutes);
        (minutes < 60 && (Self::FURTHEST_BEHIND..=Self::FURTHEST_AHEAD).contains(&zone)).then_some(Zone(zone))
    }

    /// The zone a clock stands for that says `local` when it is `utc`
    /// (both in seconds since 1970): the difference to the nearest quarter
    /// of an hour. `None` if no place on earth is that far from UTC: the
    /// clock is wrong then, not in another zone.
    pub const fn between(local: i64, utc: i64) -> Option<Zone> {
        const QUARTER: i64 = 15 * 60;
        let difference = local - utc;
        // To the nearest quarter, halves away from zero.
        let quarters = if difference >= 0 {
            (difference + QUARTER / 2) / QUARTER
        } else {
            (difference - QUARTER / 2) / QUARTER
        };
        let minutes = quarters * 15;
        if minutes < Self::FURTHEST_BEHIND as i64 || minutes > Self::FURTHEST_AHEAD as i64 {
            None
        } else {
            Some(Zone(minutes as i32))
        }
    }

    /// The zone in seconds.
    pub const fn seconds(self) -> i64 {
        self.0 as i64 * 60
    }
}

impl fmt::Display for Zone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { '-' } else { '+' };
        let minutes = self.0.unsigned_abs();
        write!(f, "{sign}{:02}:{:02}", minutes / 60, minutes % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Date {
        Date {
            year,
            month,
            day,
            hour,
            minute,
            second,
        }
    }

    #[test]
    fn known_moments() {
        assert_eq!(date(1970, 1, 1, 0, 0, 0).to_seconds(), Some(0));
        assert_eq!(date(1970, 1, 2, 0, 0, 1).to_seconds(), Some(86_401));
        assert_eq!(date(2000, 3, 1, 0, 0, 0).to_seconds(), Some(951_868_800));
        assert_eq!(date(2026, 12, 10, 12, 34, 56).to_seconds(), Some(1_796_906_096));
        assert_eq!(date(2038, 1, 19, 3, 14, 8).to_seconds(), Some(1 << 31));
        assert_eq!(date(1969, 12, 31, 23, 59, 59).to_seconds(), Some(-1));
        assert_eq!(Date::from_seconds(0), Some(date(1970, 1, 1, 0, 0, 0)));
        assert_eq!(Date::from_seconds(-1), Some(date(1969, 12, 31, 23, 59, 59)));
        assert_eq!(Date::from_seconds(1_796_906_096), Some(date(2026, 12, 10, 12, 34, 56)));
        assert_eq!(Date::from_seconds(951_782_400), Some(date(2000, 2, 29, 0, 0, 0)));
    }

    #[test]
    fn every_day_of_four_centuries_there_and_back() {
        // From 1900 (no leap year) over 2000 (one) to 2300.
        let mut seconds = date(1900, 1, 1, 12, 0, 0).to_seconds().unwrap();
        let end = date(2300, 1, 1, 12, 0, 0).to_seconds().unwrap();
        let mut before = Date::from_seconds(seconds - 86_400).unwrap();
        while seconds <= end {
            let now = Date::from_seconds(seconds).unwrap();
            assert!(now.is_valid(), "{now}");
            assert_eq!(now.to_seconds(), Some(seconds), "{now}");
            assert!(now > before, "{before} then {now}");
            // The day after the last of a month is the first of the next.
            if now.day != before.day + 1 {
                assert_eq!(now.day, 1, "{before} then {now}");
                assert_eq!(before.day, days_in(before.year, before.month), "{before} then {now}");
            }
            before = now;
            seconds += 86_400;
        }
    }

    #[test]
    fn dates_there_are_not() {
        for wrong in [
            date(2026, 0, 1, 0, 0, 0),
            date(2026, 13, 1, 0, 0, 0),
            date(2026, 2, 29, 0, 0, 0),
            date(1900, 2, 29, 0, 0, 0),
            date(2026, 4, 31, 0, 0, 0),
            date(2026, 1, 0, 0, 0, 0),
            date(2026, 1, 1, 24, 0, 0),
            date(2026, 1, 1, 0, 60, 0),
            date(2026, 1, 1, 0, 0, 60),
            date(1600, 1, 1, 0, 0, 0),
        ] {
            assert_eq!(wrong.to_seconds(), None, "{wrong}");
        }
        assert!(date(2024, 2, 29, 23, 59, 59).is_valid());
        assert!(date(2000, 2, 29, 0, 0, 0).is_valid());
        assert_eq!(Date::from_seconds(i64::MAX / 2), None);
        assert_eq!(Date::from_seconds(-20_000_000_000), None);
    }

    #[test]
    fn a_date_in_writing() {
        assert_eq!(date(2030, 1, 2, 3, 4, 5).to_string(), "2030-01-02 03:04:05");
    }

    #[test]
    fn zones_in_writing() {
        assert_eq!(Zone::parse("+01:00"), Some(Zone(60)));
        assert_eq!(Zone::parse("-03:30"), Some(Zone(-210)));
        assert_eq!(Zone::parse("+2"), Some(Zone(120)));
        assert_eq!(Zone::parse("0"), Some(Zone::UTC));
        assert_eq!(Zone::parse(" +05:45 "), Some(Zone(345)));
        assert_eq!(Zone::parse("+14:00"), Some(Zone(840)));
        assert_eq!(Zone::parse("-12:00"), Some(Zone(-720)));
        for wrong in ["", "+", "+14:15", "-12:15", "+1:60", "1:2:3", "+a", "+001:00", "automatic", "+1:"] {
            assert_eq!(Zone::parse(wrong), None, "{wrong:?}");
        }
        assert_eq!(Zone(60).to_string(), "+01:00");
        assert_eq!(Zone(-210).to_string(), "-03:30");
        assert_eq!(Zone::UTC.to_string(), "+00:00");
        for zone in [Zone(-720), Zone(-15), Zone(0), Zone(345), Zone(840)] {
            assert_eq!(Zone::parse(&zone.to_string()), Some(zone));
        }
    }

    #[test]
    fn the_zone_of_a_clock() {
        let utc = date(2030, 1, 2, 3, 4, 5).to_seconds().unwrap();
        // Exactly one hour ahead, and a little off either way.
        assert_eq!(Zone::between(utc + 3600, utc), Some(Zone(60)));
        assert_eq!(Zone::between(utc + 3600 + 40, utc), Some(Zone(60)));
        assert_eq!(Zone::between(utc + 3600 - 35, utc), Some(Zone(60)));
        // Seven minutes off is nearer to the hour, eight to the quarter.
        assert_eq!(Zone::between(utc + 3600 + 7 * 60, utc), Some(Zone(60)));
        assert_eq!(Zone::between(utc + 3600 + 8 * 60, utc), Some(Zone(75)));
        assert_eq!(Zone::between(utc, utc), Some(Zone::UTC));
        assert_eq!(Zone::between(utc - 20, utc), Some(Zone::UTC));
        assert_eq!(Zone::between(utc - 5 * 3600, utc), Some(Zone(-300)));
        assert_eq!(Zone::between(utc - 5 * 3600 - 8 * 60, utc), Some(Zone(-315)));
        assert_eq!(Zone::between(utc + 14 * 3600, utc), Some(Zone(840)));
        assert_eq!(Zone::between(utc - 12 * 3600, utc), Some(Zone(-720)));
        // Further than any place on earth: the clock is wrong.
        assert_eq!(Zone::between(utc + 14 * 3600 + 8 * 60, utc), None);
        assert_eq!(Zone::between(utc - 13 * 3600, utc), None);
        assert_eq!(Zone::between(utc - 3 * 365 * 86_400, utc), None);
        assert_eq!(Zone(60).seconds(), 3600);
    }
}
