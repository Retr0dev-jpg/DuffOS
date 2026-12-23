//! The registers of the real-time clock, and the date they stand for.
//!
//! The clock on the board keeps a date and a time of day in seven bytes. How
//! they are written is up to the firmware: as plain numbers or with a decimal
//! digit in each half of a byte, the hours up to 24 or up to 12 with a mark
//! for the afternoon. The second status register says which, and whoever sets
//! the clock writes them the way it already has them, for the firmware and
//! other systems read it too.

use core::fmt;

/// In the second status register: hours count to 24, and numbers are plain.
const HOURS_TO_24: u8 = 1 << 1;
const BINARY: u8 = 1 << 2;
/// In the hours, where they count to 12: it is the afternoon.
const AFTERNOON: u8 = 1 << 7;

/// The years the clock can be set to. A board without a register for the
/// century has two digits for the year, and those are read as this century.
pub const YEARS: core::ops::RangeInclusive<u16> = 2000..=2099;

/// What the registers hold: seconds, minutes, hours, day, month, year of the
/// century, century.
pub type Raw = [u8; 7];

/// A calendar date and time of day, as kept by the hardware clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl fmt::Display for DateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// The date and time that the registers stand for, if they hold one. The
/// century is 0 where there is no register for it. `status_b` is what the
/// second status register holds.
pub fn decode(raw: Raw, status_b: u8) -> Option<DateTime> {
    let number = |value: u8| if status_b & BINARY != 0 { value } else { (value >> 4) * 10 + (value & 0x0F) };

    let [second, minute, raw_hour, day, month, year, century] = raw;
    let afternoon = raw_hour & AFTERNOON != 0;
    let mut hour = number(raw_hour & !AFTERNOON);
    if status_b & HOURS_TO_24 == 0 {
        // 12 AM is midnight, 12 PM is noon.
        hour = hour % 12 + if afternoon { 12 } else { 0 };
    }
    let century = number(century);
    let year = number(year) as u16 + if (19..=29).contains(&century) { century as u16 * 100 } else { 2000 };

    let time = DateTime {
        year,
        month: number(month),
        day: number(day),
        hour,
        minute: number(minute),
        // A leap second would not fit into a FAT time stamp anyway.
        second: number(second).min(59),
    };
    let valid = (1..=12).contains(&time.month) && (1..=31).contains(&time.day) && time.hour < 24 && time.minute < 60;
    valid.then_some(time)
}

/// The other way: what the registers have to hold for a date and a time that
/// there is, written as the second status register asks for it. `None` for a
/// year outside of [`YEARS`].
pub fn encode(time: &DateTime, status_b: u8) -> Option<Raw> {
    if !YEARS.contains(&time.year) {
        return None;
    }
    let number = |value: u8| if status_b & BINARY != 0 { value } else { (value / 10) << 4 | (value % 10) };
    let hour = if status_b & HOURS_TO_24 != 0 {
        number(time.hour)
    } else {
        let of_twelve = if time.hour % 12 == 0 { 12 } else { time.hour % 12 };
        number(of_twelve) | if time.hour >= 12 { AFTERNOON } else { 0 }
    };
    Some([
        number(time.second),
        number(time.minute),
        hour,
        number(time.day),
        number(time.month),
        number((time.year % 100) as u8),
        number((time.year / 100) as u8),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> DateTime {
        DateTime { year, month, day, hour, minute, second }
    }

    #[test]
    fn the_registers_are_read_in_each_of_their_forms() {
        let moment = at(2026, 12, 23, 14, 5, 59);
        assert_eq!(decode([0x59, 0x05, 0x14, 0x23, 0x12, 0x26, 0x20], HOURS_TO_24), Some(moment));
        assert_eq!(decode([59, 5, 14, 23, 12, 26, 20], HOURS_TO_24 | BINARY), Some(moment));
        assert_eq!(decode([0x59, 0x05, 0x02 | AFTERNOON, 0x23, 0x12, 0x26, 0x20], 0), Some(moment));
        assert_eq!(decode([59, 5, 2 | AFTERNOON, 23, 12, 26, 20], BINARY), Some(moment));
        // Noon and midnight have the same number, and a mark tells them apart.
        assert_eq!(decode([0, 0, 0x12 | AFTERNOON, 1, 1, 0x26, 0x20], 0).unwrap().hour, 12);
        assert_eq!(decode([0, 0, 0x12, 1, 1, 0x26, 0x20], 0).unwrap().hour, 0);
    }

    #[test]
    fn a_century_nobody_keeps_is_this_one() {
        let year = |century: u8| decode([0, 0, 0, 1, 1, 0x26, century], HOURS_TO_24).unwrap().year;
        assert_eq!((year(0), year(0x20), year(0x19), year(0x21)), (2026, 2026, 1926, 2126));
        // A register that holds something else altogether.
        assert_eq!((year(0x99), year(0xFF)), (2026, 2026));
    }

    #[test]
    fn what_is_no_date_is_none() {
        for raw in [
            [0, 0, 0, 1, 0, 26, 20],
            [0, 0, 0, 1, 13, 26, 20],
            [0, 0, 0, 0, 1, 26, 20],
            [0, 0, 0, 32, 1, 26, 20],
            [0, 0, 24, 1, 1, 26, 20],
            [0, 60, 0, 1, 1, 26, 20],
        ] {
            assert_eq!(decode(raw, HOURS_TO_24 | BINARY), None, "{raw:?}");
        }
        // The 60th second is a second there is, and is shown as the 59th.
        assert_eq!(decode([60, 0, 0, 1, 1, 26, 20], HOURS_TO_24 | BINARY).unwrap().second, 59);
    }

    #[test]
    fn what_is_written_is_read_back() {
        for status_b in [0, BINARY, HOURS_TO_24, BINARY | HOURS_TO_24] {
            for hour in 0..24 {
                for (year, month, day) in [(2000, 1, 1), (2024, 2, 29), (2026, 12, 23), (2099, 12, 31)] {
                    let moment = at(year, month, day, hour, 59 - hour, 2 * hour);
                    let raw = encode(&moment, status_b).unwrap();
                    assert_eq!(decode(raw, status_b), Some(moment), "{status_b:#x}");
                    // A board without a century has none to give back.
                    let without = [raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], 0];
                    assert_eq!(decode(without, status_b), Some(moment), "{status_b:#x}");
                }
            }
        }
        assert_eq!(encode(&at(1999, 12, 31, 0, 0, 0), BINARY), None);
        assert_eq!(encode(&at(2100, 1, 1, 0, 0, 0), BINARY), None);
    }

    #[test]
    fn a_moment_in_writing() {
        assert_eq!(at(2026, 1, 2, 3, 4, 5).to_string(), "2026-01-02 03:04:05");
    }
}
