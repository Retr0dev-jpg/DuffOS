//! What goes to a device for sound over USB: how many frames are in which packet, and how
//! many of them have been played.
//!
//! The bus gives a stream a turn a thousand times a second, or 8000 times. Each turn takes
//! one packet, and what is in it has to be exactly as much as the device plays until the
//! next. 48,000 frames a second are 48 in each of a thousand packets; 44,100 are 44 in nine
//! of ten and 45 in the tenth. That is right for a device that goes by the clock of the
//! bus, or by what it gets. Many have a clock of their own, which is a little faster or
//! slower: those say every few milliseconds how many frames they want ([`Pace::told`]). If
//! nobody listened, such a headset would click every few seconds.
//!
//! [`Line`] has all of that for one device. It takes the steps of the mixer, makes the rate
//! of the device out of them if that is another one, and cuts packets. It never looks at a
//! clock to say how much was played: that is what was in the packets the controller is
//! done with. So the mixer goes as fast as the device does, and nothing ever drifts apart.
//! The clock only tells whether what it says can be true ([`Watch`]).

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::convert::Layout;
use crate::lap::Fault;
use crate::mixer::STEP;
use crate::resample::Resampler;
use crate::{Frame, RATE, SILENCE};

/// The bits behind the point of the numbers of frames that a device tells.
const POINT: u32 = 16;
/// How much less a device is believed for a number that cannot be; each one that can be makes
/// up for one part of that. With so many parts it is not believed at all, until all of them
/// are made up for.
const DOUBT_FOR_ONE: u8 = 8;
const MOST_DOUBT: u8 = 32;
/// A device that says that its clock is further beside the rate than one part in so many is not
/// believed.
const MOST_BESIDE: u32 = 8;

/// How many frames the next packet has.
#[derive(Debug, Clone)]
pub struct Pace {
    rate: u32,
    packets_per_second: u32,
    /// How often in a second a device counts for what it tells: once for each frame of the
    /// bus, a millisecond or an eighth of one. A packet can last several of them.
    counted: u32,
    /// What did not make a whole frame: in parts of `packets_per_second`, or in parts of
    /// 65536 once the device has said how fast it is.
    rest: u32,
    /// What the device has said last: so many frames for a packet, with 16 bits behind the
    /// point.
    told: Option<u32>,
    /// By how many bits what it says has to be moved for that.
    shift: Option<i32>,
    doubt: u8,
    is_believed: bool,
}

impl Pace {
    /// `is_fast` for a device at 480 Mbit/s or more, whose bus has a turn every 125
    /// microseconds.
    pub const fn new(rate: u32, packets_per_second: u32, is_fast: bool) -> Self {
        assert!(packets_per_second > 0);
        let counted = if is_fast { 8000 } else { 1000 };
        Self { rate, packets_per_second, counted, rest: 0, told: None, shift: None, doubt: 0, is_believed: true }
    }

    /// Takes what a device says about how fast it is: the bytes of a packet, lowest first.
    ///
    /// The specification wants three bytes with 14 bits behind the point at 12 Mbit/s, and
    /// four with 16 at 480. Some devices do it the other way, or count something else, so
    /// what is nearly the rate is looked for when the first one comes. A number that is more
    /// than an eighth beside the rate ([`MOST_BESIDE`]) is no clock that is a little wrong. A
    /// device says some of those when it begins; one that goes on with them goes by the clock of
    /// the bus here, whatever it says in between.
    pub fn told(&mut self, bytes: &[u8]) {
        let number = match *bytes {
            [a, b, c] => u32::from_le_bytes([a, b, c, 0]),
            [a, b, c, d, ..] => u32::from_le_bytes([a, b, c, d]),
            // Nothing is sent when nothing has changed.
            _ => return,
        };
        // It does not know it yet.
        if number == 0 {
            return;
        }
        let usual = (u64::from(self.rate) << POINT) / u64::from(self.counted);
        let moved = |shift: i32| match shift {
            0.. => u64::from(number) << shift,
            _ => u64::from(number) >> -shift,
        };
        let is_near = |shift: &i32| moved(*shift).abs_diff(usual) <= usual / u64::from(MOST_BESIDE);
        // Perhaps the first was wrong, and the form of all others is not that of the first.
        self.shift = self.shift.or_else(|| (-16..=16).find(is_near)).filter(is_near);
        self.doubt = match self.shift {
            Some(_) => self.doubt.saturating_sub(1),
            None => (self.doubt + DOUBT_FOR_ONE).min(MOST_DOUBT),
        };
        self.is_believed = self.doubt == 0 || self.is_believed && self.doubt < MOST_DOUBT;
        let turns = u64::from((self.counted / self.packets_per_second).max(1));
        let told = match self.shift {
            _ if !self.is_believed => None,
            Some(shift) => u32::try_from(moved(shift) * turns).ok(),
            None => self.told,
        };
        if told.is_some() != self.told.is_some() {
            self.rest = 0;
        }
        self.told = told;
    }

    /// The most frames that a packet can have, whatever the device says.
    const fn most(&self) -> u32 {
        (self.rate + self.rate / MOST_BESIDE).div_ceil(self.packets_per_second) + 1
    }

    /// How many frames the next packet has, and not more than `most`.
    fn next(&mut self, most: u32) -> u32 {
        let (more, whole) = match self.told {
            Some(told) => (told, 1 << POINT),
            None => (self.rate, self.packets_per_second),
        };
        let sum = self.rest + more;
        let frames = sum / whole;
        self.rest = sum % whole;
        // What does not go into a packet is not made up for later: the next is as full.
        frames.min(most)
    }
}

/// Sees whether what a device says about how much it has played can be true.
#[derive(Debug, Clone, Default)]
struct Watch {
    /// When it was last seen to have played more, and how much that was.
    moved: u64,
    played: u64,
    /// What it had played at which time, to see from there whether it is too fast.
    since: (u64, u64),
}

/// After so many frames without any movement a device counts as standing still, and after so
/// many it is counted anew whether it is too fast: see [`crate::lap`].
const STANDSTILL: u64 = RATE as u64;
const COMPARED_FOR: u64 = 10 * RATE as u64;

impl Watch {
    /// It has played so many frames at this `time`, which is counted in frames as well.
    /// `ahead` is how much it may have taken at once.
    fn look(&mut self, played: u64, time: u64, ahead: u64) -> Result<(), Fault> {
        if played > self.played {
            (self.played, self.moved) = (played, time);
        } else if time.saturating_sub(self.moved) > STANDSTILL {
            return Err(Fault::StandsStill);
        }
        let (since, had) = self.since;
        let elapsed = time.saturating_sub(since);
        let faster = played.saturating_sub(had).saturating_sub(elapsed);
        // The clock itself can be wrong by a third in a simulated computer.
        if faster > ahead + elapsed / 2 {
            return Err(Fault::TooFast(faster));
        }
        if elapsed > COMPARED_FOR {
            self.since = (time, played);
        }
        Ok(())
    }
}

/// What lies between the mixer and the packets of a device.
///
/// Times are counted in frames of the mixer since it began, as in [`crate::mixer`].
pub struct Line {
    pace: Pace,
    layout: Layout,
    rate: u32,
    /// The most frames in a packet.
    most: u32,
    /// `None` if the device has the rate of the system.
    resampler: Option<Resampler>,
    /// What is in no packet yet, at the rate of the device.
    waiting: Vec<Frame>,
    /// How many frames each packet has that is on its way.
    under_way: VecDeque<u16>,
    /// How many packets the controller was done with at the last look.
    settled: u64,
    /// The frames of the device that were played since `begun`.
    done: u64,
    begun: u64,
    /// Up to where the mixer has come.
    mixed: u64,
    watch: Watch,
}

impl Line {
    /// For a device that plays at `rate`, in packets of up to `packet_bytes`. `None` if it
    /// cannot be: not one frame goes into a packet, or the system cannot make the rate.
    pub fn new(pace: Pace, layout: Layout, packet_bytes: u16) -> Option<Self> {
        let most = (usize::from(packet_bytes) / layout.frame_bytes()).min(pace.most() as usize);
        let rate = pace.rate;
        let resampler = if rate == RATE { None } else { Some(Resampler::new(RATE, rate)?) };
        let mut line = Self {
            pace,
            layout,
            rate,
            most: u32::try_from(most).ok().filter(|most| *most > 0)?,
            resampler,
            waiting: Vec::new(),
            under_way: VecDeque::new(),
            settled: 0,
            done: 0,
            begun: 0,
            mixed: 0,
            watch: Watch::default(),
        };
        // It begins with silence: the mixer comes a step later.
        line.add(&[SILENCE; STEP]);
        line.mixed = STEP as u64;
        Some(line)
    }

    /// The most bytes that a packet has. That can be far less than the device has room for:
    /// many have it for 1024 in every setting, where two channels at 48,000 need 24.
    pub const fn packet_bytes(&self) -> u16 {
        (self.most as usize * self.layout.frame_bytes()) as u16
    }

    /// Takes what a device says about how fast it is, see [`Pace::told`].
    pub fn told(&mut self, bytes: &[u8]) {
        self.pace.told(bytes);
    }

    fn add(&mut self, frames: &[Frame]) {
        match &mut self.resampler {
            Some(resampler) => resampler.push(frames, &mut self.waiting),
            None => self.waiting.extend_from_slice(frames),
        }
    }

    /// Takes the frames of a step that begins at this time. If that is later than where the
    /// last one ended, nothing was heard in between.
    pub fn put(&mut self, at: u64, frames: &[Frame; STEP]) {
        self.begun += at.saturating_sub(self.mixed);
        self.mixed = at + STEP as u64;
        self.add(frames);
    }

    /// Cuts packets out of what waits, as many as there are whole ones, but no more than
    /// `places` may be on their way at a time. Their bytes are added to `bytes`, one behind the
    /// other, and how many each has to `lengths`.
    pub fn cut(&mut self, places: usize, bytes: &mut Vec<u8>, lengths: &mut Vec<u16>) {
        let mut cut = 0;
        while self.under_way.len() < places {
            let before = self.pace.clone();
            let frames = self.pace.next(self.most) as usize;
            let Some(packet) = self.waiting.get(cut..cut + frames) else {
                self.pace = before;
                break;
            };
            let length = bytes.len();
            self.layout.write(packet, bytes);
            lengths.push((bytes.len() - length) as u16);
            self.under_way.push_back(frames as u16);
            cut += frames;
        }
        self.waiting.drain(..cut);
    }

    /// The controller is done with so many packets since the beginning, at this `time` by the
    /// clock. Returns how much was played.
    ///
    /// If nothing is on its way any more, the mixer was late, and the device has had nothing
    /// to play for a while. How long is not known. Then it is one frame more than the mixer
    /// has made, by which that sees it.
    pub fn played(&mut self, settled: u64, time: u64) -> Result<u64, Fault> {
        let packets = settled.saturating_sub(self.settled);
        self.settled = self.settled.max(settled);
        for _ in 0..packets {
            self.done += u64::from(self.under_way.pop_front().unwrap_or(0));
        }
        let played = if self.under_way.is_empty() {
            // What was left did not make a packet, or had no place among those that were on
            // their way. The next begins anew.
            self.waiting.clear();
            if let Some(resampler) = &mut self.resampler {
                resampler.start();
            }
            (self.begun, self.done) = (self.mixed, 0);
            self.mixed + 1
        } else {
            self.begun + self.done * u64::from(RATE) / u64::from(self.rate)
        };
        let played = played.min(self.mixed + 1);
        self.watch.look(played, time, self.mixed.saturating_sub(played) + STANDSTILL / 4)?;
        Ok(played)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::Sample;

    const STEREO: Layout = Layout::new(Sample::I16, 2).unwrap();

    fn packets(pace: &mut Pace, count: usize) -> Vec<u32> {
        (0..count).map(|_| pace.next(1000)).collect()
    }

    #[test]
    fn a_device_that_goes_by_the_bus() {
        assert_eq!(packets(&mut Pace::new(48_000, 1000, false), 5), [48; 5]);
        assert_eq!(packets(&mut Pace::new(48_000, 8000, true), 5), [6; 5]);
        // 44 in nine of ten.
        let ten = [44, 44, 44, 44, 44, 44, 44, 44, 44, 45];
        let mut pace = Pace::new(44_100, 1000, false);
        assert_eq!((packets(&mut pace, 10), packets(&mut pace, 10)), (ten.to_vec(), ten.to_vec()));
        // No more than fits, and what did not is not made up for.
        let mut pace = Pace::new(48_000, 1000, false);
        assert_eq!([40, 40, 100].map(|most| pace.next(most)), [40, 40, 48]);
    }

    /// Not one frame too many or too few, however long it plays.
    #[test]
    fn an_hour_of_44_100_frames_a_second() {
        const SECONDS: u64 = 3600;
        for (packets, is_fast) in [(1000, false), (8000, true)] {
            let mut pace = Pace::new(44_100, packets, is_fast);
            let count = SECONDS * u64::from(packets);
            let frames: u64 = (0..count).map(|_| u64::from(pace.next(1000))).sum();
            assert_eq!(frames, SECONDS * 44_100);
        }
    }

    /// In both forms there are, and in others that devices send.
    #[test]
    fn what_a_device_says_about_how_fast_it_is() {
        let frames = |rate, packets, is_fast, said: &[&[u8]]| {
            let mut pace = Pace::new(rate, packets, is_fast);
            said.iter().for_each(|said| pace.told(said));
            (0..1000).map(|_| pace.next(1000)).sum::<u32>()
        };
        let of = |number: f64, bits: u32| ((number * f64::from(1 << bits)) as u32).to_le_bytes();
        // 48.1 and 47.9 in a millisecond, with 14 bits behind the point.
        assert_eq!(frames(48_000, 1000, false, &[&of(48.1, 14)[..3]]), 48_099);
        assert_eq!(frames(48_000, 1000, false, &[&of(47.9, 14)[..3]]), 47_899);
        // With 16, and in four bytes.
        assert_eq!(frames(48_000, 1000, false, &[&of(48.1, 16)]), 48_099);
        // In an eighth of one, with 16, and packets for all eight.
        assert_eq!(frames(48_000, 8000, true, &[&of(6.0125, 16)]), 6_012);
        assert_eq!(frames(48_000, 1000, true, &[&of(6.0125, 16)]), 48_099);
        // The same in the form of the slow ones, and one that counts milliseconds.
        assert_eq!(frames(48_000, 8000, true, &[&of(6.0125, 14)[..3]]), 6_012);
        assert_eq!(frames(48_000, 8000, true, &[&of(48.1, 16)]), 6_012);
        // Nothing, and what cannot be: it goes on as it was.
        for nonsense in [&[][..], &[1, 2], &[0; 3], &[0; 4], &[0xFF; 4], &of(40.0, 14)[..3]] {
            assert_eq!(frames(48_000, 1000, false, &[nonsense]), 48_000, "{nonsense:?}");
            assert_eq!(frames(48_000, 1000, false, &[&of(48.1, 14)[..3], nonsense]), 48_099, "{nonsense:?}");
        }
        // Half of what it was is not taken for the same in another form, but for wrong. If the
        // first was wrong and not that, it is seen soon.
        let (right, half) = (of(48.1, 14), of(24.0, 14));
        assert_eq!(frames(48_000, 1000, false, &[&right[..3], &half[..3]]), 48_099);
        assert_eq!(frames(48_000, 1000, false, &[&half[..3], &right[..3], &right[..3]]), 48_099);
    }

    /// Some of what it says cannot be: at the beginning, or all the time.
    #[test]
    fn a_device_that_talks_nonsense() {
        let mut pace = Pace::new(48_000, 1000, false);
        let right = ((48.1 * 16384.0) as u32).to_le_bytes();
        let is_right = |pace: &mut Pace, second: u32| packets(pace, 1000).iter().sum::<u32>().abs_diff(second) <= 1;
        // It has counted from nothing.
        for frames in [0_u32, 3, 11, 19, 27, 35, 41] {
            pace.told(&(frames << 14).to_le_bytes()[..3]);
        }
        pace.told(&right[..3]);
        assert!(is_right(&mut pace, 48_100));
        // One that was wrong too often has to be right for a while.
        (0..5).for_each(|_| pace.told(&[0xFF; 3]));
        assert!(is_right(&mut pace, 48_000));
        (0..MOST_DOUBT - 1).for_each(|_| pace.told(&right[..3]));
        assert!(is_right(&mut pace, 48_000));
        pace.told(&right[..3]);
        assert!(is_right(&mut pace, 48_100));
        // Now and then one is wrong.
        for _ in 0..100 {
            pace.told(&[0xFF; 3]);
            (0..8).for_each(|_| pace.told(&right[..3]));
        }
        assert!(is_right(&mut pace, 48_100));
        // Whatever comes to its mind, for a minute: it does not get more than some
        // milliseconds too much or too little.
        for seed in 1..50_u32 {
            let mut pace = Pace::new(48_000, 1000, false);
            let mut state = seed;
            let mut frames = 0;
            for _ in 0..60_000 / 8 {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                pace.told(&(state >> 8).to_le_bytes()[..3]);
                frames += packets(&mut pace, 8).iter().sum::<u32>();
            }
            assert!(frames.abs_diff(60 * 48_000) < 4 * 48, "{seed}: {frames}");
        }
    }

    /// A device with a clock of its own, and the bus and the engine around it.
    struct Headset {
        line: Line,
        packets_per_second: u64,
        is_fast: bool,
        /// How far its clock is off, in millionths.
        off: i64,
        /// The packets that are on their way, in frames of the device, and how many went.
        under_way: VecDeque<u16>,
        settled: u64,
        /// What it has and has not played, in millionths of a frame.
        kept: i64,
        least: i64,
        most: i64,
        /// Whether it says how fast it is.
        speaks: bool,
        mixed: u64,
        dry: usize,
        bytes: usize,
    }

    impl Headset {
        fn new(rate: u32, packets_per_second: u32, is_fast: bool, off: i64, speaks: bool) -> Self {
            let pace = Pace::new(rate, packets_per_second, is_fast);
            Self {
                line: Line::new(pace, STEREO, 1024).unwrap(),
                packets_per_second: packets_per_second.into(),
                is_fast,
                off,
                under_way: VecDeque::new(),
                settled: 0,
                kept: 0,
                least: i64::MAX,
                most: 0,
                speaks,
                mixed: STEP as u64,
                dry: 0,
                bytes: 0,
            }
        }

        /// How many millionths of a frame it plays in a packet's time.
        fn plays(&self) -> i64 {
            i64::from(self.line.rate) * (1_000_000 + self.off) / self.packets_per_second as i64
        }

        fn send(&mut self) {
            let (mut bytes, mut lengths) = (Vec::new(), Vec::new());
            self.line.cut(240, &mut bytes, &mut lengths);
            assert_eq!(bytes.len(), lengths.iter().map(|&length| usize::from(length)).sum());
            self.bytes += bytes.len();
            self.under_way.extend(lengths.iter().map(|length| length / 4));
            assert!(self.under_way.len() <= 240);
        }

        /// So many packets' time passes. `begins` once it has enough to play for some
        /// milliseconds, as such devices do.
        fn plays_for(&mut self, packets: u64, begins: bool) {
            for _ in 0..packets {
                if let Some(frames) = self.under_way.pop_front() {
                    self.settled += 1;
                    self.kept += i64::from(frames) * 1_000_000;
                }
                if begins {
                    self.kept -= self.plays();
                    (self.least, self.most) = (self.least.min(self.kept), self.most.max(self.kept));
                }
            }
            if self.speaks {
                let turns = if self.is_fast { 8000 } else { 1000 };
                // It keeps what it has where it was: a little more is wanted if it has less.
                let wanted = i64::from(self.line.rate) * (1_000_000 + self.off) / turns + (4_000_000 - self.kept).clamp(-200_000, 200_000) / 100;
                let bits = if self.is_fast { 16 } else { 14 };
                let number = ((wanted << bits) / 1_000_000) as u32;
                self.line.told(&number.to_le_bytes()[..if self.is_fast { 4 } else { 3 }]);
            }
        }

        /// The engine looks, as `kernel/src/audio/engine.rs` does it: 30 ms ahead.
        fn look(&mut self, time: u64) -> Result<u64, Fault> {
            let played = self.line.played(self.settled, time)?;
            self.send();
            if played > self.mixed {
                self.dry += 1;
                self.mixed = played;
            }
            while self.mixed < played + 3 * STEP as u64 {
                self.line.put(self.mixed, &[[1000, -1000]; STEP]);
                self.send();
                self.mixed += STEP as u64;
            }
            Ok(played)
        }
    }

    /// Plays for `seconds`, with a look every 10 ms or so. Returns the headset, and how much
    /// it says it has played.
    fn play(mut headset: Headset, seconds: u64) -> (Headset, u64) {
        headset.send();
        let mut state = 0x9E37_79B9_u32;
        let (mut packets, mut played) = (0, 0);
        let mut begun = 0;
        while packets < seconds * headset.packets_per_second {
            let time = packets * u64::from(RATE) / headset.packets_per_second;
            played = headset.look(time).unwrap();
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            // From 6 to 14 ms, and now and then 20.
            let ms = if state >> 28 == 0 { 20 } else { 6 + u64::from(state >> 16) % 9 };
            let passed = (ms * headset.packets_per_second / 1000).max(1);
            headset.plays_for(passed, begun > 2);
            begun += 1;
            packets += passed;
        }
        (headset, played)
    }

    /// A headset whose clock is off by a thousandth, which is more than a fast one may be, for
    /// two minutes: it never has less than nothing, and never more than some milliseconds.
    #[test]
    fn a_headset_with_a_clock_of_its_own() {
        for (rate, packets, is_fast) in [(48_000, 1000, false), (48_000, 8000, true), (44_100, 1000, false), (96_000, 8000, true)] {
            for off in [-1000, 0, 1000] {
                let (headset, played) = play(Headset::new(rate, packets, is_fast, off, true), 120);
                assert_eq!(headset.dry, 0, "{rate} {off}");
                let ms = i64::from(rate) * 1000;
                assert!(headset.least > 0 && headset.most < 40 * ms, "{rate} {off}: {} to {}", headset.least / ms, headset.most / ms);
                // The time of the mixer is that of the headset.
                let expected = (120 * u64::from(RATE)) as f64 * (1.0 + off as f64 / 1e6);
                assert!((played as f64 - expected).abs() < 5000.0, "{rate} {off}: {played} for {expected}");
            }
            // The same without listening to it: it runs dry, or has more and more.
            let (deaf, _) = play(Headset::new(rate, packets, is_fast, 1000, false), 120);
            assert!(deaf.least < 0);
            let (deaf, _) = play(Headset::new(rate, packets, is_fast, -1000, false), 120);
            assert!(deaf.most > 100 * i64::from(rate) * 1000);
        }
    }

    #[test]
    fn what_is_played_is_what_was_in_the_packets() {
        let mut line = Line::new(Pace::new(48_000, 1000, false), STEREO, 192).unwrap();
        let (mut bytes, mut lengths) = (Vec::new(), Vec::new());
        line.put(480, &[[1, 2]; STEP]);
        line.cut(8, &mut bytes, &mut lengths);
        assert_eq!((lengths.len(), bytes.len(), bytes.iter().all(|byte| *byte == 0)), (8, 8 * 192, true));
        // No place is free until the controller is done with some.
        line.cut(8, &mut bytes, &mut lengths);
        assert_eq!(lengths.len(), 8);
        assert_eq!(line.played(3, 100), Ok(3 * 48));
        assert_eq!(line.played(3, 110), Ok(3 * 48));
        line.cut(8, &mut bytes, &mut lengths);
        assert_eq!((lengths.len(), &bytes[10 * 192..10 * 192 + 4]), (11, &[1, 0, 2, 0][..]));
        assert_eq!(line.played(10, 400), Ok(480));
    }

    /// The mixer was late: the device has run dry. That is seen, and the count goes on from
    /// there.
    #[test]
    fn nothing_left_to_play() {
        for rate in [48_000, 44_100, 16_000] {
            let mut line = Line::new(Pace::new(rate, 1000, false), STEREO, 192).unwrap();
            let (mut bytes, mut lengths) = (Vec::new(), Vec::new());
            line.cut(60, &mut bytes, &mut lengths);
            line.put(480, &[[5000, 5000]; STEP]);
            line.cut(60, &mut bytes, &mut lengths);
            let all = lengths.len() as u64;
            assert_eq!(line.played(all, 1500), Ok(961));
            assert_eq!(line.played(all, 1600), Ok(961));
            for step in 0..100 {
                line.put(961 + step * 480, &[[5000, 5000]; STEP]);
            }
            line.cut(60, &mut bytes, &mut lengths);
            assert_eq!(lengths.len(), all as usize + 60);
            let played = line.played(all + 30, 3000).unwrap();
            assert!(played.abs_diff(961 + 30 * 48) < 48, "{rate}: {played}");
        }
    }

    #[test]
    fn what_cannot_be_true() {
        let mut headset = Headset::new(48_000, 1000, false, 0, false);
        headset.send();
        // The controller is done with nothing.
        let fault = (1..).find_map(|look| headset.look(look * STEP as u64).err().map(|fault| (look, fault)));
        assert_eq!(fault, Some((101, Fault::StandsStill)));
        // It is done with everything at once.
        let mut headset = Headset::new(48_000, 1000, false, 0, false);
        headset.send();
        let fault = (1..).find_map(|look| {
            let fault = headset.look(look * STEP as u64).err();
            headset.plays_for(240, false);
            fault.map(|fault| (look, fault))
        });
        assert!(matches!(fault, Some((..100, Fault::TooFast(_)))), "{fault:?}");
        // More packets than there were do not count, and neither do fewer than before.
        let mut line = Line::new(Pace::new(48_000, 1000, false), STEREO, 192).unwrap();
        line.cut(60, &mut Vec::new(), &mut Vec::new());
        assert_eq!(line.played(4, 480), Ok(192));
        assert_eq!(line.played(2, 480), Ok(192));
        assert_eq!(line.played(u64::from(u16::MAX), 480), Ok(481));
        // Not one frame goes into such packets, or the rate is none.
        assert!(Line::new(Pace::new(48_000, 1000, false), STEREO, 3).is_none());
        assert!(Line::new(Pace::new(3, 1000, false), STEREO, 192).is_none());
    }

    /// Whatever the device says about its clock, and however late the controller and the mixer
    /// are: no packet is longer than there is room for, no more are on their way than there are
    /// places, and what was played never goes back, nor further than what there was.
    #[test]
    fn whatever_happens() {
        let mut state = 0x1234_5678_u32;
        let mut random = |below: u32| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state % below
        };
        for round in 0..300 {
            let rate: u32 = [48_000, 44_100, 96_000, 192_000, 384_000, 8_000, 4_000, 37_800][random(8) as usize];
            let is_fast = random(2) == 0;
            let packets_per_second = if is_fast { 8000 >> random(4) } else { 1000 >> random(4) };
            let sample = [Sample::I16, Sample::I24, Sample::I32][random(3) as usize];
            let layout = Layout::new(sample, 1 + random(8) as u8).unwrap();
            let needed = rate.div_ceil(packets_per_second) as usize * layout.frame_bytes();
            // As many bytes as it needs, or a few more.
            let Ok(packet_bytes) = u16::try_from(needed + [0, 300][random(2) as usize]) else {
                continue;
            };
            let places = 8 + random(233) as usize;
            let mut line = Line::new(Pace::new(rate, packets_per_second, is_fast), layout, packet_bytes).unwrap();
            assert!((needed..=packet_bytes.into()).contains(&line.packet_bytes().into()));
            let (mut sent, mut settled, mut before, mut time, mut mixed) = (0, 0_u64, 0, 0, STEP as u64);
            let (mut bytes, mut lengths) = (Vec::new(), Vec::new());
            for _ in 0..60 {
                // Something that could be right, in both forms, or something that is not.
                let near = u64::from(rate) * u64::from(900 + random(200));
                match random(4) {
                    0 => line.told(&random(u32::MAX).to_le_bytes()[..random(5) as usize]),
                    1 => line.told(&((near << 14) / 1_000_000).to_le_bytes()[..3]),
                    2 => line.told(&((near << 16) / 8_000_000).to_le_bytes()[..4]),
                    _ => {}
                }
                settled += u64::from(random(places as u32 + 1)).min(sent - settled);
                time += u64::from(random(3000));
                let Ok(played) = line.played(settled, time) else {
                    break;
                };
                assert!(played >= before && played <= mixed + 1, "{round}: {played} after {before}, of {mixed}");
                before = played;
                mixed = mixed.max(played);
                while mixed < played + 3 * STEP as u64 {
                    line.put(mixed, &[[1, 1]; STEP]);
                    mixed += STEP as u64;
                    bytes.clear();
                    lengths.clear();
                    line.cut(places, &mut bytes, &mut lengths);
                    sent += lengths.len() as u64;
                    assert_eq!(bytes.len(), lengths.iter().map(|&length| usize::from(length)).sum());
                    let is_whole = |length: &u16| usize::from(*length).is_multiple_of(layout.frame_bytes());
                    assert!(lengths.iter().all(|length| *length <= line.packet_bytes() && is_whole(length)));
                    assert!(sent - settled <= places as u64);
                }
            }
        }
    }

    #[test]
    fn silence_goes_out_first_and_then_the_sound() {
        // 24 bits in four bytes, and at another rate.
        let wide = Layout::new(Sample::I32, 2).unwrap();
        let mut line = Line::new(Pace::new(96_000, 1000, true), wide, 1024).unwrap();
        for step in 1..5 {
            line.put(step * 480, &[[0x1234, -0x1234]; STEP]);
        }
        let (mut bytes, mut lengths) = (Vec::new(), Vec::new());
        line.cut(240, &mut bytes, &mut lengths);
        assert!(lengths.iter().all(|&length| length == 96 * 8) && lengths.len() >= 48);
        let sample = |at: usize| i32::from_le_bytes(bytes[at * 8..at * 8 + 4].try_into().unwrap()) >> 16;
        assert!((0..900).all(|at| sample(at) == 0));
        assert!((1100..4500).all(|at| (sample(at) - 0x1234).abs() < 4));
    }
}
