//! Roots, powers, logarithms and angles.
//!
//! Each function brings its number near to zero first, by a rule that holds for
//! all numbers, and adds up a series there, in which every term is much smaller
//! than the one before. They work with more digits than are kept, so that of
//! the fifty of a result the last one is right, but for one case in a million
//! of millions in which it is one off.
//!
//! What they come to can be beyond the numbers a calculator has. Whoever calls
//! them looks after that.

use core::cmp::Ordering;

use crate::decimal::{Decimal, KEPT, MOST, SURE};
use crate::{Angle, Problem};

/// The digits of the steps on the way. Some of them are lost there.
const FINE: u32 = 68;
/// Whole exponents up to this are multiplied out. Beyond, the logarithm loses
/// less.
const MULTIPLIED_OUT: u128 = 10_000;
/// The power of ten from which on an angle is too large: the digits of a number
/// do not say any more where on the circle it is.
const ANGLE_LIMIT: i32 = 20;

/// A number from its digits, 72 at the most. It is taken for one that has no
/// end and was cut off there.
const fn constant(text: &str, exponent: i32) -> Decimal {
    let bytes = text.as_bytes();
    let mut digits = [0; 8];
    let mut index = 0;
    while index < bytes.len() {
        let place = bytes.len() - 1 - index;
        digits[place / 9] += (bytes[index] - b'0') as u32 * 10u32.pow(place as u32 % 9);
        index += 1;
    }
    Decimal { negative: false, digits, exponent, exact: false }
}

pub(crate) const PI: Decimal = constant("31415926535897932384626433832795028841971693993751058209749445923078164", -70);
pub(crate) const E: Decimal = constant("27182818284590452353602874713526624977572470936999595749669676277240766", -70);
const LN_10: Decimal = constant("23025850929940456840179914546843642076011014886287729760333279009675726", -70);
/// Half of pi with 120 digits, in three numbers whose sum it is: a whole number
/// of 20 digits times each of the first two is exact.
const HALF_PI: [Decimal; 3] = [
    constant("1570796326794896619231321691639751442098", -39),
    constant("5846996875529104874722961539082031431044", -79),
    constant("9931401741267105853399107404325664115332", -119),
];

const HALF: Decimal = constant("5", -1);
const TWO: Decimal = Decimal::small(2);
/// One part of 256, which is two eight times.
const PART: Decimal = constant("390625", -8);
/// Whether a number is nearer to 1 or to 10 for a logarithm: about the root of
/// ten.
const MIDDLE: Decimal = constant("316", -2);
const RIGHT_ANGLE: Decimal = constant("9", 1);
const HALF_CIRCLE: Decimal = constant("18", 1);

/// A short whole number.
fn whole(value: i32) -> Decimal {
    Decimal::from(i64::from(value))
}

fn minus(a: &Decimal, b: &Decimal, keep: u32) -> Decimal {
    a.plus_to(&b.negated(), keep)
}

/// Adds up a series that begins with `first`. `next` makes each term from the
/// one before and its number, counted from 1.
fn series(first: Decimal, mut next: impl FnMut(&Decimal, i32) -> Decimal) -> Decimal {
    let (mut sum, mut term) = (first, first);
    for number in 1.. {
        term = next(&term, number);
        if term.is_zero() || term.magnitude() < sum.magnitude() - FINE as i32 {
            break;
        }
        sum = sum.plus_to(&term, FINE);
    }
    sum
}

/// The root of a number that is not negative, by Newton: the mean of a guess
/// and of the number divided by it has twice as many right digits.
fn square_root(value: &Decimal) -> Decimal {
    if value.is_zero() {
        return *value;
    }
    let half = value.magnitude().div_euclid(2);
    // From 1 up to 100. The first steps bring the guess near, and eight of them
    // are enough for the largest; the ninth is there to be sure.
    let value = value.shifted(-2 * half);
    let mut root = Decimal::small(3);
    for _ in 0..9 {
        root = value.over_to(&root, FINE).plus_to(&root, FINE).times_to(&HALF, FINE);
    }
    root.shifted(half)
}

/// `root` as a result, marked as exact if its power is the number itself.
fn as_exact_root(root: Decimal, value: &Decimal, exponent: u32) -> Decimal {
    let root = Decimal { exact: true, ..root.rounded(KEPT) };
    let power = root.power_to(exponent, MOST);
    Decimal { exact: value.exact && power.exact && power == *value, ..root }
}

pub(crate) fn sqrt(value: Decimal) -> Result<Decimal, Problem> {
    if value.negative { Err(Problem::NoResult) } else { Ok(as_exact_root(square_root(&value), &value, 2)) }
}

/// `e` to the power of a number, before it is rounded.
fn exponential(value: &Decimal) -> Result<Decimal, Problem> {
    if value.magnitude() >= 5 {
        return Err(if value.negative { Problem::TooSmall } else { Problem::TooLarge });
    }
    // e^x is 10^k times e^(x - k ln 10).
    let tens = value.over_to(&LN_10, 20).to_whole();
    let rest = minus(value, &tens.times_to(&LN_10, MOST), MOST);
    let part = rest.times_to(&PART, FINE);
    let mut result = series(Decimal::ONE, |term, number| term.times_to(&part, FINE).over_to(&whole(number), FINE));
    for _ in 0..8 {
        result = result.times_to(&result, FINE);
    }
    let tens = tens.as_integer().and_then(|tens| i32::try_from(tens).ok()).ok_or(Problem::TooLarge)?;
    Ok(result.shifted(tens))
}

pub(crate) fn exp(value: Decimal) -> Result<Decimal, Problem> {
    if value.is_zero() {
        return Ok(Decimal { exact: value.exact, ..Decimal::ONE });
    }
    Ok(exponential(&value)?.rounded(KEPT).inexact())
}

/// Whether a number that is not negative is 1, but for what rounding has left of
/// it. A logarithm or a high power would show that and nothing else: the one of a
/// third times three is -1e-50. Elsewhere all fifty digits count.
fn is_one(value: &Decimal) -> bool {
    value.settled() == Decimal::ONE
}

/// The logarithm in two parts: the natural one of a number near 1, and the
/// power of ten that it was multiplied with.
fn logarithm(value: &Decimal) -> Result<(Decimal, i32), Problem> {
    if value.is_zero() || value.negative {
        return Err(Problem::NoResult);
    }
    let mut tens = value.magnitude();
    if value.shifted(-tens).compare_sizes(&MIDDLE) == Ordering::Greater {
        tens += 1;
    }
    let mut near = value.shifted(-tens);
    if is_one(&near) {
        return Ok((Decimal::ZERO, tens));
    }
    let mut times = TWO;
    let mut above = minus(&near, &Decimal::ONE, MOST);
    // The logarithm of a root is half of the logarithm.
    while above.magnitude() >= -1 && !above.is_zero() {
        near = square_root(&near);
        times = times.plus_to(&times, FINE);
        above = minus(&near, &Decimal::ONE, MOST);
    }
    let ratio = above.over_to(&near.plus_to(&Decimal::ONE, FINE), FINE);
    let square = ratio.times_to(&ratio, FINE);
    let mut power = ratio;
    let sum = series(ratio, |_, number| {
        power = power.times_to(&square, FINE);
        power.over_to(&whole(2 * number + 1), FINE)
    });
    Ok((sum.times_to(&times, FINE), tens))
}

/// The natural logarithm, before it is rounded.
fn natural(value: &Decimal) -> Result<Decimal, Problem> {
    let (near, tens) = logarithm(value)?;
    Ok(near.plus_to(&whole(tens).times_to(&LN_10, FINE), FINE))
}

pub(crate) fn ln(value: Decimal) -> Result<Decimal, Problem> {
    let result = natural(&value)?.rounded(KEPT);
    Ok(if result.is_zero() { Decimal { exact: value.exact, ..result } } else { result.inexact() })
}

pub(crate) fn log(value: Decimal) -> Result<Decimal, Problem> {
    let (near, tens) = logarithm(&value)?;
    if near.is_zero() {
        return Ok(Decimal { exact: value.exact, ..whole(tens) });
    }
    Ok(near.over_to(&LN_10, FINE).plus_to(&whole(tens), KEPT).inexact())
}

pub(crate) fn power(base: Decimal, exponent: Decimal) -> Result<Decimal, Problem> {
    let exponent = exponent.settled();
    let exact = base.exact && exponent.exact;
    let is_whole = exponent.exponent >= 0;
    let is_odd = exponent.exponent == 0 && exponent.digits[0] % 2 == 1;
    if exponent.is_zero() {
        return Ok(Decimal { exact, ..Decimal::ONE });
    }
    if base.is_zero() {
        return if exponent.negative { Err(Problem::DivisionByZero) } else { Ok(base) };
    }
    if base.negative && !is_whole {
        return Err(Problem::NoResult);
    }
    if is_one(&base.absolute()) {
        return Ok(Decimal { negative: base.negative && is_odd, exact, ..Decimal::ONE });
    }
    if let Some(times) = exponent.as_integer().map(i128::unsigned_abs)
        && times <= MULTIPLIED_OUT
    {
        let result = base.power_to(times as u32, FINE);
        let result = if exponent.negative { Decimal::ONE.over_to(&result, KEPT) } else { result.rounded(KEPT) };
        return Ok(Decimal { exact: result.exact && exact, ..result });
    }
    let result = exponential(&natural(&base.absolute())?.times_to(&exponent, FINE))?;
    Ok(Decimal { negative: base.negative && is_odd, ..result }.rounded(KEPT).inexact())
}

/// The number whose power with `degree` is `value`.
pub(crate) fn root(value: Decimal, degree: Decimal) -> Result<Decimal, Problem> {
    let degree = degree.settled();
    if degree.is_zero() {
        return Err(Problem::DivisionByZero);
    }
    if value.is_zero() {
        return if degree.negative { Err(Problem::DivisionByZero) } else { Ok(value) };
    }
    let is_odd = degree.exponent == 0 && degree.digits[0] % 2 == 1;
    if value.negative && !is_odd {
        return Err(Problem::NoResult);
    }
    let size = value.absolute();
    let result = exponential(&natural(&size)?.over_to(&degree, FINE))?;
    let result = match degree.as_integer() {
        Some(times @ 1..=1000) => as_exact_root(result, &size, times as u32),
        _ => result.rounded(KEPT).inexact(),
    };
    Ok(Decimal { negative: value.negative, ..result })
}

/// Where an angle is on the circle: in which quarter, and how far from the
/// middle of it, in radians.
fn on_circle(value: &Decimal, angle: Angle) -> Result<(u8, Decimal), Problem> {
    if value.magnitude() >= ANGLE_LIMIT {
        return Err(Problem::AngleTooLarge);
    }
    let quarters;
    let mut rest = *value;
    match angle {
        Angle::Radians => {
            quarters = value.over_to(&HALF_PI[0], 30).to_whole();
            for part in &HALF_PI {
                rest = minus(&rest, &quarters.times_to(part, MOST), MOST);
            }
        }
        Angle::Degrees => {
            quarters = value.over_to(&RIGHT_ANGLE, 30).to_whole();
            rest = minus(&rest, &quarters.times_to(&RIGHT_ANGLE, MOST), MOST);
        }
    }
    // The sine of pi is nothing, although only fifty digits of pi are there.
    if !quarters.is_zero() && !value.exact && rest.magnitude() < value.magnitude() - SURE {
        rest = Decimal::ZERO;
    }
    if angle == Angle::Degrees {
        rest = rest.times_to(&PI, FINE).over_to(&HALF_CIRCLE, FINE);
    }
    let quarter = quarters.as_integer().unwrap_or(0).rem_euclid(4) as u8;
    Ok((quarter, rest))
}

/// The sine and the cosine of an angle of up to an eighth of the circle.
fn sine_series(angle: &Decimal) -> Decimal {
    let square = angle.times_to(angle, FINE).negated();
    series(*angle, |term, number| term.times_to(&square, FINE).over_to(&whole(2 * number * (2 * number + 1)), FINE))
}

fn cosine_series(angle: &Decimal) -> Decimal {
    let square = angle.times_to(angle, FINE).negated();
    series(Decimal::ONE, |term, number| term.times_to(&square, FINE).over_to(&whole(2 * number * (2 * number - 1)), FINE))
}

/// Rounds what a function of an angle came to. It is exact where the angle is
/// one of the four corners of the circle.
fn corner(result: Decimal, value: &Decimal, rest: &Decimal) -> Decimal {
    Decimal { exact: value.exact && rest.is_zero(), ..result.rounded(KEPT) }
}

pub(crate) fn sin(value: Decimal, angle: Angle) -> Result<Decimal, Problem> {
    let (quarter, rest) = on_circle(&value, angle)?;
    let result = if quarter % 2 == 0 { sine_series(&rest) } else { cosine_series(&rest) };
    Ok(corner(if quarter < 2 { result } else { result.negated() }, &value, &rest))
}

pub(crate) fn cos(value: Decimal, angle: Angle) -> Result<Decimal, Problem> {
    let (quarter, rest) = on_circle(&value, angle)?;
    let result = if quarter % 2 == 0 { cosine_series(&rest) } else { sine_series(&rest) };
    Ok(corner(if matches!(quarter, 0 | 3) { result } else { result.negated() }, &value, &rest))
}

pub(crate) fn tan(value: Decimal, angle: Angle) -> Result<Decimal, Problem> {
    let (quarter, rest) = on_circle(&value, angle)?;
    let (sine, cosine) = (sine_series(&rest), cosine_series(&rest));
    let (above, below) = if quarter % 2 == 0 { (sine, cosine) } else { (cosine.negated(), sine) };
    if below.is_zero() {
        return Err(Problem::NoResult);
    }
    Ok(corner(above.over_to(&below, FINE), &value, &rest))
}

/// The angle that has this tangent, in radians, before it is rounded.
fn arc_tangent(value: &Decimal) -> Decimal {
    if value.is_zero() {
        return *value;
    }
    let is_large = value.compare_sizes(&Decimal::ONE) == Ordering::Greater;
    let mut tangent = if is_large { Decimal::ONE.over_to(value, FINE) } else { *value };
    // The tangent of half the angle, three times.
    for _ in 0..3 {
        let root = square_root(&tangent.times_to(&tangent, FINE).plus_to(&Decimal::ONE, FINE));
        tangent = tangent.over_to(&root.plus_to(&Decimal::ONE, FINE), FINE);
    }
    let square = tangent.times_to(&tangent, FINE).negated();
    let mut power = tangent;
    let sum = series(tangent, |_, number| {
        power = power.times_to(&square, FINE);
        power.over_to(&whole(2 * number + 1), FINE)
    });
    let result = sum.times_to(&Decimal::small(8), FINE);
    if is_large {
        minus(&Decimal { negative: value.negative, ..PI.times_to(&HALF, FINE) }, &result, FINE)
    } else {
        result
    }
}

/// An angle in radians as a result.
fn as_angle(radians: Decimal, angle: Angle) -> Decimal {
    let result = match angle {
        Angle::Radians => radians,
        Angle::Degrees => radians.times_to(&HALF_CIRCLE, FINE).over_to(&PI, FINE),
    };
    result.rounded(KEPT).inexact()
}

pub(crate) fn atan(value: Decimal, angle: Angle) -> Result<Decimal, Problem> {
    Ok(if value.is_zero() { value } else { as_angle(arc_tangent(&value), angle) })
}

/// A number that can be a sine: from -1 to 1. One that should be 1 and was
/// rounded can be a little beyond, or below, where the angle changes with the
/// root of that little.
fn as_sine(value: Decimal) -> Result<Decimal, Problem> {
    let value = value.settled();
    if value.compare_sizes(&Decimal::ONE) == Ordering::Greater { Err(Problem::NoResult) } else { Ok(value) }
}

pub(crate) fn asin(value: Decimal, angle: Angle) -> Result<Decimal, Problem> {
    let value = as_sine(value)?;
    if value.is_zero() {
        return Ok(value);
    }
    // The cosine, as the root of (1 - x)(1 + x).
    let product = minus(&Decimal::ONE, &value, MOST).times_to(&value.plus_to(&Decimal::ONE, MOST), FINE);
    if product.is_zero() {
        return Ok(as_angle(Decimal { negative: value.negative, ..PI.times_to(&HALF, FINE) }, angle));
    }
    Ok(as_angle(arc_tangent(&value.over_to(&square_root(&product), FINE)), angle))
}

pub(crate) fn acos(value: Decimal, angle: Angle) -> Result<Decimal, Problem> {
    let value = as_sine(value)?;
    let (above, below) = (minus(&Decimal::ONE, &value, MOST), value.plus_to(&Decimal::ONE, MOST));
    if above.is_zero() {
        return Ok(above);
    }
    if below.is_zero() {
        return Ok(as_angle(PI, angle));
    }
    // Twice the angle with this tangent. That is right near 1 as well, where a
    // quarter of the circle less the arc sine would lose digits.
    let half = arc_tangent(&square_root(&above.over_to(&below, FINE)));
    Ok(as_angle(half.times_to(&TWO, FINE), angle))
}
