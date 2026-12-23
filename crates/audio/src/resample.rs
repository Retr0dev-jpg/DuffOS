//! Makes one rate out of another: 48,000 frames a second out of the 44,100 a
//! piece of music has, for example.
//!
//! The frames of a sound are points on a smooth line, and there is only one
//! line through them without tones above half of the rate. A frame at another
//! time is read off that line. It is the sum of all frames there are, each
//! times a factor that depends on how far away it is: `sin(πx)/(πx)`. The factors
//! become small only slowly, so they are faded out with a window (Kaiser's,
//! with β = 8) and end eight frames to each side: sixteen frames make one.
//!
//! The factors are in a table with 128 places from one frame to the next. What
//! is between two places is on the straight line between them. Without that,
//! 44,100 to 48,000 would hiss: -50 dB instead of -80 for a tone of 10 kHz.
//!
//! If the new rate is the lower one, tones above half of it must go first, or
//! they come back as others that were never played. Then the factors are
//! spread over so many more frames that eight of the *new* ones lie on each
//! side.
//!
//! Sixteen frames are few. Tones up to a third of the slower rate (14.7 kHz of
//! 44.1) are right: what is wrong with them is 80 dB below them, a few dB more
//! or less by the rates. Above that they become quieter: by 0.6 dB at 0.4 of the
//! rate (17.6 kHz), and by 3 at 0.45. Few people hear anything there.

use alloc::vec::Vec;

use crate::{Frame, SILENCE, saturated};

/// The slowest and the fastest rate that can be made into another. The number
/// comes out of files. It decides how many frames are looked at for a new one,
/// so it needs an end.
pub const LEAST_RATE: u32 = 4_000;
pub const MOST_RATE: u32 = 384_000;

/// How many frames on each side have a part in a new one.
const SIDE: usize = 8;

/// How many places the table has from one frame to the next.
const PHASES: usize = 128;

/// The factors by their distance, in 32768ths; the table has only one side,
/// because the other one is the same. The tests make it again.
const FACTORS: [i16; SIDE * PHASES + 1] = [
    31785, 31782, 31772, 31757, 31735, 31707, 31673, 31633, 31586, 31533, 31474, 31409, 31338,
    31261, 31178, 31089, 30994, 30892, 30785, 30673, 30554, 30429, 30299, 30163, 30022, 29875,
    29722, 29564, 29400, 29231, 29057, 28878, 28693, 28504, 28309, 28109, 27905, 27695, 27481,
    27263, 27039, 26811, 26579, 26343, 26102, 25857, 25608, 25355, 25098, 24837, 24572, 24304,
    24033, 23758, 23479, 23198, 22913, 22625, 22335, 22041, 21745, 21446, 21145, 20841, 20535,
    20227, 19916, 19604, 19290, 18974, 18656, 18337, 18016, 17694, 17371, 17046, 16721, 16394,
    16067, 15739, 15411, 15082, 14753, 14423, 14094, 13764, 13434, 13105, 12775, 12447, 12118,
    11790, 11463, 11137, 10811, 10487, 10163, 9841, 9520, 9201, 8883, 8566, 8251, 7938, 7627, 7318,
    7010, 6705, 6402, 6102, 5803, 5507, 5214, 4923, 4635, 4350, 4068, 3788, 3512, 3238, 2968, 2701,
    2437, 2176, 1919, 1666, 1415, 1169, 926, 686, 451, 219, -9, -234, -454, -670, -883, -1091,
    -1295, -1495, -1691, -1883, -2071, -2255, -2434, -2609, -2780, -2946, -3108, -3266, -3419,
    -3568, -3713, -3853, -3989, -4121, -4248, -4371, -4489, -4603, -4713, -4818, -4919, -5015,
    -5107, -5195, -5279, -5358, -5433, -5504, -5570, -5633, -5691, -5745, -5795, -5840, -5882,
    -5920, -5953, -5983, -6009, -6031, -6049, -6063, -6074, -6081, -6084, -6084, -6080, -6072,
    -6061, -6047, -6029, -6008, -5984, -5957, -5926, -5892, -5856, -5816, -5773, -5728, -5680,
    -5629, -5575, -5519, -5460, -5399, -5336, -5270, -5201, -5131, -5059, -4984, -4907, -4829,
    -4748, -4666, -4582, -4497, -4410, -4321, -4231, -4139, -4046, -3952, -3857, -3760, -3663,
    -3564, -3465, -3365, -3264, -3162, -3060, -2957, -2853, -2749, -2645, -2540, -2435, -2330,
    -2225, -2120, -2015, -1909, -1804, -1699, -1594, -1490, -1386, -1282, -1179, -1076, -973, -872,
    -771, -670, -571, -472, -374, -277, -181, -86, 8, 101, 192, 283, 373, 461, 548, 633, 718, 801,
    882, 962, 1041, 1118, 1194, 1268, 1340, 1411, 1480, 1548, 1613, 1678, 1740, 1801, 1860, 1917,
    1973, 2026, 2078, 2128, 2177, 2223, 2268, 2311, 2352, 2391, 2428, 2464, 2497, 2529, 2559, 2587,
    2613, 2637, 2660, 2681, 2699, 2717, 2732, 2745, 2757, 2767, 2775, 2782, 2787, 2790, 2791, 2791,
    2789, 2785, 2780, 2773, 2765, 2755, 2744, 2731, 2716, 2701, 2683, 2665, 2645, 2623, 2600, 2576,
    2551, 2525, 2497, 2468, 2438, 2407, 2375, 2341, 2307, 2272, 2235, 2198, 2160, 2121, 2081, 2040,
    1999, 1957, 1914, 1871, 1826, 1782, 1736, 1691, 1644, 1597, 1550, 1502, 1454, 1406, 1357, 1308,
    1259, 1210, 1160, 1111, 1061, 1011, 961, 911, 861, 811, 761, 711, 662, 612, 563, 514, 465, 416,
    368, 320, 272, 225, 178, 131, 85, 40, -6, -50, -94, -138, -181, -223, -265, -306, -347, -387,
    -426, -464, -502, -539, -576, -611, -646, -680, -714, -746, -778, -809, -839, -868, -896, -924,
    -950, -976, -1001, -1025, -1048, -1070, -1091, -1112, -1131, -1150, -1168, -1185, -1201, -1216,
    -1230, -1243, -1255, -1267, -1277, -1287, -1296, -1304, -1311, -1317, -1322, -1327, -1330,
    -1333, -1335, -1336, -1336, -1336, -1335, -1333, -1330, -1326, -1322, -1316, -1311, -1304,
    -1297, -1289, -1280, -1271, -1261, -1250, -1239, -1227, -1214, -1201, -1187, -1173, -1158,
    -1143, -1127, -1111, -1094, -1077, -1059, -1041, -1023, -1004, -985, -965, -945, -924, -904,
    -883, -862, -840, -818, -796, -774, -751, -729, -706, -683, -660, -637, -613, -590, -567, -543,
    -519, -496, -472, -448, -425, -401, -378, -354, -331, -307, -284, -261, -238, -215, -192, -170,
    -147, -125, -103, -81, -60, -39, -17, 3, 24, 44, 64, 84, 104, 123, 142, 160, 178, 196, 214, 231,
    248, 264, 280, 296, 311, 326, 341, 355, 369, 382, 395, 407, 420, 431, 443, 453, 464, 474, 484,
    493, 502, 510, 518, 525, 533, 539, 546, 551, 557, 562, 566, 571, 574, 578, 581, 583, 586, 587,
    589, 590, 591, 591, 591, 590, 590, 588, 587, 585, 583, 580, 578, 575, 571, 567, 563, 559, 554,
    549, 544, 539, 533, 527, 521, 514, 508, 501, 494, 486, 479, 471, 463, 455, 447, 438, 430, 421,
    412, 403, 394, 385, 375, 366, 356, 347, 337, 327, 317, 307, 297, 287, 277, 267, 257, 247, 237,
    227, 217, 206, 196, 186, 176, 166, 156, 146, 136, 127, 117, 107, 98, 88, 79, 69, 60, 51, 42, 33,
    24, 15, 7, -2, -10, -18, -26, -34, -42, -50, -57, -65, -72, -79, -86, -93, -99, -106, -112,
    -118, -124, -129, -135, -140, -146, -151, -156, -160, -165, -169, -173, -177, -181, -185, -188,
    -192, -195, -198, -200, -203, -205, -208, -210, -212, -213, -215, -217, -218, -219, -220, -221,
    -221, -222, -222, -222, -222, -222, -222, -222, -221, -220, -220, -219, -218, -216, -215, -214,
    -212, -211, -209, -207, -205, -203, -201, -199, -196, -194, -191, -189, -186, -183, -180, -177,
    -175, -172, -168, -165, -162, -159, -156, -152, -149, -145, -142, -139, -135, -131, -128, -124,
    -121, -117, -113, -110, -106, -103, -99, -95, -92, -88, -84, -81, -77, -73, -70, -66, -63, -59,
    -56, -52, -49, -45, -42, -39, -35, -32, -29, -26, -23, -20, -17, -14, -11, -8, -5, -2, 1, 3, 6,
    9, 11, 14, 16, 18, 21, 23, 25, 27, 29, 31, 33, 35, 37, 39, 40, 42, 43, 45, 46, 48, 49, 50, 51,
    53, 54, 55, 56, 57, 57, 58, 59, 60, 60, 61, 61, 62, 62, 62, 63, 63, 63, 63, 63, 63, 63, 63, 63,
    63, 63, 63, 62, 62, 62, 61, 61, 61, 60, 60, 59, 58, 58, 57, 57, 56, 55, 54, 54, 53, 52, 51, 50,
    50, 49, 48, 47, 46, 45, 44, 43, 42, 41, 40, 39, 38, 37, 36, 35, 34, 33, 32, 31, 30, 29, 28, 27,
    26, 26, 25, 24, 23, 22, 21, 20, 19, 18, 17, 16, 15, 14, 13, 13, 12, 11, 10, 9, 9, 8, 7, 6, 6, 5,
    4, 4, 3, 2, 2, 1, 0, 0, -1, -1, -2, -2, -3, -3, -4, -4, -5, -5, -5, -6, -6, -6, -7, -7, -7, -8,
    -8, -8, -8, -9, -9, -9, -9, -9, -9, -10, -10, -10, -10, -10, -10, -10, -10, -10, -10, -10, -10,
    -10, -10, -10, -10, -10, -10, -10, -10, -10, -10, -10, -9, -9, -9, -9, -9, -9, -9, -9, -8, -8,
    -8, -8, -8, -8, -8, -7, -7, -7, -7, -7, -7, -6, -6, -6, -6, -6, -6, -5, -5, -5, -5, -5, -5, -4,
    -4, -4, -4, -4, -4, -3, -3, -3, -3, -3, -3, -3, -2, -2, -2, -2,
];

/// Where the table ends, as a [`Resampler::place`].
const END: u64 = ((SIDE * PHASES) as u64) << PLACE_BITS;

/// The bits of a place in the table behind the point.
const PLACE_BITS: u32 = 32;

/// The bits of the part of a step between two places, for the line between them.
const PART_BITS: u32 = 15;

/// The bits of [`Resampler::spread`] behind the point.
const SPREAD_BITS: u32 = 24;

/// Changes the rate of a sound that comes in pieces.
///
/// Nothing is rounded in where a new frame lies: after a year, exactly as many
/// frames have come out as have to.
pub struct Resampler {
    /// Both rates, without what divides both: 147 and 160 for 44,100 to 48,000.
    from: u32,
    to: u32,
    /// Where the next frame is: so many `to`ths of a frame behind the last of
    /// the first `side` frames in `kept`.
    behind: u32,
    /// How many frames on each side are looked at.
    side: usize,
    /// How far a `to`th of a frame goes in the table.
    place: u64,
    /// What the factors have to be divided by if they are spread, as a factor.
    spread: i64,
    /// What came in and is still needed.
    kept: Vec<Frame>,
}

impl Resampler {
    /// `None` if a rate is not between [`LEAST_RATE`] and [`MOST_RATE`].
    pub fn new(from: u32, to: u32) -> Option<Self> {
        let rates = LEAST_RATE..=MOST_RATE;
        if !rates.contains(&from) || !rates.contains(&to) {
            return None;
        }
        let common = greatest_common_divisor(from, to);
        let (from, to) = (from / common, to / common);
        let slower = from.max(to);
        let mut new = Self {
            from,
            to,
            behind: 0,
            side: (SIDE * slower as usize).div_ceil(to as usize),
            place: ((PHASES as u64) << PLACE_BITS) / u64::from(slower),
            spread: (i64::from(to) << SPREAD_BITS) / i64::from(slower),
            kept: Vec::new(),
        };
        new.start();
        Some(new)
    }

    /// Before the first frame there was silence.
    fn start(&mut self) {
        self.behind = 0;
        self.kept.clear();
        self.kept.resize(self.side - 1, SILENCE);
    }

    /// Takes the next frames, and adds to `out` what can be made of them. The
    /// last few wait for those that come after them.
    pub fn push(&mut self, frames: &[Frame], out: &mut Vec<Frame>) {
        if self.from == self.to {
            out.extend_from_slice(frames);
            return;
        }
        self.kept.extend_from_slice(frames);
        out.reserve((frames.len() as u64 * u64::from(self.to) / u64::from(self.from)) as usize + 1);
        let mut first = 0;
        while let Some(near) = self.kept.get(first..first + 2 * self.side) {
            out.push(self.between(near));
            self.behind += self.from;
            first += (self.behind / self.to) as usize;
            self.behind %= self.to;
        }
        self.kept.drain(..first);
    }

    /// The sound ends here: adds what is still to come. If frames follow, they
    /// are the beginning of another sound.
    pub fn finish(&mut self, out: &mut Vec<Frame>) {
        if self.from != self.to {
            let silence = [SILENCE; 64];
            let mut missing = self.side;
            while missing > 0 {
                let now = missing.min(silence.len());
                self.push(&silence[..now], out);
                missing -= now;
            }
            self.start();
        }
    }

    /// The new frame, out of those around it.
    fn between(&self, near: &[Frame]) -> Frame {
        let (before, after) = near.split_at(self.side);
        let step = u64::from(self.to) * self.place;
        let mut sum = [0i64; 2];
        add_side(&mut sum, before.iter().rev(), u64::from(self.behind) * self.place, step);
        add_side(&mut sum, after.iter(), u64::from(self.to - self.behind) * self.place, step);
        sum.map(|sum| {
            const BITS: u32 = PART_BITS + SPREAD_BITS;
            saturated(((sum >> PART_BITS) * self.spread + (1 << (BITS - 1))) >> BITS)
        })
    }
}

/// Adds up the frames on one side, from the near one outwards. `place` is where
/// the factor of the nearest is in the table, and `step` how far it is to the
/// next. The sum has [`PART_BITS`] twice behind the point.
fn add_side<'a>(sum: &mut [i64; 2], frames: impl Iterator<Item = &'a Frame>, mut place: u64, step: u64) {
    for frame in frames {
        if place >= END {
            return;
        }
        let at = (place >> PLACE_BITS) as usize;
        let part = (place >> (PLACE_BITS - PART_BITS)) as i64 & ((1 << PART_BITS) - 1);
        let (here, next) = (i64::from(FACTORS[at]), i64::from(FACTORS[at + 1]));
        let factor = (here << PART_BITS) + (next - here) * part;
        for (sum, &sample) in sum.iter_mut().zip(frame) {
            *sum += i64::from(sample) * factor;
        }
        place += step;
    }
}

fn greatest_common_divisor(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    /// The rates files and devices have (the first eleven are those a codec of
    /// Intel HD Audio can name).
    const RATES: [u32; 13] =
        [8_000, 11_025, 16_000, 22_050, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 12_000, 24_000];

    /// What Kaiser's window is made of: the Bessel function I0.
    fn bessel(x: f64) -> f64 {
        let (mut term, mut sum) = (1.0, 1.0);
        for number in 1..60 {
            term *= (x / 2.0 / f64::from(number)).powi(2);
            sum += term;
        }
        sum
    }

    /// The factor for a distance in frames, before it is rounded. It goes on
    /// up to 0.97 of half of the rate.
    fn factor(distance: f64) -> f64 {
        const UP_TO: f64 = 0.97;
        let x = PI * UP_TO * distance;
        let sinc = if distance == 0.0 { 1.0 } else { x.sin() / x };
        let inside = (1.0 - (distance / SIDE as f64).powi(2)).max(0.0);
        UP_TO * sinc * bessel(8.0 * inside.sqrt()) / bessel(8.0)
    }

    #[test]
    fn the_table_is_a_sine_that_fades_out() {
        for (place, &value) in FACTORS.iter().enumerate() {
            let exact = 32768.0 * factor(place as f64 / PHASES as f64);
            assert_eq!(f64::from(value), exact.round(), "{place}");
        }
    }

    fn resampled(from: u32, to: u32, frames: &[Frame]) -> Vec<Frame> {
        let mut resampler = Resampler::new(from, to).unwrap();
        let mut out = Vec::new();
        resampler.push(frames, &mut out);
        resampler.finish(&mut out);
        out
    }

    /// A tone on the left, and its quarter of a swing later on the right.
    fn tone(rate: u32, frequency: f64, size: f64, frames: usize) -> Vec<Frame> {
        let at = |number: usize| 2.0 * PI * frequency * number as f64 / f64::from(rate);
        (0..frames).map(|number| [at(number).sin(), at(number).cos()].map(|sample| (size * sample).round() as i16)).collect()
    }

    /// How much of a tone is in a sound: its size.
    fn share(sound: &[Frame], rate: u32, frequency: f64) -> f64 {
        let mut sum = [0.0, 0.0];
        for (number, frame) in sound.iter().enumerate() {
            let at = 2.0 * PI * frequency * number as f64 / f64::from(rate);
            sum[0] += f64::from(frame[0]) * at.sin();
            sum[1] += f64::from(frame[0]) * at.cos();
        }
        sum[0].hypot(sum[1]) * 2.0 / sound.len() as f64
    }

    fn decibels(of: f64, to: f64) -> f64 {
        20.0 * (of / to).max(1e-9).log10()
    }

    /// The error of a tone after its rate was changed, in decibels below it:
    /// what is between each frame and the exact one, all together. And the same
    /// without what is only a change of the level.
    fn errors(from: u32, to: u32, frequency: f64) -> (f64, f64, f64) {
        const SIZE: f64 = 16384.0;
        let frames = (from as usize / 10).max(2000);
        let out = resampled(from, to, &tone(from, frequency, SIZE, frames));
        let exact = |number: usize| SIZE * (2.0 * PI * frequency * number as f64 / f64::from(to)).sin();
        // Not at the ends, where silence meets the tone.
        let middle = || (out.len() / 8..out.len() * 7 / 8).map(|number| (f64::from(out[number][0]), exact(number)));
        let power: f64 = middle().map(|(_, exact)| exact * exact).sum();
        let level = middle().map(|(is, exact)| is * exact).sum::<f64>() / power;
        let error = |level: f64| middle().map(|(is, exact)| (is - level * exact).powi(2)).sum::<f64>();
        (10.0 * (error(1.0) / power).log10(), 10.0 * (error(level) / power).log10(), decibels(level.abs(), 1.0))
    }

    /// Every rate into every other one. Tones by their share of the slower of
    /// both rates; what is allowed is what the head of this file promises.
    #[test]
    fn tones_stay_what_they_are() {
        for from in RATES {
            for to in RATES.into_iter().filter(|&to| to != from) {
                for (share, most, level) in [
                    (0.02, -80.0, 0.002),
                    (0.1, -84.0, 0.002),
                    (0.2, -77.0, 0.002),
                    (0.3, -81.0, 0.002),
                    (1.0 / 3.0, -64.0, 0.006),
                    (0.4, -24.0, 0.6),
                ] {
                    let (error, _, change) = errors(from, to, share * f64::from(from.min(to)));
                    assert!(error <= most && change.abs() <= level, "{from} to {to}, {share}: {error:.1} dB, level {change:.3} dB");
                }
            }
        }
    }

    /// The numbers for the documents: `cargo test -p duffos-audio errors_of -- --ignored --nocapture`.
    #[test]
    #[ignore = "prints a table and checks nothing"]
    fn errors_of_the_rates_in_use() {
        for (from, to) in [(44_100, 48_000), (48_000, 44_100)] {
            for frequency in [100.0, 1_000.0, 5_000.0, 10_000.0, 14_000.0, 15_000.0, 16_000.0, 17_000.0, 18_000.0, 20_000.0] {
                let (error, rest, level) = errors(from, to, frequency);
                println!("{from} to {to}, {frequency:5} Hz: {error:6.1} dB, {rest:6.1} dB besides the level, level {level:5.2} dB");
            }
        }
        for share in [0.02, 0.1, 0.2, 0.3, 1.0 / 3.0, 0.36, 0.4, 0.45] {
            let mut all = Vec::new();
            for from in RATES {
                for to in RATES.into_iter().filter(|&to| to != from) {
                    all.push((errors(from, to, share * f64::from(from.min(to))).0, from, to));
                }
            }
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            println!("{share:.3} of the slower rate: from {:?} to {:?}", all[0], all[all.len() - 1]);
        }
    }

    /// 1 kHz of a piece of music: the pitch, and the tones that mirror it at
    /// the old rate and come back below the new one.
    #[test]
    fn what_mirrors_is_not_heard() {
        let out = resampled(44_100, 48_000, &tone(44_100, 1_000.0, 16384.0, 44_100));
        assert_eq!(out.len(), 48_000);
        assert!(decibels(share(&out, 48_000, 1_000.0), 16384.0).abs() < 0.001);
        for number in 1..5 {
            for mirror in [44_100.0 * f64::from(number) - 1_000.0, 44_100.0 * f64::from(number) + 1_000.0] {
                let folded = (mirror - 48_000.0 * (mirror / 48_000.0).round()).abs();
                let loud = decibels(share(&out, 48_000, folded), 16384.0);
                assert!(loud < -90.0, "{mirror} Hz at {folded}: {loud:.1} dB");
            }
        }
        // The pitch: how often it goes up through zero in a second.
        let ups = out.windows(2).filter(|pair| pair[0][0] < 0 && pair[1][0] >= 0).count();
        assert!((999..=1000).contains(&ups), "{ups}");
    }

    /// Tones that the new rate cannot hold are gone and not something else.
    #[test]
    fn what_does_not_fit_is_gone() {
        for (from, to) in [(96_000, 48_000), (192_000, 44_100), (44_100, 8_000), (48_000, 11_025), (192_000, 8_000)] {
            for part in [0.7, 0.8, 1.0, 1.3] {
                let frequency = part * f64::from(to);
                if frequency >= f64::from(from) / 2.0 {
                    continue;
                }
                let out = resampled(from, to, &tone(from, frequency, 16384.0, from as usize / 4));
                let middle = &out[out.len() / 8..out.len() * 7 / 8];
                let loudest = middle.iter().flatten().map(|sample| sample.unsigned_abs()).max().unwrap();
                assert!(loudest <= 3, "{from} to {to}, {frequency} Hz: {loudest}");
            }
        }
    }

    /// The same, computed without a table and frame by frame from the start.
    fn slowly(from: u32, to: u32, frames: &[Frame], number: usize) -> [f64; 2] {
        let at = number as f64 * f64::from(from) / f64::from(to);
        let spread = (f64::from(to) / f64::from(from)).min(1.0);
        let mut sum = [0.0, 0.0];
        for (place, frame) in frames.iter().enumerate() {
            let distance = (place as f64 - at).abs() * spread;
            if distance < SIDE as f64 {
                for side in 0..2 {
                    sum[side] += f64::from(frame[side]) * factor(distance) * spread;
                }
            }
        }
        sum.map(|sum| sum.clamp(-32768.0, 32767.0))
    }

    fn noise(frames: usize) -> Vec<Frame> {
        let mut state = 7u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 16) as i16
        };
        (0..frames).map(|_| [next(), next()]).collect()
    }

    #[test]
    fn every_frame_is_near_the_exact_one() {
        let frames = noise(300);
        for from in RATES.into_iter().chain([LEAST_RATE, 44_056, 96_001]) {
            for to in RATES.into_iter().chain([LEAST_RATE, 47_952]).filter(|&to| to != from) {
                let out = resampled(from, to, &frames);
                assert_eq!(out.len() as u64, (300 * u64::from(to)).div_ceil(from.into()), "{from} to {to}");
                for number in (0..out.len()).step_by(1 + out.len() / 40) {
                    let exact = slowly(from, to, &frames, number);
                    for side in 0..2 {
                        let off = (f64::from(out[number][side]) - exact[side]).abs();
                        // Of noise that is as loud as can be. The factors are
                        // rounded, and their line is drawn with a ruler.
                        assert!(off <= 6.0, "{from} to {to}, frame {number}: {:.1} was {}", exact[side], out[number][side]);
                    }
                }
            }
        }
    }

    #[test]
    fn the_pieces_a_sound_comes_in_make_no_difference() {
        let frames = noise(5000);
        const PAIRS: [(u32, u32); 6] =
            [(44_100, 48_000), (48_000, 44_100), (8_000, 48_000), (192_000, 11_025), (48_000, 48_000), (384_000, 4_000)];
        for (from, to) in PAIRS {
            let whole = resampled(from, to, &frames);
            let (mut resampler, mut out) = (Resampler::new(from, to).unwrap(), Vec::new());
            let (mut rest, mut length) = (&frames[..], 0);
            while !rest.is_empty() {
                let (now, later) = rest.split_at(length.min(rest.len()));
                resampler.push(now, &mut out);
                assert!(resampler.kept.len() < 3 * resampler.side, "{from} to {to}");
                rest = later;
                length = (length * 7 + 1) % 300;
            }
            resampler.finish(&mut out);
            assert_eq!(out, whole, "{from} to {to}");
            // The next sound begins as if there had been none before.
            out.clear();
            resampler.push(&frames, &mut out);
            resampler.finish(&mut out);
            assert_eq!(out, whole, "{from} to {to}, again");
        }
    }

    /// Ten minutes of 44,100 are ten minutes of 48,000, to the frame.
    #[test]
    fn a_long_sound_stays_as_long() {
        let (mut resampler, mut out) = (Resampler::new(44_100, 48_000).unwrap(), Vec::new());
        let block = [SILENCE; 441];
        let mut made = 0;
        for number in 1..=60_000u64 {
            resampler.push(&block, &mut out);
            made += out.len() as u64;
            out.clear();
            // Eight frames wait for what comes behind them.
            assert_eq!(made, ((number * 441 - 8) * 160).div_ceil(147), "{number}");
        }
    }

    #[test]
    fn a_level_stays_where_it_is() {
        for from in RATES {
            for to in RATES.into_iter().filter(|&to| to != from) {
                let out = resampled(from, to, &[[30000, -30000]; 2000]);
                for frame in &out[out.len() / 8..out.len() * 7 / 8] {
                    assert!((frame[0] - 30000).abs() <= 6 && (frame[1] + 30000).abs() <= 6, "{from} to {to}: {frame:?}");
                }
            }
        }
    }

    /// The loudest there can be, up and down at every distance: the result
    /// would be far outside of a sample, and the sums become as large as they
    /// ever do.
    #[test]
    fn nothing_overflows() {
        for (from, to) in [(MOST_RATE, LEAST_RATE), (LEAST_RATE, MOST_RATE), (44_100, 48_000), (383_999, 4_001), (4_001, 383_999)] {
            for length in [1, 2, 3, 48, 96, 97, 200] {
                let frames: Vec<Frame> =
                    (0..4000).map(|at| if at / length % 2 == 0 { [i16::MIN, i16::MAX] } else { [i16::MAX, i16::MIN] }).collect();
                let out = resampled(from, to, &frames);
                assert!(!out.is_empty());
            }
        }
    }

    #[test]
    fn rates_that_no_sound_has() {
        for rate in [0, 1, LEAST_RATE - 1, MOST_RATE + 1, u32::MAX] {
            assert!(Resampler::new(rate, RATES[0]).is_none() && Resampler::new(RATES[0], rate).is_none());
        }
        assert!(resampled(44_100, 48_000, &[]).is_empty());
        assert_eq!(resampled(48_000, 48_000, &[[1, 2]]), [[1, 2]]);
    }
}
