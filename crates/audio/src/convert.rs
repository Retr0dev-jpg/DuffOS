//! Reads and writes sound in the forms that files and devices have.
//!
//! Samples can be 8, 16, 24 or 32 bits long or a number with a point, and there
//! can be one channel or eight. A program reads them into [`Frame`]s, whatever
//! it was; a driver writes frames the way its device wants them.
//!
//! What becomes shorter is rounded and not cut off. More than two channels
//! become two: what is in front of the listener or behind him goes to the side
//! where it is, or in equal parts to both.

use alloc::vec::Vec;

use crate::{Frame, saturated};

/// How a sample is written. The lowest byte comes first in all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sample {
    /// From 0 to 255; silence is 128. The only one without a sign.
    U8,
    I16,
    /// Three bytes.
    I24,
    /// Also for 20 and 24 bits that lie in the upper part of four bytes.
    I32,
    /// A number between -1 and 1, in the form of a processor (IEEE 754).
    F32,
}

impl Sample {
    pub const fn bytes(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::I16 => 2,
            Self::I24 => 3,
            Self::I32 | Self::F32 => 4,
        }
    }

    /// Reads one, as a number of 32 bits. `bytes` are as many as it has.
    fn read(self, bytes: &[u8]) -> i32 {
        // To the upper end of four bytes: so a short one has the same size as
        // a long one, and its sign.
        let mut whole = [0; 4];
        whole[4 - bytes.len()..].copy_from_slice(bytes);
        let whole = u32::from_le_bytes(whole);
        match self {
            Self::U8 => (whole ^ 1 << 31) as i32,
            Self::I16 | Self::I24 | Self::I32 => whole as i32,
            Self::F32 => from_float(whole),
        }
    }

    fn write(self, sample: i16, out: &mut Vec<u8>) {
        let whole = i32::from(sample) << 16;
        match self {
            Self::U8 => out.push(((i32::from(sample) + 0x80) >> 8).min(0x7F) as u8 ^ 0x80),
            Self::I16 => out.extend_from_slice(&sample.to_le_bytes()),
            Self::I24 => out.extend_from_slice(&whole.to_le_bytes()[1..]),
            Self::I32 => out.extend_from_slice(&whole.to_le_bytes()),
            Self::F32 => out.extend_from_slice(&to_float(sample).to_le_bytes()),
        }
    }
}

/// The bits a number with a point has for its digits, one more in front of them
/// that is always set, and what its exponent is for a number between 1 and 2.
const DIGITS: u32 = 23;
const ONE: u32 = 127;

/// A number with a point, by its bits, as a number of 32 bits: 1 is the end of
/// the range. What is beyond it stays there, and what is no number at all is
/// silence. The kernel uses this crate, so no such number is computed with.
fn from_float(bits: u32) -> i32 {
    let is_negative = bits >> 31 != 0;
    let (exponent, digits) = (bits >> DIGITS & 0xFF, bits & ((1 << DIGITS) - 1));
    if exponent >= ONE {
        let is_none = exponent == 0xFF && digits != 0;
        return if is_none {
            0
        } else if is_negative {
            i32::MIN
        } else {
            i32::MAX
        };
    }
    let right = ONE - exponent + DIGITS;
    if right >= u64::BITS {
        return 0;
    }
    // Rounded to the nearest: one bit more than is needed, and half of it.
    let digits = u64::from(digits | 1 << DIGITS) << 31;
    let size = (((digits >> (right - 1)) + 1) >> 1).min(i32::MAX as u64) as i32;
    if is_negative { -size } else { size }
}

/// The bits of `sample` / 32768 as a number with a point. It fits exactly.
fn to_float(sample: i16) -> u32 {
    let size = u32::from(sample.unsigned_abs());
    let Some(highest) = size.checked_ilog2() else {
        return 0;
    };
    let digits = size << (DIGITS - highest) & ((1 << DIGITS) - 1);
    u32::from(sample < 0) << 31 | (ONE + highest - 15) << DIGITS | digits
}

/// How much of each channel goes to the left and to the right, in 32768ths, for
/// one channel up to eight. The order of the channels is that of WAV and of
/// FLAC: front left and right, the middle, the low tones, back left and right,
/// the sides.
///
/// The middle and what is behind have 0.71 of the front, half of the power. The
/// factors of one side together are one, so nothing can become too loud. The
/// channel for the low tones is left out: it is made for a loudspeaker of its
/// own, and what belongs to the music is in the others, too.
const PARTS: [&[[u16; 2]]; 8] = [
    &[[32768, 32768]],
    &[[32768, 0], [0, 32768]],
    &[[19195, 0], [0, 19195], [13573, 13573]],
    &[[19195, 0], [0, 19195], [13573, 0], [0, 13573]],
    &[[13574, 0], [0, 13574], [9597, 9597], [9597, 0], [0, 9597]],
    &[[13574, 0], [0, 13574], [9597, 9597], [0, 0], [9597, 0], [0, 9597]],
    &[[11244, 0], [0, 11244], [7951, 7951], [0, 0], [5622, 5622], [7951, 0], [0, 7951]],
    &[[10499, 0], [0, 10499], [7423, 7423], [0, 0], [7423, 0], [0, 7423], [7423, 0], [0, 7423]],
];

/// The form of a sound: how its samples are written, and how many of them
/// belong to one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    sample: Sample,
    channels: u8,
}

impl Layout {
    /// `None` without a channel, and for more than eight: nothing says where
    /// the ninth would be.
    pub const fn new(sample: Sample, channels: u8) -> Option<Self> {
        if channels >= 1 && channels as usize <= PARTS.len() { Some(Self { sample, channels }) } else { None }
    }

    /// How many bytes one moment takes.
    pub const fn frame_bytes(self) -> usize {
        self.sample.bytes() * self.channels as usize
    }

    /// Reads as many whole frames as there are, and says how many bytes that
    /// were. What is left is the beginning of the next frame.
    pub fn read(self, bytes: &[u8], out: &mut Vec<Frame>) -> usize {
        const HALF: i64 = 1 << 30;
        let parts = PARTS[usize::from(self.channels) - 1];
        let frames = bytes.chunks_exact(self.frame_bytes());
        let used = bytes.len() - frames.remainder().len();
        out.extend(frames.map(|frame| {
            let mut sum = [HALF; 2];
            for (sample, parts) in frame.chunks_exact(self.sample.bytes()).zip(parts) {
                let sample = i64::from(self.sample.read(sample));
                for (sum, &part) in sum.iter_mut().zip(parts) {
                    *sum += sample * i64::from(part);
                }
            }
            sum.map(|sum| saturated(sum >> 31))
        }));
        used
    }

    /// Writes frames. With one channel it is the middle between left and right;
    /// with more than two, those behind the first two are silent.
    pub fn write(self, frames: &[Frame], out: &mut Vec<u8>) {
        out.reserve(frames.len() * self.frame_bytes());
        for &[left, right] in frames {
            if self.channels == 1 {
                self.sample.write(((i32::from(left) + i32::from(right) + 1) >> 1) as i16, out);
                continue;
            }
            self.sample.write(left, out);
            self.sample.write(right, out);
            for _ in 2..self.channels {
                self.sample.write(0, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Sample; 5] = [Sample::U8, Sample::I16, Sample::I24, Sample::I32, Sample::F32];

    fn read(sample: Sample, channels: u8, bytes: &[u8]) -> Vec<Frame> {
        let mut out = Vec::new();
        assert_eq!(Layout::new(sample, channels).unwrap().read(bytes, &mut out), bytes.len());
        out
    }

    fn written(sample: Sample, channels: u8, frames: &[Frame]) -> Vec<u8> {
        let mut out = Vec::new();
        Layout::new(sample, channels).unwrap().write(frames, &mut out);
        out
    }

    #[test]
    fn samples_of_every_kind() {
        assert_eq!(read(Sample::U8, 2, &[0, 128, 255, 127]), [[-32768, 0], [32512, -256]]);
        assert_eq!(read(Sample::I16, 2, &[0x34, 0x12, 0x00, 0x80]), [[0x1234, -32768]]);
        assert_eq!(read(Sample::I24, 2, &[0x7F, 0x34, 0x12, 0x80, 0x34, 0x12]), [[0x1234, 0x1235]]);
        assert_eq!(read(Sample::I32, 2, &[0xFF, 0x7F, 0x34, 0x12, 0x00, 0x80, 0x34, 0x12]), [[0x1234, 0x1235]]);
        // The highest one would become 32768 when it is rounded.
        assert_eq!(read(Sample::I24, 2, &[0xFF, 0xFF, 0x7F, 0x00, 0x00, 0x80]), [[32767, -32768]]);
        assert_eq!(read(Sample::I32, 2, &[0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF]), [[0, -1]]);
    }

    fn float(value: f32) -> i16 {
        read(Sample::F32, 1, &value.to_le_bytes())[0][0]
    }

    #[test]
    fn numbers_with_a_point() {
        for (value, sample) in [
            (0.0, 0),
            (-0.0, 0),
            (0.5, 16384),
            (-0.5, -16384),
            (1.0, 32767),
            (-1.0, -32768),
            (1.5, 32767),
            (f32::MAX, 32767),
            (f32::MIN, -32768),
            (f32::INFINITY, 32767),
            (f32::NEG_INFINITY, -32768),
            (f32::NAN, 0),
            (-f32::NAN, 0),
            (f32::MIN_POSITIVE, 0),
            (f32::from_bits(1), 0),
            (1.0 / 32768.0, 1),
            (-1.0 / 32768.0, -1),
            (0.49 / 32768.0, 0),
            (0.51 / 32768.0, 1),
        ] {
            assert_eq!(float(value), sample, "{value}");
        }
    }

    /// Every exponent, with digits that are easily rounded wrong, against what
    /// a processor computes.
    #[test]
    fn numbers_with_a_point_are_rounded_as_a_processor_does() {
        for exponent in 0..=0xFE_u32 {
            for digits in [0, 1, 2, 3, 0x3F_FFFF, 0x40_0000, 0x40_0001, 0x55_5555, 0x7F_FFFE, 0x7F_FFFF] {
                for sign in [0, 1] {
                    let bits = sign << 31 | exponent << DIGITS | digits;
                    let exact = f64::from(f32::from_bits(bits)) * f64::from(1u32 << 31);
                    // Conversions in Rust stay at the end of the range.
                    assert_eq!(from_float(bits), exact.round() as i32, "{bits:08X}");
                }
            }
        }
    }

    #[test]
    fn what_is_written_is_what_is_read() {
        for sample in i16::MIN..=i16::MAX {
            let frame = [sample, !sample];
            for kind in ALL {
                let bytes = written(kind, 2, &[frame]);
                assert_eq!(bytes.len(), 2 * kind.bytes());
                let [left, right] = read(kind, 2, &bytes)[0];
                if kind == Sample::U8 {
                    // The highest that 8 bits can say is 32512.
                    let far = |a: i16, b: i16| (i32::from(a) - i32::from(b.min(32512))).abs();
                    assert!(far(left, sample) <= 128 && far(right, !sample) <= 128, "{sample}");
                } else {
                    assert_eq!([left, right], frame, "{kind:?}");
                }
            }
            assert_eq!(f32::from_bits(to_float(sample)), f32::from(sample) / 32768.0);
        }
    }

    #[test]
    fn frames_for_devices() {
        let frames = [[0x1234, -2], [32767, 32767]];
        assert_eq!(written(Sample::I16, 2, &frames), [0x34, 0x12, 0xFE, 0xFF, 0xFF, 0x7F, 0xFF, 0x7F]);
        // The sixteen bits are the upper ones of 24 and of 32.
        assert_eq!(written(Sample::I24, 2, &frames[..1]), [0, 0x34, 0x12, 0, 0xFE, 0xFF]);
        assert_eq!(written(Sample::I32, 2, &frames[..1]), [0, 0, 0x34, 0x12, 0, 0, 0xFE, 0xFF]);
        assert_eq!(written(Sample::U8, 2, &[[-32768, 0], [127, 128], [32767, -129]]), [0, 128, 128, 129, 255, 127]);
        // One channel gets both, four have two that are silent.
        assert_eq!(written(Sample::I16, 1, &[[100, 201], [-32768, -32768], [32767, 32767]]), [151, 0, 0, 0x80, 0xFF, 0x7F]);
        assert_eq!(written(Sample::U8, 4, &[[256, -256]]), [129, 127, 128, 128]);
        assert_eq!(written(Sample::I16, 3, &[[1, 2], [3, 4]]), [1, 0, 2, 0, 0, 0, 3, 0, 4, 0, 0, 0]);
    }

    /// Each channel alone, at half of what it can be: where it is heard, and
    /// how loud.
    #[test]
    fn channels_go_to_the_side_where_they_are() {
        let heard = |channels: u8, channel: u8| {
            let bytes: Vec<u8> = (0..channels).flat_map(|at| if at == channel { [0, 0x40] } else { [0, 0] }).collect();
            read(Sample::I16, channels, &bytes)[0]
        };
        let all = |channels: u8| (0..channels).map(|channel| heard(channels, channel)).collect::<Vec<_>>();
        assert_eq!(all(1), [[16384, 16384]]);
        assert_eq!(all(2), [[16384, 0], [0, 16384]]);
        assert_eq!(all(3), [[9598, 0], [0, 9598], [6787, 6787]]);
        assert_eq!(all(4), [[9598, 0], [0, 9598], [6787, 0], [0, 6787]]);
        assert_eq!(all(5), [[6787, 0], [0, 6787], [4799, 4799], [4799, 0], [0, 4799]]);
        assert_eq!(all(6), [[6787, 0], [0, 6787], [4799, 4799], [0, 0], [4799, 0], [0, 4799]]);
        assert_eq!(all(7), [[5622, 0], [0, 5622], [3976, 3976], [0, 0], [2811, 2811], [3976, 0], [0, 3976]]);
        assert_eq!(all(8)[..5], [[5250, 0], [0, 5250], [3712, 3712], [0, 0], [3712, 0]]);
        assert_eq!(all(8)[5..], [[0, 3712], [3712, 0], [0, 3712]]);
    }

    #[test]
    fn the_parts_of_a_side_are_one_and_have_the_right_size() {
        for (channels, parts) in (1..).zip(PARTS) {
            assert_eq!(parts.len(), channels);
            for side in 0..2 {
                assert_eq!(parts.iter().map(|part| u32::from(part[side])).sum::<u32>(), 32768, "{channels}");
                // Against the front of the same side: 0.71, and of that 0.71
                // again for what is behind and in the middle.
                let front = f64::from(parts[side.min(channels - 1)][side]);
                for part in &parts[2.min(channels)..] {
                    let share = f64::from(part[side]) / front;
                    let near = |wanted: f64| (share - wanted).abs() < 0.0002;
                    assert!(near(0.0) || near(0.5f64.sqrt()) || (channels == 7 && near(0.5)), "{channels}: {share}");
                }
            }
        }
        // All of them as loud as can be: nothing overflows, nothing is lost.
        for channels in 1..=8 {
            let fill = |value: i32| value.to_le_bytes().repeat(channels.into());
            assert_eq!(read(Sample::I32, channels, &fill(i32::MIN)), [[-32768; 2]]);
            assert_eq!(read(Sample::I32, channels, &fill(i32::MAX)), [[32767; 2]]);
        }
    }

    #[test]
    fn a_frame_that_is_cut_off_waits() {
        for kind in ALL {
            for channels in 1..=8 {
                let layout = Layout::new(kind, channels).unwrap();
                let whole = layout.frame_bytes();
                assert_eq!(whole, kind.bytes() * usize::from(channels));
                let bytes: Vec<u8> = (0..3 * whole).map(|at| (at * 37) as u8).collect();
                for end in 0..=bytes.len() {
                    let mut out = Vec::new();
                    let used = layout.read(&bytes[..end], &mut out);
                    assert_eq!((used, out.len()), (end / whole * whole, end / whole));
                }
            }
        }
        assert_eq!(Layout::new(Sample::I16, 0), None);
        assert_eq!(Layout::new(Sample::I16, 9), None);
        assert_eq!(Layout::new(Sample::I16, 255), None);
    }
}
