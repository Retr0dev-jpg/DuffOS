//! How much memory a sound takes while it is read, counted by the allocator. What a file
//! says about itself must not make it more than a sound of its kind can need.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ptr;
use std::time::Instant;

use duffos_media::{Bytes, MediaError, Stop, open};

use crate::{Random, flac, names, sample, vorbis};

thread_local! {
    /// What is in use, and the most that was, both since the last beginning. Each test has
    /// a thread of its own, so they do not count for each other.
    static USED: Cell<usize> = const { Cell::new(0) };
    static MOST: Cell<usize> = const { Cell::new(0) };
    /// How much there is of it altogether.
    static THERE: Cell<usize> = const { Cell::new(isize::MAX as usize) };
}

/// A program has 256 KiB for its stack.
const STACK_BYTES: usize = 96 * 1024;

struct Counter;

#[global_allocator]
static COUNTER: Counter = Counter;

// SAFETY: every call goes on to the allocator of the system as it came. What is counted
// beside it are numbers of the thread that need no memory of their own.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if USED.get().wrapping_add(layout.size()).cast_signed() > THERE.get().cast_signed() {
            return ptr::null_mut();
        }
        // SAFETY: the caller keeps to the rules for this very call.
        let memory = unsafe { System.alloc(layout) };
        if !memory.is_null() {
            USED.set(USED.get().wrapping_add(layout.size()));
            // What a test had before it began to count may go in between, and then less
            // than nothing is in use.
            MOST.set(MOST.get().max(USED.get().cast_signed().max(0).cast_unsigned()));
        }
        memory
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        // SAFETY: as above.
        unsafe { System.dealloc(memory, layout) };
        USED.set(USED.get().wrapping_sub(layout.size()));
    }
}

/// A file whose own memory does not count, because it is on a disk.
struct Lent(&'static [u8]);

impl Lent {
    fn new(bytes: Vec<u8>) -> Self {
        Self(bytes.leak())
    }
}

impl Bytes for Lent {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_at(&mut self, at: u64, buffer: &mut [u8]) -> Result<usize, Stop> {
        let rest = usize::try_from(at).ok().and_then(|at| self.0.get(at..)).unwrap_or_default();
        let count = rest.len().min(buffer.len());
        buffer[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    }
}

/// Opens a file, plays all of it, and says how much memory that took at the most, without
/// the frames that were handed out.
fn most(bytes: &'static [u8]) -> (Result<usize, MediaError>, usize) {
    with(isize::MAX as usize, bytes)
}

/// The same where there is only so much memory.
fn with(there: usize, bytes: &'static [u8]) -> (Result<usize, MediaError>, usize) {
    let mut frames = Vec::with_capacity(1 << 17);
    USED.set(0);
    MOST.set(0);
    THERE.set(there);
    let played = (|| {
        let mut source = open(Box::new(Lent(bytes)))?;
        let mut count = 0;
        while source.read(&mut frames)? {
            count += frames.len();
            frames.clear();
        }
        source.seek(count as u64 / 2)?;
        source.read(&mut frames)?;
        Ok(count)
    })();
    THERE.set(isize::MAX as usize);
    (played, MOST.get())
}

/// What is promised: the piece of the file that is in memory, and 16 KiB for this and that.
const PROMISED: usize = (64 + 16) * 1024;
/// What the books of codes of a Vorbis take, as encoders write them.
const FOR_BOOKS: usize = 192 * 1024;
/// For MP3 as much again: some 22 KiB for the decoder, and where some of the frames are.
const FOR_MP3: usize = 64 * 1024;

#[test]
fn a_sound_takes_what_is_promised() {
    for name in names() {
        let (played, most) = most(Lent::new(sample(&name)).0);
        // Of FLAC a frame is in memory as well, as numbers of eight bytes. Of Vorbis there
        // are three halves of a block for each channel, with four bytes for a number, and
        // the books of codes.
        let more = match name.as_str() {
            "eight.flac" => 8 * 8 * 2500,
            "six.flac" => 8 * 6 * 1000,
            "left.flac" => 8 * 2 * 576,
            "mono.flac" => 8 * 1152,
            "middle.flac" => 8 * 2 * 6000,
            _ if name.ends_with(".flac") => 8 * 2 * 4608,
            _ if name.ends_with(".mp3") => FOR_MP3,
            "six.ogg" => 4 * 3 * 6 * 1024 + FOR_BOOKS,
            _ if name.ends_with(".ogg") => 4 * 3 * 2 * 1024 + FOR_BOOKS,
            _ => 0,
        };
        println!("{name}: {most} bytes");
        assert!(played.is_ok() && most <= PROMISED + more, "{name}: {most}");
    }
    // A long one takes no more; the samples are shorter than the piece that is in memory.
    let (played, most) = most(Lent::new(sample("stereo.mp3").repeat(100)).0);
    println!("a long MP3: {most} bytes");
    assert!(played.is_ok() && most > PROMISED && most <= PROMISED + FOR_MP3, "{most}");
}

/// The largest frames there can be, and a file that is only one long claim.
#[test]
fn the_largest_frames_have_a_limit() {
    const LIMIT: usize = 8 * 1024 * 1024;
    let mut random = Random::new(8);
    let file = |count: u16, samples: &mut dyn FnMut() -> [u8; 4]| {
        let mut bytes = b"fLaC\x80\0\0\x22".to_vec();
        bytes.extend([0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0x0A, 0xC4, 0x4F, 0xF0, 0, 0, 0, 0]);
        bytes.extend([0; 16]);
        for number in 0..3 {
            let head = [0xFF, 0xF8, 0x79, 0x7E, number, (count - 1).to_be_bytes()[0], (count - 1).to_be_bytes()[1]];
            let eight = head.iter().fold(0u8, |sum, &byte| (0..8).fold(sum ^ byte, |sum, _| if sum & 0x80 != 0 { sum << 1 ^ 7 } else { sum << 1 }));
            let mut frame = [&head[..], &[eight]].concat();
            for _ in 0..8 {
                frame.extend([2]);
                (0..count).for_each(|_| frame.extend(samples()));
            }
            let sixteen = |sum: u16, _| if sum & 0x8000 != 0 { sum << 1 ^ 0x8005 } else { sum << 1 };
            let sum = frame.iter().fold(0u16, |sum, &byte| (0..8).fold(sum ^ u16::from(byte) << 8, sixteen));
            frame.extend(sum.to_be_bytes());
            bytes.extend(frame);
        }
        Lent::new(bytes).0
    };
    let largest = file(65_535, &mut || (random.any() as u32).to_le_bytes());
    let (played, most_bytes) = most(largest);
    println!("three frames of {} bytes: {most_bytes} bytes", largest.len() / 3);
    assert_eq!(played, Ok(3 * 65_535));
    assert!(most_bytes <= LIMIT, "{most_bytes}");
    // The same cut off, so that the frames never come to their end.
    for end in [100, 100_000, 1_000_000, 2_000_000] {
        let (played, most_bytes) = most(&largest[..end]);
        assert!(played.is_err() && most_bytes <= LIMIT, "{end}: {played:?}, {most_bytes}");
    }
}

/// The largest books of codes, and larger ones, which are refused before they take
/// anything.
#[test]
fn the_books_of_vorbis_have_a_limit() {
    const LIMIT: usize = 4 * 1024 * 1024;
    let begin = Instant::now();
    let (played, most_bytes) = most(Lent::new(vorbis::largest(16, 1)).0);
    println!("{played:?}, {most_bytes} bytes, {:?}", begin.elapsed());
    assert_eq!(played, Ok(3 * 4096));
    assert!(most_bytes <= LIMIT, "{most_bytes}");
    for (bits, values) in [(16, 4), (17, 1), (16, 8)] {
        let (played, most_bytes) = most(Lent::new(vorbis::largest(bits, values)).0);
        println!("{played:?}, {most_bytes} bytes");
        assert!(played.is_err() && most_bytes <= LIMIT, "{bits}, {values}: {played:?}, {most_bytes}");
    }
}

/// A block that says it is long, a text that is, and a picture that is said to be larger
/// than everything there is.
#[test]
fn lengths_that_lie_take_nothing() {
    let flac = sample("16.flac");
    let long = |count: usize| {
        let text = [&[0; 4][..], &1u32.to_le_bytes(), &(count as u32).to_le_bytes(), b"TITLE=", &vec![b'a'; count - 6]].concat();
        let block = [&[4][..], &(text.len() as u32).to_be_bytes()[1..], &text].concat();
        Lent::new([&flac[..4], &[0, 0, 0, 34], &flac[8..42], &block, &flac[42..]].concat()).0
    };
    let (played, with_text) = most(long(10_000_000));
    assert_eq!(played, Ok(6000));
    assert!(with_text <= PROMISED + 8 * 2 * 4608, "{with_text}");

    let mut source = open(Box::new(Lent::new(sample("tags.flac")))).unwrap();
    USED.set(0);
    MOST.set(0);
    // Whatever the limit is, only what is there takes memory.
    let cover = source.cover(usize::MAX).unwrap().unwrap();
    assert_eq!(cover.len(), sample("cover.png").len());
    assert!(MOST.get() <= PROMISED, "{}", MOST.get());
}

#[test]
fn a_computer_without_enough_memory_is_an_error() {
    // Whoever asks in the ordinary way for what is not there ends the program, and with it
    // this test. Two thousand bytes for this and that are there.
    let mut files: Vec<(String, &'static [u8])> = names().into_iter().map(|name| (name.clone(), Lent::new(sample(&name)).0)).collect();
    let mut random = Random::new(9);
    files.push(("made".into(), Lent::new(flac::make(&mut random, false).bytes).0));
    for (name, bytes) in files {
        let (played, enough) = most(bytes);
        let mut refused = 0;
        for there in (0..150).map(|part| 2000 + enough * part / 100) {
            let (less, _) = with(there, bytes);
            if less.is_err() {
                assert_eq!(less, Err(MediaError::NoMemory), "{name}, {there} bytes of {enough}");
                refused += 1;
            } else {
                assert_eq!(less, played, "{name}");
            }
        }
        // And in the end there is enough.
        assert!((50..150).contains(&refused), "{name}: {refused}");
    }
}

#[test]
fn a_small_stack_is_enough() {
    for name in names() {
        let play = {
            let name = name.clone();
            move || crate::heard(&sample(&name)).is_ok()
        };
        let thread = std::thread::Builder::new().stack_size(STACK_BYTES).spawn(play).unwrap();
        assert!(thread.join().unwrap(), "{name}");
    }
}
