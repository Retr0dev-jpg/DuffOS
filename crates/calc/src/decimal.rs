//! Decimal numbers with fifty digits, and the four kinds of arithmetic.

use core::cmp::Ordering;

use crate::wide::{Wide, count_digits};
use crate::Problem;

/// The digits a result keeps. That is more than are ever shown, so that a third
/// times three is shown as one.
pub(crate) const KEPT: u32 = 50;
/// The most digits a [`Decimal`] can have.
pub(crate) const MOST: u32 = 72;
/// So many digits of a number that was rounded are right for sure, however long
/// the way to it was within reason.
pub(crate) const SURE: i32 = 46;
/// The powers of ten that no number reaches, up and down.
const TOO_HIGH: i32 = 10_000;
const TOO_LOW: i32 = -10_000;

/// A decimal number: whole digits times a power of ten.
///
/// There is one way only to write a number: without zeros at the end of its
/// digits, and zero is no digits times one.
#[derive(Clone, Copy, Debug)]
pub struct Decimal {
    pub(crate) negative: bool,
    /// Nine digits each, the lowest ones first.
    pub(crate) digits: [u32; 8],
    pub(crate) exponent: i32,
    /// Nothing was rounded on the way to it.
    pub(crate) exact: bool,
}

/// Two numbers are equal if they are the same, however they came about.
impl PartialEq for Decimal {
    fn eq(&self, other: &Self) -> bool {
        self.negative == other.negative && self.digits == other.digits && self.exponent == other.exponent
    }
}

impl Eq for Decimal {}

impl Default for Decimal {
    fn default() -> Self {
        Self::ZERO
    }
}

impl From<i64> for Decimal {
    fn from(value: i64) -> Self {
        let mut wide = Wide::ZERO;
        let digits = value.unsigned_abs();
        for place in (0..20).rev() {
            wide = wide.push((digits / 10u64.pow(place) % 10) as u8);
        }
        Self::new(value < 0, wide, 0, false, true, MOST)
    }
}

impl Decimal {
    pub const ZERO: Self = Self { negative: false, digits: [0; 8], exponent: 0, exact: true };
    pub(crate) const ONE: Self = Self::small(1);

    /// A number from 0 to 9.
    pub(crate) const fn small(digit: u32) -> Self {
        Self { negative: false, digits: [digit, 0, 0, 0, 0, 0, 0, 0], exponent: 0, exact: true }
    }

    /// The number that has these digits, rounded to `keep` of them; where it is
    /// in the middle between two, to the one with an even last digit. `more`
    /// says that other digits than zeros follow.
    pub(crate) fn new(negative: bool, value: Wide, exponent: i32, more: bool, exact: bool, keep: u32) -> Self {
        let dropped = value.digits().saturating_sub(keep);
        let (mut value, half, nothing) = value.without_digits(dropped, more);
        if half == Ordering::Greater || half == Ordering::Equal && !value.digit(0).is_multiple_of(2) {
            value = value.plus(&Wide::new(&[1]));
        }
        let exact = exact && nothing;
        if value.is_zero() {
            return Self { exact, ..Self::ZERO };
        }
        let zeros = value.zeros();
        let (value, ..) = value.without_digits(zeros, false);
        Self { negative, digits: value.low(), exponent: exponent + (dropped + zeros) as i32, exact }
    }

    pub(crate) fn wide(&self) -> Wide {
        Wide::new(&self.digits)
    }

    /// How many digits it has; none for zero.
    fn count(&self) -> u32 {
        count_digits(&self.digits)
    }

    pub fn is_zero(&self) -> bool {
        self.digits == [0; 8]
    }

    pub fn is_negative(&self) -> bool {
        self.negative
    }

    /// The power of ten that the first digit counts: 2 for 123, -1 for 0.5.
    pub(crate) fn magnitude(&self) -> i32 {
        self.exponent + self.count() as i32 - 1
    }

    pub(crate) fn rounded(&self, keep: u32) -> Self {
        Self::new(self.negative, self.wide(), self.exponent, false, self.exact, keep)
    }

    /// The short number that was meant, if rounding left something of it: 1 for
    /// 0.999.. with fifty nines. A number that came about exactly stays what it
    /// is, and so does one that does not end in ten zeros or nines.
    pub(crate) fn settled(&self) -> Self {
        let short = self.rounded(SURE as u32);
        if !self.exact && short.count() <= SURE as u32 - 10 { short } else { *self }
    }

    pub(crate) fn inexact(self) -> Self {
        Self { exact: false, ..self }
    }

    pub fn negated(self) -> Self {
        Self { negative: !self.negative && !self.is_zero(), ..self }
    }

    pub(crate) fn absolute(self) -> Self {
        Self { negative: false, ..self }
    }

    /// The same digits, times a power of ten.
    pub(crate) fn shifted(self, by: i32) -> Self {
        if self.is_zero() { self } else { Self { exponent: self.exponent + by, ..self } }
    }

    /// The nearest whole number, from halves away from zero.
    pub(crate) fn to_whole(self) -> Self {
        if self.exponent >= 0 {
            return self;
        }
        let dropped = self.exponent.unsigned_abs();
        if dropped > MOST + 1 {
            return Self::ZERO;
        }
        let (value, half, _) = self.wide().without_digits(dropped, false);
        let value = if half == Ordering::Less { value } else { value.plus(&Wide::new(&[1])) };
        Self::new(self.negative, value, 0, false, true, MOST)
    }

    /// A whole number, if it is one and no longer than 27 digits.
    pub(crate) fn as_integer(&self) -> Option<i128> {
        if self.exponent < 0 || self.magnitude() >= 27 {
            return None;
        }
        let digits: [u32; 3] = self.wide().with_zeros(self.exponent as u32).low();
        let value = digits.iter().rev().fold(0, |value, &piece| value * 1_000_000_000 + i128::from(piece));
        Some(if self.negative { -value } else { value })
    }

    /// What stands in front of the decimal sign, if 64 bits are enough for it.
    pub fn whole_part(&self) -> Option<i64> {
        let number = self.settled();
        let behind = number.exponent.min(0).unsigned_abs();
        if behind >= number.count() {
            return Some(0);
        }
        let (value, ..) = number.wide().without_digits(behind, false);
        let whole = Self::new(number.negative, value, number.exponent.max(0), false, true, MOST);
        whole.as_integer().and_then(|value| i64::try_from(value).ok())
    }

    /// Compares what two numbers are without their signs.
    pub(crate) fn compare_sizes(&self, other: &Self) -> Ordering {
        if self.is_zero() || other.is_zero() {
            return other.is_zero().cmp(&self.is_zero());
        }
        // Digits that begin at the same place, both as long as they can be.
        let front = |number: &Self| number.wide().with_zeros(MOST - number.count());
        self.magnitude().cmp(&other.magnitude()).then_with(|| front(self).cmp(&front(other)))
    }

    /// The sum, rounded to `keep` digits.
    pub(crate) fn plus_to(&self, other: &Self, keep: u32) -> Self {
        let exact = self.exact && other.exact;
        if self.is_zero() || other.is_zero() {
            let sum = if self.is_zero() { other } else { self };
            return Self { exact, ..*sum }.rounded(keep);
        }
        let (large, small) = if self.magnitude() >= other.magnitude() { (self, other) } else { (other, self) };
        // So far apart, the small one changes none of the digits that stay. It
        // is seen only in that the sum is not exact.
        if large.magnitude() - small.magnitude() > MOST as i32 {
            return large.rounded(keep).inexact();
        }
        let exponent = large.exponent.min(small.exponent);
        let [a, b] = [large, small].map(|number| number.wide().with_zeros((number.exponent - exponent) as u32));
        if large.negative == small.negative {
            return Self::new(large.negative, a.plus(&b), exponent, false, exact, keep);
        }
        let (negative, value) = if a >= b { (large.negative, a.minus(&b)) } else { (small.negative, b.minus(&a)) };
        Self::new(negative, value, exponent, false, exact, keep)
    }

    /// The product, rounded to `keep` digits.
    pub(crate) fn times_to(&self, other: &Self, keep: u32) -> Self {
        let product = self.wide().times(&other.wide());
        let exponent = self.exponent + other.exponent;
        Self::new(self.negative != other.negative, product, exponent, false, self.exact && other.exact, keep)
    }

    /// The quotient, rounded to `keep` digits, by a number that is not zero.
    pub(crate) fn over_to(&self, other: &Self, keep: u32) -> Self {
        let (value, by) = (self.wide(), other.wide());
        // So many zeros behind it that the quotient has two digits more than are
        // kept.
        let zeros = (by.digits() + keep + 2).saturating_sub(value.digits());
        let (quotient, rest) = value.with_zeros(zeros).over(&by);
        let exponent = self.exponent - other.exponent - zeros as i32;
        let exact = self.exact && other.exact;
        Self::new(self.negative != other.negative, quotient, exponent, !rest.is_zero(), exact, keep)
    }

    /// The number, if a calculator goes so far.
    pub(crate) fn in_range(self) -> Result<Self, Problem> {
        match self.magnitude() {
            _ if self.is_zero() => Ok(self),
            TOO_HIGH.. => Err(Problem::TooLarge),
            ..=TOO_LOW => Err(Problem::TooSmall),
            _ => Ok(self),
        }
    }

    pub fn plus(self, other: Self) -> Result<Self, Problem> {
        let sum = self.plus_to(&other, KEPT);
        if self.is_zero() || other.is_zero() {
            return Ok(sum);
        }
        // Two numbers of which one was rounded, and what is left between them is
        // smaller than what is known of them: 1/3*3 - 1 is nothing.
        let largest = self.magnitude().max(other.magnitude());
        if !sum.exact && !sum.is_zero() && sum.magnitude() < largest - SURE {
            return Ok(Self::ZERO.inexact());
        }
        sum.in_range()
    }

    pub fn minus(self, other: Self) -> Result<Self, Problem> {
        self.plus(other.negated())
    }

    pub fn times(self, other: Self) -> Result<Self, Problem> {
        self.times_to(&other, KEPT).in_range()
    }

    pub fn over(self, other: Self) -> Result<Self, Problem> {
        if other.is_zero() {
            return Err(Problem::DivisionByZero);
        }
        self.over_to(&other, KEPT).in_range()
    }

    /// What is left of a division whose result is a whole number. It has the
    /// sign of the number that is divided: -7 divided by 3 is -2, and -1 is left.
    pub fn remainder(self, other: Self) -> Result<Self, Problem> {
        if other.is_zero() {
            return Err(Problem::DivisionByZero);
        }
        let exact = self.exact && other.exact;
        if self.is_zero() || self.magnitude() < other.magnitude() - 1 {
            return Ok(Self { exact, ..self });
        }
        // The digits that say what is left are not known any more.
        if !exact && self.magnitude() - other.magnitude() >= SURE {
            return Err(Problem::NoResult);
        }
        let exponent = self.exponent.min(other.exponent);
        // Not more zeros than there are digits in the number that is divided, or
        // it would be much the smaller one.
        let divisor = other.wide().with_zeros((other.exponent - exponent) as u32);
        let left_of = |value: Wide| value.over(&divisor).1;
        // The power of ten behind that number can have thousands of zeros. What
        // it leaves is worked out from what its half leaves.
        let zeros = self.exponent - exponent;
        let mut power = left_of(Wide::new(&[1]));
        for bit in (0..32 - zeros.leading_zeros()).rev() {
            power = left_of(power.times(&power));
            if zeros >> bit & 1 != 0 {
                power = left_of(power.push(0));
            }
        }
        let rest = left_of(left_of(self.wide()).times(&power));
        let [rest, missing] = [rest, divisor.minus(&rest)].map(|value| Self::new(self.negative, value, exponent, false, exact, KEPT));
        // A third goes three times into one, and nothing is left, although only
        // fifty digits of the third are there.
        let is_nothing = |number: &Self| number.magnitude() < self.magnitude() - SURE;
        Ok(if !exact && (is_nothing(&rest) || is_nothing(&missing)) { Self::ZERO.inexact() } else { rest })
    }

    /// The power with a whole exponent that is not negative, with `keep` digits
    /// on the way.
    pub(crate) fn power_to(&self, mut exponent: u32, keep: u32) -> Self {
        let (mut result, mut square) = (Self::ONE, *self);
        loop {
            if exponent & 1 != 0 {
                result = result.times_to(&square, keep);
            }
            exponent >>= 1;
            if exponent == 0 {
                return result;
            }
            square = square.times_to(&square, keep);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(text: &str) -> Decimal {
        crate::text::read(text).unwrap().0
    }

    /// What is left of rounding counts as nothing, and that must not happen to a
    /// number that nothing was rounded in.
    #[test]
    fn it_is_known_whether_something_was_rounded() {
        let [one, three, tiny] = ["1", "3", "1e-80"].map(number);
        let long = number(&"7".repeat(50));
        for (result, exact) in [
            (one.plus(three), true),
            (one.plus(tiny), false),
            (tiny.plus(one), false),
            (one.plus(number("1e-49")), true),
            (one.plus(number("1e-50")), false),
            (tiny.plus(Decimal::ZERO), true),
            (three.times(three), true),
            (long.times(three), false),
            (one.over(number("8")), true),
            (one.over(three), false),
            (number("6").over(three), true),
            (number("1e300").remainder(number("7")), true),
        ] {
            assert_eq!(result.unwrap().exact, exact, "{result:?}");
        }
        // It is passed on, but two such numbers can be the same.
        let third = one.over(three).unwrap();
        assert!(!third.times(three).unwrap().exact);
        assert_eq!(third.minus(third), Ok(Decimal::ZERO));
        assert_eq!(one.plus(tiny), Ok(one));
    }

    #[test]
    fn a_number_that_was_meant_to_be_short_is_found_again() {
        let one = Decimal::ONE.over(Decimal::small(3)).unwrap().times(Decimal::small(3)).unwrap();
        assert_ne!(one, Decimal::ONE);
        assert_eq!(one.settled(), Decimal::ONE);
        // One that is there on purpose, and one that has no end.
        let nines = number(&format!("0.{}", "9".repeat(50)));
        assert_eq!(nines.settled(), nines);
        let third = Decimal::ONE.over(Decimal::small(3)).unwrap();
        assert_eq!(third.settled(), third);
    }

    #[test]
    fn sizes_are_compared_without_the_signs() {
        let numbers = ["0", "1e-9000", "0.5", "1", "1.0000000000000000000000000000000000000000000000001", "9", "10", "1e9000"].map(number);
        for (a, first) in numbers.iter().enumerate() {
            for (b, second) in numbers.iter().enumerate() {
                assert_eq!(first.negated().compare_sizes(second), a.cmp(&b), "{first} and {second}");
            }
        }
    }

    #[test]
    fn halves_are_rounded_away_from_zero_to_a_whole_number() {
        for (text, whole) in [("0.4", 0), ("0.5", 1), ("1.49", 1), ("2.5", 3), ("1e-300", 0), ("12e3", 12_000), ("0.05", 0)] {
            assert_eq!(number(text).to_whole(), Decimal::from(whole), "{text}");
            assert_eq!(number(text).negated().to_whole(), Decimal::from(-whole), "-{text}");
        }
    }
}
