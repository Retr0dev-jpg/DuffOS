//! Time (section 2.2 of the document).

use std::fmt;

/// A date and a time of the day, without a time zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    pub year: i64,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl Date {
    /// What the clock on the wall showed so many seconds after the beginning
    /// of 1970, or before it.
    pub fn of(seconds: i64) -> Self {
        const DAY: i64 = 24 * 60 * 60;
        let rest = seconds.rem_euclid(DAY);
        // The calendar is the same again after 400 years, which have 146,097
        // days. The search goes from the beginning of such a period, so that a
        // year is never far away.
        let mut day = seconds.div_euclid(DAY);
        let mut year = 1970 + 400 * day.div_euclid(146_097);
        day = day.rem_euclid(146_097);
        while day >= days_in_year(year) {
            day -= days_in_year(year);
            year += 1;
        }
        let mut month = 1;
        while day >= days_in_month(year, month) {
            day -= days_in_month(year, month);
            month += 1;
        }
        Self {
            year,
            month,
            day: day as u8 + 1,
            hour: (rest / 3600) as u8,
            minute: (rest / 60 % 60) as u8,
            second: (rest % 60) as u8,
        }
    }
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in_year(year: i64) -> i64 {
    if is_leap(year) { 366 } else { 365 }
}

fn days_in_month(year: i64, month: u8) -> i64 {
    match month {
        2 => 28 + i64::from(is_leap(year)),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { year, month, day, hour, minute, second } = self;
        write!(f, "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_of_the_document_and_of_the_calendar() {
        for (seconds, shown) in [
            (1_798_031_107, "2026-12-23 13:05:07"),
            (0, "1970-01-01 00:00:00"),
            (-1, "1969-12-31 23:59:59"),
            (951_782_400, "2000-02-29 00:00:00"),
            (4_107_542_400, "2100-03-01 00:00:00"),
            (-11_670_998_400, "1600-02-29 00:00:00"),
        ] {
            assert_eq!(Date::of(seconds).to_string(), shown);
        }
    }
}
