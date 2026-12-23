//! From a volume in percent to a factor.
//!
//! An ear hears the same step where the power grows by the same factor, not by
//! the same amount. So the percents are steps of the same number of decibels:
//! 100 % is the sound as it is, 1 % is 50 decibels below it, which is just to
//! be heard in a quiet room, and 0 % is nothing at all.

use crate::mix::Gain;

/// How far below the full level 1 % is, in hundredths of a decibel.
const RANGE: i32 = 5000;

/// The factors of 0 to 100 %, in 32768ths. The tests make the table again.
const GAINS: [u16; 101] = [
    0, 104, 110, 116, 123, 131, 139, 147, 156, 165, 175, 185, 196, 208, 221, 234, 248, 263, 278,
    295, 313, 332, 351, 372, 395, 418, 443, 470, 498, 528, 559, 593, 628, 666, 706, 748, 793, 841,
    891, 944, 1001, 1061, 1124, 1191, 1263, 1338, 1418, 1503, 1593, 1689, 1790, 1897, 2011, 2131,
    2259, 2394, 2537, 2689, 2850, 3021, 3201, 3393, 3596, 3812, 4040, 4282, 4538, 4810, 5098, 5403,
    5726, 6069, 6432, 6818, 7226, 7658, 8117, 8603, 9118, 9664, 10242, 10856, 11505, 12194, 12924,
    13698, 14518, 15387, 16309, 17285, 18320, 19417, 20579, 21811, 23117, 24501, 25968, 27523,
    29171, 30917, 32768,
];

/// The factor for a volume. More than 100 % does not exist and counts as it.
pub fn gain(percent: u8) -> Gain {
    let parts = GAINS.get(usize::from(percent)).copied();
    parts.map_or(Gain::FULL, Gain::new)
}

/// How far below the full level a volume is, in hundredths of a decibel: 0 at
/// 100 %, -5000 at 1 %. `None` at 0 %, which has no decibels. For amplifiers in
/// the hardware, whose steps are counted in decibels.
pub fn hundredths(percent: u8) -> Option<i32> {
    let above = i32::from(percent.min(100)) - 1;
    (above >= 0).then(|| above * RANGE / 99 - RANGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_what_a_logarithm_says() {
        for percent in 1..=100u8 {
            let decibels = -50.0 + f64::from(percent - 1) * 50.0 / 99.0;
            let exact = 32768.0 * 10f64.powf(decibels / 20.0);
            assert_eq!(f64::from(gain(percent).parts()), exact.round(), "{percent} %");
            let hundredths = f64::from(hundredths(percent).unwrap());
            assert!((hundredths - decibels * 100.0).abs() <= 1.0, "{percent} %");
        }
    }

    #[test]
    fn the_ends_and_the_way_between_them() {
        assert_eq!((gain(0), gain(100), gain(255)), (Gain::SILENT, Gain::FULL, Gain::FULL));
        assert_eq!((hundredths(0), hundredths(1), hundredths(100), hundredths(255)), (None, Some(-5000), Some(0), Some(0)));
        assert!((0..100).all(|percent| gain(percent) < gain(percent + 1)));
    }
}
