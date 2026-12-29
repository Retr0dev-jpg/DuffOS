//! Something with a clock of its own that plays: a headset, or a box with a socket for
//! one. It hears every packet, plays as fast as its own clock goes, and says how fast that is.
//! Its time is counted in the packets that come, one for each turn of the bus. So whether
//! it runs dry, or has more than it can keep, does not depend on how busy this computer is, but
//! only on whether the machine has listened to it.
//!
//! How it is plugged in says what it is:
//!
//! - with nothing behind `plug`: a headset with a microphone. It speaks version 1.0 of the
//!   specification at 12 Mbit/s, and takes 44,100 and 48,000 frames a second with 16 or 24 bits;
//! - `converter`: the box with a socket. It speaks version 2.0 at 480 Mbit/s, with 24 bits in
//!   four bytes, 96,000 frames as well, and a clock that is chosen from two;
//! - `fast` or `slow`: its clock is wrong by [`WRONG`] millionths, forty times as much as that
//!   of a good one;
//! - `cd`: it takes 44,100 frames a second and nothing else;
//! - `nonsense`: what it says about its clock cannot be. That itself is right;
//! - `stalls`: it refuses whatever it is asked or told about its sound;
//! - `silent`: it does not answer that at all;
//! - `late`: while it plays it takes its time ([`LATE_MS`]) for whatever it is asked or told about
//!   its sound;
//! - `keys`: it has keys as well, like a keyboard (`key a`), and does not say a word when it is
//!   told which lights are on. Until the machine has had enough of that it can ask nothing else of it.
//!
//! If nothing comes for a while in the middle of its stream, whoever wears it hears nothing. That
//! is in what it has played, by the clock of this computer, and it says for how long it was
//! ([`UNHEARD_MS`]).
//!
//! What it has played it hands over when its stream ends, for the step `usb-sound`.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::Result;
use crate::sound;

use super::Device;
use super::descriptors::{Answer, Descriptors, INTERRUPT, REPORTS, Setup, configuration, device, endpoint, hid, interface as hid_interface};
use super::keyboard::{self, Keyboard};

pub const NAME: &str = "headset";
const HEADSET: u16 = 5;
const CONVERTER: u16 = 6;
const CLASS_SOUND: u8 = 1;
/// The subclasses of the interface that controls, and of one with a stream.
const CONTROL: u8 = 1;
const STREAMING: u8 = 2;
/// The protocol of version 2.0.
const VERSION_2: u8 = 0x20;
/// What it hears comes here, how fast it is goes there, and there is what is spoken into it.
const EARS: u8 = 0x01;
const PACE: u8 = 0x83;
const VOICE: u8 = 0x84;
/// The interface with the ears.
const STREAM: u8 = 1;
/// The interface with the keys, and the request that tells it its lights.
const KEYS: u8 = 3;
const TELL_LIGHTS: (u8, u8) = (0x21, 0x09);
/// Its units: what sets the volume, and in version 2.0 what chooses the clock, and the clocks.
const VOLUME: u8 = 5;
const CHOICE: u8 = 10;
const CLOCK: u8 = 11;
const CLOCK_OUTSIDE: u8 = 12;
/// How wrong the clock is of one that is fast or slow, in millionths.
const WRONG: i64 = 2_000;
/// It begins to play when it has so much, and can keep so much, in milliseconds.
const BEGINS_AT_MS: u32 = 4;
const ROOM_MS: u32 = 12;
/// So long one takes for an answer that is `late`.
const LATE_MS: u64 = 800;
/// A pause of so many milliseconds between two packets is one that the machine has made. This
/// computer and QEMU make some as well when they are busy, and those are shorter: the machine
/// hands its packets over some 30 ms before their turn.
const UNHEARD_MS: u64 = 200;
/// The volumes it has, in parts of a decibel of which there are 256.
const LEAST: i16 = -50 * 256;
const MOST: i16 = 0;
const STEP: i16 = 128;

/// What it does with what it is asked about its sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Manner {
    Good,
    Stalls,
    Silent,
    Late,
}

pub struct Headset {
    descriptors: Descriptors,
    manner: Manner,
    is_converter: bool,
    /// How wrong its clock is, in millionths.
    wrong: i64,
    talks_nonsense: bool,
    keys: Option<Keyboard>,
    /// The frames a second that it was told to play.
    rate: u32,
    /// How many bytes a sample has in the setting it is in.
    sample_bytes: usize,
    /// While its interface is in a setting with a stream.
    playing: Option<Playing>,
    /// What it has played, and what there is to say about that.
    played: Vec<Vec<u8>>,
    said: Vec<String>,
}

/// What it does while packets come.
struct Playing {
    rate: u32,
    /// How many packets come in a second, and how many frames it plays in that time,
    /// in millionths of a frame.
    packets_per_second: u64,
    speed: u64,
    /// What it has and has not played yet, and the part of a frame that it is at.
    kept: VecDeque<[i16; 2]>,
    rest: u64,
    has_begun: bool,
    heard: Vec<[i16; 2]>,
    dry: usize,
    too_much: usize,
    packets: u64,
    /// When the last one came, and for how many milliseconds none did in all.
    last: Option<Instant>,
    unheard_ms: u64,
    /// The packets about its pace that were sent.
    told: u64,
}

impl Playing {
    fn new(rate: u32, packets_per_second: u32, wrong: i64) -> Self {
        Self {
            rate,
            packets_per_second: packets_per_second.into(),
            speed: (i64::from(rate) * (1_000_000 + wrong)) as u64,
            kept: VecDeque::new(),
            rest: 0,
            has_begun: false,
            heard: Vec::new(),
            dry: 0,
            too_much: 0,
            packets: 0,
            last: None,
            unheard_ms: 0,
            told: 0,
        }
    }

    fn frames_in(&self, ms: u32) -> usize {
        (self.rate * ms / 1000) as usize
    }

    /// A packet comes at this moment, and the time until the next one passes.
    fn hear(&mut self, frames: impl Iterator<Item = [i16; 2]>, now: Instant) {
        self.packets += 1;
        let pause = self.last.replace(now).map_or(Duration::ZERO, |last| now.duration_since(last));
        if pause >= Duration::from_millis(UNHEARD_MS) {
            let ms = pause.as_millis() as u32;
            self.unheard_ms += u64::from(ms);
            self.heard.extend(self.kept.drain(..));
            self.heard.extend(std::iter::repeat_n([0; 2], self.frames_in(ms)));
            self.has_begun = false;
        }
        self.kept.extend(frames);
        if self.kept.len() > self.frames_in(ROOM_MS) {
            self.kept.truncate(self.frames_in(ROOM_MS));
            self.too_much += 1;
        }
        self.has_begun |= self.kept.len() >= self.frames_in(BEGINS_AT_MS);
        if !self.has_begun {
            return;
        }
        self.rest += self.speed;
        let whole = self.packets_per_second * 1_000_000;
        let frames = (self.rest / whole) as usize;
        self.rest %= whole;
        if frames > self.kept.len() {
            // It is silent until it has enough again.
            self.has_begun = false;
            self.dry += 1;
        }
        self.heard.extend(self.kept.drain(..frames.min(self.kept.len())));
    }

    /// How many frames it wants for a turn of the bus, `turns` of which make a second, with so
    /// many bits behind the point. If it has more or less than it likes, it says a little less
    /// or more than its clock does.
    fn pace(&self, turns: u64, bits: u32) -> u32 {
        let missing = self.frames_in(BEGINS_AT_MS) as i64 - self.kept.len() as i64;
        // As much as makes up for it in a second.
        let speed = self.speed as i64 + missing * 1_000_000;
        ((speed as u64) << bits).div_ceil(turns * 1_000_000) as u32
    }

    /// What it has played, as [`sound::Recording::of`] takes it.
    fn recording(&self) -> Vec<u8> {
        let (from, to) = (u64::from(self.rate), u64::from(sound::RATE));
        let count = self.heard.len().saturating_sub(1) as u64 * to / from;
        let at = |place: u64| {
            // Between two frames, as far as the moment is from each.
            let (frame, part) = ((place * from / to) as usize, (place * from % to) as i64);
            [0, 1].map(|side| {
                let [this, next] = [0, 1].map(|further| i64::from(self.heard[frame + further][side]));
                (this + (next - this) * part / to as i64) as i16
            })
        };
        (0..count).flat_map(at).flat_map(i16::to_le_bytes).collect()
    }

    fn describe(&self) -> String {
        let ms = self.heard.len() as u64 * 1000 / u64::from(self.rate);
        let times = |count: usize| if count == 0 { "never".to_string() } else { format!("{count} times") };
        let unheard = if self.unheard_ms == 0 { "never".to_string() } else { format!("for {} ms", self.unheard_ms) };
        format!(
            "played for {ms} ms with {} frames a second; it ran dry: {}; it had too much: {}; nothing came: {unheard}",
            self.rate,
            times(self.dry),
            times(self.too_much)
        )
    }
}

impl Headset {
    pub fn new() -> Self {
        Self::with(&[]).expect("without a word it can be plugged in")
    }

    fn with(words: &[&str]) -> Result<Self> {
        let mut headset = Self {
            descriptors: Descriptors {
                device: device(HEADSET, 1),
                configurations: Vec::new(),
                product: "Lab Headset",
                texts: Vec::new(),
                report: None,
            },
            manner: Manner::Good,
            is_converter: false,
            wrong: 0,
            talks_nonsense: false,
            keys: None,
            rate: 44_100,
            sample_bytes: 0,
            playing: None,
            played: Vec::new(),
            said: Vec::new(),
        };
        let mut rates = &[44_100, 48_000][..];
        for word in words {
            match *word {
                "converter" => headset.is_converter = true,
                "fast" => headset.wrong = WRONG,
                "slow" => headset.wrong = -WRONG,
                "cd" => rates = &[44_100],
                "nonsense" => headset.talks_nonsense = true,
                // Nobody could tell them which of two they should have.
                "stalls" => (headset.manner, headset.rate, rates) = (Manner::Stalls, 48_000, &[48_000]),
                "silent" => (headset.manner, headset.rate, rates) = (Manner::Silent, 48_000, &[48_000]),
                "late" => headset.manner = Manner::Late,
                "keys" => headset.keys = Some(Keyboard::new()),
                _ => return Err(format!("{NAME} cannot be plugged in as: {}", words.join(" ")).into()),
            }
        }
        headset.descriptors.configurations = vec![if headset.is_converter { of_a_converter() } else { of_a_headset(rates, headset.keys.is_some()) }];
        if headset.keys.is_some() {
            headset.descriptors.report = Some(keyboard::REPORTS.to_vec());
        }
        if headset.is_converter {
            headset.descriptors.device = device(CONVERTER, 1);
            headset.descriptors.product = "Lab Converter";
        }
        Ok(headset)
    }

    /// How many turns the bus has in a second.
    fn turns(&self) -> u32 {
        if self.is_converter { 8000 } else { 1000 }
    }

    /// What there is behind a request about its sound, by its unit or its endpoint.
    fn answer(&mut self, setup: Setup, data: &[u8], said: &mut Vec<String>) -> Option<Vec<u8>> {
        let done = Some(Vec::new());
        let [channel, control] = setup.value.to_le_bytes();
        let [_, unit] = setup.index.to_le_bytes();
        let to_it = |bytes: &[u8]| i16::from_le_bytes([bytes[0], bytes[1]]);
        match (self.is_converter, setup.what(), unit, control, data) {
            // The volume of version 1.0, of each side, and silence for both.
            (false, (0xA1, 0x82), VOLUME, 2, _) => Some(LEAST.to_le_bytes().to_vec()),
            (false, (0xA1, 0x83), VOLUME, 2, _) => Some(MOST.to_le_bytes().to_vec()),
            (false, (0xA1, 0x84), VOLUME, 2, _) => Some(STEP.to_le_bytes().to_vec()),
            // That of version 2.0.
            (true, (0xA1, 2), VOLUME, 2, _) => {
                Some([1_i16, LEAST, MOST, STEP].iter().flat_map(|number| number.to_le_bytes()).collect())
            }
            (_, (0x21, 1), VOLUME, 2, data @ [_, _]) => {
                let level = f64::from(to_it(data)) / 256.0;
                said.push(format!("volume {level:.1} dB on channel {channel}"));
                done
            }
            (_, (0x21, 1), VOLUME, 1, [mute]) => {
                said.push(if *mute == 0 { "is not mute" } else { "is mute" }.into());
                done
            }
            // How fast it is to play: the endpoint in version 1.0, the clock in version 2.0.
            (false, (0x22, 1), 0, 1, &[a, b, c]) if setup.index == EARS.into() => self.play_at(u32::from_le_bytes([a, b, c, 0]), said),
            (true, (0x21, 1), CLOCK, 1, &[a, b, c, d]) => self.play_at(u32::from_le_bytes([a, b, c, d]), said),
            (true, (0xA1, 1), CLOCK, 1, _) => Some(self.rate.to_le_bytes().to_vec()),
            (true, (0xA1, 2), CLOCK, 1, _) => {
                let span = |rate: u32| [rate.to_le_bytes(), rate.to_le_bytes(), [0; 4]].concat();
                Some([&[3, 0][..], &[44_100, 48_000, 96_000].map(span).concat()].concat())
            }
            (true, (0xA1, 1), CHOICE, 1, _) => Some(vec![1]),
            _ => None,
        }
    }

    /// The answer to a request about its sound that it does not think about for long.
    fn answer_now(&mut self, setup: Setup, data: &[u8], said: &mut Vec<String>) -> Answer {
        match self.answer(setup, data, said) {
            Some(mut answer) => {
                answer.truncate(setup.length.into());
                Answer::Data(answer)
            }
            None => Answer::Stall,
        }
    }

    fn play_at(&mut self, rate: u32, said: &mut Vec<String>) -> Option<Vec<u8>> {
        said.push(format!("{rate} frames a second"));
        self.rate = rate;
        // In version 1.0 it is told that when its stream has begun already.
        if let Some(playing) = &mut self.playing {
            *playing = Playing::new(rate, playing.packets_per_second as u32, self.wrong);
        }
        Some(Vec::new())
    }

    /// Its stream is over.
    fn end(&mut self) {
        if let Some(playing) = self.playing.take().filter(|playing| playing.packets > 0) {
            self.said.push(playing.describe());
            self.played.push(playing.recording());
        }
    }
}

/// An interface for sound in one of its settings.
fn interface(number: u8, setting: u8, subclass: u8, protocol: u8, endpoints: u8) -> [u8; 9] {
    [9, 4, number, setting, endpoints, CLASS_SOUND, subclass, protocol, 0]
}

/// Its units of version 1.0: from the computer over the volume to the ears, and from the
/// microphone to the computer. Behind them come the keys, if it has any.
fn of_a_headset(rates: &[u32], has_keys: bool) -> Vec<u8> {
    let rates_in_bytes: Vec<u8> = rates.iter().flat_map(|rate| rate.to_le_bytes()[..3].to_vec()).collect();
    let stream = |setting: u8, bytes: u8| {
        let format = [&[8 + rates_in_bytes.len() as u8, 0x24, 2, 1, 2, bytes, 8 * bytes, rates.len() as u8], &rates_in_bytes[..]].concat();
        // A millisecond with one frame more than there are in it.
        let [low, high] = (49 * 2 * u16::from(bytes)).to_le_bytes();
        [
            &interface(STREAM, setting, STREAMING, 0, 2)[..],
            &[7, 0x24, 1, 1, 1, 1, 0],
            &format,
            // It has its own clock, and the endpoint that says how fast that is.
            &[9, 5, EARS, 0x05, low, high, 1, 0, PACE],
            &[7, 0x25, 1, u8::from(rates.len() > 1), 0, 0, 0],
            &[9, 5, PACE, 0x11, 3, 0, 1, 3, 0],
        ]
        .concat()
    };
    let body = [
        &interface(0, 0, CONTROL, 0, 0)[..],
        &[10, 0x24, 1, 0, 1, 61, 0, 2, 1, 2],
        &[12, 0x24, 2, 1, 1, 1, 0, 2, 3, 0, 0, 0],
        &[10, 0x24, 6, VOLUME, 1, 1, 0b01, 0b10, 0b10, 0],
        &[9, 0x24, 3, 6, 2, 4, 0, VOLUME, 0],
        &[12, 0x24, 2, 2, 4, 2, 0, 1, 0, 0, 0, 0],
        &[9, 0x24, 3, 7, 1, 1, 0, 2, 0],
        &interface(STREAM, 0, STREAMING, 0, 0),
        &stream(1, 2),
        &stream(2, 3),
        &interface(2, 0, STREAMING, 0, 0),
        &interface(2, 1, STREAMING, 0, 1),
        &[7, 0x24, 1, 7, 1, 1, 0],
        &[11, 0x24, 2, 1, 1, 2, 16, 1, 0x80, 0xBB, 0],
        &[9, 5, VOICE, 0x0D, 96, 0, 1, 0, 0],
        &[7, 0x25, 1, 0, 0, 0, 0],
    ]
    .concat();
    let keys = [hid_interface(KEYS, 0, 0, 1), hid(keyboard::REPORTS.len() as u16), endpoint(REPORTS, INTERRUPT, 64, 4)].concat();
    match has_keys {
        true => configuration(1, 4, &[body, keys].concat()),
        false => configuration(1, 3, &body),
    }
}

/// Its units of version 2.0: from the computer over the volume to the socket, and two
/// clocks with what chooses from them.
fn of_a_converter() -> Vec<u8> {
    let body = [
        &[8, 11, 0, 2, CLASS_SOUND, 0, VERSION_2, 0][..],
        &interface(0, 0, CONTROL, VERSION_2, 0),
        &[9, 0x24, 1, 0, 2, 8, 81, 0, 0],
        &[8, 0x24, 0x0A, CLOCK, 3, 0b0111, 0, 0],
        &[8, 0x24, 0x0A, CLOCK_OUTSIDE, 0, 0b0101, 0, 0],
        &[9, 0x24, 0x0B, CHOICE, 2, CLOCK, CLOCK_OUTSIDE, 3, 0],
        &[17, 0x24, 2, 1, 1, 1, 0, CHOICE, 2, 3, 0, 0, 0, 0, 0, 0, 0],
        &[18, 0x24, 6, VOLUME, 1, 0b1111, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        &[12, 0x24, 3, 6, 3, 6, 0, VOLUME, CHOICE, 0, 0, 0],
        &interface(STREAM, 0, STREAMING, VERSION_2, 0),
        &interface(STREAM, 1, STREAMING, VERSION_2, 2),
        &[16, 0x24, 1, 1, 0, 1, 1, 0, 0, 0, 2, 3, 0, 0, 0, 0],
        &[6, 0x24, 2, 1, 4, 24],
        // An eighth of a millisecond, with one frame more than there are in it.
        &[7, 5, EARS, 0x05, 13 * 8, 0, 1],
        &[8, 0x25, 1, 0, 0, 0, 0, 0],
        &[7, 5, PACE, 0x11, 4, 0, 4],
    ]
    .concat();
    configuration(1, 2, &body)
}

impl Device for Headset {
    fn descriptors(&self) -> &Descriptors {
        &self.descriptors
    }

    fn is_fast(&self) -> bool {
        self.is_converter
    }

    fn plug(&mut self, words: &[String]) -> Result<()> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        // What the one before has played is still wanted.
        let played = std::mem::take(&mut self.played);
        let said = std::mem::take(&mut self.said);
        *self = Self { played, said, ..Self::with(&words)? };
        Ok(())
    }

    fn reset(&mut self) {
        self.end();
    }

    fn control(&mut self, setup: Setup, data: &[u8], said: &mut Vec<String>) -> Answer {
        if let Some(keys) = self.keys.as_mut().filter(|_| setup.index == KEYS.into()) {
            return if setup.what() == TELL_LIGHTS { Answer::Nothing } else { keys.control(setup, data, said) };
        }
        match self.manner {
            Manner::Stalls => return Answer::Stall,
            Manner::Silent => return Answer::Nothing,
            Manner::Late if self.playing.is_some() => return Answer::Nothing,
            Manner::Late | Manner::Good => {}
        }
        self.answer_now(setup, data, said)
    }

    fn answer_later(&mut self, setup: Setup, data: &[u8], waits_for: Duration, said: &mut Vec<String>) -> Answer {
        if self.manner != Manner::Late || setup.index == KEYS.into() || waits_for < Duration::from_millis(LATE_MS) {
            return Answer::Nothing;
        }
        self.answer_now(setup, data, said)
    }

    fn choose(&mut self, interface: u8, setting: u8) {
        if interface != STREAM {
            return;
        }
        self.end();
        self.sample_bytes = match (self.is_converter, setting) {
            (true, _) => 4,
            (false, 1) => 2,
            (false, _) => 3,
        };
        self.playing = (setting != 0).then(|| Playing::new(self.rate, self.turns(), self.wrong));
    }

    fn hear(&mut self, _endpoint: u8, packet: &[u8]) {
        let bytes = self.sample_bytes;
        // The upper 16 bits of each.
        let sample = |sample: &[u8]| i16::from_le_bytes([sample[bytes - 2], sample[bytes - 1]]);
        if let Some(playing) = &mut self.playing {
            playing.hear(packet.chunks_exact(2 * bytes).map(|frame| [sample(frame), sample(&frame[bytes..])]), Instant::now());
        }
    }

    fn speak(&mut self, _endpoint: u8) -> Option<Vec<u8>> {
        let (is_converter, turns) = (self.is_converter, self.turns());
        let playing = self.playing.as_mut()?;
        // One every millisecond.
        if playing.told * u64::from(turns / 1000) >= playing.packets {
            return None;
        }
        playing.told += 1;
        let number = match (self.talks_nonsense, is_converter) {
            (true, _) => (playing.told as u32).wrapping_mul(0x9E37_79B9),
            (false, true) => playing.pace(turns.into(), 16),
            (false, false) => playing.pace(turns.into(), 14),
        };
        Some(match is_converter {
            true => number.to_le_bytes().to_vec(),
            // Version 1.0 says it every eighth time, and nothing in between.
            false if playing.told % 8 == 1 => number.to_le_bytes()[..3].to_vec(),
            false => Vec::new(),
        })
    }

    fn go_on(&mut self, _now: Instant, said: &mut Vec<String>) {
        said.append(&mut self.said);
    }

    fn documents(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.played)
    }

    fn order(&mut self, words: &[String]) -> Result<()> {
        if let Some(keys) = &mut self.keys {
            return keys.order(words);
        }
        Err(format!("{NAME} does not know what to do with: {}", words.join(" ")).into())
    }

    fn report(&mut self, now: Instant) -> Option<Vec<u8>> {
        self.keys.as_mut()?.report(now)
    }

    fn is_at_rest(&self) -> bool {
        self.keys.as_ref().is_none_or(Keyboard::is_at_rest)
    }
}

#[cfg(test)]
mod tests {
    use duffos_audio::uac::{self, Wire};
    use duffos_kcore::usb::{Setup as KernelSetup, Speed, configuration as reading};

    use super::*;

    fn plugged(words: &str) -> Headset {
        let mut headset = Headset::new();
        let words: Vec<String> = words.split_whitespace().map(String::from).collect();
        headset.plug(&words).unwrap();
        headset
    }

    /// The control endpoint, from the side of the driver.
    impl Wire for Headset {
        fn ask(&mut self, question: KernelSetup, answer: &mut [u8]) -> Option<usize> {
            match self.control(taken_over(question), &[], &mut Vec::new()) {
                Answer::Data(data) => {
                    answer[..data.len()].copy_from_slice(&data);
                    Some(data.len())
                }
                _ => None,
            }
        }

        fn tell(&mut self, request: KernelSetup, data: &[u8]) -> bool {
            let mut said = Vec::new();
            let is_done = self.control(taken_over(request), data, &mut said) == Answer::DONE;
            self.said.append(&mut said);
            is_done
        }
    }

    fn taken_over(setup: KernelSetup) -> Setup {
        let KernelSetup { request_type, request, value, index, length } = setup;
        Setup { request_type, request, value, index, length }
    }

    /// The driver of the kernel reads what it says, and tells it what it has to know.
    #[test]
    fn the_driver_understands_it() {
        for (words, speed, rate, bits, has_level) in [
            ("", Speed::Full, 48_000, 16, true),
            ("cd slow", Speed::Full, 44_100, 16, true),
            ("stalls", Speed::Full, 48_000, 16, false),
            ("silent", Speed::Full, 48_000, 16, false),
            ("keys", Speed::Full, 48_000, 16, true),
            ("converter", Speed::High, 48_000, 24, true),
        ] {
            let mut headset = plugged(words);
            let configuration = headset.descriptors.configurations[0].clone();
            assert_eq!(usize::from(u16::from_le_bytes([configuration[2], configuration[3]])), configuration.len());
            let function = reading::groups(&configuration).find_map(|group| uac::read(&configuration, &group, speed)).unwrap();
            assert_eq!((function.outputs.len(), function.inputs.len()), (1, usize::from(!headset.is_converter)));
            let speaker = uac::Speaker::new(&function, &function.outputs[0], &mut headset).unwrap();
            assert_eq!((speaker.way().rate, speaker.setting().bits, speaker.has_level()), (rate, bits, has_level), "{words}");
            assert_eq!(speaker.setting().feedback.unwrap().address, PACE);
            assert_eq!(speaker.before_setting(&mut headset), rate);
            headset.choose(STREAM, speaker.setting().number);
            speaker.after_setting(&mut headset);
            assert_eq!(headset.playing.as_ref().unwrap().rate, rate);
        }
        // A converter that says nothing about its rates cannot be used.
        let mut headset = plugged("converter stalls");
        let configuration = headset.descriptors.configurations[0].clone();
        let function = reading::groups(&configuration).find_map(|group| uac::read(&configuration, &group, Speed::High)).unwrap();
        assert!(uac::Speaker::new(&function, &function.outputs[0], &mut headset).is_none());
        assert!(Headset::with(&["loud"]).is_err());
    }

    /// Whoever sends 48 frames each time, and does not listen: one that is right is fine
    /// with that, and the others are not.
    #[test]
    fn it_notices_who_does_not_listen() {
        let end = |words: &str| {
            let mut headset = plugged(words);
            headset.rate = 48_000;
            headset.choose(STREAM, 1);
            let mut told = 0;
            for _ in 0..10_000 {
                headset.hear(EARS, &[7; 48 * 4]);
                while headset.speak(PACE).is_some() {
                    told += 1;
                }
            }
            headset.choose(STREAM, 0);
            assert_eq!((told, headset.documents().len()), (10_000, 1));
            headset.said.pop().unwrap()
        };
        let nothing_wrong = "with 48000 frames a second; it ran dry: never; it had too much: never";
        assert!(end("").contains(nothing_wrong) && end("nonsense").contains(nothing_wrong));
        assert!(end("slow").contains("had too much: 576 times"), "{}", end("slow"));
        assert!(end("fast").contains("ran dry: 6 times"), "{}", end("fast"));
    }

    /// Whoever sends nothing for a while is found out: it is silent for as long.
    #[test]
    fn it_notices_when_nothing_comes() {
        let mut playing = Playing::new(48_000, 1000, 0);
        let start = Instant::now();
        let mut hear = |from_ms: u64, to_ms: u64| {
            (from_ms..to_ms).for_each(|ms| playing.hear([[9; 2]; 48].into_iter(), start + Duration::from_millis(ms)));
        };
        hear(0, 100);
        // This computer was busy, and then the machine.
        hear(100 + UNHEARD_MS - 2, 400);
        hear(1000, 1100);
        assert!(playing.describe().ends_with("it had too much: never; nothing came: for 601 ms"), "{}", playing.describe());
        let silent = playing.heard.iter().filter(|frame| **frame == [0; 2]).count();
        assert_eq!(silent, 601 * 48);
        assert!(!playing.heard[..150 * 48].contains(&[0; 2]) && playing.heard.ends_with(&[[9; 2]; 90 * 48]));
    }

    /// One takes its time while it plays, and one says nothing about its lights.
    #[test]
    fn it_can_be_slow_to_answer() {
        let volume = Setup { request_type: 0x21, request: 1, value: 0x0201, index: u16::from(VOLUME) << 8, length: 2 };
        let lights = Setup { request_type: 0x21, request: 9, value: 0x0201, index: KEYS.into(), length: 2 };
        let mut said = Vec::new();
        let mut headset = plugged("late keys");
        assert_eq!(headset.control(volume, &[0, 0], &mut said), Answer::DONE);
        headset.choose(STREAM, 1);
        assert_eq!(headset.control(volume, &[0, 0], &mut said), Answer::Nothing);
        let (soon, late) = (Duration::from_millis(LATE_MS - 1), Duration::from_millis(LATE_MS));
        assert_eq!(headset.answer_later(volume, &[0, 0], soon, &mut said), Answer::Nothing);
        assert_eq!((said.len(), headset.answer_later(volume, &[0, 0], late, &mut said), said.len()), (1, Answer::DONE, 2));
        assert_eq!(headset.control(lights, &[1, 2], &mut said), Answer::Nothing);
        assert_eq!(headset.answer_later(lights, &[1, 2], late, &mut said), Answer::Nothing);
        assert_eq!(headset.control(Setup { request: 0x0A, ..lights }, &[], &mut said), Answer::DONE);
        assert_eq!(headset.descriptors.answer(Setup { request_type: 0x81, request: 6, value: 0x2200, index: KEYS.into(), length: 9 }),
            Some(Answer::Data(keyboard::REPORTS[..9].to_vec())));
        headset.order(&["key".into(), "a".into()]).unwrap();
        assert!(headset.report(Instant::now()).is_some());
        let mut without = plugged("");
        assert!(without.control(lights, &[1, 2], &mut said) == Answer::Stall && without.order(&["key".into(), "a".into()]).is_err());
    }

    /// What it says about its pace, and what it plays at another rate.
    #[test]
    fn it_says_how_fast_it_is() {
        let mut headset = plugged("fast");
        headset.choose(STREAM, 1);
        headset.hear(EARS, &[0; 4 * 176]);
        // It has as much as it likes, less what it has played meanwhile.
        let said = headset.speak(PACE).unwrap();
        let frames = f64::from(u32::from_le_bytes([said[0], said[1], said[2], 0])) / 16384.0;
        assert!((frames - 44.1 * 1.002 - 0.044).abs() < 0.001, "{frames}");
        assert_eq!(headset.speak(PACE), None);
        headset.hear(EARS, &[0; 4]);
        assert_eq!((headset.speak(PACE), headset.speak(PACE)), (Some(Vec::new()), None));

        let mut converter = plugged("converter");
        converter.choose(STREAM, 1);
        converter.rate = 48_000;
        converter.choose(STREAM, 1);
        for at in 0..8000_u32 {
            let sample = |at: u32| ((f64::from(at) * 0.06).sin() * 1e9) as i32;
            let packet: Vec<u8> = (0..6).flat_map(|frame| [sample(6 * at + frame); 2]).flat_map(i32::to_le_bytes).collect();
            converter.hear(EARS, &packet);
        }
        let said = converter.speak(PACE).unwrap();
        assert!((f64::from(u32::from_le_bytes(said.try_into().unwrap())) / 65536.0 - 6.0).abs() < 0.001);
        converter.choose(STREAM, 0);
        // 0.06 of a turn's radius for each frame are 458 swings a second.
        let recording = sound::Recording::of(&converter.documents()[0]);
        let wanted = sound::Wanted { alone: true, ..sound::Wanted::parse("458", 900).unwrap() };
        recording.find(&wanted, 0).unwrap();
    }
}
