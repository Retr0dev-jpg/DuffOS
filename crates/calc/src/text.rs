//! Numbers as text: reading the ones that are typed, and showing results.

use alloc::format;
use alloc::string::String;
use core::fmt;

use duffos_lang::Locale;

use crate::Problem;
use crate::decimal::{Decimal, KEPT, MOST};
use crate::wide::Wide;

/// The most digits of a number that are shown.
pub const SHOWN: u32 = 34;
/// A number between zero and one with more zeros than this behind the decimal
/// sign is shown with a power of ten.
const MOST_ZEROS: i32 = 6;
/// Powers of ten beyond this are all the same: no number goes so far.
const FAR: i32 = 1 << 20;

/// Reads the number at the front of a text, and says how many bytes it has:
/// digits, a decimal sign with digits on at least one side of it, and perhaps
/// `e` and a power of ten.
///
/// Both `.` and `,` are the decimal sign, whatever the language: people type
/// what they are used to. So neither can stand between groups of digits, and a
/// number with two of them is an error rather than a guess.
pub(crate) fn read(text: &str) -> Result<(Decimal, usize), Problem> {
    let bytes = text.as_bytes();
    let (mut value, mut exponent) = (Wide::ZERO, 0);
    let (mut more, mut any, mut behind) = (false, false, false);
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'0'..=b'9' if value.digits() < MOST => {
                any = true;
                value = value.push(byte - b'0');
                exponent -= i32::from(behind);
            }
            // More digits than a number has: only their count matters, and
            // whether they are something.
            b'0'..=b'9' => {
                more |= byte != b'0';
                exponent += i32::from(!behind);
            }
            b'.' | b',' if behind => return Err(Problem::BadNumber),
            b'.' | b',' => behind = true,
            _ => break,
        }
        at += 1;
    }
    if !any {
        return Err(Problem::BadNumber);
    }
    if let Some((power, length)) = read_power(&bytes[at..]) {
        exponent = power.saturating_add(exponent);
        at += length;
    }
    Ok((Decimal::new(false, value, exponent.clamp(-FAR, FAR), more, true, KEPT), at))
}

/// Reads `e` and a power of ten. `None` if there is something else, as the `e`
/// that is a number itself.
fn read_power(bytes: &[u8]) -> Option<(i32, usize)> {
    let [b'e' | b'E', rest @ ..] = bytes else { return None };
    let (negative, digits) = match rest {
        [b'-', digits @ ..] => (true, digits),
        [b'+', digits @ ..] => (false, digits),
        digits => (false, digits),
    };
    let count = digits.iter().take_while(|byte| byte.is_ascii_digit()).count();
    if count == 0 {
        return None;
    }
    let power = digits[..count].iter().fold(0i32, |power, byte| power.saturating_mul(10).saturating_add(i32::from(byte - b'0')));
    Some((if negative { -power } else { power }, bytes.len() - digits.len() + count))
}

/// The decimal sign of a language.
pub(crate) fn sign_of(locale: &Locale) -> String {
    // A locale has it only in how it writes a number.
    String::from(locale.decimal(0).trim_matches('0'))
}

impl Decimal {
    /// The number as the language writes it, with its decimal sign, and with 34
    /// digits at the most. A very large or small one has a power of ten:
    /// `1.5e+40`. What is shown can be typed again.
    ///
    /// The groups of large numbers are not kept apart. What a language has for
    /// that is the decimal sign of another, and `1,234` typed again would be
    /// little more than one.
    pub fn shown(self, locale: &Locale) -> String {
        self.written(&sign_of(locale))
    }

    fn written(self, sign: &str) -> String {
        let number = self.rounded(SHOWN);
        if number.is_zero() {
            return String::from("0");
        }
        let value = number.wide();
        let digits: String = (0..value.digits()).rev().map(|place| char::from(b'0' + value.digit(place))).collect();
        let zeros = |count: i32| "0".repeat(count as usize);
        let magnitude = number.magnitude();
        let size = match magnitude {
            // Whole, or with a sign among the digits.
            0.. if magnitude < SHOWN as i32 => match digits.split_at_checked(magnitude as usize + 1) {
                Some((front, behind)) if !behind.is_empty() => format!("{front}{sign}{behind}"),
                _ => format!("{digits}{}", zeros(number.exponent)),
            },
            ..0 if magnitude >= -MOST_ZEROS - 1 => format!("0{sign}{}{digits}", zeros(-magnitude - 1)),
            _ => {
                let (first, others) = digits.split_at(1);
                format!("{first}{}{others}e{magnitude:+}", if others.is_empty() { "" } else { sign })
            }
        };
        if number.is_negative() { format!("-{size}") } else { size }
    }
}

/// The number as it is written in logs and by commands, with a point.
impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&self.written("."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Digits beyond the fifty that stay, and beyond those that are looked at,
    /// say to which side a number in the middle is rounded.
    #[test]
    fn a_long_number_is_rounded_by_all_its_digits() {
        let front = format!("1.{}2", "0".repeat(48));
        let number = |digits: &str| read(digits).unwrap().0;
        let up = number(&format!("1.{}3", "0".repeat(48)));
        assert_eq!(number(&format!("{front}5{}", "0".repeat(40))), number(&front));
        assert_eq!(number(&format!("{front}5{}1", "0".repeat(40))), up);
        assert_eq!(number(&format!("{front}51")), up);
        assert_eq!(number(&format!("{front}49{}", "9".repeat(40))), number(&front));
    }

    #[test]
    fn a_number_ends_where_another_sign_begins() {
        for (text, length) in [("1+2", 1), ("1.5e3x", 5), ("1e", 1), ("1e+", 1), ("1e-x", 1), ("12,", 3), (".5.", 0), ("7\u{20ac}", 1)] {
            assert_eq!(read(text).map_or(0, |(_, length)| length), length, "{text}");
        }
    }
}
