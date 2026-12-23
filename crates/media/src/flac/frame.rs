//! A frame of FLAC: some thousand samples of each channel, which stand on their own.
//!
//! Every channel is a row of guesses, each made out of the few samples before it, and
//! of how far the guesses are off (RFC 9639, section 9). The two checksums say whether all
//! of it is right, so nothing in here has to be believed: it only must not run away with
//! numbers that are made up.

use alloc::vec::Vec;

use super::bits::Bits;
use crate::checksum::{eight, sixteen};
use crate::{MediaError, make_room};

/// The most bytes the head of a frame has.
pub const HEAD_BYTES: usize = 16;
/// The most samples of a channel in a frame.
pub const MOST_COUNT: u64 = 65_535;
/// The largest frame there can be: as many samples as there may be, of eight channels,
/// with 32 bits, as they are, and some bytes in front of and behind each channel.
pub const MOST_BYTES: usize = MOST_COUNT as usize * 8 * 4 + 1024;
/// The shortest one: a head of six bytes, one sample for all of a channel, and the
/// checksum.
pub const LEAST_BYTES: u64 = 10;

/// Why a frame cannot be read.
#[derive(Debug)]
pub enum Fault {
    /// It goes on where the bytes end.
    Ends,
    /// It is no frame, or not as it was written.
    Damaged,
    NoMemory,
}

impl From<MediaError> for Fault {
    fn from(_: MediaError) -> Self {
        Fault::NoMemory
    }
}

/// How two channels are written that are much alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pair {
    /// Each on its own; also any other number of them.
    Apart,
    /// The second one is the left one less the right one.
    LeftSide,
    /// The first one is that.
    SideRight,
    /// The first one is the middle between both, the second one the difference.
    MidSide,
}

/// The head of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    /// Which frame it is, or, if they are not all of the same length, which sample it
    /// begins with.
    pub number: u64,
    pub is_sample: bool,
    /// How many samples each channel has.
    pub count: u32,
    /// What the frame does not say itself stands at the beginning of the file.
    pub rate: Option<u32>,
    pub bits: Option<u8>,
    pub channels: u8,
    pair: Pair,
    /// How long the head is.
    bytes: usize,
}

impl Head {
    /// Reads the head at the beginning of `bytes`, if there is one.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let &[0xFF, second @ (0xF8 | 0xF9), lengths, forms, ..] = bytes else {
            return None;
        };
        let (pair, channels) = match forms >> 4 {
            code @ 0..=7 => (Pair::Apart, code + 1),
            8 => (Pair::LeftSide, 2),
            9 => (Pair::SideRight, 2),
            10 => (Pair::MidSide, 2),
            _ => return None,
        };
        let bits = match forms >> 1 & 7 {
            0 => None,
            1 => Some(8),
            2 => Some(12),
            4 => Some(16),
            5 => Some(20),
            6 => Some(24),
            7 => Some(32),
            _ => return None,
        };
        if forms & 1 != 0 {
            return None;
        }

        let mut rest = &bytes[4..];
        let number = coded_number(&mut rest)?;
        let mut take = |count| {
            let (some, behind) = rest.split_at_checked(count)?;
            rest = behind;
            Some(some.iter().fold(0, |number, &byte| number << 8 | u32::from(byte)))
        };
        let count = match lengths >> 4 {
            0 => return None,
            1 => 192,
            code @ 2..=5 => 576 << (code - 2),
            6 => take(1)? + 1,
            7 => take(2)? + 1,
            code => 256 << (code - 8),
        };
        // There is one number that is not allowed, so that it always fits into two bytes.
        if u64::from(count) > MOST_COUNT {
            return None;
        }
        let rate = match lengths & 15 {
            0 => None,
            code @ 1..=11 => Some([88_200, 176_400, 192_000, 8000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 96_000][usize::from(code) - 1]),
            12 => Some(take(1)? * 1000),
            13 => Some(take(2)?),
            14 => Some(take(2)? * 10),
            _ => return None,
        };
        let sum = take(1)?;
        let length = bytes.len() - rest.len();
        (u32::from(eight(&bytes[..length - 1])) == sum).then_some(Self {
            number,
            is_sample: second == 0xF9,
            count,
            rate,
            bits,
            channels,
            pair,
            bytes: length,
        })
    }
}

/// A number that takes as many bytes as it needs, up to seven, written as characters are
/// in UTF-8.
fn coded_number(bytes: &mut &[u8]) -> Option<u64> {
    let (&first, mut rest) = bytes.split_first()?;
    let more = match first.leading_ones() {
        0 => 0,
        ones @ 2..=7 => ones - 1,
        _ => return None,
    };
    let mut number = if more == 0 { first.into() } else { u64::from(first) & (0x3F >> more) };
    for _ in 0..more {
        let (&byte, behind) = rest.split_first()?;
        if byte & 0xC0 != 0x80 {
            return None;
        }
        number = number << 6 | u64::from(byte & 0x3F);
        rest = behind;
    }
    *bytes = rest;
    Some(number)
}

/// Reads the frame at the beginning of `bytes`, whose head is `head`, and says how long it
/// is. The samples go into `samples`, one channel behind the other.
pub fn read(bytes: &[u8], head: &Head, bits: u8, samples: &mut Vec<i64>) -> Result<usize, Fault> {
    samples.clear();
    make_room(samples, head.count as usize * usize::from(head.channels))?;
    let mut input = Bits::new(bytes.get(head.bytes..).ok_or(Fault::Ends)?);
    for channel in 0..head.channels {
        // The difference of two numbers needs one bit more than each of them.
        let is_side = matches!((head.pair, channel), (Pair::LeftSide | Pair::MidSide, 1) | (Pair::SideRight, 0));
        let start = samples.len();
        samples.resize(start + head.count as usize, 0);
        read_channel(&mut input, u32::from(bits) + u32::from(is_side), &mut samples[start..])?;
    }
    input.end_byte()?;
    let length = head.bytes + input.bytes_read();
    let sum = bytes.get(length..length + 2).ok_or(Fault::Ends)?;
    if sixteen(&bytes[..length]) != u16::from_be_bytes([sum[0], sum[1]]) {
        return Err(Fault::Damaged);
    }

    if head.pair != Pair::Apart {
        let (first, second) = samples.split_at_mut(head.count as usize);
        for (first, second) in first.iter_mut().zip(second) {
            match head.pair {
                Pair::Apart => {}
                Pair::LeftSide => *second = *first - *second,
                Pair::SideRight => *first += *second,
                Pair::MidSide => {
                    // The last bit of the sum was cut off, but the difference has it.
                    let sum = *first << 1 | *second & 1;
                    (*first, *second) = ((sum + *second) >> 1, (sum - *second) >> 1);
                }
            }
        }
    }
    Ok(length + 2)
}

fn read_channel(input: &mut Bits<'_>, bits: u32, samples: &mut [i64]) -> Result<(), Fault> {
    if input.read(1)? != 0 {
        return Err(Fault::Damaged);
    }
    let kind = input.read(6)? as usize;
    // The lowest bits of all samples may be zeros, which are not written then.
    let zeros = if input.read(1)? == 0 { 0 } else { input.read_zeros()? + 1 };
    if zeros >= u64::from(bits) {
        return Err(Fault::Damaged);
    }
    let zeros = zeros as u32;
    let bits = bits - zeros;

    match kind {
        0 => samples.fill(input.read_signed(bits)?),
        1 => {
            for sample in samples.iter_mut() {
                *sample = input.read_signed(bits)?;
            }
        }
        8..=12 => {
            const FACTORS: [&[i64]; 5] = [&[], &[1], &[2, -1], &[3, -3, 1], &[4, -6, 4, -1]];
            let factors = FACTORS[kind - 8];
            read_first(input, bits, samples, factors.len())?;
            read_errors(input, samples, factors.len())?;
            add_guesses(samples, factors, 0, bits)?;
        }
        32.. => {
            let order = kind - 31;
            read_first(input, bits, samples, order)?;
            let precision = input.read(4)? as u32 + 1;
            let shift = input.read_signed(5)?;
            if precision == 16 || shift < 0 {
                return Err(Fault::Damaged);
            }
            let mut factors = [0; 32];
            for factor in &mut factors[..order] {
                *factor = input.read_signed(precision)?;
            }
            read_errors(input, samples, order)?;
            add_guesses(samples, &factors[..order], shift as u32, bits)?;
        }
        _ => return Err(Fault::Damaged),
    }
    if zeros > 0 {
        for sample in samples {
            *sample <<= zeros;
        }
    }
    Ok(())
}

/// The first samples, which nothing can be guessed from.
fn read_first(input: &mut Bits<'_>, bits: u32, samples: &mut [i64], order: usize) -> Result<(), Fault> {
    for sample in samples.get_mut(..order).ok_or(Fault::Damaged)? {
        *sample = input.read_signed(bits)?;
    }
    Ok(())
}

/// How far each guess is off. The numbers are small, most of them, so they are written
/// in parts: the lower bits as they are, and the rest as a run of zeros (Rice codes). How
/// many bits are the lower ones changes from one stretch of the frame to the next.
fn read_errors(input: &mut Bits<'_>, samples: &mut [i64], order: usize) -> Result<(), Fault> {
    let width = match input.read(2)? {
        0 => 4,
        1 => 5,
        _ => return Err(Fault::Damaged),
    };
    let stretches = 1 << input.read(4)?;
    let length = samples.len() / stretches;
    if !samples.len().is_multiple_of(stretches) || length < order {
        return Err(Fault::Damaged);
    }
    let mut from = order;
    for stretch in 1..=stretches {
        let errors = &mut samples[from..stretch * length];
        from = stretch * length;
        let lower = input.read(width)? as u32;
        if lower == (1 << width) - 1 {
            // As they are, with so many bits each.
            let bits = input.read(5)? as u32;
            for error in errors {
                *error = input.read_signed(bits)?;
            }
            continue;
        }
        for error in errors {
            let upper = input.read_zeros()?;
            let number = upper << lower | input.read(lower)?;
            // Those below nothing are the odd ones.
            *error = (number >> 1) as i64 ^ -((number & 1) as i64);
        }
    }
    Ok(())
}

/// Makes samples out of what is off. Each guess is a sum of the samples before it, the last
/// one with the first factor, and becomes smaller by `shift` bits.
fn add_guesses(samples: &mut [i64], factors: &[i64], shift: u32, bits: u32) -> Result<(), Fault> {
    let order = factors.len();
    let spare = 64 - bits;
    for at in order..samples.len() {
        let (before, rest) = samples.split_at_mut(at);
        let sum: i64 = before[at - order..].iter().rev().zip(factors).map(|(sample, factor)| sample * factor).sum();
        let sample = (sum >> shift) + rest[0];
        // A sample that needs more bits than it can have would make the next ones larger
        // and larger, until there are no numbers for them.
        if sample << spare >> spare != sample {
            return Err(Fault::Damaged);
        }
        rest[0] = sample;
    }
    Ok(())
}
