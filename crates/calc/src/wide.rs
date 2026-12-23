//! Whole numbers with many digits, in pieces of nine.
//!
//! Nine decimal digits fit into 32 bits, and the product of two pieces into 64.
//! With pieces of ten digits' worth of bits the arithmetic would be the same,
//! but every rounding to a decimal digit would be a long division.

use core::cmp::Ordering;

/// What a piece counts up to.
const BASE: u64 = 1_000_000_000;
/// The digits of a piece.
const PIECE_DIGITS: u32 = 9;
/// The pieces of a number: two of 72 digits multiplied, and one to spare.
const PIECES: usize = 17;

const POWERS: [u32; 10] = [1, 10, 100, 1000, 10_000, 100_000, 1_000_000, 10_000_000, 100_000_000, 1_000_000_000];

/// How many digits the number has that these pieces make, the lowest first.
/// None for zero.
pub(crate) fn count_digits(pieces: &[u32]) -> u32 {
    let last = pieces.iter().rposition(|&piece| piece != 0);
    last.map_or(0, |last| last as u32 * PIECE_DIGITS + pieces[last].ilog10() + 1)
}

/// A whole number, its lowest piece first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wide([u32; PIECES]);

impl Wide {
    pub(crate) const ZERO: Self = Self([0; PIECES]);

    /// From the pieces of a shorter number.
    pub(crate) fn new(pieces: &[u32]) -> Self {
        let mut wide = Self::ZERO;
        wide.0[..pieces.len()].copy_from_slice(pieces);
        wide
    }

    /// The lowest pieces. The others have to be zero.
    pub(crate) fn low<const COUNT: usize>(&self) -> [u32; COUNT] {
        debug_assert!(self.0[COUNT..].iter().all(|&piece| piece == 0));
        core::array::from_fn(|index| self.0[index])
    }

    pub(crate) fn is_zero(&self) -> bool {
        self.0 == [0; PIECES]
    }

    /// How many pieces it has without the zeros in front.
    fn pieces(&self) -> usize {
        self.0.iter().rposition(|&piece| piece != 0).map_or(0, |last| last + 1)
    }

    /// How many digits it has; none for zero.
    pub(crate) fn digits(&self) -> u32 {
        count_digits(&self.0)
    }

    /// The digit that stands for so many times ten to the power of `place`.
    pub(crate) fn digit(&self, place: u32) -> u8 {
        let piece = self.0[(place / PIECE_DIGITS) as usize];
        (piece / POWERS[(place % PIECE_DIGITS) as usize] % 10) as u8
    }

    /// Multiplies by a number of one piece and adds another one.
    fn times_piece(&self, by: u32, plus: u32) -> Self {
        let mut carry = u64::from(plus);
        let product = self.0.map(|piece| {
            let value = u64::from(piece) * u64::from(by) + carry;
            carry = value / BASE;
            (value % BASE) as u32
        });
        debug_assert_eq!(carry, 0, "a number has too many digits");
        Self(product)
    }

    /// Puts a digit behind the last one.
    pub(crate) fn push(&self, digit: u8) -> Self {
        self.times_piece(10, digit.into())
    }

    /// Divides by a number of one piece, and says what is left.
    fn over_piece(&self, by: u32) -> (Self, u32) {
        let mut rest = 0;
        let mut quotient = Self::ZERO;
        for index in (0..PIECES).rev() {
            let value = rest * BASE + u64::from(self.0[index]);
            quotient.0[index] = (value / u64::from(by)) as u32;
            rest = value % u64::from(by);
        }
        (quotient, rest as u32)
    }

    /// Puts so many zeros behind it.
    pub(crate) fn with_zeros(&self, count: u32) -> Self {
        let whole = (count / PIECE_DIGITS) as usize;
        let mut moved = Self::ZERO;
        moved.0[whole..].copy_from_slice(&self.0[..PIECES - whole]);
        debug_assert!(self.0[PIECES - whole..].iter().all(|&piece| piece == 0), "a number has too many digits");
        moved.times_piece(POWERS[(count % PIECE_DIGITS) as usize], 0)
    }

    /// Takes the last `count` digits away, and says how what they were compares
    /// with half of what the last digit that stays counts, and whether they were
    /// nothing but zeros. `more` says that something follows them.
    pub(crate) fn without_digits(&self, count: u32, more: bool) -> (Self, Ordering, bool) {
        if count == 0 {
            return (*self, Ordering::Less, !more);
        }
        // Whole pieces first, but one digit less, so that some digits are left
        // to be compared.
        let whole = ((count - 1) / PIECE_DIGITS) as usize;
        let mut moved = Self::ZERO;
        moved.0[..PIECES - whole].copy_from_slice(&self.0[whole..]);
        let more = more || self.0[..whole].iter().any(|&piece| piece != 0);
        let unit = POWERS[(count - whole as u32 * PIECE_DIGITS) as usize];
        let (short, rest) = moved.over_piece(unit);
        let half = rest.cmp(&(unit / 2)).then(if more { Ordering::Greater } else { Ordering::Equal });
        (short, half, rest == 0 && !more)
    }

    /// How many zeros it has at its end. None for zero itself.
    pub(crate) fn zeros(&self) -> u32 {
        let Some(first) = self.0.iter().position(|&piece| piece != 0) else {
            return 0;
        };
        let zeros = (1..PIECE_DIGITS).take_while(|&count| self.0[first].is_multiple_of(POWERS[count as usize])).count();
        first as u32 * PIECE_DIGITS + zeros as u32
    }

    pub(crate) fn plus(&self, other: &Self) -> Self {
        let mut carry = 0;
        let mut sum = Self::ZERO;
        for index in 0..PIECES {
            let value = self.0[index] + other.0[index] + carry;
            (sum.0[index], carry) = if value >= BASE as u32 { (value - BASE as u32, 1) } else { (value, 0) };
        }
        debug_assert_eq!(carry, 0, "a sum has too many digits");
        sum
    }

    /// Takes away a number that is not larger.
    pub(crate) fn minus(&self, other: &Self) -> Self {
        let mut borrow = 0;
        let mut difference = Self::ZERO;
        for index in 0..PIECES {
            let taken = other.0[index] + borrow;
            (difference.0[index], borrow) =
                if self.0[index] >= taken { (self.0[index] - taken, 0) } else { (self.0[index] + BASE as u32 - taken, 1) };
        }
        debug_assert_eq!(borrow, 0, "more was taken away than there was");
        difference
    }

    /// Multiplies. Together the two may have as many digits as there is room
    /// for.
    pub(crate) fn times(&self, other: &Self) -> Self {
        let mut product = [0u32; 2 * PIECES];
        for (at, &piece) in self.0[..self.pieces()].iter().enumerate() {
            let mut carry = 0;
            for (index, &by) in other.0.iter().enumerate() {
                let value = u64::from(product[at + index]) + u64::from(piece) * u64::from(by) + carry;
                product[at + index] = (value % BASE) as u32;
                carry = value / BASE;
            }
            product[at + PIECES] = carry as u32;
        }
        debug_assert!(product[PIECES..].iter().all(|&piece| piece == 0), "a product has too many digits");
        Self(core::array::from_fn(|index| product[index]))
    }

    /// Divides by a number that is not zero, and says what is left.
    ///
    /// This is long division as on paper, with pieces in place of digits. Each
    /// piece of the result is guessed from the first ones of both numbers, and
    /// the guess is one too high now and then (Knuth, The Art of Computer
    /// Programming, volume 2, 4.3.1, algorithm D).
    pub(crate) fn over(&self, by: &Self) -> (Self, Self) {
        let count = by.pieces();
        if count <= 1 {
            let (quotient, rest) = self.over_piece(by.0[0]);
            return (quotient, Self::new(&[rest]));
        }
        // The guess is good if the divisor begins with a large piece.
        let factor = BASE / (u64::from(by.0[count - 1]) + 1);
        let by = by.times_piece(factor as u32, 0).0.map(u64::from);
        let mut rest = [0u64; PIECES + 1];
        let mut carry = 0;
        for (index, &piece) in self.0.iter().enumerate() {
            let value = u64::from(piece) * factor + carry;
            rest[index] = value % BASE;
            carry = value / BASE;
        }
        rest[PIECES] = carry;

        let mut quotient = Self::ZERO;
        for at in (0..=PIECES - count).rev() {
            let front = rest[at + count] * BASE + rest[at + count - 1];
            let (mut guess, mut left) = (front / by[count - 1], front % by[count - 1]);
            while left < BASE && (guess >= BASE || guess * by[count - 2] > left * BASE + rest[at + count - 2]) {
                guess -= 1;
                left += by[count - 1];
            }
            // Take that many times the divisor away.
            let mut borrow = 0;
            for index in 0..count {
                let taken = guess * by[index] + borrow;
                let (low, high) = (taken % BASE, taken / BASE);
                borrow = high;
                if rest[at + index] < low {
                    rest[at + index] += BASE;
                    borrow += 1;
                }
                rest[at + index] -= low;
            }
            if rest[at + count] < borrow {
                // Once too often.
                guess -= 1;
                let mut carry = 0;
                for index in 0..count {
                    let value = rest[at + index] + by[index] + carry;
                    rest[at + index] = value % BASE;
                    carry = value / BASE;
                }
                rest[at + count] += carry;
            }
            rest[at + count] -= borrow;
            quotient.0[at] = guess as u32;
        }
        let left = Self(core::array::from_fn(|index| rest[index] as u32));
        (quotient, left.over_piece(factor as u32).0)
    }
}

impl Ord for Wide {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.iter().rev().cmp(other.0.iter().rev())
    }
}

impl PartialOrd for Wide {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAST: u32 = BASE as u32 - 1;

    /// Pieces of which many are the smallest and the largest there are, where
    /// carries go far and guesses are wrong.
    fn number(state: &mut u64, pieces: usize) -> Wide {
        let mut next = |limit: u32| {
            *state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (*state >> 33) as u32 % limit
        };
        let pieces: Vec<u32> = (0..pieces)
            .map(|_| match next(8) {
                0..3 => 0,
                3 => 1,
                4 => LAST,
                5 => BASE as u32 / 2,
                6 => LAST - 1,
                _ => next(BASE as u32),
            })
            .collect();
        Wide::new(&pieces)
    }

    #[test]
    fn what_is_divided_and_multiplied_again_is_the_same() {
        let mut state = 1;
        for round in 0..200_000 {
            let (value, by) = (number(&mut state, round % PIECES), number(&mut state, 1 + round % 9));
            if by.is_zero() {
                continue;
            }
            let (quotient, rest) = value.over(&by);
            assert!(rest < by, "{value:?} by {by:?}");
            assert_eq!(quotient.times(&by).plus(&rest), value, "{value:?} by {by:?}");
            assert_eq!(value.minus(&rest).plus(&rest), value);
        }
    }

    /// The first pieces of these numbers say that the divisor fits once more
    /// than it does, and only its last piece says that it does not. Chance finds
    /// that once in some hundred million divisions.
    #[test]
    fn a_guess_that_is_one_too_high_is_corrected() {
        let half = BASE as u32 / 2;
        let (value, by) = (Wide::new(&[0, 0, half, half - 1]), Wide::new(&[1, 0, half]));
        let (quotient, rest) = value.over(&by);
        assert_eq!(quotient, Wide::new(&[LAST - 1]));
        assert_eq!(quotient.times(&by).plus(&rest), value);
        assert!(rest < by);
    }

    #[test]
    fn digits_are_taken_away_with_what_they_say_about_rounding() {
        // 42 123456789 500000000
        let number = Wide::new(&[500_000_000, 123_456_789, 42]);
        assert_eq!((number.digits(), number.zeros()), (20, 8));
        let digits: Vec<u8> = (0..20).rev().map(|place| number.digit(place)).collect();
        assert_eq!(digits, [4, 2, 1, 2, 3, 4, 5, 6, 7, 8, 9, 5, 0, 0, 0, 0, 0, 0, 0, 0]);
        for (count, more, left, half, nothing) in [
            (0, false, &[500_000_000, 123_456_789, 42][..], Ordering::Less, true),
            (0, true, &[500_000_000, 123_456_789, 42], Ordering::Less, false),
            (8, false, &[234_567_895, 421], Ordering::Less, true),
            (9, false, &[123_456_789, 42], Ordering::Equal, false),
            (9, true, &[123_456_789, 42], Ordering::Greater, false),
            (10, false, &[212_345_678, 4], Ordering::Greater, false),
            (18, false, &[42], Ordering::Less, false),
            (19, false, &[4], Ordering::Less, false),
            (20, false, &[], Ordering::Less, false),
            (30, false, &[], Ordering::Less, false),
        ] {
            assert_eq!(number.without_digits(count, more), (Wide::new(left), half, nothing), "{count} digits");
        }
        assert_eq!(number.with_zeros(9), Wide::new(&[0, 500_000_000, 123_456_789, 42]));
        assert_eq!(number.with_zeros(11).without_digits(11, false).0, number);
        assert_eq!(Wide::ZERO.push(7).push(0).push(3), Wide::new(&[703]));
        assert_eq!((Wide::ZERO.digits(), Wide::ZERO.zeros()), (0, 0));
    }
}
