//! Listens to what a virtual machine has played.
//!
//! QEMU writes it into a file ([`crate::qemu::sound`]). Whether a tone is in it
//! is looked up by its numbers, in pieces of 50 ms: how much of a piece swings as
//! often as the tone does, and how much as often as its neighbours. Everything is
//! computed with whole numbers but the swings themselves, which are rounded to
//! whole numbers before they are used, so the answer is the same on every
//! computer.

use std::f64::consts::PI;
use std::fs;
use std::ops::Range;
use std::path::Path;

use crate::Result;

/// What is heard at one moment: left and right.
type Frame = [i16; 2];

/// How many frames the machine plays in a second. QEMU is told to write as many.
pub const RATE: u32 = 48_000;
/// How long the head of the file is that QEMU writes. What it says about the
/// length of the file is only right if QEMU ended by itself, so it is not looked at.
const HEAD: usize = 44;

/// For how many milliseconds a file with so many bytes plays.
pub fn ms_of(bytes: u64) -> u64 {
    bytes.saturating_sub(HEAD as u64) / size_of::<Frame>() as u64 * 1000 / u64::from(RATE)
}

/// How many frames are looked at together, and how long they last.
const PIECE: usize = 2400;
const PIECE_MS: u32 = 1000 * PIECE as u32 / RATE;
/// How far away the neighbours of a tone are, in hertz. A piece at whose edges the
/// sound fades in and out has nothing of a tone there, and a tone that is some 7 Hz
/// beside the one that is looked for has a hundredth of itself in one of them.
const NEIGHBOUR: u32 = 2 * RATE / PIECE as u32;
/// How much stronger a tone has to be than its neighbours, and than everything else
/// in the piece if it is to be alone: 20 dB.
const STRONGER: u64 = 100;
/// The swings are counted in parts of 2 to this power.
const SWING_BITS: u32 = 14;
/// How loud a tone is, is counted in sixteenths of a step of a sample.
const FINER: i64 = 16;
/// The quietest tone that counts, in these sixteenths: 66 dB below the loudest.
const QUIETEST: u64 = 16 * FINER as u64;
/// The tones that can be told from others.
pub const TONES: Range<u32> = 100..20_000;
/// Of so many pieces of a tone one may be without it: the machine is an emulated
/// one, and what it plays has gaps when this computer has much else to do.
const GAPS: usize = 10;

/// A tone, or several at once, that is looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// How often each of them swings in a second.
    pub tones: Vec<u32>,
    pub ms: u32,
    /// Whether nothing else may be heard with them.
    pub alone: bool,
    /// Where they are to be heard, if not on both sides.
    pub side: Option<Side>,
}

/// One of the two sides, by its place in a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left = 0,
    Right = 1,
}

impl Wanted {
    /// Reads `440`, or `440+1000` for two at once.
    pub fn parse(tones: &str, ms: u32) -> Result<Self> {
        let read = |text: &str| text.parse().ok().filter(|tone| TONES.contains(tone));
        let read: Option<Vec<u32>> = tones.split('+').map(read).collect();
        let tones = read.ok_or_else(|| {
            format!("a tone has {} to {} Hz, and several at once a + in between, not {tones:?}", TONES.start, TONES.end - 1)
        })?;
        let near = |a: &u32, b: &u32| a.abs_diff(*b) <= 2 * NEIGHBOUR;
        if tones.iter().enumerate().any(|(at, a)| tones[..at].iter().any(|b| near(a, b))) {
            return Err(format!("tones within {} Hz of each other cannot be told apart", 2 * NEIGHBOUR).into());
        }
        if ms == 0 {
            return Err("a tone lasts longer than nothing".into());
        }
        Ok(Self { tones, ms, alone: false, side: None })
    }

    fn pieces(&self) -> usize {
        self.ms.div_ceil(PIECE_MS) as usize
    }

    /// The words for it: "440 Hz and 1000 Hz".
    fn name(&self) -> String {
        let tones: Vec<String> = self.tones.iter().map(|tone| format!("{tone} Hz")).collect();
        let side = match self.side {
            None => "",
            Some(Side::Left) => " at the left alone",
            Some(Side::Right) => " at the right alone",
        };
        tones.join(" and ") + side
    }
}

/// Where a tone was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The pieces of the recording.
    pub pieces: Range<usize>,
    /// How many of them have the tone.
    pub heard: usize,
}

impl Found {
    /// The words for it.
    pub fn describe(&self, wanted: &Wanted) -> String {
        let (heard, all) = (self.heard, self.pieces.len());
        format!("{} from {} on, in {heard} of {all} pieces of {PIECE_MS} ms", wanted.name(), moment(self.pieces.start))
    }
}

/// The moment a piece begins, in seconds.
fn moment(piece: usize) -> String {
    let ms = piece * PIECE_MS as usize;
    format!("{}.{:02} s", ms / 1000, ms % 1000 / 10)
}

/// How a tone swings over a piece, in two forms a quarter of a swing apart: one of
/// them, or both together, are in step with it wherever it begins. Both come from
/// nothing at the beginning of the piece and go back to nothing at its end.
struct Swing([Vec<i64>; 2]);

impl Swing {
    fn new(tone: u32) -> Self {
        let at = |frame: usize| 2.0 * PI * f64::from(tone) * frame as f64 / f64::from(RATE);
        let form = |swing: fn(f64) -> f64| (0..PIECE).map(|frame| whole(fade(frame) * swing(at(frame)))).collect();
        Self([form(f64::cos), form(f64::sin)])
    }
}

fn whole(part: f64) -> i64 {
    (part * f64::from(1 << SWING_BITS)).round() as i64
}

/// How much of a frame of a piece is looked at.
fn fade(frame: usize) -> f64 {
    0.5 - 0.5 * (2.0 * PI * (frame as f64 + 0.5) / PIECE as f64).cos()
}

/// One channel of a piece.
type Channel = Vec<i64>;

/// How loud a tone is in one channel of a piece: the square of how far it swings, in
/// sixteenths of a step of a sample.
fn loudness(channel: &Channel, swing: &Swing) -> u64 {
    // The sum of a tone with its own swing: a quarter of all frames for each step.
    const WHOLE: i64 = (PIECE as i64 / 4) << SWING_BITS;
    let part = |form: &Vec<i64>| {
        let sum: i64 = channel.iter().zip(form).map(|(sample, swing)| sample * swing).sum();
        (sum * FINER / WHOLE).unsigned_abs().pow(2)
    };
    swing.0.iter().map(part).sum()
}

/// How loud everything in one channel of a piece is together, in the same unit: what
/// a single tone would have that is as strong as all of it.
fn everything(channel: &Channel, fades: &[i64]) -> u64 {
    // The sum of the squares of a tone: half of them for its swing, and three
    // eighths of that for the way it comes and goes.
    const WHOLE: u64 = PIECE as u64 * 3 / 16;
    let part = |(sample, fade): (&i64, &i64)| ((sample * fade * FINER) >> SWING_BITS).unsigned_abs().pow(2);
    channel.iter().zip(fades).map(part).sum::<u64>() / WHOLE
}

/// What a machine has played, from its start to its end. While nothing is played
/// QEMU writes nothing, so what is silent in between can be missing.
pub struct Recording {
    frames: Vec<Frame>,
}

impl Recording {
    /// Reads the file. If there is none, nothing was played: QEMU makes it for the first
    /// device that is ready to play.
    pub fn read(file: &Path) -> Result<Self> {
        if !file.try_exists()? {
            return Ok(Self { frames: Vec::new() });
        }
        let bytes = fs::read(file).map_err(|e| format!("cannot read what was played, {}: {e}", file.display()))?;
        Self::from_bytes(&bytes).map_err(|e| format!("{}: {e}", file.display()).into())
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let (head, sound) = bytes.split_at_checked(HEAD).ok_or("it is too short for a file with sound")?;
        let short = |at: usize| u16::from_le_bytes([head[at], head[at + 1]]);
        let rate = u32::from_le_bytes([head[24], head[25], head[26], head[27]]);
        let parts = [&head[..4], &head[8..16], &head[36..40]];
        if parts != [b"RIFF" as &[u8], b"WAVEfmt ", b"data"] {
            return Err("it does not begin as QEMU writes such a file".into());
        }
        if (short(20), short(22), rate, short(34)) != (1, 2, RATE, 16) {
            return Err(format!("it has another form than {RATE} frames a second, two channels and 16 bits").into());
        }
        Ok(Self::of(sound))
    }

    /// What is in these bytes: 48,000 frames a second, of two channels with 16 bits each.
    pub fn of(sound: &[u8]) -> Self {
        // A frame that was cut off at the end is left out.
        let (frames, _) = sound.as_chunks::<4>();
        let frame = |&[a, b, c, d]: &[u8; 4]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])];
        Self { frames: frames.iter().map(frame).collect() }
    }

    /// How many whole pieces there are.
    fn pieces(&self) -> usize {
        self.frames.len() / PIECE
    }

    /// The left and the right side of a piece.
    fn channels(&self, piece: usize) -> [Channel; 2] {
        let frames = &self.frames[piece * PIECE..][..PIECE];
        [0, 1].map(|side| frames.iter().map(|frame| i64::from(frame[side])).collect())
    }

    /// The first frame, if there is one, that is no silence.
    fn first_sound(&self) -> Option<usize> {
        self.frames.iter().position(|frame| *frame != [0, 0])
    }

    /// Fails if anything at all is heard.
    pub fn is_silent(&self) -> Result<()> {
        match self.first_sound() {
            None => Ok(()),
            Some(frame) => Err(format!("something is heard from {} on: {}", moment(frame / PIECE), self.outline()).into()),
        }
    }

    /// Fails if the machine has played for longer than so many milliseconds, whatever that
    /// was.
    pub fn is_over_after(&self, ms: u32) -> Result<()> {
        let played = self.frames.len() * 1000 / RATE as usize;
        if played <= ms as usize {
            return Ok(());
        }
        Err(format!("the machine has played for {played} ms, not {ms} at the most: {}", self.outline()).into())
    }

    /// Looks from the piece `from` on for a time in which nothing at all is heard.
    pub fn find_silence(&self, ms: u32, from: usize) -> Result<Range<usize>> {
        let is_silent = |piece: usize| self.frames[piece * PIECE..][..PIECE].iter().all(|frame| *frame == [0, 0]);
        let long = ms.div_ceil(PIECE_MS).max(1) as usize;
        let mut silent = 0;
        for piece in from..self.pieces() {
            silent = if is_silent(piece) { silent + 1 } else { 0 };
            if silent == long {
                return Ok(piece + 1 - long..piece + 1);
            }
        }
        Err(format!("there are no {ms} ms of silence behind {}. This was played: {}", moment(from), self.outline()).into())
    }

    /// Looks for the tones from the piece `from` on: the first place where they are
    /// heard on both sides, or on the one that is wanted and not on the other, for as long
    /// as wanted, but for a gap here and there.
    pub fn find(&self, wanted: &Wanted, from: usize) -> Result<Found> {
        let swings: Vec<[Swing; 3]> =
            wanted.tones.iter().map(|&tone| [tone, tone - NEIGHBOUR, tone + NEIGHBOUR].map(Swing::new)).collect();
        let fades: Vec<i64> = (0..PIECE).map(|frame| whole(fade(frame))).collect();
        let is_heard = |channel: &Channel| {
            let mut together = 0;
            for [swing, below, above] in &swings {
                let tone = loudness(channel, swing);
                let beside = [below, above].into_iter().any(|swing| loudness(channel, swing) * STRONGER > tone);
                if tone < QUIETEST * QUIETEST || beside {
                    return false;
                }
                together += tone;
            }
            !wanted.alone || everything(channel, &fades).saturating_sub(together) * STRONGER <= together
        };
        let is_right = |piece: usize| {
            let heard = self.channels(piece).each_ref().map(is_heard);
            match wanted.side {
                None => heard == [true; 2],
                Some(side) => heard[side as usize] && !heard[1 - side as usize],
            }
        };
        let heard: Vec<bool> = (from..self.pieces()).map(is_right).collect();
        let long = wanted.pieces();
        let count = |pieces: &[bool]| pieces.iter().filter(|heard| **heard).count();
        let begins = |at: &usize| heard[*at] && count(&heard[*at..][..long]) >= long - long / GAPS;
        if let Some(at) = (0..(heard.len() + 1).saturating_sub(long)).find(begins) {
            let pieces = from + at..from + at + long;
            return Ok(Found { heard: count(&heard[at..][..long]), pieces });
        }
        let behind = if from == 0 { String::new() } else { format!(" behind {}", moment(from)) };
        let alone = if wanted.alone { " and nothing else" } else { "" };
        Err(format!(
            "{}{alone} is not heard for {} ms{behind}, only in {} pieces of {PIECE_MS} ms in all. This was played: {}",
            wanted.name(),
            wanted.ms,
            count(&heard),
            self.outline()
        )
        .into())
    }

    /// What was played, in words, for somebody who has to find out why it was not
    /// what it should be: from when on which tone was the strongest.
    fn outline(&self) -> String {
        /// The tones that are looked at, and how many changes are told.
        const TRIED: Range<u32> = 5..200;
        const TOLD: usize = 16;
        let swings: Vec<(u32, Swing)> = TRIED.map(|tone| tone * RATE / PIECE as u32).map(|tone| (tone, Swing::new(tone))).collect();
        let mut told: Vec<(usize, Option<u32>)> = Vec::new();
        for piece in 0..self.pieces() {
            let [left, right] = self.channels(piece);
            let both: Channel = left.iter().zip(&right).map(|(left, right)| (left + right) / 2).collect();
            let strongest = swings.iter().map(|(tone, swing)| (loudness(&both, swing), *tone)).max();
            let tone = strongest.filter(|(loudness, _)| *loudness >= QUIETEST * QUIETEST).map(|(_, tone)| tone);
            if told.last().is_none_or(|(_, last)| *last != tone) {
                told.push((piece, tone));
            }
        }
        let mut words: Vec<String> = told
            .iter()
            .take(TOLD)
            .map(|(piece, tone)| {
                let what = tone.map_or("nothing".to_string(), |tone| format!("about {tone} Hz"));
                format!("{what} from {} on", moment(*piece))
            })
            .collect();
        if told.len() > TOLD {
            words.push(format!("{} more changes", told.len() - TOLD));
        }
        words.push(format!("the end at {}", moment(self.pieces())));
        words.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file as QEMU writes it, with a head that was not finished.
    fn file(frames: &[Frame]) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x80\xBB\0\0\0\xEE\x02\0\x04\0\x10\0data\0\0\0\0".to_vec();
        bytes.extend(frames.iter().flatten().flat_map(|sample| sample.to_le_bytes()));
        bytes
    }

    fn recording(frames: &[Frame]) -> Recording {
        Recording::from_bytes(&file(frames)).unwrap()
    }

    /// Tones at once for a time: how often each swings, and how far.
    fn played(tones: &[(f64, f64)], ms: usize) -> Vec<Frame> {
        let sample = |frame: usize| {
            let swing = |(tone, far): &(f64, f64)| far * (2.0 * PI * tone * frame as f64 / f64::from(RATE) + 1.0).sin();
            tones.iter().map(swing).sum::<f64>().round() as i16
        };
        (0..ms * RATE as usize / 1000).map(|frame| [sample(frame); 2]).collect()
    }

    fn found(recording: &Recording, tones: &str, ms: u32, alone: bool) -> Option<Range<usize>> {
        let wanted = Wanted { alone, ..Wanted::parse(tones, ms).unwrap() };
        recording.find(&wanted, 0).ok().map(|found| found.pieces)
    }

    #[test]
    fn a_tone_is_found_where_it_is() {
        // 320 ms of nothing: the tone begins in the middle of a piece.
        let sound = recording(&[played(&[], 320), played(&[(440.0, 8000.0)], 2000), played(&[], 500)].concat());
        assert_eq!(found(&sound, "440", 1900, true), Some(7..45));
        assert_eq!(found(&sound, "440", 2000, false), Some(7..47));
        assert_eq!(found(&sound, "440", 2500, false), None);
        for other in ["400", "480", "880", "1000", "220"] {
            assert_eq!(found(&sound, other, 50, false), None, "{other}");
        }
        let wanted = Wanted::parse("440", 1900).unwrap();
        let place = sound.find(&wanted, 0).unwrap();
        assert_eq!(place.describe(&wanted), "440 Hz from 0.35 s on, in 38 of 38 pieces of 50 ms");
        // Behind it there is none.
        let error = sound.find(&wanted, place.pieces.end).unwrap_err().to_string();
        assert_eq!(
            error,
            "440 Hz is not heard for 1900 ms behind 2.25 s, only in 1 pieces of 50 ms in all. This was played: nothing from \
             0.00 s on, about 440 Hz from 0.30 s on, nothing from 2.35 s on, the end at 2.80 s"
        );
    }

    #[test]
    fn a_tone_on_one_side_is_told_from_one_on_both() {
        let left = played(&[(440.0, 8000.0)], 1000).iter().map(|frame| [frame[0], 0]).collect::<Vec<_>>();
        let right = played(&[(550.0, 8000.0)], 1000).iter().map(|frame| [0, frame[0]]).collect::<Vec<_>>();
        let sound = recording(&[left, right, played(&[(700.0, 8000.0)], 1000)].concat());
        let found = |tone: &str, side| {
            let wanted = Wanted { side, alone: true, ..Wanted::parse(tone, 900).unwrap() };
            sound.find(&wanted, 0).map(|found| (found.pieces.start, found.describe(&wanted))).ok()
        };
        let is_at = |tone, side| found(tone, side).map(|(start, _)| start);
        assert_eq!([None, Some(Side::Left), Some(Side::Right)].map(|side| is_at("440", side)), [None, Some(0), None]);
        assert_eq!([None, Some(Side::Left), Some(Side::Right)].map(|side| is_at("550", side)), [None, None, Some(20)]);
        assert_eq!([None, Some(Side::Left), Some(Side::Right)].map(|side| is_at("700", side)), [Some(40), None, None]);
        assert!(found("550", Some(Side::Right)).unwrap().1.starts_with("550 Hz at the right alone from 1.00 s on"));
    }

    #[test]
    fn a_tone_that_is_a_little_too_high_or_too_low_is_another_one() {
        for (hertz, is_it) in [(440.0, true), (443.0, true), (437.0, true), (451.0, false), (429.0, false), (404.25, false), (478.9, false)] {
            let sound = recording(&played(&[(hertz, 20_000.0)], 1000));
            assert_eq!(found(&sound, "440", 900, false).is_some(), is_it, "{hertz}");
        }
        // What a tone beside it has more than the one that is looked for counts as something else.
        assert!(found(&recording(&played(&[(441.0, 20_000.0)], 1000)), "440", 900, true).is_some());
        assert!(found(&recording(&played(&[(443.0, 20_000.0)], 1000)), "440", 900, true).is_none());
    }

    #[test]
    fn the_quiet_ones_count_down_to_a_limit() {
        for (far, counts) in [(32_767.0, true), (300.0, true), (20.0, true), (12.0, false), (0.0, false)] {
            let sound = recording(&played(&[(1000.0, far)], 1000));
            assert_eq!(found(&sound, "1000", 1000, false).is_some(), counts, "{far}");
        }
    }

    #[test]
    fn two_tones_at_once_and_the_one_that_goes_on() {
        let both = played(&[(440.0, 8000.0), (1000.0, 6000.0)], 1000);
        let sound = recording(&[played(&[(440.0, 8000.0)], 1000), both, played(&[(1000.0, 6000.0)], 1000)].concat());
        assert_eq!(found(&sound, "440+1000", 500, true), Some(20..30));
        assert_eq!(found(&sound, "440", 2000, false), Some(0..40));
        // Alone it is heard for one second, and the other for the last one.
        assert_eq!(found(&sound, "440", 1000, true), Some(0..20));
        assert_eq!(found(&sound, "440", 1500, true), None);
        assert_eq!(found(&sound, "1000", 1000, true), Some(40..60));
        // One after the other in the order they were played, and not the other way.
        let [first, second] = ["440", "1000"].map(|tone| Wanted { alone: true, ..Wanted::parse(tone, 1000).unwrap() });
        let place = sound.find(&first, 0).unwrap();
        assert_eq!(sound.find(&second, place.pieces.end).unwrap().pieces, 40..60);
        assert!(sound.find(&first, 60).is_err());
    }

    #[test]
    fn a_gap_is_let_pass_and_many_are_not() {
        let with_gaps = |every: usize| {
            let mut frames = played(&[(440.0, 8000.0)], 2000);
            for piece in frames.chunks_mut(PIECE).skip(1).step_by(every) {
                piece[1000..1500].fill([0, 0]);
            }
            recording(&frames)
        };
        assert_eq!(with_gaps(12).find(&Wanted::parse("440", 2000).unwrap(), 0).unwrap().heard, 36);
        assert_eq!(found(&with_gaps(6), "440", 2000, false), None);
    }

    #[test]
    fn both_sides_have_to_play() {
        let mut frames = played(&[(440.0, 8000.0)], 1000);
        assert!(found(&recording(&frames), "440", 1000, true).is_some());
        frames.iter_mut().for_each(|frame| frame[1] = 0);
        assert_eq!(found(&recording(&frames), "440", 50, false), None);
    }

    #[test]
    fn noise_is_no_tone_and_no_silence() {
        let mut state = 1u32;
        let mut noise = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 18) as i16
        };
        let sound = recording(&(0..48_000).map(|_| [noise(), noise()]).collect::<Vec<_>>());
        for tone in ["100", "440", "1000", "19000"] {
            assert_eq!(found(&sound, tone, 100, false), None, "{tone}");
        }
        assert!(sound.is_silent().is_err());
    }

    #[test]
    fn silence_is_nothing_at_all() {
        assert!(recording(&[]).is_silent().is_ok());
        assert!(recording(&played(&[], 700)).is_silent().is_ok());
        // One click is enough, also behind the last whole piece.
        let mut frames = played(&[], 710);
        *frames.last_mut().unwrap() = [0, -1];
        let error = recording(&frames).is_silent().unwrap_err().to_string();
        assert_eq!(error, "something is heard from 0.70 s on: nothing from 0.00 s on, the end at 0.70 s");
        assert_eq!(found(&recording(&[]), "440", 50, false), None);
        let nothing = Recording::read(Path::new("no such file")).unwrap();
        assert!(nothing.is_silent().is_ok() && nothing.find_silence(50, 0).is_err());
    }

    #[test]
    fn how_long_was_played() {
        let sound = recording(&[played(&[(440.0, 8000.0)], 700), played(&[], 800)].concat());
        assert!(sound.is_over_after(1500).is_ok() && recording(&[]).is_over_after(1).is_ok());
        let error = sound.is_over_after(1499).unwrap_err().to_string();
        assert!(error.starts_with("the machine has played for 1500 ms, not 1499 at the most: about 440 Hz"), "{error}");
    }

    #[test]
    fn silence_in_the_middle() {
        let tone = |ms| played(&[(440.0, 8000.0)], ms);
        let mut frames = [tone(1000), played(&[], 520), tone(1000), played(&[], 700)].concat();
        let sound = recording(&frames);
        assert_eq!(sound.find_silence(500, 0).unwrap(), 20..30);
        assert_eq!(sound.find_silence(500, 10).unwrap(), 20..30);
        assert_eq!(sound.find_silence(500, 25).unwrap(), 51..61);
        assert!(sound.find_silence(500, 60).is_err());
        // One click is enough here, too.
        frames[25 * PIECE] = [1, 0];
        assert_eq!(recording(&frames).find_silence(300, 0).unwrap(), 51..57);
        let error = recording(&frames).find_silence(1000, 5).unwrap_err().to_string();
        assert!(error.starts_with("there are no 1000 ms of silence behind 0.25 s. This was played: about 440 Hz"), "{error}");
    }

    #[test]
    fn a_file_is_what_qemu_writes_or_none() {
        let whole = file(&played(&[(440.0, 8000.0)], 100));
        let cut_off = Recording::from_bytes(&whole[..whole.len() - 3]).unwrap();
        assert_eq!(cut_off.frames.len(), 4799);
        for length in 0..HEAD {
            assert!(Recording::from_bytes(&whole[..length]).is_err(), "{length}");
        }
        // Another beginning, one channel, 44,100 frames, 8 bits.
        for (at, byte) in [(0, b'X'), (12, b'X'), (36, b'X'), (22, 1), (24, 0x44), (34, 8)] {
            let mut other = whole.clone();
            other[at] = byte;
            assert!(Recording::from_bytes(&other).is_err(), "{at}");
        }
    }

    #[test]
    fn what_can_be_looked_for() {
        assert_eq!(Wanted::parse("440+1000", 2000).unwrap().tones, [440, 1000]);
        for wrong in ["", "440+", "+440", "four", "99", "20000", "440+500", "440+440", "440 1000", "-440"] {
            assert!(Wanted::parse(wrong, 1000).is_err(), "{wrong:?}");
        }
        assert!(Wanted::parse("440", 0).is_err());
        assert_eq!(Wanted::parse("440", 1).unwrap().pieces(), 1);
        assert_eq!(Wanted::parse("440", 2000).unwrap().pieces(), 40);
    }
}
