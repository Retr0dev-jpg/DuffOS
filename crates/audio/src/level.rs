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

/// How loud a device is that has a volume of its own, and what the mixer does besides.
///
/// A device can take its time until it does what it is told. Until then it is as loud as it was,
/// and what is to be quieter at once is made so by the mixer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Told {
    /// The volume that it was told last. Zero: none yet, and nothing is to be heard of it.
    pub percent: u8,
    /// What the mixer does for that volume: something, if the device could not do all of it.
    pub rest: Gain,
    /// `false` if the device can do nothing at all, and the mixer does everything.
    pub is_by_device: bool,
}

impl Told {
    /// What the mixer does for the volume `percent` as long as the device can still be expected to do
    /// its part at any moment: nothing, unless it is a matter of the mixer alone.
    fn unless_by_device(self, percent: u8) -> Gain {
        if self.is_by_device { self.rest } else { gain(percent) }
    }

    /// What the mixer does for the volume `percent` until the device has been told: it makes up for
    /// what the device is too loud. What the device is too quiet nobody can make up for.
    fn until_told(self, percent: u8) -> Gain {
        // The percents are steps of the same number of decibels.
        let too_loud = self.percent.min(100).saturating_sub(percent);
        self.unless_by_device(percent).and(if self.is_by_device { gain(100 - too_loud) } else { Gain::FULL })
    }
}

/// The volume of a device of which somebody else asks everything: what it is to be told, and what
/// the mixer does until it has been.
///
/// A device gets a moment to become quieter by itself. Mostly it is faster than that, and the sound
/// would be too quiet for a moment if both did it. When the moment is over the mixer makes up for
/// what is missing, and goes on with that until the device has done what is wanted last. A volume
/// that is changed meanwhile gets no moment of its own: whoever pulls the slider down is not to
/// hear in the middle of it how loud the device still is.
#[derive(Debug, Clone, Copy)]
pub struct Follower {
    /// How long the moment is, in milliseconds.
    patience_ms: u64,
    /// How loud the device should be, whether it has been told that yet or not.
    wanted: u8,
    /// When the moment is over, if there is one.
    until: Option<u64>,
    /// Nothing of it was to be heard until now.
    is_silent: bool,
}

impl Follower {
    /// For a device that has been told `percent` and has played nothing yet.
    pub const fn new(percent: u8, patience_ms: u64) -> Self {
        Self { patience_ms, wanted: percent, until: None, is_silent: true }
    }

    /// Nothing of it is heard for a while.
    pub fn is_silenced(&mut self) {
        self.is_silent = true;
    }

    /// It is to be as loud as `percent` says at the time `now`, in milliseconds. Returns whether it
    /// has to be told. To be silent is the work of the mixer, and nothing it is told.
    pub fn want(&mut self, percent: u8, told: Told, now: u64) -> bool {
        if percent == 0 || percent == self.wanted {
            return false;
        }
        if told.percent == self.wanted {
            self.until = Some(now + self.patience_ms);
        }
        self.wanted = percent;
        true
    }

    /// What the mixer does for the volume that is wanted.
    pub fn gain(&mut self, told: Told) -> Gain {
        // Behind silence it is too quiet for a moment rather than too loud.
        if core::mem::take(&mut self.is_silent) || told.percent == self.wanted {
            self.until = None;
        }
        if self.until.is_some() { told.unless_by_device(self.wanted) } else { told.until_told(self.wanted) }
    }

    /// Whether the moment has just come to its end, and the mixer has to do something else.
    pub fn is_late(&mut self, now: u64) -> bool {
        self.until.take_if(|until| *until <= now).is_some()
    }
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
    fn a_device_that_takes_its_time() {
        let told = Told { percent: 60, rest: Gain::FULL, is_by_device: true };
        assert_eq!((told.until_told(60), told.unless_by_device(40)), (Gain::FULL, Gain::FULL));
        // As loud as 40 % is, if the device still plays with 60.
        let heard = u32::from(gain(60).and(told.until_told(40)).parts());
        assert!(heard.abs_diff(gain(40).parts().into()) <= 2, "{heard}");
        // It is not louder before the device is.
        assert_eq!(told.until_told(80), Gain::FULL);
        // One that cannot be as quiet as it should has some of it done by the mixer already.
        let quiet = Told { percent: 20, rest: gain(90), ..told };
        assert!(quiet.until_told(10).parts().abs_diff(gain(80).parts()) <= 2);
        // One of which nothing was to be heard, and one that can do nothing.
        assert_eq!(Told { percent: 0, rest: Gain::SILENT, ..told }.until_told(30), Gain::SILENT);
        let deaf = Told { percent: 60, rest: gain(60), is_by_device: false };
        assert_eq!((deaf.until_told(30), deaf.unless_by_device(80)), (gain(30), gain(80)));
    }

    /// The mixer never makes it louder on the way down, however slow the device is.
    #[test]
    fn a_slider_that_is_pulled_down() {
        let mut told = Told { percent: 60, rest: Gain::FULL, is_by_device: true };
        let mut volume = Follower::new(60, 100);
        assert_eq!(volume.gain(told), Gain::FULL);
        // The device has a moment, and it does not begin anew with every step.
        assert!(volume.want(55, told, 1_000) && !volume.is_late(1_050));
        assert_eq!(volume.gain(told), Gain::FULL);
        assert!(volume.want(50, told, 1_060) && !volume.is_late(1_099));
        assert!(volume.is_late(1_100) && !volume.is_late(1_100));
        assert_eq!(volume.gain(told), gain(90));
        // It stays as quiet as it is wanted, step by step, also when the device has come half the way.
        assert!(volume.want(45, told, 1_120));
        assert_eq!(volume.gain(told), gain(85));
        told.percent = 55;
        assert_eq!((volume.gain(told), volume.want(40, told, 1_130), volume.gain(told)), (gain(90), true, gain(85)));
        // Once it has done it all, there is another moment the next time.
        told.percent = 40;
        assert_eq!((volume.gain(told), volume.is_late(9_000)), (Gain::FULL, false));
        assert!(!volume.want(40, told, 9_000) && volume.want(30, told, 9_000));
        assert_eq!((volume.gain(told), volume.is_late(9_100), volume.gain(told)), (Gain::FULL, true, gain(90)));
    }

    #[test]
    fn a_device_that_was_silent() {
        let told = Told { percent: 60, rest: Gain::FULL, is_by_device: true };
        let mut volume = Follower::new(60, 100);
        // It has played nothing yet: it does not begin louder than it should be.
        assert!(volume.want(20, told, 0));
        assert_eq!((volume.gain(told), volume.is_late(1_000)), (gain(60), false));
        // To be silent is nothing it is told, and what was wanted before still is behind that.
        assert!(!volume.want(0, told, 1_000));
        volume.is_silenced();
        assert_eq!((volume.want(20, told, 2_000), volume.gain(told)), (false, gain(60)));
        // It is as loud as it was, and quieter than wanted: nobody makes up for that.
        assert!(volume.want(80, told, 2_000));
        assert_eq!(volume.gain(told), Gain::FULL);
    }

    #[test]
    fn the_ends_and_the_way_between_them() {
        assert_eq!((gain(0), gain(100), gain(255)), (Gain::SILENT, Gain::FULL, Gain::FULL));
        assert_eq!((hundredths(0), hundredths(1), hundredths(100), hundredths(255)), (None, Some(-5000), Some(0), Some(0)));
        assert!((0..100).all(|percent| gain(percent) < gain(percent + 1)));
    }
}
