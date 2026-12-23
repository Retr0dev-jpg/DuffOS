//! The books of codes. A file brings its own: what is frequent in it has a short code. A
//! code stands for a number, and in some books the number for a row of values.

use alloc::vec::Vec;

use super::bits::{Bits, width};
use crate::{MediaError, grow, make_room};

/// So many bits at the beginning of a code are looked up in a table. Most codes are
/// shorter.
const SHORT_BITS: u32 = 9;
/// What all books of a file may have together, codes and values. Those of a usual file
/// come to some ten thousand.
pub const MOST_NUMBERS: usize = 1 << 18;

pub struct Book {
    /// For each beginning of a code: the number it stands for and, below it, how long the
    /// code is; or zero if it is longer, or none.
    short: Vec<u32>,
    /// The longer codes in the order of what they are when their first bit is the highest
    /// one: the code, the number and the length.
    long: Vec<(u32, u32)>,
    /// How many values belong to a number.
    pub dimensions: usize,
    values: Values,
}

/// The values that belong to a number.
enum Values {
    None,
    /// Each is one of so many, and the number says which one for each place.
    Grid(Vec<f32>),
    /// They stand one row behind the other.
    Rows(Vec<f32>),
    /// The same, and each value is added to the one before it in its row.
    GridSums(Vec<f32>),
    RowSums(Vec<f32>),
}

impl Book {
    /// Reads a book. `room` is what all books may still have together.
    pub fn read(bits: &mut Bits<'_>, room: &mut usize) -> Result<Self, MediaError> {
        const TOO_LARGE: MediaError = MediaError::TABLES;
        if ends(bits.read(24))? != 0x56_4342 {
            return Err(MediaError::CONTRADICTS);
        }
        let dimensions = ends(bits.read(16))? as usize;
        let entries = ends(bits.read(24))? as usize;
        *room = room.checked_sub(entries).ok_or(TOO_LARGE)?;
        let lengths = read_lengths(bits, entries)?;
        let (short, long) = assign(&lengths)?;

        let kind = ends(bits.read(4))?;
        let values = match kind {
            0 => Values::None,
            1 | 2 => {
                let least = number(ends(bits.read(32))?);
                let step = number(ends(bits.read(32))?);
                let length = ends(bits.read(4))? + 1;
                let is_sum = ends(bits.read_flag())?;
                let count = if kind == 1 { root(entries, dimensions) } else { entries.saturating_mul(dimensions) };
                *room = room.checked_sub(count).ok_or(TOO_LARGE)?;
                let mut values = Vec::new();
                make_room(&mut values, count)?;
                for _ in 0..count {
                    values.push(ends(bits.read(length))? as f32 * step + least);
                }
                match (kind, is_sum) {
                    (1, false) => Values::Grid(values),
                    (1, true) => Values::GridSums(values),
                    (_, false) => Values::Rows(values),
                    (_, true) => Values::RowSums(values),
                }
            }
            _ => return Err(MediaError::CONTRADICTS),
        };
        // A row without a value would never fill anything.
        if dimensions == 0 && !matches!(values, Values::None) {
            return Err(MediaError::CONTRADICTS);
        }
        Ok(Self { short, long, dimensions, values })
    }

    pub fn has_values(&self) -> bool {
        !matches!(self.values, Values::None)
    }

    /// Reads a code, and gives the number it stands for. `None` if the packet ends in
    /// front of its end, or if no code begins like this.
    pub fn number(&self, bits: &mut Bits<'_>) -> Option<u32> {
        let next = bits.peek();
        let short = self.short[(next & ((1 << SHORT_BITS) - 1)) as usize];
        if short != 0 {
            bits.skip(short & 0x3F)?;
            return Some(short >> 6);
        }
        let next = next.reverse_bits();
        let behind = self.long.partition_point(|&(code, _)| code <= next);
        let &(code, packed) = self.long.get(behind.checked_sub(1)?)?;
        let length = packed & 0x3F;
        if (code ^ next).leading_zeros() < length {
            return None;
        }
        bits.skip(length)?;
        Some(packed >> 6)
    }

    /// Reads a code, and hands the values it stands for to `each`, with their places.
    pub fn values(&self, bits: &mut Bits<'_>, mut each: impl FnMut(usize, f32)) -> Option<()> {
        let entry = self.number(bits)? as usize;
        let mut sum = 0.0;
        match &self.values {
            Values::None => return None,
            Values::Grid(values) => {
                let mut rest = entry;
                for place in 0..self.dimensions {
                    each(place, values[rest % values.len()]);
                    rest /= values.len();
                }
            }
            Values::GridSums(values) => {
                let mut rest = entry;
                for place in 0..self.dimensions {
                    sum += values[rest % values.len()];
                    each(place, sum);
                    rest /= values.len();
                }
            }
            Values::Rows(values) => {
                for (place, &value) in values[entry * self.dimensions..][..self.dimensions].iter().enumerate() {
                    each(place, value);
                }
            }
            Values::RowSums(values) => {
                for (place, value) in values[entry * self.dimensions..][..self.dimensions].iter().enumerate() {
                    sum += value;
                    each(place, sum);
                }
            }
        }
        Some(())
    }
}

/// What the head of a file lacks was cut off.
pub fn ends<T>(read: Option<T>) -> Result<T, MediaError> {
    read.ok_or(MediaError::ENDS)
}

/// Reads how long the code for each number is. Zero is for a number that is not used.
fn read_lengths(bits: &mut Bits<'_>, entries: usize) -> Result<Vec<u8>, MediaError> {
    let mut lengths = Vec::new();
    make_room(&mut lengths, entries)?;
    if ends(bits.read_flag())? {
        // They become longer and longer; what is said is how many have each length.
        let mut length = ends(bits.read(5))? + 1;
        while lengths.len() < entries {
            let count = ends(bits.read(width((entries - lengths.len()) as u32)))? as usize;
            if count > entries - lengths.len() || length > 32 {
                return Err(MediaError::CONTRADICTS);
            }
            lengths.resize(lengths.len() + count, length as u8);
            length += 1;
        }
    } else {
        let has_holes = ends(bits.read_flag())?;
        for _ in 0..entries {
            let is_used = !has_holes || ends(bits.read_flag())?;
            lengths.push(if is_used { ends(bits.read(5))? as u8 + 1 } else { 0 });
        }
    }
    Ok(lengths)
}

type Tables = (Vec<u32>, Vec<(u32, u32)>);

/// Gives each number its code. The codes themselves are not in the file: each number, one
/// after the other, gets the first one of its length that is free, where a code is free if
/// it is not the beginning of another and has none at its own beginning. In the end none
/// may be free, or bits could mean nothing.
fn assign(lengths: &[u8]) -> Result<Tables, MediaError> {
    let mut short = Vec::new();
    grow(&mut short, 1 << SHORT_BITS, 0)?;
    let mut long = Vec::new();
    let used = lengths.iter().filter(|&&length| length > 0).count();
    if used == 0 {
        return Ok((short, long));
    }
    if used == 1 {
        // One number needs no code, but it has one all the same: a single bit.
        let entry = lengths.iter().position(|&length| length > 0).unwrap_or_default();
        if lengths[entry] != 1 {
            return Err(MediaError::CONTRADICTS);
        }
        short.fill((entry as u32) << 6 | 1);
        return Ok((short, long));
    }
    make_room(&mut long, lengths.iter().filter(|&&length| u32::from(length) > SHORT_BITS).count())?;

    // The codes that are free, one of each length at the most, as their first bit is the
    // highest one. All others are longer ones that begin like these. The first entry is
    // for the code without a bit, which everything begins with.
    let mut free = [None; 33];
    free[0] = Some(0u32);
    for (entry, &length) in lengths.iter().enumerate() {
        let length = usize::from(length);
        if length == 0 {
            continue;
        }
        let from = (0..=length).rev().find(|&length| free[length].is_some()).ok_or(MediaError::CONTRADICTS)?;
        let code = free[from].take().ok_or(MediaError::CONTRADICTS)?;
        // The code is the shorter one with zeros behind it. What begins like it and has a
        // one instead of one of those zeros is free now.
        for (length, free) in free.iter_mut().enumerate().take(length + 1).skip(from + 1) {
            *free = Some(code | 1 << (32 - length));
        }
        let packed = (entry as u32) << 6 | length as u32;
        if length as u32 <= SHORT_BITS {
            for place in (code.reverse_bits() as usize..1 << SHORT_BITS).step_by(1 << length) {
                short[place] = packed;
            }
        } else {
            long.push((code, packed));
        }
    }
    if free.iter().any(Option::is_some) {
        return Err(MediaError::CONTRADICTS);
    }
    long.sort_unstable();
    Ok((short, long))
}

/// A number with a point, as Vorbis writes it: 21 bits for the digits, 10 for the
/// exponent, and the sign.
fn number(bits: u32) -> f32 {
    let digits = f64::from(bits & 0x1F_FFFF);
    let size = digits * libm::exp2(f64::from(bits >> 21 & 0x3FF) - 788.0);
    if bits >> 31 != 0 { -size as f32 } else { size as f32 }
}

/// How many values each place of a row has to choose from, if all rows together are
/// `entries`: the largest number whose power is not larger.
fn root(entries: usize, dimensions: usize) -> usize {
    let power = |number: usize| (0..dimensions).try_fold(1, |power: usize, _| power.checked_mul(number).filter(|&power| power <= entries));
    (1..=entries).take_while(|&number| power(number).is_some()).last().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example of the description of Vorbis: the lengths, and the codes they get.
    #[test]
    fn codes_are_given_out_as_the_description_has_it() {
        let lengths = [2, 4, 4, 4, 4, 2, 3, 3];
        let codes = ["00", "0100", "0101", "0110", "0111", "10", "110", "111"];
        let (short, long) = assign(&lengths).unwrap();
        assert!(long.is_empty());
        for (entry, code) in codes.iter().enumerate() {
            let bits = code.bytes().rev().fold(0, |bits, bit| bits << 1 | usize::from(bit - b'0'));
            for more in 0..1 << (9 - code.len()) {
                assert_eq!(short[bits | more << code.len()], (entry << 6 | code.len()) as u32, "{code}");
            }
        }
    }

    #[test]
    fn lengths_that_make_no_codes() {
        // Too many, too few, and a single one that is too long.
        for lengths in [&[1, 1, 1][..], &[1, 2], &[2, 2, 2], &[3], &[1, 2, 3, 3, 32]] {
            assert!(assign(lengths).is_err(), "{lengths:?}");
        }
        for lengths in [&[1][..], &[0, 1, 0], &[1, 1], &[], &[0, 0], &[1, 2, 3, 3]] {
            assert!(assign(lengths).is_ok(), "{lengths:?}");
        }
    }

    /// Codes as long as can be, and one book with every length.
    #[test]
    fn long_codes_are_found() {
        let lengths: Vec<u8> = (1..=32).chain([32]).collect();
        let (short, long) = assign(&lengths).unwrap();
        let book = Book { short, long, dimensions: 1, values: Values::None };
        for entry in 0..33 {
            // So many ones and then a zero, but for the last one.
            let code = (1u64 << entry) - 1;
            let bytes = (code.min(u64::from(u32::MAX)) | 0xAA << 33).to_le_bytes();
            let mut bits = Bits::new(&bytes);
            assert_eq!(book.number(&mut bits), Some(entry));
            let length = (entry + 1).min(32);
            assert_eq!(bits.peek(), (u64::from_le_bytes(bytes) >> length) as u32);
            // Cut off in front of its last bit.
            let bytes = &bytes[..(length as usize - 1) / 8];
            assert_eq!(book.number(&mut Bits::new(bytes)), None);
        }
    }

    #[test]
    fn numbers_with_a_point() {
        let write = |value: f64| {
            let exponent = value.abs().log2().floor() as i32 - 20;
            let digits = (value.abs() * 2f64.powi(-exponent)) as u32;
            u32::from(value < 0.0) << 31 | ((exponent + 788) as u32) << 21 | digits
        };
        for value in [1.0, -1.0, 0.5, 3.25, -1024.0, 1e-3, 12345.0] {
            assert!((f64::from(number(write(value))) - value).abs() <= value.abs() * 1e-6, "{value}");
        }
        assert_eq!(number(0), 0.0);
    }

    #[test]
    fn roots() {
        for (entries, dimensions, expected) in [(81, 4, 3), (80, 4, 2), (6561, 8, 3), (1, 5, 1), (0, 3, 0), (289, 2, 17), (288, 2, 16), (7, 1, 7), (5, 65_535, 1)] {
            assert_eq!(root(entries, dimensions), expected, "{entries}, {dimensions}");
        }
        // Without a dimension every number will do; there is no such book with values.
        assert_eq!(root(10, 0), 10);
    }
}
