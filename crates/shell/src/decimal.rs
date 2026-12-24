//! Numbers with a point in them, as `seq`, `sleep` and `printf` take them.
//!
//! They are kept as whole numbers of tenths, hundredths and so on, so that
//! nothing is ever off by a little: ten steps of 0.1 are 1.

use alloc::format;
use alloc::string::String;

/// The most digits a number can have, in front of the point and behind it
/// together. All that is worked out with them fits then.
const MAX_DIGITS: usize = 30;

/// `digits` / 10^`places`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Decimal {
    pub digits: i128,
    pub places: u32,
}

impl Decimal {
    /// Reads a number like `12`, `-0.5`, `.5` or `+3.`.
    pub fn parse(text: &str) -> Option<Self> {
        let (minus, number) = match text.strip_prefix(['-', '+']) {
            Some(number) => (text.starts_with('-'), number),
            None => (false, text),
        };
        let (whole, part) = number.split_once('.').unwrap_or((number, ""));
        let count = whole.len() + part.len();
        let is_number = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
        if count == 0 || count > MAX_DIGITS || !is_number(whole) || !is_number(part) {
            return None;
        }
        let digits = whole.bytes().chain(part.bytes()).fold(0, |sum, digit| sum * 10 + (digit - b'0') as i128);
        Some(Self {
            digits: if minus { -digits } else { digits },
            places: part.len() as u32,
        })
    }

    /// The same number with so many places behind the point. What does not
    /// fit is rounded to the nearest number, and from the middle to the even
    /// one. `None` if it gets too long.
    pub fn with_places(self, places: u32) -> Option<Self> {
        let digits = if places >= self.places {
            self.digits.checked_mul(10i128.checked_pow(places - self.places)?)?
        } else {
            let unit = 10i128.pow(self.places - places);
            let (whole, rest) = (self.digits / unit, self.digits % unit);
            let up = match (rest.abs() * 2).cmp(&unit) {
                core::cmp::Ordering::Less => false,
                core::cmp::Ordering::Equal => whole % 2 != 0,
                core::cmp::Ordering::Greater => true,
            };
            if up { whole + self.digits.signum() } else { whole }
        };
        Some(Self { digits, places })
    }

    /// The number without its sign, with all its places.
    pub fn text(self) -> String {
        let digits = format!("{:0width$}", self.digits.unsigned_abs(), width = self.places as usize + 1);
        let (whole, part) = digits.split_at(digits.len() - self.places as usize);
        if part.is_empty() { digits } else { format!("{whole}.{part}") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decimal(digits: i128, places: u32) -> Option<Decimal> {
        Some(Decimal { digits, places })
    }

    #[test]
    fn numbers_are_read() {
        for (text, number) in [
            ("12", decimal(12, 0)),
            ("-0.50", decimal(-50, 2)),
            (".5", decimal(5, 1)),
            ("+3.", decimal(3, 0)),
            ("-.001", decimal(-1, 3)),
            ("0", decimal(0, 0)),
            ("", None),
            (".", None),
            ("-", None),
            ("1.2.3", None),
            ("--1", None),
            ("1e3", None),
            (" 1", None),
            ("12a", None),
        ] {
            assert_eq!(Decimal::parse(text), number, "{text}");
        }
        assert!(Decimal::parse(&"9".repeat(MAX_DIGITS)).is_some());
        assert!(Decimal::parse(&"9".repeat(MAX_DIGITS + 1)).is_none());
    }

    #[test]
    fn places_are_added_and_rounded_away() {
        let rounded = |text: &str, places| Decimal::parse(text).unwrap().with_places(places).unwrap().digits;
        assert_eq!(rounded("1.5", 3), 1500);
        assert_eq!(rounded("2.5", 0), 2);
        assert_eq!(rounded("3.5", 0), 4);
        assert_eq!(rounded("-2.51", 0), -3);
        assert_eq!(rounded("-0.4", 0), 0);
        assert_eq!(rounded("0.125", 2), 12);
        assert_eq!(rounded("0.126", 2), 13);
        assert_eq!(rounded("99.96", 1), 1000);
        assert_eq!(Decimal::parse("1").unwrap().with_places(60), None);
    }

    #[test]
    fn numbers_are_written() {
        for (digits, places, text) in [(5, 0, "5"), (5, 1, "0.5"), (-1234, 2, "12.34"), (0, 2, "0.00"), (100, 2, "1.00")] {
            assert_eq!(Decimal { digits, places }.text(), text);
        }
    }
}
