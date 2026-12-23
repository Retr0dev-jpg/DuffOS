//! What is heard in the samples, what they say about themselves, and jumps.

use std::sync::atomic::Ordering;

use duffos_audio::convert::{Layout, Sample};
use duffos_media::{Frame, Info, MediaError, Tags, open};

use crate::device::Device;
use crate::{Random, difference, heard, names, rest, sample};

const WAV: u64 = 1000;
const FLAC: u64 = 6000;

/// The formula of samples/make.py: a sample with 24 bits.
fn value(at: i64, channel: i64) -> i32 {
    let tone = (at * (1009 + 211 * channel) % 0x1_0000 - 32768).abs() - 16384;
    let hiss = ((at * 1_103_515_245 + 12345 + channel * 777) >> 16 & 0xFF) - 128;
    (tone * 300 + hiss * 16) as i32
}

/// What is to be heard of a file with samples of so many bits.
fn expected(frames: u64, channels: u8, bits: u32) -> Vec<Frame> {
    let layout = Layout::new(Sample::I32, channels).unwrap();
    let samples = (0..frames as i64).flat_map(|at| (0..i64::from(channels)).map(move |channel| value(at, channel)));
    let bytes: Vec<u8> = samples.flat_map(|value| (value >> (24 - bits) << (32 - bits)).to_le_bytes()).collect();
    let mut frames = Vec::new();
    layout.read(&bytes, &mut frames);
    frames
}

fn tags() -> Tags {
    Tags { title: Some("Perché no?".into()), artist: Some("The Rests".into()), album: Some("Silence".into()), track: Some(7) }
}

/// Its name, the rate, the channels, the bits a sample has, and those that matter.
const WAVS: [(&str, u32, u8, u8, u32); 11] = [
    ("u8.wav", 44_100, 2, 8, 8),
    ("16.wav", 44_100, 2, 16, 16),
    ("24.wav", 44_100, 2, 24, 24),
    ("32.wav", 44_100, 2, 32, 24),
    ("f32.wav", 44_100, 2, 32, 24),
    ("f64.wav", 44_100, 2, 64, 24),
    ("mono.wav", 8000, 1, 16, 16),
    ("six.wav", 48_000, 6, 16, 16),
    ("eight.wav", 96_000, 8, 24, 24),
    ("tags.wav", 44_100, 1, 16, 16),
    ("piped.wav", 44_100, 1, 16, 16),
];

const FLACS: [(&str, u32, u8, u8, u32); 9] = [
    ("16.flac", 44_100, 2, 16, 16),
    ("24.flac", 44_100, 2, 24, 24),
    ("mono.flac", 8000, 1, 16, 16),
    ("six.flac", 48_000, 6, 16, 16),
    ("eight.flac", 96_000, 8, 24, 24),
    ("left.flac", 44_100, 2, 16, 16),
    ("right.flac", 44_100, 2, 16, 16),
    ("middle.flac", 192_000, 2, 16, 16),
    ("tags.flac", 44_100, 2, 16, 16),
];

#[test]
fn every_sample_is_heard_as_it_was_made() {
    let kinds = [("WAV", WAV, &WAVS[..]), ("FLAC", FLAC, &FLACS[..])];
    for (format, frames, files) in kinds {
        for &(name, rate, channels, bits, true_bits) in files {
            let (info, heard) = heard(&sample(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
            let tags = if name.starts_with("tags") { tags() } else { Tags::default() };
            assert_eq!(info, Info { rate, channels, bits, frames: Some(frames), format, tags }, "{name}");
            assert!(heard == expected(frames, channels, true_bits), "{name}");
        }
    }
}

/// Those that are not as they were made, and where it is written what is to be heard.
const LOSSY: [(&str, &str, u32, u8, &str); 13] = [
    ("stereo.mp3", "stereo.mp3", 44_100, 2, "MP3"),
    ("vbr.mp3", "vbr.mp3", 48_000, 2, "MP3"),
    ("mono.mp3", "mono.mp3", 22_050, 1, "MP3"),
    ("low.mp3", "low.mp3", 8000, 1, "MP3"),
    ("plain.mp3", "plain.mp3", 32_000, 2, "MP3"),
    ("tags.mp3", "tags.mp3", 44_100, 1, "MP3"),
    ("tags-last.mp3", "mono.mp3", 22_050, 1, "MP3"),
    ("stereo.ogg", "stereo.ogg", 44_100, 2, "Ogg Vorbis"),
    ("mono.ogg", "mono.ogg", 22_050, 1, "Ogg Vorbis"),
    ("six.ogg", "six.ogg", 48_000, 6, "Ogg Vorbis"),
    ("other.ogg", "other.ogg", 48_000, 2, "Ogg Vorbis"),
    ("tags.ogg", "tags.ogg", 44_100, 1, "Ogg Vorbis"),
    ("made.ogg", "made.ogg", 44_100, 2, "Ogg Vorbis"),
];

#[test]
fn what_was_made_smaller_is_heard_as_another_program_plays_it() {
    for (name, expected, rate, channels, format) in LOSSY {
        let (info, frames) = heard(&sample(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
        let expected = heard(&sample(&format!("heard/{expected}.flac"))).unwrap().1;
        let tags = if name.starts_with("tags") { tags() } else { Tags::default() };
        assert_eq!(info, Info { rate, channels, bits: 16, frames: Some(frames.len() as u64), format, tags }, "{name}");
        // ffmpeg has left out the last packet of one of them.
        let (frames, more) = frames.split_at(expected.len());
        assert!(more.is_empty() || name == "tags.ogg" && more.len() == 128, "{name}");
        let difference = difference(frames, &expected);
        println!("{name}: {} moments, a difference of {difference}", frames.len());
        // The decoder for the last two multiplies with 32,767 instead of 32,768.
        let most = if matches!(name, "other.ogg" | "made.ogg") { 2 } else { 1 };
        assert!(difference <= most, "{name}: {difference}");
    }
}

#[test]
fn kinds_that_are_not_read_have_a_name() {
    for (name, why) in [
        ("refused-pcm_alaw.wav", "a WAV with sound for telephones"),
        ("refused-adpcm_ms.wav", "a WAV that is packed as ADPCM"),
        ("refused-adpcm_ima_wav.wav", "a WAV that is packed as ADPCM"),
    ] {
        assert_eq!(heard(&sample(name)).err(), Some(MediaError::NotSupported(why)), "{name}");
    }
    let kinds: [(&[u8], &str); 5] = [
        (b"\0\0\0\x20ftypM4A \0\0\0\0", "MPEG-4"),
        (b"FORM\0\0\0\x20AIFFCOMM", "AIFF"),
        (b"\xFF\xF1\x50\x80\x20\x1F\xFC\x21", "AAC"),
        (b"\x30\x26\xB2\x75\x8E\x66\xCF\x11\xA6\xD9", "WMA"),
        (b"MThd\0\0\0\x06\0\x01", "MIDI"),
    ];
    for (name, kind) in [("refused.mp2", "MP2"), ("refused.ogg", "Opus")] {
        assert_eq!(heard(&sample(name)).err(), Some(MediaError::NotSupported(kind)));
    }
    for (bytes, name) in kinds {
        assert_eq!(heard(bytes).err(), Some(MediaError::NotSupported(name)));
    }
    // If the page is damaged that says what is in an Ogg, it is not another kind.
    let ogg = sample("stereo.ogg");
    let wrong = [&ogg[..40], &[!ogg[40]], &ogg[41..]].concat();
    for bytes in [&wrong[..], &ogg[..20]] {
        assert_eq!(heard(bytes).err(), Some(MediaError::Damaged("its beginning is not complete")));
    }
    let nothing: [&[u8]; 5] = [b"", b"R", b"\x89PNG\r\n\x1A\n", b"RIFF\0\0\0\0AVI LIST", &[0; 1000]];
    for bytes in nothing {
        assert_eq!(heard(bytes).err(), Some(MediaError::Unknown));
    }
}

#[test]
fn the_cover_is_found() {
    let picture = sample("cover.png");
    for name in ["tags.flac", "tags.mp3", "tags.ogg"] {
        let whole = heard(&sample(name)).unwrap().1;
        let mut source = open(Box::new(sample(name))).unwrap();
        assert_eq!(source.cover(picture.len()), Ok(Some(picture.clone())), "{name}");
        assert_eq!(source.cover(picture.len() - 1), Ok(None));
        // It does not move the sound.
        let mut frames = Vec::new();
        source.read(&mut frames).unwrap();
        assert_eq!(source.cover(1 << 20), Ok(Some(picture.clone())));
        frames.extend(rest(&mut *source).unwrap());
        assert!(frames == whole, "{name}");
    }
    for name in ["16.flac", "mono.mp3", "mono.ogg", "16.wav"] {
        assert_eq!(open(Box::new(sample(name))).unwrap().cover(1 << 20), Ok(None));
    }
}

#[test]
fn a_jump_leads_to_the_very_frame() {
    let mut random = Random::new(1);
    for name in names() {
        let bytes = sample(&name);
        let whole = heard(&bytes).unwrap().1;
        let mut source = open(Box::new(bytes)).unwrap();
        let mut places = vec![0, 1, whole.len() - 1, whole.len(), 0];
        places.extend((0..60).map(|_| random.below(whole.len() + 1)));
        for place in places {
            assert_eq!(source.seek(place as u64), Ok(place as u64), "{name}");
            // Sometimes to the end, and sometimes only a little.
            let mut frames = Vec::new();
            if random.is_one_in(4) {
                frames = rest(&mut *source).unwrap();
                assert_eq!(frames.len(), whole.len() - place, "{name}, {place}");
            } else {
                while frames.is_empty() && source.read(&mut frames).unwrap() {}
            }
            assert!(frames == whole[place..place + frames.len()], "{name}, {place}");
        }
        assert_eq!(source.seek(whole.len() as u64 + 1), Ok(whole.len() as u64));
        assert_eq!(source.seek(u64::MAX), Ok(whole.len() as u64));
        assert!(rest(&mut *source).unwrap().is_empty(), "{name}");
    }
}

/// After an error everything can go on: a jump that has failed was none, and what is read
/// next is what would have been read.
#[test]
fn a_device_that_fails_in_a_jump_changes_nothing() {
    let mut random = Random::new(13);
    let mut stopped = 0;
    for name in names() {
        let bytes = sample(&name);
        let whole = heard(&bytes).unwrap().1;
        let device = Device { at_once: 1000, ..Device::new(&bytes) };
        let counters = device.counters.clone();
        let mut source = open(Box::new(device)).unwrap();
        let mut at = 0;
        for _ in 0..200 {
            counters.fails_after.store(random.below(20) as u64, Ordering::Relaxed);
            if random.is_one_in(3) {
                let place = random.below(whole.len() + 1);
                match source.seek(place as u64) {
                    Ok(there) => at = there as usize,
                    Err(error) => {
                        assert_eq!(error, MediaError::Stopped);
                        stopped += 1;
                    }
                }
            } else if random.is_one_in(10) {
                stopped += usize::from(source.cover(1 << 20).is_err());
            } else {
                let mut frames = Vec::new();
                stopped += usize::from(source.read(&mut frames).is_err());
                assert!(frames == whole[at..at + frames.len()], "{name}, {at}");
                at += frames.len();
            }
        }
    }
    assert!(stopped > 200, "{stopped}");
}

/// How the bytes come does not matter: a few at a time, or from a disk that fails now and
/// then and is asked again.
#[test]
fn a_slow_or_failing_device_changes_nothing() {
    for name in names() {
        let bytes = sample(&name);
        let whole = heard(&bytes).unwrap();
        let mut source = open(Box::new(Device { at_once: 1000, ..Device::new(&bytes) })).unwrap();
        assert!(rest(&mut *source).unwrap() == whole.1, "{name}");
        // One that says it has more than there is.
        let mut source = open(Box::new(Device { size: u64::MAX, ..Device::new(&bytes) })).unwrap();
        assert!(rest(&mut *source).unwrap() == whole.1, "{name}");

        let device = Device { at_once: 1000, ..Device::new(&bytes) };
        let counters = device.counters.clone();
        let mut source = open(Box::new(device)).unwrap();
        let mut frames = Vec::new();
        let mut stopped = 0;
        loop {
            counters.fails_after.store(3, Ordering::Relaxed);
            match source.read(&mut frames) {
                Ok(true) => {}
                Ok(false) => break,
                Err(error) => {
                    assert_eq!(error, MediaError::Stopped);
                    stopped += 1;
                }
            }
        }
        assert!(frames == whole.1, "{name}, stopped {stopped} times");
        // The short ones are in memory since they were opened.
        assert!(stopped > 0 || bytes.len() < 100_000, "{name}");
    }
}
