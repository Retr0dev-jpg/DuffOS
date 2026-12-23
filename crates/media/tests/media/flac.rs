//! FLAC files made by chance: every way there is to write a frame, in every mixture. What
//! comes out has to be what went in. That these files are right is what ffmpeg says
//! (programs.rs).

use std::sync::atomic::Ordering;

use duffos_audio::convert::{Layout, Sample};
use duffos_media::Frame;

use crate::device::Device;
use crate::{Random, heard, open, rest};

/// Writes bits, the highest one of each number first.
#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
    bits: usize,
}

impl Writer {
    fn put(&mut self, number: i64, bits: u32) {
        for bit in (0..bits).rev() {
            if self.bits.is_multiple_of(8) {
                self.bytes.push(0);
            }
            *self.bytes.last_mut().unwrap() |= ((number >> bit & 1) as u8) << (7 - self.bits % 8);
            self.bits += 1;
        }
    }

    fn zeros(&mut self, count: i64) {
        for _ in 0..count {
            self.put(0, 1);
        }
    }

    fn end_byte(&mut self) {
        self.bits = 8 * self.bytes.len();
    }

    fn sum(&mut self, bits: u32, polynomial: u32) {
        let top = 1 << (bits - 1);
        let sum = self.bytes.iter().fold(0u32, |sum, &byte| {
            (0..8).fold(sum ^ u32::from(byte) << (bits - 8), |sum, _| if sum & top != 0 { sum << 1 ^ polynomial } else { sum << 1 }) & ((2 << (bits - 1)) - 1)
        });
        self.put(sum.into(), bits);
    }
}

/// A file, and what is in it.
pub struct Made {
    pub bytes: Vec<u8>,
    pub rate: u32,
    pub bits: u32,
    /// Each channel for itself.
    pub samples: Vec<Vec<i64>>,
    /// Where the frames begin, and which sample each begins with; at the end the end of
    /// the file and of the sound.
    pub frames: Vec<(usize, usize)>,
}

impl Made {
    pub fn expected(&self) -> Vec<Frame> {
        let layout = Layout::new(Sample::I32, self.samples.len() as u8).unwrap();
        let bytes: Vec<u8> = (0..self.samples[0].len())
            .flat_map(|at| self.samples.iter().map(move |channel| channel[at]))
            .flat_map(|sample| ((sample << (32 - self.bits)) as i32).to_le_bytes())
            .collect();
        let mut frames = Vec::new();
        layout.read(&bytes, &mut frames);
        frames
    }
}

/// A sound that is one of many kinds.
pub fn channel(random: &mut Random, count: usize, bits: u32) -> Vec<i64> {
    let most = (1i64 << (bits - 1)) - 1;
    let step = 1 + random.below(3000) as i64;
    // The lowest bits may be zeros, and then a frame may say so.
    let coarse = if random.is_one_in(4) { random.below(bits as usize - 1) as u32 } else { 0 };
    let kind = random.below(6);
    let mut last = 0;
    (0..count as i64)
        .map(|at| {
            let sample = match kind {
                0 => 0,
                1 => random.any() as i64 >> (64 - bits),
                2 => [most, -most - 1][random.below(2)],
                3 => {
                    last = (last + random.below(41) as i64 - 20).clamp(-most, most);
                    last
                }
                _ => ((at * step) % 0x1_0000 - 32768).abs() * most / 32768 - random.below(2 + most as usize / 1000) as i64,
            };
            sample >> coarse << coarse
        })
        .collect()
}

/// Makes a file. If `is_usual`, a frame has at least 16 samples, as the standard wants it
/// for all but the last, and not too many, and the heads of all frames are written in the
/// same way: ffmpeg leaves out frames that are not like that.
pub fn make(random: &mut Random, is_usual: bool) -> Made {
    let bits = [8, 12, 16, 16, 20, 24, 24, 32][random.below(8)];
    let channels = if random.is_one_in(2) { 2 } else { 1 + random.below(8) };
    let rate = [8000, 44_100, 48_000, 96_000, 11_025, 37_000, 65_000, 123_450][random.below(8)];
    let count = 1 + random.below(20_000);
    let samples: Vec<Vec<i64>> = (0..channels).map(|_| channel(random, count, bits)).collect();
    // The last ones are only for some files.
    let (least, special) = if is_usual { (16, 3) } else { (1, usize::from(count > 5000)) };
    let lengths = [192, 576, 1152, 4608, 256, 1024, 4096, 100, 256, 257, 3000, 16_384, 20_001, 1];
    let lengths = &lengths[..lengths.len() - special];
    let is_fixed = random.is_one_in(2);
    let length = lengths[random.below(lengths.len())].max(least);

    let mut bytes = b"fLaC".to_vec();
    let mut head = Writer::default();
    head.put(0x80, 8);
    head.put(34, 24);
    head.put(if is_fixed { length as i64 } else { 16 }, 16);
    head.put(if is_fixed { length as i64 } else { 0xFFFF }, 16);
    head.put(0, 48);
    head.put(rate.into(), 20);
    head.put(channels as i64 - 1, 3);
    head.put(i64::from(bits) - 1, 5);
    head.put(count as i64, 36);
    // No checksum over everything.
    head.put(0, 64);
    head.put(0, 64);
    bytes.extend(head.bytes);

    let mut frames = Vec::new();
    let mut heads = Heads { is_fixed, rate, bits, rate_way: random.below(5), says_bits: random.below(4) > 0 };
    let mut at = 0;
    while at < count {
        let length = if is_fixed { length } else { lengths[random.below(lengths.len())].max(least) }.min(count - at);
        frames.push((bytes.len(), at));
        let number = if is_fixed { frames.len() - 1 } else { at };
        let pieces: Vec<&[i64]> = samples.iter().map(|channel| &channel[at..at + length]).collect();
        if !is_usual {
            heads.rate_way = random.below(5);
            heads.says_bits = random.below(4) > 0;
        }
        bytes.extend(frame(random, &pieces, number, &heads));
        at += length;
    }
    frames.push((bytes.len(), count));
    Made { bytes, rate, bits, samples, frames }
}

/// How the heads of frames are written.
struct Heads {
    /// Whether they have numbers of frames, and not of samples.
    is_fixed: bool,
    rate: u32,
    bits: u32,
    /// The rate is a code, or a number in one of three ways, or not there at all.
    rate_way: usize,
    says_bits: bool,
}

fn frame(random: &mut Random, channels: &[&[i64]], number: usize, heads: &Heads) -> Vec<u8> {
    let &Heads { is_fixed, rate, bits, rate_way, says_bits } = heads;
    let count = channels[0].len();
    let pair = if channels.len() == 2 { random.below(4) } else { 0 };
    let mut out = Writer::default();
    out.put(if is_fixed { 0xFFF8 } else { 0xFFF9 }, 16);
    let usual = [0, 192, 576, 1152, 2304, 4608, 0, 0, 256, 512, 1024, 2048, 4096, 8192, 16_384, 32_768];
    let length = usual.iter().position(|&length| length == count && random.below(4) > 0);
    let length = length.unwrap_or(if count <= 256 && random.below(4) > 0 { 6 } else { 7 });
    out.put(length as i64, 4);
    let usual = [0, 88_200, 176_400, 192_000, 8000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 96_000];
    let ways = [
        (0, 0, 0),
        (usual.iter().position(|&usual| usual == rate).unwrap_or(0), 0, 0),
        (if rate % 1000 == 0 && rate < 256_000 { 12 } else { 0 }, rate / 1000, 8),
        (if rate < 65_536 { 13 } else { 0 }, rate, 16),
        (if rate % 10 == 0 { 14 } else { 0 }, rate / 10, 16),
    ];
    let (code, value, width) = ways[rate_way];
    out.put(code as i64, 4);
    out.put(if pair == 0 { channels.len() as i64 - 1 } else { pair as i64 + 7 }, 4);
    out.put(if says_bits { [8, 12, 0, 16, 20, 24, 32].iter().position(|&known| known == bits).unwrap() as i64 + 1 } else { 0 }, 3);
    out.put(0, 1);
    if number < 0x80 {
        out.put(number as i64, 8);
    } else {
        let more = (1..7).find(|more| number < 1 << (6 * more + 6 - more)).unwrap();
        out.put((0xFF00 >> (more + 1) & 0xFF) | (number >> (6 * more)) as i64, 8);
        for part in (0..more).rev() {
            out.put(0x80 | (number >> (6 * part) & 0x3F) as i64, 8);
        }
    }
    if matches!(length, 6 | 7) {
        out.put(count as i64 - 1, if length == 6 { 8 } else { 16 });
    }
    if code != 0 {
        out.put(value.into(), width);
    }
    out.sum(8, 0x07);

    let side = |left: &[i64], right: &[i64]| -> Vec<i64> { left.iter().zip(right).map(|(left, right)| left - right).collect() };
    match (pair, channels) {
        (1, [left, right]) => {
            write_channel(random, &mut out, left, bits);
            write_channel(random, &mut out, &side(left, right), bits + 1);
        }
        (2, [left, right]) => {
            write_channel(random, &mut out, &side(left, right), bits + 1);
            write_channel(random, &mut out, right, bits);
        }
        (3, [left, right]) => {
            let middle: Vec<i64> = left.iter().zip(*right).map(|(left, right)| (left + right) >> 1).collect();
            write_channel(random, &mut out, &middle, bits);
            write_channel(random, &mut out, &side(left, right), bits + 1);
        }
        _ => {
            for channel in channels {
                write_channel(random, &mut out, channel, bits);
            }
        }
    }
    out.end_byte();
    out.sum(16, 0x8005);
    out.bytes
}

/// Writes the samples of one channel in one of the four ways.
fn write_channel(random: &mut Random, out: &mut Writer, samples: &[i64], bits: u32) {
    let zeros = samples.iter().fold(0, |all, sample| all | sample).trailing_zeros();
    let zeros = if zeros < bits && random.below(3) > 0 { zeros } else { 0 };
    let bits = bits - zeros;
    let samples: Vec<i64> = samples.iter().map(|sample| sample >> zeros).collect();
    let begin = |out: &mut Writer, kind: usize| {
        out.put(kind as i64, 7);
        out.put(i64::from(zeros > 0), 1);
        if zeros > 0 {
            out.zeros(i64::from(zeros) - 1);
            out.put(1, 1);
        }
    };

    if samples.iter().all(|&sample| sample == samples[0]) && random.below(3) > 0 {
        begin(out, 0);
        return out.put(samples[0], bits);
    }
    // Guesses that are far off are written all the same, but not if a number for that has
    // more than 32 bits.
    let (kind, factors, precision, shift) = if random.is_one_in(2) {
        let factors = [&[][..], &[1], &[2, -1], &[3, -3, 1], &[4, -6, 4, -1]][random.below(5)].to_vec();
        (8 + factors.len(), factors, 0, 0)
    } else {
        let most = [4, 32][random.below(2)];
        let order = 1 + random.below(most);
        let precision = 1 + random.below(15) as u32;
        let mut factors: Vec<i64> = (0..order).map(|_| random.any() as i64 >> (64 - precision) >> random.below(precision as usize)).collect();
        if random.below(4) > 0 && precision > 3 {
            // One that has something to do with sound: the last sample, or a line through
            // the last two.
            factors.fill(0);
            let one = 1 << (precision - 3);
            factors[0] = one * if order > 1 { 2 } else { 1 };
            if order > 1 {
                factors[1] = -one;
            }
            (31 + order, factors, precision, precision - 3)
        } else {
            (31 + order, factors, precision, random.below(16) as u32)
        }
    };
    let order = factors.len();
    let errors: Option<Vec<i64>> = (order..samples.len().max(order))
        .map(|at| {
            let sum: i64 = factors.iter().zip(samples[..at].iter().rev()).map(|(factor, sample)| factor * sample).sum();
            let error = samples[at] - (sum >> shift);
            (error.abs() < 1 << 31).then_some(error)
        })
        .collect();
    let Some(errors) = errors.filter(|_| samples.len() >= order && random.below(10) > 0) else {
        begin(out, 1);
        for &sample in &samples {
            out.put(sample, bits);
        }
        return;
    };

    begin(out, kind);
    for &sample in &samples[..order] {
        out.put(sample, bits);
    }
    if kind >= 32 {
        out.put(i64::from(precision) - 1, 4);
        out.put(shift.into(), 5);
        for &factor in &factors {
            out.put(factor, precision);
        }
    }
    // Large numbers need the way that has more bits for how many the lower ones are, or
    // the runs of zeros become endless.
    let is_wide = random.is_one_in(2) || errors.iter().any(|error| error.abs() >= 1 << 20);
    out.put(is_wide.into(), 2);
    let parts = (0..16).filter(|part| samples.len().is_multiple_of(1 << part) && samples.len() >> part >= order).count();
    let part = random.below(parts);
    out.put(part as i64, 4);
    let mut errors = &errors[..];
    for stretch in 0..1 << part {
        let (these, rest) = errors.split_at((samples.len() >> part) - if stretch == 0 { order } else { 0 });
        errors = rest;
        let folded: Vec<i64> = these.iter().map(|error| error << 1 ^ error >> 63).collect();
        let most = folded.iter().copied().max().unwrap_or(0);
        let width = 64 - most.leading_zeros();
        let (field, none) = if is_wide { (5, 31) } else { (4, 15) };
        let lower = width.saturating_sub(random.below(8) as u32);
        if lower >= none || random.is_one_in(8) {
            // As they are. The sign needs a place as well, but nothing at all needs none.
            let width = if width == 0 { random.below(3) as u32 } else { width };
            if width < 32 {
                out.put(none.into(), field);
                out.put(width.into(), 5);
                for &error in these {
                    out.put(error, width);
                }
                continue;
            }
        }
        let lower = lower.min(none - 1);
        out.put(lower.into(), field);
        for number in folded {
            out.zeros(number >> lower);
            out.put(1, 1);
            out.put(number, lower);
        }
    }
}

#[test]
fn every_way_to_write_a_frame_is_read() {
    let mut random = Random::new(2);
    for case in 0..400 {
        let made = make(&mut random, false);
        let (info, frames) = heard(&made.bytes).unwrap_or_else(|error| panic!("{case}: {error}"));
        assert_eq!((info.rate, info.bits.into(), info.channels.into()), (made.rate, made.bits, made.samples.len()), "{case}");
        assert_eq!(info.frames, Some(made.samples[0].len() as u64), "{case}");
        assert!(frames == made.expected(), "{case}");
    }
}

#[test]
fn jumps_in_long_files() {
    let mut random = Random::new(3);
    // Many short frames, some of which are found by halves and some one after the other.
    let samples: Vec<Vec<i64>> = (0..2).map(|_| (0..400_000).map(|_| random.any() as i64 >> 48).collect()).collect();
    for is_fixed in [true, false] {
        let mut bytes = make(&mut random, false).bytes[..42].to_vec();
        let mut at = 0;
        let mut number = 0;
        while at < samples[0].len() {
            let length = if is_fixed { 1152 } else { 100 + random.below(3000) }.min(samples[0].len() - at);
            let pieces = [&samples[0][at..at + length], &samples[1][at..at + length]];
            let mut frame = Writer::default();
            frame.put(if is_fixed { 0xFFF8 } else { 0xFFF9 }, 16);
            frame.put(0x7918, 16);
            // Always four bytes, which is more than most of them need.
            let coded: usize = if is_fixed { number } else { at };
            frame.put(0xF0 | (coded >> 18) as i64, 8);
            for shift in [12, 6, 0] {
                frame.put(0x80 | (coded >> shift & 0x3F) as i64, 8);
            }
            frame.put(length as i64 - 1, 16);
            frame.sum(8, 0x07);
            for piece in pieces {
                frame.put(2, 8);
                piece.iter().for_each(|&sample| frame.put(sample, 16));
            }
            frame.sum(16, 0x8005);
            bytes.extend(frame.bytes);
            at += length;
            number += 1;
        }
        let expected: Vec<Frame> = samples[0].iter().zip(&samples[1]).map(|(&left, &right)| [left as i16, right as i16]).collect();
        let size = bytes.len() as u64;
        let device = Device::new(&bytes);
        let counters = device.counters.clone();
        let mut source = open(Box::new(device)).unwrap();
        assert_eq!(source.info().frames, Some(400_000));
        counters.requests.store(0, Ordering::Relaxed);
        assert!(rest(&mut *source).unwrap() == expected);
        // The file is fetched in large pieces, however short the frames are.
        assert!(counters.requests.load(Ordering::Relaxed) <= size / (32 * 1024) + 1);
        for _ in 0..200 {
            let place = random.below(400_000);
            assert_eq!(source.seek(place as u64), Ok(place as u64));
            let mut frames = Vec::new();
            while frames.is_empty() && source.read(&mut frames).unwrap() {}
            assert!(!frames.is_empty() && frames == expected[place..place + frames.len()], "{place}");
        }
    }
}
