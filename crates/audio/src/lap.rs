//! How far a device is that plays a buffer around and around.
//!
//! All it says is a place in the buffer. How many frames it has played in all has
//! to be made out of that: each look counts how far the place went on, and the
//! clock says whether it went around more than once since. What a broken device
//! says must not be believed: a place outside of the buffer, one that does not
//! move, one that moves faster than time does.

use core::fmt;

use crate::RATE;

/// How many frames are played in a time, given in `ticks` of a clock with `hz` of
/// them in a second.
pub fn frames_in(ticks: u64, hz: u64) -> u64 {
    (u128::from(ticks) * u128::from(RATE) / u128::from(hz.max(1))) as u64
}

/// After so many frames without any movement a device counts as standing still: a
/// second. A real one moves every few microseconds. One that a program pretends to
/// be waits as long as that program does.
const STANDSTILL: u64 = RATE as u64;

/// Why a device cannot be believed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// It says that it is at this place, behind the end of the buffer.
    Outside(u32),
    StandsStill,
    /// It played so many frames more than time has passed for.
    TooFast(u64),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Outside(place) => write!(f, "it says that it is at frame {place}, outside of its buffer"),
            Self::StandsStill => write!(f, "it does not play on"),
            Self::TooFast(frames) => write!(f, "it says that it is {frames} frames further than it can be"),
        }
    }
}

/// After so many frames, ten seconds, it is counted anew whether the device is too
/// fast: its clock and that of the computer never agree entirely.
const COMPARED_FOR: u64 = 10 * RATE as u64;
/// A device may be faster than the clock by one part in so many. Real ones agree to a few
/// parts in ten thousand. In a simulated computer that has other work to do, the clock
/// itself is wrong when it was measured at a bad moment: by a third at the worst that was
/// seen. A device that names any places at all is still found out, after some seconds.
const MOST_FASTER: u64 = 2;

/// Whole laps that were counted because so much time had passed.
#[derive(Debug, Clone, Copy)]
struct Guess {
    /// The time of the look before, and what had been counted then.
    time: u64,
    counted: u64,
    frames: u64,
}

/// The way of a device around its buffer.
#[derive(Debug, Clone)]
pub struct Laps {
    /// How many frames the buffer has.
    len: u64,
    place: u64,
    played: u64,
    /// The same without a lap that was taken back since. It catches up.
    counted: u64,
    /// The last laps that only the clock knows of.
    guess: Option<Guess>,
    /// The time of the last look, and of the last one that saw it move, in frames since
    /// the device began.
    looked: u64,
    moved: u64,
    /// What it had played at which time, to see from there whether it is too fast.
    since: (u64, u64),
}

impl Laps {
    /// For a device that begins now, at the beginning of a buffer of `len` frames.
    pub const fn new(len: u32) -> Self {
        assert!(len > 0);
        Self { len: len as u64, place: 0, played: 0, counted: 0, guess: None, looked: 0, moved: 0, since: (0, 0) }
    }

    /// How many frames were played up to the last look.
    pub const fn played(&self) -> u64 {
        self.played
    }

    /// The device says that it is at `place`, `time` after it began, counted in frames.
    /// Returns how many it has played.
    pub fn look(&mut self, place: u32, time: u64) -> Result<u64, Fault> {
        if u64::from(place) >= self.len {
            return Err(Fault::Outside(place));
        }
        let place = u64::from(place);
        let before = core::mem::replace(&mut self.looked, time);
        let passed = time.saturating_sub(before);
        let further = (place + self.len - self.place) % self.len;
        // As many whole laps more as bring it nearest to what the clock says.
        let laps = (passed.saturating_sub(further) + self.len / 2) / self.len;
        let gone = further + laps * self.len;
        // A device that is simulated stands still with everything around it, and catches up
        // at once. The laps that the clock had suggested were none then.
        let guess = self.guess.filter(|guess| time.saturating_sub(guess.time) < STANDSTILL);
        let is_wrong = |guess: &Guess| {
            let since_then = self.counted + gone - guess.counted;
            let time_since = time.saturating_sub(guess.time);
            since_then.saturating_sub(time_since) > self.len / 2 + time_since / MOST_FASTER
        };
        let (had, guess) = match guess {
            Some(guess) if is_wrong(&guess) => (self.counted - guess.frames, None),
            guess => (self.counted, guess),
        };
        let counted = had + gone;
        let (since, had_counted) = self.since;
        let elapsed = time.saturating_sub(since);
        let ahead = counted.saturating_sub(had_counted).saturating_sub(elapsed);
        // Nearly a whole lap in no time is a small step back: a device may say where it is
        // a little early and correct itself.
        let is_a_step_back = further > passed + self.len / 2 && ahead > self.len / 2;
        if gone == 0 || is_a_step_back {
            return match time.saturating_sub(self.moved) > STANDSTILL {
                true => Err(Fault::StandsStill),
                false => Ok(self.played),
            };
        }
        if ahead > self.len + elapsed / MOST_FASTER {
            return Err(Fault::TooFast(ahead));
        }
        self.place = place;
        self.counted = counted;
        self.guess = if laps > 0 { Some(Guess { time: before, counted: had, frames: laps * self.len }) } else { guess };
        self.played = self.played.max(counted);
        self.moved = time;
        if elapsed > COMPARED_FOR {
            self.since = (time, counted);
        }
        Ok(self.played)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 80 ms, and a look every 10.
    const LEN: u32 = 3840;
    const STEP: u64 = 480;

    #[test]
    fn frames_by_the_clock() {
        assert_eq!(frames_in(2_000_000_000, 2_000_000_000), 48_000);
        assert_eq!(frames_in(1, 2_000_000_000), 0);
        assert_eq!(frames_in(62_500, 3_000_000_000), 1);
        // A year at 5 GHz, and a clock nobody has measured.
        assert_eq!(frames_in(5_000_000_000 * 31_536_000, 5_000_000_000), 48_000 * 31_536_000);
        assert_eq!(frames_in(7, 0), 336_000);
    }

    /// A device whose clock is a little faster than that of the computer, or a little
    /// slower, over an hour.
    #[test]
    fn around_and_around() {
        for parts in [999_000_u64, 1_000_000, 1_001_000] {
            let mut laps = Laps::new(LEN);
            for look in 1..=360_000 {
                let time = look * STEP;
                let played = time * parts / 1_000_000;
                assert_eq!(laps.look((played % u64::from(LEN)) as u32, time), Ok(played), "{parts}");
            }
            assert_eq!(laps.played(), 360_000 * STEP * parts / 1_000_000);
        }
    }

    /// Nobody looked for a while: the clock says how many laps that were.
    #[test]
    fn looks_that_come_late() {
        let mut laps = Laps::new(LEN);
        let mut time = 0;
        for pause in [480, 5_000, 3_840, 100_000, 1, 7_679, 48_000, 480] {
            time += pause;
            assert_eq!(laps.look((time % u64::from(LEN)) as u32, time), Ok(time));
        }
    }

    /// A machine that is simulated stands still with everything that is outside of it,
    /// and catches up.
    #[test]
    fn a_device_that_stops_for_a_moment() {
        let mut laps = Laps::new(LEN);
        assert_eq!(laps.look(480, 480), Ok(480));
        for look in 2..=7 {
            assert_eq!(laps.look(480, look * STEP), Ok(480));
        }
        assert_eq!(laps.look(3_840 - 10, 3_840), Ok(3_830));
    }

    /// Nobody looks meanwhile, because whoever does stands still as well.
    #[test]
    fn a_lap_that_was_none() {
        let mut laps = Laps::new(LEN);
        assert_eq!(laps.look(480, 480), Ok(480));
        assert_eq!(laps.look(500, 3_280), Ok(4_340));
        // It has caught up, and what was said once is not taken back.
        assert_eq!(laps.look(3_290, 3_290), Ok(4_340));
        assert_eq!(laps.look(960, 4_800), Ok(4_800));
        for time in (5_280..100_000).step_by(480) {
            assert_eq!(laps.look((time % u64::from(LEN)) as u32, time), Ok(time));
        }
    }

    /// By a twentieth, in both directions, for a minute.
    #[test]
    fn a_clock_that_is_wrong() {
        for percent in [95, 105, 133] {
            let mut laps = Laps::new(LEN);
            for time in (STEP..60 * u64::from(RATE)).step_by(STEP as usize) {
                let played = time * percent / 100;
                assert_eq!(laps.look((played % u64::from(LEN)) as u32, time), Ok(played));
            }
        }
    }

    #[test]
    fn a_small_step_back() {
        let mut laps = Laps::new(LEN);
        assert_eq!(laps.look(500, 480), Ok(500));
        assert_eq!(laps.look(490, 485), Ok(500));
        assert_eq!(laps.look(980, 960), Ok(980));
    }

    #[test]
    fn a_device_that_cannot_be_believed() {
        let mut laps = Laps::new(LEN);
        assert_eq!(laps.look(LEN, 480), Err(Fault::Outside(LEN)));
        assert_eq!(laps.look(u32::MAX, 480), Err(Fault::Outside(u32::MAX)));
        // It stands still: at the beginning, and later.
        for begun in [0, 480] {
            let mut laps = Laps::new(LEN);
            assert_eq!(laps.look(begun as u32, begun), Ok(begun));
            let fault = (1..).find_map(|look| laps.look(begun as u32, begun + look * STEP).err().map(|fault| (look, fault)));
            assert_eq!(fault, Some((101, Fault::StandsStill)));
        }
        // It runs twice as fast as it should.
        let mut laps = Laps::new(LEN);
        let fault = (1..).find_map(|look| laps.look((2 * look * STEP % u64::from(LEN)) as u32, look * STEP).err().map(|fault| (look, fault)));
        assert_eq!(fault, Some((17, Fault::TooFast(17 * STEP))));
        // It says anything that comes to its mind: it is never believed for long, and
        // never counted much further than time went.
        let mut laps = Laps::new(LEN);
        let mut place = 1_u32;
        let fault = (1..1000).find_map(|look| {
            place = place.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let fault = laps.look((place >> 8) % LEN, look * STEP).err();
            assert!(laps.played() <= look * STEP + look * STEP / MOST_FASTER + u64::from(LEN));
            fault
        });
        assert!(matches!(fault, Some(Fault::TooFast(_))), "{fault:?}");
    }

    /// Plays for 25 seconds, and returns by how many laps the count was off at the worst.
    /// The clock says `clock` hundredths of the time that passed. One look in forty is late
    /// by up to 300 ms; if `stands_still`, because the whole computer stood still, and the
    /// device catches up only after that look.
    fn worst_count(clock: u64, stands_still: bool, seed: u64) -> Result<u64, Fault> {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut random = move |below: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 20) % below
        };
        let mut laps = Laps::new(LEN);
        let place = |played: u64| (played % u64::from(LEN)) as u32;
        let (mut time, mut worst) = (0, 0);
        while time < 25 * u64::from(RATE) {
            let before = time;
            time += STEP + random(60);
            if random(40) == 0 {
                time += random(30 * STEP);
                if stands_still {
                    laps.look(place(before + random(STEP)), time * clock / 100)?;
                    time += STEP;
                }
            }
            worst = worst.max(laps.look(place(time), time * clock / 100)?.abs_diff(time));
        }
        Ok(worst / u64::from(LEN))
    }

    /// The clock was measured while the emulator had other work: it is a tenth too slow, and
    /// even with a quarter nobody says that it is the fault of the device.
    #[test]
    fn late_looks_with_a_clock_that_is_wrong() {
        for seed in 1..=100 {
            assert_eq!(worst_count(100, false, seed), Ok(0));
            assert_eq!(worst_count(95, false, seed), Ok(0));
            assert_eq!(worst_count(90, false, seed), Ok(0));
            assert!(worst_count(75, false, seed).is_ok());
        }
    }

    /// The laps that were none do not add up: sound would be skipped for each of them.
    #[test]
    fn a_computer_that_stands_still_again_and_again() {
        for seed in 1..=100 {
            let worst = worst_count(100, true, seed).unwrap();
            assert!(worst <= 3, "{worst} laps with {seed}");
            assert!(worst_count(75, true, seed).is_ok());
        }
    }

    /// Whatever a device says, and whenever somebody looks, also after a long time: what
    /// was played never goes back, and there is an answer.
    #[test]
    fn any_place_at_any_time() {
        let mut state = 0x2545_F491_4F6C_DD1D_u64;
        let mut random = move |below: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 20) % below
        };
        for _ in 0..200_000 {
            let mut laps = Laps::new(LEN);
            let (mut time, mut before) = (0, 0);
            for _ in 0..30 {
                time += match random(3) {
                    0 => random(STEP),
                    1 => random(3 * u64::from(LEN)),
                    _ => random(20 * u64::from(LEN)),
                };
                match laps.look(random(u64::from(LEN)) as u32, time) {
                    Ok(played) => {
                        assert!(played >= before && played == laps.played());
                        before = played;
                    }
                    Err(Fault::Outside(_)) => unreachable!(),
                    Err(_) => break,
                }
            }
        }
    }

    #[test]
    fn faults_in_words() {
        assert_eq!(Fault::Outside(9999).to_string(), "it says that it is at frame 9999, outside of its buffer");
        assert_eq!(Fault::StandsStill.to_string(), "it does not play on");
        assert_eq!(Fault::TooFast(4320).to_string(), "it says that it is 4320 frames further than it can be");
    }
}
