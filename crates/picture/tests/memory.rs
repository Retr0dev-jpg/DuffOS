//! How much memory reading a picture takes, counted by the allocator. What a file
//! says about its size must not make it more than what is promised at `decode`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::ptr;

use duffos_fs::crc::Crc32;
use duffos_picture::{Animation, PictureError, Size, decode, probe};

thread_local! {
    /// What is in use, and the most that was, both since the last beginning. Each
    /// test has a thread of its own, so they do not count for each other.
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

// SAFETY: every call goes on to the allocator of the system as it came. What is
// counted beside it are numbers of the thread that need no memory of their own.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if USED.get().wrapping_add(layout.size()).cast_signed() > THERE.get().cast_signed() {
            return ptr::null_mut();
        }
        // SAFETY: the caller keeps to the rules for this very call.
        let memory = unsafe { System.alloc(layout) };
        if !memory.is_null() {
            USED.set(USED.get().wrapping_add(layout.size()));
            // What a test had before it began to count may go in between, and then
            // less than nothing is in use.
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

/// The most memory that is in use at any time while something is done.
fn most<T>(work: impl FnOnce() -> T) -> (T, usize) {
    USED.set(0);
    MOST.set(0);
    let result = work();
    (result, MOST.get())
}

fn sample(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/samples").join(name);
    fs::read(path).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// What is promised: the picture, what 160 rows have, and 300 KB.
fn promised(size: Size) -> usize {
    4 * size.pixels() as usize + 160 * 4 * size.width as usize + 300 * 1024
}

/// Where a JPEG says its size: two bytes for the height and two for the width, one
/// for the number of colours and three for each of them, of which the second is its
/// grid.
fn frame(jpeg: &[u8]) -> usize {
    jpeg.windows(2).position(|two| two[0] == 0xFF && (0xC0..=0xC2).contains(&two[1])).unwrap() + 5
}

fn with_size(mut jpeg: Vec<u8>, width: u16, height: u16) -> Vec<u8> {
    let at = frame(&jpeg);
    jpeg[at..at + 2].copy_from_slice(&height.to_be_bytes());
    jpeg[at + 2..at + 4].copy_from_slice(&width.to_be_bytes());
    jpeg
}

#[test]
fn reading_takes_what_is_promised() {
    // Beside that: bytes for each pixel.
    for (name, beside) in [
        ("plain.png", 0),
        ("plain.gif", 0),
        ("plain.jpg", 0),
        ("plain-steps.jpg", 6),
        ("plain-cmyk-steps.jpg", 8),
        ("plain-turned.jpg", 4),
    ] {
        let bytes = sample(name);
        let size = probe(&bytes).unwrap().1;
        assert_eq!(size.pixels(), 800 * 600);
        let (picture, most) = most(|| decode(&bytes, size));
        // Every one of them is of one colour.
        let picture = picture.unwrap();
        assert!(picture.pixels.iter().all(|&pixel| pixel == picture.pixels[0]), "{name}");
        println!("{name}: {most} bytes, {} of them for the picture", 4 * size.pixels());
        assert!(most <= promised(size) + beside * size.pixels() as usize, "{name}: {most}");
    }
}

#[test]
fn a_jpeg_takes_what_is_promised_for_every_size_and_grid() {
    // These are small. Behind the changed head stands the same data as before, and what
    // comes of it is not the matter here.
    for (name, beside) in [
        ("gray.jpg", 0),
        ("420.jpg", 0),
        ("422.jpg", 0),
        ("444.jpg", 0),
        ("411.jpg", 0),
        ("odd-grid.jpg", 0),
        ("rgb.jpg", 0),
        ("cmyk.jpg", 0),
        ("gray-steps.jpg", 2),
        ("420-steps.jpg", 3),
        ("444-steps.jpg", 6),
        ("ycck-steps.jpg", 8),
        ("apart.jpg", 6),
    ] {
        for (width, height) in [(64, 64), (64, 6400), (6400, 64), (1600, 1280), (60_000, 32)] {
            let bytes = with_size(sample(name), width, height);
            let size = probe(&bytes).unwrap().1;
            let (_, most) = most(|| decode(&bytes, size));
            assert!(most <= promised(size) + beside * size.pixels() as usize, "{name}, {width} x {height}: {most}");
        }
    }
    // Every colour with 1, 2 or 4 samples across and down.
    let grid = |number: u32| 1 << (4 + number % 3) | 1 << (number / 3 % 3);
    for (name, beside) in [("420.jpg", 0), ("ycck-steps.jpg", 8), ("apart.jpg", 12)] {
        let bytes = with_size(sample(name), 1600, 64);
        let size = probe(&bytes).unwrap().1;
        for form in 0..9u32.pow(3) {
            let mut bytes = bytes.clone();
            let at = frame(&bytes);
            for (index, number) in [form, form / 9, form / 81].into_iter().enumerate() {
                bytes[at + 6 + 3 * index] = grid(number);
            }
            let (_, most) = most(|| decode(&bytes, size));
            assert!(most <= promised(size) + beside * size.pixels() as usize, "{name}, grid {form}: {most}");
        }
    }
}

#[test]
fn a_picture_that_is_too_large_takes_nothing() {
    for name in ["plain.png", "plain.gif", "plain.jpg", "plain-steps.jpg", "plain-turned.jpg", "v3-24.bmp", "runs-4.bmp"] {
        let bytes = sample(name);
        let Size { width, height } = probe(&bytes).unwrap().1;
        let (picture, most) = most(|| decode(&bytes, Size { width, height: height - 1 }));
        assert_eq!(picture, Err(PictureError::TooLarge(Size { width, height })));
        assert!(most < 1000, "{name}: {most}");
    }
}

#[test]
fn a_gif_that_moves_takes_two_pictures() {
    for name in ["moving.gif", "endless.gif"] {
        let bytes = sample(name);
        let size = probe(&bytes).unwrap().1;
        let (count, most) = most(|| {
            let mut animation = Animation::open(&bytes, size).unwrap();
            let mut count = 0;
            while count < 10_000 && animation.next_picture().is_some() {
                count += 1;
            }
            count
        });
        assert_eq!(count, if name == "endless.gif" { 10_000 } else { 18 });
        assert!(most <= promised(size) + 4 * size.pixels() as usize, "{name}: {most}");
    }
}

/// Nothing but zeros, packed by the rules of zlib: a zero, and then again and again
/// the last 258 bytes once more, which is thirteen bits each time.
fn zeros(runs: usize) -> Vec<u8> {
    let (mut bytes, mut bits, mut count) = (vec![0x78, 1], 0u32, 0);
    let mut add = |value: u32, length: u32| {
        bits |= value << count;
        count += length;
        while count >= 8 {
            bytes.push(bits as u8);
            bits >>= 8;
            count -= 8;
        }
    };
    // The last block, with the codes everybody knows; and a zero. Codes begin with
    // their highest bit.
    add(0b011, 3);
    add(0b0000_1100, 8);
    for _ in 0..runs {
        add(0b1010_0011, 8);
        add(0, 5);
    }
    // The end, and what fills the last byte. The checksum behind it is wrong.
    add(0, 7 + 7);
    bytes.extend([0; 4]);
    bytes
}

fn png(chunks: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let mut file = b"\x89PNG\r\n\x1A\n".to_vec();
    for (name, data) in chunks {
        let mut crc = Crc32::new();
        crc.add(name.as_slice());
        crc.add(data);
        file.extend((data.len() as u32).to_be_bytes());
        file.extend(name.as_slice());
        file.extend(*data);
        file.extend(crc.value().to_be_bytes());
    }
    file
}

#[test]
fn a_small_file_does_not_become_a_large_one() {
    // 300 KB that are 50 MB when they are unpacked.
    let bomb = zeros(200_000);
    let head = [0, 0, 0, 100, 0, 0, 0, 100, 8, 0, 0, 0, 0];
    let size = Size { width: 100, height: 100 };
    // As the pixels, of which there are ten thousand, and as a profile or a text in
    // front of them.
    let profile = [b"name\0\0", bomb.as_slice()].concat();
    let plain = zeros(40);
    for chunks in [
        vec![(b"IHDR", &head[..]), (b"IDAT", &bomb), (b"IEND", b"")],
        vec![(b"IHDR", &head), (b"iCCP", &profile), (b"IDAT", &plain), (b"IEND", b"")],
        vec![(b"IHDR", &head), (b"zTXt", &profile), (b"IDAT", &plain), (b"IEND", b"")],
    ] {
        let file = png(&chunks);
        let (picture, most) = most(|| decode(&file, size));
        assert_eq!(picture.unwrap().pixels, [0xFF00_0000; 10_000]);
        assert!(most <= promised(size), "{most}");
    }

    // Thousands of pieces of a description in front of a photograph. Whoever puts them
    // together after each of them is busy until tomorrow.
    let jpeg = sample("420.jpg");
    let mut long = jpeg[..2].to_vec();
    let piece = [b"http://ns.adobe.com/xmp/extension/\0", [b'A'; 32].as_slice(), &[0xFF; 8], &[0; 1000]].concat();
    for _ in 0..5000 {
        long.extend([0xFF, 0xE1]);
        long.extend((2 + piece.len() as u16).to_be_bytes());
        long.extend(&piece);
    }
    long.extend(&jpeg[2..]);
    let size = probe(&long).unwrap().1;
    let (picture, most) = most(|| decode(&long, size));
    assert!(picture == decode(&jpeg, size));
    assert!(most <= promised(size), "{most}");
}

/// Puts something behind a scan of a JPEG, in front of the marker with that number,
/// counted from the first scan.
fn behind_a_scan(jpeg: &[u8], number: usize, what: &[u8]) -> Vec<u8> {
    let markers = |two: &[u8]| two[0] == 0xFF && !matches!(two[1], 0 | 0xD0..=0xD7 | 0xFF);
    let first = jpeg.windows(2).position(|two| two == [0xFF, 0xDA]).unwrap() + 2;
    let places: Vec<usize> = jpeg[first..].windows(2).enumerate().filter(|(_, two)| markers(two)).map(|(at, _)| first + at).collect();
    [&jpeg[..places[number]], what, &jpeg[places[number]..]].concat()
}

#[test]
fn a_jpeg_does_not_take_more_because_its_file_is_long() {
    // Descriptions and profiles as they are in front of a picture, 6 MB of them, but
    // between two scans or behind the last one.
    let segment = |marker: u8, data: &[u8]| [&[0xFF, marker][..], &(2 + data.len() as u16).to_be_bytes(), data].concat();
    let profile = segment(0xE2, &[b"ICC_PROFILE\0\x01\x01", vec![7; 60_000].as_slice()].concat());
    let words = segment(0xE1, &[b"http://ns.adobe.com/xmp/extension/\0", [b'A'; 32].as_slice(), &[0xFF; 8], &vec![7; 60_000]].concat());
    for name in ["420-steps.jpg", "apart.jpg", "420.jpg"] {
        let whole = sample(name);
        let size = probe(&whole).unwrap().1;
        for piece in [&profile, &words] {
            for number in [0, 1].into_iter().take(if name == "420.jpg" { 1 } else { 2 }) {
                let long = behind_a_scan(&whole, number, &piece.repeat(100));
                let (picture, most) = most(|| decode(&long, size));
                assert!(picture == decode(&whole, size), "{name}");
                assert!(most <= promised(size) + 12 * size.pixels() as usize, "{name}: {most}");
            }
        }
    }

    // And what does belong to a picture, once would have been enough.
    let whole = sample("420.jpg");
    let size = probe(&whole).unwrap().1;
    let tables = segment(0xDB, &[&[3][..], &[1; 64]].concat().repeat(1000));
    let long = [&whole[..2], &tables.repeat(100), &whole[2..]].concat();
    let (picture, most) = most(|| decode(&long, size));
    assert!(picture == decode(&whole, size));
    assert!(most <= promised(size), "{most}");
}

#[test]
fn a_gif_whose_pictures_are_undone_takes_two_pictures() {
    // The same picture several times, each of which is to be undone.
    let plain = sample("plain.gif");
    let size = probe(&plain).unwrap().1;
    let first = plain.iter().position(|&byte| byte == b',').unwrap();
    let picture = [b"\x21\xF9\x04\x0C\0\0\0\0", &plain[first..plain.len() - 1]].concat();
    let bytes = [&plain[..first], &picture.repeat(4), b";"].concat();

    // Nothing was there before the first one, so whoever wants no other has it for
    // the memory of one.
    let (picture, one) = most(|| decode(&bytes, size));
    assert!(picture == decode(&plain, size));
    assert!(one <= promised(size), "{one}");
    let (count, two) = most(|| {
        let mut animation = Animation::open(&bytes, size).unwrap();
        let mut count = 0;
        while animation.next_picture().is_some() {
            count += 1;
        }
        count
    });
    assert_eq!(count, 4);
    assert!(two <= promised(size) + 4 * size.pixels() as usize, "{two}");
}

#[test]
fn a_computer_without_enough_memory_is_an_error() {
    // Whoever asks in the ordinary way for what is not there ends the program, and
    // with it this test. A thousand bytes for this and that are there.
    for name in ["plain.png", "plain.gif", "plain.jpg", "plain-steps.jpg", "plain-turned.jpg", "rgba16-interlaced.png", "apart.jpg", "v3-24.bmp", "v3-8-runs.bmp"] {
        let bytes = sample(name);
        let size = probe(&bytes).unwrap().1;
        let (picture, enough) = most(|| decode(&bytes, size));
        let mut refused = 0;
        for there in (0..150).map(|part| 1000 + enough * part / 100) {
            THERE.set(there);
            let (less, _) = most(|| decode(&bytes, size));
            THERE.set(isize::MAX as usize);
            if less.is_err() {
                assert_eq!(less, Err(PictureError::NoMemory), "{name}, {there} bytes of {enough}");
                refused += 1;
            } else {
                assert!(less == picture, "{name}");
            }
        }
        // And in the end there is enough.
        assert!((50..150).contains(&refused), "{name}: {refused}");
    }
}

#[test]
fn a_small_stack_is_enough() {
    for name in ["rgba16-interlaced.png", "palette8.png", "420.jpg", "ycck-steps.jpg", "apart.jpg", "turned-6.jpg", "moving.gif", "v5-32.bmp", "runs-4.bmp"] {
        let read = move || {
            let bytes = sample(name);
            let size = probe(&bytes).unwrap().1;
            decode(&bytes, size).unwrap().size() == size
        };
        let thread = std::thread::Builder::new().stack_size(STACK_BYTES).spawn(read).unwrap();
        assert!(thread.join().unwrap(), "{name}");
    }
}
