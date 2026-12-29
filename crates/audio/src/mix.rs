//! Adds up several sounds, each as loud as it should be.
//!
//! A block of the sum is filled with nothing, every stream that plays is added
//! to it with [`add`], and [`finish`] makes a block for the device out of it,
//! as loud as the whole system should be.
//!
//! Whoever changes the volume from one frame to the next hears a click. So a
//! factor always changes over a whole block, in as many small steps as it has
//! frames: both functions take the factor the last block ended with, and the
//! one this block should end with.

use crate::{Frame, saturated};

/// The sum of several frames: left and right. It is finer than a sample, by
/// [`FINER`], so that what was made quiet is not rounded a second time.
pub type Sum = [i32; 2];

/// How many bits the sum has below those of a sample. 24 bits are taken then,
/// and 256 streams at their loudest fit into the rest. If there are more, the
/// sum stays at the end of its range.
const FINER: u32 = 8;

/// The bits of a [`Gain`] behind the point.
const GAIN_BITS: u32 = 15;

/// How loud something is: a factor between nothing and one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Gain(u16);

impl Gain {
    pub const SILENT: Self = Self(0);
    /// As loud as it came.
    pub const FULL: Self = Self(1 << GAIN_BITS);

    /// So many 32768ths. More than all of them would be louder than the sound
    /// is, which this crate never makes: it counts as [`Gain::FULL`].
    pub const fn new(parts: u16) -> Self {
        if parts < Self::FULL.0 { Self(parts) } else { Self::FULL }
    }

    /// The factor in 32768ths.
    pub const fn parts(self) -> u16 {
        self.0
    }

    /// Both factors, one after the other.
    pub const fn and(self, other: Self) -> Self {
        Self(((self.0 as u32 * other.0 as u32) >> GAIN_BITS) as u16)
    }
}

/// The way from one factor to another over a block: a little further with each
/// frame, and there with the last one.
struct Ramp {
    /// In 32768ths, with 32 more bits behind the point.
    now: i64,
    step: i64,
}

impl Ramp {
    fn new(from: Gain, to: Gain, frames: usize) -> Self {
        let (from, to) = (i64::from(from.0) << 32, i64::from(to.0) << 32);
        Self {
            // Half of a 32768th more, so that cutting off rounds.
            now: from + (1 << 31),
            step: (to - from) / frames.max(1) as i64,
        }
    }

    /// The factor of the next frame, in 32768ths.
    fn next(&mut self) -> i32 {
        self.now += self.step;
        (self.now >> 32) as i32
    }
}

/// Adds a stream to the sum. If it has fewer frames than the sum, because it
/// ran dry, nothing is added to the rest; the factor has then reached `to` with
/// its last frame.
pub fn add(sum: &mut [Sum], frames: &[Frame], from: Gain, to: Gain) {
    const HALF: i32 = 1 << (GAIN_BITS - FINER - 1);
    let mut ramp = Ramp::new(from, to, frames.len().min(sum.len()));
    for (sum, frame) in sum.iter_mut().zip(frames) {
        let gain = ramp.next();
        for (sum, &sample) in sum.iter_mut().zip(frame) {
            *sum = sum.saturating_add((i32::from(sample) * gain + HALF) >> (GAIN_BITS - FINER));
        }
    }
}

/// Makes the frames for the device out of the sum. What is louder than a
/// sample can be stays at the end of the range.
pub fn finish(sum: &[Sum], out: &mut [Frame], from: Gain, to: Gain) {
    const HALF: i64 = 1 << (GAIN_BITS + FINER - 1);
    let mut ramp = Ramp::new(from, to, sum.len().min(out.len()));
    for (sum, frame) in sum.iter().zip(out) {
        let gain = i64::from(ramp.next());
        for (&sum, sample) in sum.iter().zip(frame) {
            *sample = saturated((i64::from(sum) * gain + HALF) >> (GAIN_BITS + FINER));
        }
    }
}

/// The middle of left and right on both sides, for a loudspeaker that plays only one of
/// them.
pub const fn middle([left, right]: Frame) -> Frame {
    // Half of the sum of two samples is one.
    let middle = ((left as i32 + right as i32) / 2) as i16;
    [middle, middle]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers that look random and are the same in every run.
    fn noise(seed: u32) -> impl FnMut() -> u32 {
        let mut state = seed;
        move || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state >> 16
        }
    }

    fn mixed(streams: &[(Vec<Frame>, Gain)], whole: Gain) -> Vec<Frame> {
        let frames = streams.iter().map(|(frames, _)| frames.len()).max().unwrap_or(0);
        let mut sum = vec![[0, 0]; frames];
        for (frames, gain) in streams {
            add(&mut sum, frames, *gain, *gain);
        }
        let mut out = vec![[0, 0]; frames];
        finish(&sum, &mut out, whole, whole);
        out
    }

    #[test]
    fn one_loudspeaker_for_both_sides() {
        assert_eq!(middle([1_000, -200]), [400, 400]);
        assert_eq!(middle([i16::MIN; 2]), [i16::MIN; 2]);
        assert_eq!(middle([i16::MAX; 2]), [i16::MAX; 2]);
        assert_eq!(middle([i16::MAX, i16::MIN]), [0, 0]);
    }

    #[test]
    fn at_full_level_everything_stays_as_it_is() {
        let frames: Vec<Frame> = (i16::MIN..=i16::MAX).map(|sample| [sample, !sample]).collect();
        assert_eq!(mixed(&[(frames.clone(), Gain::FULL)], Gain::FULL), frames);
        assert_eq!(mixed(&[(frames.clone(), Gain::SILENT)], Gain::FULL), vec![[0, 0]; frames.len()]);
        assert_eq!(mixed(&[(frames.clone(), Gain::FULL)], Gain::SILENT), vec![[0, 0]; frames.len()]);
    }

    /// Up to 32 streams, each with a level of its own, against the sum in
    /// floating point: never further away than rounding once explains, and the
    /// 512th of a sample that each stream may be off.
    #[test]
    fn the_sum_is_the_exact_one() {
        let mut next = noise(1);
        for streams in 1..=32 {
            let mut gain = || Gain::new((next() % 32769) as u16);
            let whole = gain();
            let gains: Vec<Gain> = (0..streams).map(|_| gain()).collect();
            let sounds: Vec<(Vec<Frame>, Gain)> =
                gains.iter().map(|&gain| ((0..480).map(|_| [next() as i16, next() as i16]).collect(), gain)).collect();
            let out = mixed(&sounds, whole);
            for (at, frame) in out.iter().enumerate() {
                for side in 0..2 {
                    let part = |gain: Gain| f64::from(gain.parts()) / 32768.0;
                    let sum: f64 = sounds.iter().map(|(frames, gain)| f64::from(frames[at][side]) * part(*gain)).sum();
                    let exact = (sum * part(whole)).clamp(-32768.0, 32767.0);
                    let off = (f64::from(frame[side]) - exact).abs();
                    assert!(off <= 0.5 + f64::from(streams) / 512.0, "{streams} streams: {exact} became {}", frame[side]);
                }
            }
        }
    }

    #[test]
    fn what_is_too_loud_stays_at_the_end_of_the_range() {
        let loud = |sample: i16| (vec![[sample, -sample]; 4], Gain::FULL);
        assert_eq!(mixed(&[loud(30000), loud(30000)], Gain::FULL), [[32767, -32768]; 4]);
        // The sum is more than a sample can be, the result is not.
        assert_eq!(mixed(&[loud(30000), loud(30000)], Gain::new(8192)), [[15000, -15000]; 4]);
        // More streams than fit: at the end of the range, and no panic.
        let many: Vec<_> = (0..300).map(|_| (vec![[i16::MIN, i16::MAX]; 2], Gain::FULL)).collect();
        assert_eq!(mixed(&many, Gain::FULL), [[i16::MIN, i16::MAX]; 2]);
        assert_eq!(mixed(&many[..256], Gain::new(128)), [[-32768, 32767]; 2]);
    }

    #[test]
    fn a_level_changes_in_steps_nobody_hears() {
        let gains = [0, 1, 104, 500, 16384, 32767, 32768].map(Gain::new);
        for from in gains {
            for to in gains {
                for frames in [1, 2, 7, 441, 480, 48_000] {
                    let mut ramp = Ramp::new(from, to, frames);
                    let steps: Vec<i32> = (0..frames).map(|_| ramp.next()).collect();
                    assert_eq!(*steps.last().unwrap(), i32::from(to.parts()));
                    let whole = i32::from(to.parts()) - i32::from(from.parts());
                    // Each step has its share of the way, rounded.
                    let most = whole.unsigned_abs().div_ceil(frames as u32);
                    let mut before = i32::from(from.parts());
                    for &now in &steps {
                        assert!((now - before).unsigned_abs() <= most && (now - before) * whole.signum() >= 0);
                        before = now;
                    }
                }
            }
        }
    }

    /// The same as it is heard: a loud constant that fades in and out again over
    /// two blocks, in both functions.
    #[test]
    fn no_block_begins_with_a_click() {
        let frames = [[32767, -32767]; 480];
        let mut heard = vec![[0, 0]];
        for (from, to) in [(Gain::SILENT, Gain::FULL), (Gain::FULL, Gain::FULL), (Gain::FULL, Gain::SILENT)] {
            let (mut sum, mut out) = ([[0, 0]; 480], [[0, 0]; 480]);
            add(&mut sum, &frames, from, to);
            finish(&sum, &mut out, Gain::FULL, Gain::FULL);
            let by_stream = out;
            sum.fill([0, 0]);
            add(&mut sum, &frames, Gain::FULL, Gain::FULL);
            finish(&sum, &mut out, from, to);
            assert_eq!(out, by_stream);
            heard.extend(out);
        }
        assert_eq!((heard[480], heard[960], heard[1440]), ([32767, -32767], [32767, -32767], [0, 0]));
        assert!(heard.windows(2).all(|pair| (i32::from(pair[0][0]) - i32::from(pair[1][0])).abs() <= 32768 / 480 + 1));
    }

    #[test]
    fn a_stream_that_ran_dry_ends_early() {
        let mut sum = [[256, 0]; 4];
        add(&mut sum, &[[2, 4], [2, 4]], Gain::SILENT, Gain::FULL);
        assert_eq!(sum, [[512, 512], [768, 1024], [256, 0], [256, 0]]);
        add(&mut sum, &[], Gain::SILENT, Gain::FULL);
        add(&mut [], &[[1, 1]], Gain::SILENT, Gain::FULL);
        finish(&[], &mut [[1, 1]], Gain::FULL, Gain::FULL);
        assert_eq!(sum, [[512, 512], [768, 1024], [256, 0], [256, 0]]);
        assert_eq!(Gain::new(u16::MAX), Gain::FULL);
    }
}
