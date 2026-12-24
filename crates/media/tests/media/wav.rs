//! WAV files put together by hand: the ways in which they are written, and written wrong.

use duffos_media::{Frame, MediaError, open};

use crate::{heard, sample};

fn chunk(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let filler = &[0][..data.len() % 2];
    [name, &(data.len() as u32).to_le_bytes()[..], data, filler].concat()
}

/// The chunk that says how the samples are written.
fn form(kind: u16, channels: u16, align: u16, bits: u16) -> Vec<u8> {
    let numbers = [kind, channels, 8000, 0, 0, 0, align, bits];
    chunk(b"fmt ", &numbers.map(u16::to_le_bytes).concat())
}

/// The same in the longer way, in which the true kind stands further behind.
fn long_form(kind: u16, channels: u16, align: u16, bits: u16) -> Vec<u8> {
    let numbers = [0xFFFE, channels, 8000, 0, 0, 0, align, bits, 22, bits, 0, 0, kind, 0, 0, 0x10, 0x80, 0xAA00, 0x3800, 0x719B];
    chunk(b"fmt ", &numbers.map(u16::to_le_bytes).concat())
}

fn wav(chunks: &[Vec<u8>]) -> Vec<u8> {
    let chunks = chunks.concat();
    [b"RIFF", &(chunks.len() as u32 + 4).to_le_bytes()[..], b"WAVE", &chunks].concat()
}

fn frames(bytes: &[u8]) -> Result<Vec<Frame>, MediaError> {
    heard(bytes).map(|(_, frames)| frames)
}

/// Writes another length for everything, and for the samples, which are the last chunk
/// and have `count` bytes.
fn with_lengths(mut bytes: Vec<u8>, count: usize, all: u32, samples: u32) -> Vec<u8> {
    let at = bytes.len() - count - 4;
    bytes[4..8].copy_from_slice(&all.to_le_bytes());
    bytes[at..at + 4].copy_from_slice(&samples.to_le_bytes());
    bytes
}

const SAMPLES: [u8; 8] = [1, 0, 2, 0, 3, 0, 4, 0];
const HEARD: [Frame; 2] = [[1, 2], [3, 4]];

#[test]
fn a_length_that_cannot_be_true_is_not_believed() {
    let right = wav(&[form(1, 2, 4, 16), chunk(b"data", &SAMPLES)]);
    let all = right.len() as u32 - 8;
    for (all, samples) in [(all, 8), (0, 8), (0, 0), (u32::MAX, u32::MAX), (all, 9), (all, 1 << 31), (36, 0), (0, 1000)] {
        assert_eq!(frames(&with_lengths(right.clone(), 8, all, samples)).as_deref(), Ok(&HEARD[..]), "{all}, {samples}");
    }
    // One that is shorter than what is there is believed: other things follow.
    assert_eq!(frames(&with_lengths(right.clone(), 8, all, 4)).as_deref(), Ok(&HEARD[..1]));
    // And half a frame is none.
    assert_eq!(frames(&right[..right.len() - 1]).as_deref(), Ok(&HEARD[..1]));
}

#[test]
fn a_sound_that_is_empty() {
    let empty = [wav(&[form(1, 2, 4, 16), chunk(b"data", &[])]), wav(&[form(1, 2, 4, 16), chunk(b"data", &[]), chunk(b"LIST", b"INFOINAM\x02\0\0\0a\0")])];
    for bytes in empty {
        assert_eq!(frames(&bytes), Err(MediaError::Empty));
    }
    assert_eq!(frames(&wav(&[form(1, 2, 4, 16)])), Err(MediaError::Empty));
    assert_eq!(frames(&wav(&[chunk(b"data", &SAMPLES)])), Err(MediaError::Damaged("it does not say how its samples are written")));
}

#[test]
fn chunks_in_any_order() {
    let id3 = b"ID3\x03\0\0\0\0\0\x0FTALB\0\0\0\x05\0\0\0Four";
    let bytes = wav(&[
        chunk(b"JUNK", &[0xAA; 7]),
        chunk(b"data", &SAMPLES),
        chunk(b"LIST", b"adtlnothing about it"),
        form(1, 2, 4, 16),
        chunk(b"LIST", b"INFOINAM\x03\0\0\0One\0IART\x03\0\0\0Tw\xF6\0ITRK\x01\0\0\x002\0"),
        chunk(b"id3 ", id3),
    ]);
    let (info, frames) = heard(&bytes).unwrap();
    assert_eq!(frames, HEARD);
    let tags = info.tags;
    assert_eq!([tags.title.as_deref(), tags.artist.as_deref(), tags.album.as_deref()], [Some("One"), Some("Twö"), Some("Four")]);
    assert_eq!(tags.track, Some(2));

    // Some programs write a block in front of everything.
    let bytes = [&id3[..], &bytes].concat();
    let mut source = open(Box::new(bytes)).unwrap();
    assert_eq!(source.info().tags.album.as_deref(), Some("Four"));
    assert_eq!(source.seek(1), Ok(1));
    let mut frames = Vec::new();
    source.read(&mut frames).unwrap();
    assert_eq!(frames, HEARD[1..]);
}

#[test]
fn the_picture_of_a_wav() {
    let picture = sample("cover.png");
    let data = [&b"\0image/png\0\x03\0"[..], &picture].concat();
    let entry = [b"APIC", &(data.len() as u32).to_be_bytes()[..], &[0, 0], &data].concat();
    let block = [&b"ID3\x03\0\0\0\0"[..], &[(entry.len() >> 7) as u8, entry.len() as u8 & 0x7F], &entry].concat();
    let mut source = open(Box::new(wav(&[form(1, 2, 4, 16), chunk(b"data", &SAMPLES), chunk(b"id3 ", &block)]))).unwrap();
    assert_eq!(source.cover(1000), Ok(Some(picture)));
}

#[test]
fn a_rate_that_cannot_be_played_is_not_passed_off_as_another() {
    let at = |rate: u32| {
        let mut form = form(1, 2, 4, 16);
        form[12..16].copy_from_slice(&rate.to_le_bytes());
        open(Box::new(wav(&[form, chunk(b"data", &SAMPLES)]))).map(|source| source.info().rate).map_err(|error| error.to_string())
    };
    for rate in [4_000, 8_000, 48_000, 384_000] {
        assert_eq!(at(rate), Ok(rate));
    }
    for rate in [1, 3_999, 384_001, u32::MAX] {
        assert_eq!(at(rate).unwrap_err(), "this kind of file is not read here (less than 4,000 or more than 384,000 frames a second)");
    }
}

#[test]
fn samples_that_take_more_room_than_they_need() {
    // 20 bits in three bytes and in four, 12 in two: in the upper part of them.
    let three = [0xF0, 0xFF, 0x7F, 0, 0, 0x80];
    let four = [0, 0xF0, 0xFF, 0x7F, 0, 0, 0, 0x80];
    for make in [form, long_form] {
        assert_eq!(frames(&wav(&[make(1, 2, 6, 20), chunk(b"data", &three)])).as_deref(), Ok(&[[32767, -32768]][..]));
        assert_eq!(frames(&wav(&[make(1, 2, 8, 20), chunk(b"data", &four)])).as_deref(), Ok(&[[32767, -32768]][..]));
        let two = wav(&[make(1, 1, 2, 12), chunk(b"data", &[0xF0, 0x7F])]);
        assert_eq!(heard(&two).map(|(info, frames)| (info.bits, info.channels, frames)), Ok((12, 1, vec![[0x7FF0; 2]])));
    }
    // A width that says nothing is worked out from the bits.
    for align in [0, 1, 7] {
        assert_eq!(frames(&wav(&[form(1, 2, align, 16), chunk(b"data", &SAMPLES)])).as_deref(), Ok(&HEARD[..]));
    }
}

#[test]
fn forms_that_are_not_read() {
    let error = |form: Vec<u8>| frames(&wav(&[form, chunk(b"data", &[0; 64])])).unwrap_err().to_string();
    assert_eq!(error(form(1, 9, 18, 16)), "this kind of file is not read here (more than eight channels)");
    assert_eq!(error(form(1, 300, 600, 16)), "this kind of file is not read here (more than eight channels)");
    assert_eq!(error(form(0x55, 2, 1, 0)), "this kind of file is not read here (a WAV with an MP3 in it)");
    assert_eq!(error(form(3, 1, 2, 16)), "this kind of file is not read here (a WAV with samples of an unusual length)");
    assert_eq!(error(form(1, 1, 8, 64)), "this kind of file is not read here (a WAV with samples of an unusual length)");
    for wrong in [form(1, 0, 4, 16), form(1, 2, 0, 0), form(1, 2, 60, 100), chunk(b"fmt ", &[1, 0, 2, 0])] {
        assert_eq!(error(wrong), "it is damaged (it does not say how its samples are written)");
    }
}
