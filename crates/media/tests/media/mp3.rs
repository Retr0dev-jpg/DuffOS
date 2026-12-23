//! MP3 frames put together by chance, and what lies between frames.

use std::sync::atomic::Ordering;

use duffos_audio::SILENCE;
use duffos_media::open;

use crate::device::Device;
use crate::{Random, difference, heard, rest, sample};

const LONGER: [u32; 14] = [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
const SHORTER: [u32; 14] = [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];

/// Puts bits together, the highest one first.
struct Bits {
    bytes: Vec<u8>,
    at: usize,
}

impl Bits {
    fn put(&mut self, value: usize, bits: usize) {
        for bit in (0..bits).rev() {
            let place = &mut self.bytes[self.at / 8];
            *place = *place & !(0x80 >> (self.at % 8)) | ((value >> bit & 1) as u8) << (7 - self.at % 8);
            self.at += 1;
        }
    }
}

/// What all frames of a file have in common.
#[derive(Clone, Copy, Debug)]
pub struct Form {
    /// 3 is MPEG 1, 2 is MPEG 2 and 0 is what is called 2.5.
    version: usize,
    rate: usize,
    is_mono: bool,
    has_checksum: bool,
}

impl Form {
    fn any(random: &mut Random) -> Self {
        Self { version: [3, 2, 0][random.below(3)], rate: random.below(3), is_mono: random.is_one_in(2), has_checksum: random.is_one_in(4) }
    }

    pub fn hertz(self) -> u32 {
        [44_100, 48_000, 32_000][self.rate] >> [2, 0, 1, 0][self.version]
    }
}

/// A frame whose head is right, and in which everything else is chance: what is said about
/// how the sound is packed is possible, and the sound is noise. `left_over` is what the
/// frames before it have left, and becomes what this one leaves.
fn noise(random: &mut Random, form: Form, left_over: &mut usize) -> Vec<u8> {
    let is_first = form.version == 3;
    let rate = random.below(14);
    let padding = random.below(2);
    let length = if is_first { 144_000 * LONGER[rate] } else { 72_000 * SHORTER[rate] } / form.hertz();
    let length = length as usize + padding;
    let head = [
        0xFF,
        (0xE0 | form.version << 3 | 1 << 1 | usize::from(!form.has_checksum)) as u8,
        ((rate + 1) << 4 | form.rate << 2 | padding << 1) as u8,
        // Alone, or two that are packed together in one of four ways.
        if form.is_mono { 0xC0 } else { (random.below(3) << 6 | random.below(4) << 4) as u8 },
    ];
    let mut bits = Bits { bytes: head.into_iter().chain((4..length).map(|_| random.any() as u8)).collect(), at: 32 };
    if form.has_checksum {
        bits.at += 16;
    }

    let (channels, granules) = (if form.is_mono { 1 } else { 2 }, if is_first { 2 } else { 1 });
    let side = match (is_first, form.is_mono) {
        (true, false) => 32,
        (true, true) | (false, false) => 17,
        (false, true) => 9,
    };
    let own = length - bits.at / 8 - side;
    let begin = random.below((*left_over).min(if is_first { 511 } else { 255 }) + 1);
    bits.put(begin, if is_first { 9 } else { 8 });
    bits.put(0, match (is_first, form.is_mono) {
        (true, false) => 3,
        (true, true) => 5,
        (false, false) => 2,
        (false, true) => 1,
    });
    if is_first {
        bits.put(random.any() as usize, 4 * channels);
    }
    let mut room = 8 * (begin + own);
    for _ in 0..channels * granules {
        let some = random.below(room.min(4095) + 1);
        room -= some;
        bits.put(some, 12);
        // Seldom more than there may be.
        bits.put(if random.is_one_in(300) { random.below(512) } else { random.below(289) }, 9);
        bits.put(random.any() as usize, 8);
        bits.put(random.any() as usize, if is_first { 4 } else { 9 });
        let is_special = random.is_one_in(2);
        bits.put(is_special.into(), 1);
        // The special ones have three kinds and a fourth that there is not.
        bits.put(random.any() as usize, 22);
        if is_first {
            bits.put(random.any() as usize, 1);
        }
        bits.put(random.any() as usize, 2);
    }
    *left_over = (room / 8).min(511);
    bits.bytes
}

/// The file is cut off while it plays, in the middle of a frame that was there when it was
/// opened. What is missing is silent.
#[test]
fn a_file_may_become_shorter_while_it_plays() {
    for name in ["low.mp3", "mono.mp3", "stereo.mp3"] {
        let bytes = sample(name);
        let one = places(&bytes);
        let long = bytes[one[1]..].repeat(1 + 150_000 / bytes.len());
        let places = places(&long);
        // More than what is in memory when it is opened.
        let frame = places.iter().position(|&at| at > 100_000).unwrap();
        for more in 0..places[frame + 1] - places[frame] {
            let device = Device { at_once: 1000, ..Device::new(&long) };
            let counters = device.counters.clone();
            let mut source = open(Box::new(device)).unwrap();
            let length = source.info().frames.unwrap();
            let samples = length / (places.len() as u64 - 1);
            counters.cut_at.store((places[frame] + more) as u64, Ordering::Relaxed);
            let place = samples * (frame as u64 - 20);
            assert_eq!(source.seek(place), Ok(place));
            let frames = rest(&mut *source).unwrap();
            assert_eq!(frames.len() as u64, length - place, "{name}, {more}");
            let (loud, silent) = frames.split_at(20 * samples as usize);
            assert!(loud.iter().any(|&frame| frame != SILENCE) && silent.iter().all(|&frame| frame == SILENCE), "{name}, {more}");
        }
    }
}

/// Files of noise. Not one of them may end the program, and most frames have to be heard.
fn check_noise(seed: u64, count: usize) {
    let mut random = Random::new(seed);
    let (mut all, mut loud) = (0, 0);
    for _ in 0..count {
        let form = Form::any(&mut random);
        let mut left_over = 0;
        let frames: Vec<Vec<u8>> = (0..50).map(|_| noise(&mut random, form, &mut left_over)).collect();
        let (info, heard) = heard(&frames.concat()).unwrap();
        assert_eq!((info.rate, info.channels), (form.hertz(), if form.is_mono { 1 } else { 2 }));
        let samples = if form.version == 3 { 1152 } else { 576 };
        assert_eq!((info.frames, heard.len()), (Some(50 * samples as u64), 50 * samples), "{form:?}");
        all += 50;
        loud += heard.chunks(samples).filter(|frames| frames.iter().any(|&frame| frame != SILENCE)).count();
    }
    println!("{all} frames, {loud} of them were heard");
    assert!(loud > all / 3);
}

#[test]
fn noise_does_not_end_the_program() {
    check_noise(30, 300);
}

#[test]
#[ignore = "takes some minutes"]
fn a_lot_of_noise_does_not_end_the_program() {
    check_noise(31, 100_000);
}

/// Where the frames of a file begin that has nothing else in it, and where it ends.
fn places(bytes: &[u8]) -> Vec<usize> {
    let is_first = bytes[1] >> 3 & 3 == 3;
    let mut places = vec![0];
    let mut at = 0;
    while at < bytes.len() {
        let rate = [44_100, 48_000, 32_000][usize::from(bytes[at + 2] >> 2 & 3)] >> [2, 0, 1, 0][usize::from(bytes[at + 1] >> 3 & 3)];
        let number = usize::from(bytes[at + 2] >> 4) - 1;
        let length = if is_first { 144_000 * LONGER[number] } else { 72_000 * SHORTER[number] } / rate;
        at += length as usize + usize::from(bytes[at + 2] >> 1 & 1);
        places.push(at);
    }
    places
}

/// Something between the frames, in front of them and behind them changes nothing but the
/// sound right behind it, which lacks what the frames before it had left.
#[test]
fn rubbish_is_passed_over() {
    let mut random = Random::new(32);
    let bytes = sample("plain.mp3");
    let whole = heard(&bytes).unwrap().1;
    let places = places(&bytes);
    let end = places.len() - 1;
    for _ in 0..200 {
        // Not behind the first ones: four in a row are what makes a file an MP3.
        let place = [0, 4 + random.below(end - 3)][usize::from(!random.is_one_in(5))];
        let count = 1 + random.below(3000);
        let rubbish: Vec<u8> = (0..count).map(|_| if random.is_one_in(20) { 0xFF } else { random.any() as u8 }).collect();
        let (one, two) = bytes.split_at(places[place]);
        let (info, frames) = heard(&[one, &rubbish, two].concat()).unwrap();
        assert_eq!((info.frames, frames.len()), (Some(whole.len() as u64), whole.len()), "{place}");
        // The frame behind it, and the one after it, which goes on from there.
        let from = 1152 * place;
        assert!(frames[..from] == whole[..from]);
        let to = (from + 4 * 1152).min(whole.len());
        assert!(frames[to..] == whole[to..], "{place}");
    }
}

/// A frame whose sound is damaged is silent, or sounds wrong; one whose head is damaged is
/// not there. But the sound stays as long as it was.
#[test]
fn a_damaged_frame_does_not_make_the_sound_shorter() {
    let bytes = sample("stereo.mp3");
    let places = places(&bytes);
    let whole = heard(&bytes).unwrap().1;
    for frame in 5..places.len() - 1 {
        for at in [0, 1, 4, 10, 50] {
            let mut bytes = bytes.clone();
            bytes[places[frame] + at] ^= 0xFF;
            let (info, frames) = heard(&bytes).unwrap();
            assert_eq!((info.frames, frames.len()), (Some(whole.len() as u64), whole.len()), "{frame}, {at}");
            // The first one says how many there are; and this is what was cut away in front.
            let from = 1152 * (frame - 1) - 1105;
            assert!(frames[..from] == whole[..from], "{frame}, {at}");
            if at < 2 {
                // One less of those that are there makes room for silence behind the last one.
                let there = 1152 * (places.len() - 3) - 1105;
                assert!(there < frames.len() && frames[there..].iter().all(|&frame| frame == SILENCE));
            }
        }
    }
}

/// Without what the first frame says all frames are counted, and nothing is cut away.
#[test]
fn a_file_that_does_not_know_its_length_is_counted() {
    let bytes = sample("stereo.mp3");
    let places = places(&bytes);
    let whole = heard(&bytes).unwrap().1;
    let (info, frames) = heard(&bytes[places[1]..]).unwrap();
    let count = 1152 * (places.len() - 2);
    assert_eq!((info.frames, frames.len()), (Some(count as u64), count));
    let skipped = (0..count).find(|&at| difference(&frames[at..at + whole.len()], &whole) == 0).unwrap();
    // What the encoder and the decoder have put in front: 576 of LAME, and 529.
    assert_eq!(skipped, 1105);

    // Two files behind each other: the first frame does not count all of them.
    let two = [&bytes[..], &bytes[places[1]..]].concat();
    let (info, frames) = heard(&two).unwrap();
    assert_eq!(info.frames, Some(frames.len() as u64));
    assert!(frames.len() > 2 * whole.len() && difference(&frames[..whole.len() - 1152], &whole[..whole.len() - 1152]) == 0);
    // And one that was cut off.
    let (info, frames) = heard(&bytes[..places[5]]).unwrap();
    assert_eq!((info.frames, frames.len()), (Some(4 * 1152 - 1105), 4 * 1152 - 1105));
}

/// The mark of the encoder of those who have invented MP3 is no sound.
#[test]
fn the_other_kind_of_first_frame_is_passed_over() {
    let bytes = sample("stereo.mp3");
    let places = places(&bytes);
    let mut first = vec![0; places[1]];
    first[..4].copy_from_slice(&bytes[..4]);
    first[36..40].copy_from_slice(b"VBRI");
    let (info, frames) = heard(&[&first, &bytes[places[1]..]].concat()).unwrap();
    let whole = heard(&bytes[places[1]..]).unwrap();
    assert!((info, frames) == whole);
}

/// A long file, in which not every frame is kept in mind, and where a jump has to read some
/// of it but not all.
#[test]
fn jumps_in_a_long_file() {
    let mut random = Random::new(33);
    let bytes = sample("mono.mp3");
    let places = places(&bytes);
    let sound = &bytes[places[1]..places[places.len() - 1]];
    let count = 20_000 / (places.len() - 2);
    let long: Vec<u8> = (0..count).flat_map(|_| sound).copied().collect();
    let whole = heard(&long).unwrap().1;
    assert_eq!(whole.len(), count * 576 * (places.len() - 2));
    let device = Device::new(&long);
    let counters = device.counters.clone();
    let mut source = open(Box::new(device)).unwrap();
    counters.fetched.store(0, Ordering::Relaxed);
    for _ in 0..200 {
        let place = random.below(whole.len());
        assert_eq!(source.seek(place as u64), Ok(place as u64));
        let mut frames = Vec::new();
        while frames.len() < 3000 && source.read(&mut frames).unwrap() {}
        assert!(frames == whole[place..place + frames.len()], "{place}");
        assert!(counters.fetched.swap(0, Ordering::Relaxed) <= 4 * 64 * 1024);
    }
    source.seek(0).unwrap();
    assert!(rest(&mut *source).unwrap() == whole);
}
