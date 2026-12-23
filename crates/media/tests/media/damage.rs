//! Files that were cut off, have wrong bits, or were made to do harm. What can be heard is
//! heard at its place, and nothing takes longer than it may.

use std::sync::atomic::Ordering;
use std::time::Instant;

use duffos_audio::SILENCE;
use duffos_media::{Frame, MediaError, open};

use crate::device::Device;
use crate::{Random, flac, heard, names, rest, sample, vorbis};

/// Reads a damaged file, and jumps in it. Of a sound that has no end only the beginning
/// is heard.
fn try_out(bytes: &[u8], random: &mut Random) -> Result<Vec<Frame>, MediaError> {
    const MOST: usize = 1 << 20;
    let mut source = open(Box::new(bytes.to_vec()))?;
    let mut frames = Vec::new();
    let mut times = 0;
    while frames.len() < MOST && source.read(&mut frames)? {
        times += 1;
        assert!(times < 100_000, "it does not end");
    }
    let place = random.below(frames.len() + 1);
    source.seek(place as u64)?;
    let mut again = Vec::new();
    while again.is_empty() && source.read(&mut again)? {}
    source.cover(1 << 20)?;
    Ok(frames)
}

/// All lengths in the head of a file, and so many of the others.
fn check_cuts(others: usize) {
    let mut random = Random::new(4);
    for name in names() {
        let bytes = sample(&name);
        let whole = heard(&bytes).unwrap().1;
        let others: Vec<usize> = (0..others).map(|_| random.below(bytes.len())).collect();
        for end in (0..bytes.len().min(300)).chain(others) {
            match try_out(&bytes[..end], &mut random) {
                Ok(frames) => assert!(whole.starts_with(&frames), "{name}, {end}"),
                Err(MediaError::NoMemory | MediaError::Stopped) => panic!("{name}, {end}"),
                Err(_) => {}
            }
        }
    }
}

/// Files in which some bits are wrong, or some bytes are missing, or there twice.
fn check_mixtures(count: usize) {
    let mut random = Random::new(5);
    let (mut files, mut played) = (0, 0);
    for name in names() {
        let bytes = sample(&name);
        for _ in 0..count {
            let mut bytes = bytes.clone();
            for _ in 0..1 + random.below(4) {
                // Most often near the beginning, where the lengths are.
                let area = [100, 1000, bytes.len()][random.below(3)].min(bytes.len());
                let at = random.below(area);
                match random.below(6) {
                    0..3 => bytes[at] ^= 1 << random.below(8),
                    3 => bytes[at] = [0, 0x7F, 0x80, 0xFF][random.below(4)],
                    4 => drop(bytes.drain(at..at + random.below((bytes.len() - at).min(5000)))),
                    _ => {
                        let some = bytes[at..at + random.below((bytes.len() - at).min(5000))].to_vec();
                        bytes.splice(at..at, some);
                    }
                }
                if bytes.is_empty() {
                    break;
                }
            }
            // A page with a wrong checksum is not read any further, so it gets the right one now
            // and then.
            if random.is_one_in(2) {
                vorbis::mend(&mut bytes);
            }
            files += 1;
            played += usize::from(try_out(&bytes, &mut random).is_ok());
        }
    }
    println!("{files} files, {played} of them were heard");
}

/// Heads of Vorbis and packets in which some bits are wrong, and pages that are right.
fn check_vorbis(count: usize) {
    let mut random = Random::new(10);
    let mut played = 0;
    for _ in 0..count {
        let made = vorbis::make(&mut random, &[b"TITLE=One"]);
        let head: usize = made.pages[..made.head].iter().map(Vec::len).sum();
        let mut bytes = made.bytes();
        for _ in 0..1 + random.below(3) {
            let at = if random.is_one_in(2) { random.below(head) } else { random.below(bytes.len()) };
            bytes[at] = if random.is_one_in(2) { random.any() as u8 } else { bytes[at] ^ 1 << random.below(8) };
        }
        vorbis::mend(&mut bytes);
        played += usize::from(try_out(&bytes, &mut random).is_ok());
    }
    println!("{count} files of Vorbis, {played} of them were heard");
}

#[test]
fn a_file_that_was_cut_off_is_played_as_far_as_it_goes() {
    check_cuts(100);
}

#[test]
fn nothing_damaged_ends_the_program() {
    check_mixtures(300);
    check_vorbis(500);
}

#[test]
#[ignore = "takes some minutes"]
fn many_damaged_files() {
    check_cuts(5000);
    check_mixtures(20_000);
    check_vorbis(100_000);
}

/// A frame with a wrong bit is silent, and nothing else changes.
#[test]
fn a_damaged_frame_of_flac_is_silent() {
    let mut random = Random::new(6);
    let mut silent = 0;
    for _ in 0..300 {
        let made = flac::make(&mut random, true);
        let expected = made.expected();
        // The first one says how all are, and the last one where the end is.
        if made.frames.len() < 4 {
            continue;
        }
        let frame = 1 + random.below(made.frames.len() - 3);
        let [(at, from), (end, to)] = [made.frames[frame], made.frames[frame + 1]];
        let mut bytes = made.bytes.clone();
        bytes[at + random.below(end - at)] ^= 1 << random.below(8);
        let (info, frames) = heard(&bytes).unwrap();
        assert_eq!(info.frames, Some(expected.len() as u64));
        assert!(frames.len() == expected.len() && frames[..from] == expected[..from] && frames[to..] == expected[to..]);
        assert!(frames[from..to].iter().all(|&frame| frame == SILENCE));
        silent += 1;

        // A jump into it leads there all the same.
        let mut source = open(Box::new(bytes)).unwrap();
        let place = from + random.below(to - from);
        assert_eq!(source.seek(place as u64), Ok(place as u64));
        assert!(rest(&mut *source).unwrap() == frames[place..]);
    }
    assert!(silent > 100, "{silent}");
}

/// The beginning is missing, as with a stream somebody has joined in the middle.
#[test]
fn a_flac_without_its_beginning_starts_at_nothing() {
    let mut random = Random::new(7);
    let made = std::iter::repeat_with(|| flac::make(&mut random, true)).find(|made| made.frames.len() > 10).unwrap();
    let (at, from) = made.frames[4];
    let (info, frames) = heard(&[&made.bytes[..42], &made.bytes[at..]].concat()).unwrap();
    assert_eq!(info.frames, Some(frames.len() as u64));
    assert!(frames == made.expected()[from..]);
}

/// Puts rubbish in front of the sound and behind it, and looks at how long a call takes and
/// how much it reads.
fn check_busy(name: &str, begin: usize, rubbish: &[(&str, Vec<u8>)]) {
    let real = sample(name);
    for (kind, rubbish) in rubbish {
        for at in [begin, real.len()] {
            let bytes = [&real[..at], rubbish, &real[begin..]].concat();
            let device = Device::new(&bytes);
            let counters = device.counters.clone();
            let start = Instant::now();
            let source = open(Box::new(device));
            let fetched = counters.fetched.swap(0, Ordering::Relaxed);
            println!("{name}, {kind} at {at}: opened in {:?}, {fetched} bytes were fetched", start.elapsed());
            // Without a number in front all frames may have to be counted.
            assert!(fetched < 2 * bytes.len() as u64 + (4 << 20));
            let Ok(mut source) = source else {
                continue;
            };
            let (mut calls, mut longest, mut most) = (0, 0, 0);
            let mut frames = Vec::new();
            loop {
                let start = Instant::now();
                if !source.read(&mut frames).unwrap() {
                    break;
                }
                calls += 1;
                longest = longest.max(start.elapsed().as_millis());
                most = most.max(counters.fetched.swap(0, Ordering::Relaxed));
                if calls == 200 {
                    break;
                }
            }
            let start = Instant::now();
            source.seek(3000).unwrap();
            println!("  {calls} calls, {} frames; the longest took {longest} ms, {most} bytes were fetched at the most", frames.len());
            println!("  a jump: {:?}, {} bytes were fetched", start.elapsed(), counters.fetched.load(Ordering::Relaxed));
            assert!(most < 100 << 20);
        }
    }
}

/// No call reads much more of a file than there may be to find in it.
#[test]
fn no_call_is_busy_without_an_end() {
    let head = |number: u8| {
        // As long as can be, eight channels, 24 bits; then samples as they are.
        let mut head = vec![0xFF, 0xF8, 0x70, 0x7C, number, 0xFF, 0xFE];
        let sum = head.iter().fold(0u8, |sum, &byte| (0..8).fold(sum ^ byte, |sum, _| if sum & 0x80 != 0 { sum << 1 ^ 7 } else { sum << 1 }));
        head.push(sum);
        head.extend([2; 8]);
        head
    };
    let nothing = ("nothing", vec![0; 5_000_000]);
    let half = ("half a sign", vec![0xFF; 5_000_000]);
    let real = sample("eight.flac");
    let begin = 42 + real[42..].windows(2).position(|two| two == [0xFF, 0xF8]).unwrap();
    let heads = ("heads of frames", (0..200_000).flat_map(|number| head(number as u8 & 0x7F)).collect());
    check_busy("eight.flac", begin, &[heads, nothing.clone(), half.clone()]);

    // The longest frames there are, of which each one is said to be in all others.
    let heads = ("heads of frames", [0xFF, 0xFB, 0xE8, 0].repeat(1_000_000));
    check_busy("plain.mp3", 0, &[heads.clone(), nothing.clone(), half.clone()]);
    check_busy("stereo.mp3", 417, &[heads, nothing.clone(), half]);

    // As long as a page can be, too.
    let sign = ("heads of pages", [b"OggS\0\0".as_slice(), &[0; 8], &7u32.to_le_bytes(), &[0; 8], &[255; 6]].concat().repeat(150_000));
    let real = sample("stereo.ogg");
    let begin = real.windows(4).rposition(|four| four == b"OggS").unwrap();
    check_busy("stereo.ogg", begin, &[sign, nothing]);
}
