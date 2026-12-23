//! The way from pitches to samples (an inverse MDCT), and the slope with which one block
//! passes into the next.

use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_2, TAU};

use crate::{MediaError, grow};

/// A number with a real and an imaginary part.
type Complex = (f32, f32);

fn times((a, b): Complex, (c, d): Complex) -> Complex {
    (a * c - b * d, a * d + b * c)
}

/// What is needed for blocks of one length.
pub struct Transform {
    /// The samples of a block.
    pub length: usize,
    /// The turns in front of and behind the Fourier transform, and those within it.
    around: Vec<Complex>,
    within: Vec<Complex>,
    /// How loud each sample of the first half is, beside a block of the same length.
    pub slope: Vec<f32>,
}

impl Transform {
    /// `length` is a power of two from 64 to 8192.
    pub fn new(length: usize) -> Result<Self, MediaError> {
        let turn = |part: f64| -> Complex { (libm::cos(TAU * part) as f32, -libm::sin(TAU * part) as f32) };
        let quarter = length / 4;
        let mut around = Vec::new();
        grow(&mut around, quarter, (0.0, 0.0))?;
        for (at, around) in around.iter_mut().enumerate() {
            *around = turn((at as f64 + 0.125) / length as f64);
        }
        let mut within = Vec::new();
        grow(&mut within, quarter / 2, (0.0, 0.0))?;
        for (at, within) in within.iter_mut().enumerate() {
            *within = turn(at as f64 / quarter as f64);
        }
        let mut slope = Vec::new();
        grow(&mut slope, length / 2, 0.0)?;
        for (at, slope) in slope.iter_mut().enumerate() {
            let sine = libm::sin((at as f64 + 0.5) / length as f64 * 2.0 * FRAC_PI_2);
            *slope = libm::sin(FRAC_PI_2 * sine * sine) as f32;
        }
        Ok(Self { length, around, within, slope })
    }

    /// Turns the loudness of `length / 2` pitches into `length` samples. `work` has a
    /// quarter as many places.
    ///
    /// The four quarters of the result are two, each there twice: the first one is the
    /// second from behind and the other way up, the last one is the third from behind.
    pub fn samples(&self, pitches: &[f32], work: &mut [Complex], out: &mut [f32]) {
        let quarter = self.length / 4;
        let half = 2 * quarter;
        let shift = usize::BITS - quarter.trailing_zeros();
        for (at, &around) in self.around.iter().enumerate() {
            // In the order the Fourier transform begins with: that of the bits of the place
            // from behind.
            work[at.reverse_bits() >> shift] = times((pitches[2 * at], pitches[half - 1 - 2 * at]), around);
        }
        self.fourier(work);
        for (at, (&value, &around)) in work.iter().zip(&self.around).enumerate() {
            let (real, imaginary) = times(value, around);
            for (place, value) in [(2 * at, imaginary), (half - 1 - 2 * at, -real)] {
                if place < quarter {
                    out[quarter + place] = value;
                    out[quarter - 1 - place] = -value;
                } else {
                    out[quarter + place] = value;
                    out[self.length + quarter - 1 - place] = value;
                }
            }
        }
    }

    /// The Fourier transform of a quarter of the length, in place.
    fn fourier(&self, values: &mut [Complex]) {
        let mut half = 1;
        while half < values.len() {
            let step = self.within.len() / half;
            for block in values.chunks_exact_mut(2 * half) {
                let (lower, upper) = block.split_at_mut(half);
                for ((lower, upper), &turn) in lower.iter_mut().zip(upper).zip(self.within.iter().step_by(step)) {
                    let (a, b) = *lower;
                    let (c, d) = times(*upper, turn);
                    *lower = (a + c, b + d);
                    *upper = (a - c, b - d);
                }
            }
            half *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the transform is, written as the description has it, against the short way.
    #[test]
    fn the_short_way_is_the_long_one() {
        for length in [64, 128, 256, 1024] {
            let transform = Transform::new(length).unwrap();
            let pitches: Vec<f32> = (0..length / 2).map(|at| ((at * at * 7919 + at * 31) % 2001) as f32 / 1000.0 - 1.0).collect();
            let (mut work, mut out) = (vec![(0.0, 0.0); length / 4], vec![0.0; length]);
            transform.samples(&pitches, &mut work, &mut out);
            for (at, &sample) in out.iter().enumerate() {
                let moment = at as f64 + 0.5 + length as f64 / 4.0;
                let exact: f64 = pitches.iter().enumerate().map(|(pitch, &value)| f64::from(value) * (TAU / length as f64 * moment * (pitch as f64 + 0.5)).cos()).sum();
                assert!((f64::from(sample) - exact).abs() < 2e-5 * (length as f64).sqrt(), "{length}, {at}: {sample}, {exact}");
            }
        }
    }

    /// Two blocks beside each other are as loud together as one.
    #[test]
    fn slopes_fit_together() {
        for length in [64, 256, 8192] {
            let slope = Transform::new(length).unwrap().slope;
            for (up, down) in slope.iter().zip(slope.iter().rev()) {
                assert!((up * up + down * down - 1.0).abs() < 1e-6);
            }
            assert!(slope.is_sorted());
        }
    }
}
