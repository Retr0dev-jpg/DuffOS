//! What the programs of this computer write is read here, and has to show the same
//! as with them. pictures.py makes the files, different ones for every number it
//! begins with. If a program is not here, what needs it is passed over, with a word
//! about it; the pictures in samples/ are read everywhere.

#![cfg(target_os = "linux")]

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use duffos_picture::{Animation, Picture, Size, decode, probe};

/// A folder of its own for each test, gone at its end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("duffos-picture-{}-{name}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The largest difference between a picture and what is to be seen: red, green,
/// blue and what covers the ground, for each pixel. The colour of one nothing is
/// seen of has no meaning.
fn difference(picture: &Picture, expected: &[u8]) -> u8 {
    assert_eq!(expected.len(), 4 * picture.pixels.len());
    let pixels = picture.pixels.iter().zip(expected.as_chunks::<4>().0);
    pixels
        .map(|(pixel, &[red, green, blue, cover])| {
            let ours = pixel.to_be_bytes();
            if ours[0] == 0 && cover == 0 {
                return 0;
            }
            [cover, red, green, blue].iter().zip(ours).map(|(&theirs, ours)| theirs.abs_diff(ours)).max().unwrap_or_default()
        })
        .max()
        .unwrap_or_default()
}

/// Has pictures made and compares them.
fn compare(kind: &str, seed: u32, count: u32) {
    let folder = Folder::new(&format!("{kind}-{seed}"));
    let started = Command::new("python3")
        .args(["-I", "-"])
        .arg(&folder.0)
        .args([kind.to_owned(), seed.to_string(), count.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut python = match started {
        Err(error) if error.kind() == ErrorKind::NotFound => return println!("python3 is not here"),
        started => started.unwrap(),
    };
    python.stdin.take().unwrap().write_all(include_bytes!("pictures.py")).unwrap();
    let output = python.wait_with_output().unwrap();
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(said.contains("is not here"), "{said}");
        return println!("{said}");
    }

    let lines = String::from_utf8(output.stdout).unwrap();
    let (mut pictures, mut largest) = (0, 0);
    for line in lines.lines() {
        let mut fields = line.split('\t');
        let name = fields.next().unwrap();
        let mut numbers = fields.map(|field| field.parse::<u32>().unwrap());
        let mut number = || numbers.next().unwrap();
        let (off, size) = (number(), Size { width: number(), height: number() });
        let times: Vec<u32> = numbers.collect();

        let bytes = fs::read(folder.0.join(name)).unwrap();
        let expected = fs::read(folder.0.join(format!("{name}.raw"))).unwrap();
        let case = format!("{kind}, seed {seed}, {line}");
        let mut check = |picture: &Picture, expected: &[u8]| {
            assert_eq!(picture.size(), size, "{case}");
            let difference = difference(picture, expected);
            assert!(u32::from(difference) <= off, "{case}: {difference} off in picture {pictures}");
            largest = largest.max(difference);
            pictures += 1;
        };

        assert_eq!(probe(&bytes).map(|(_, size)| size), Some(size), "{case}");
        let picture = decode(&bytes, size).unwrap_or_else(|error| panic!("{case}: {error}"));
        let each = 4 * size.pixels() as usize;
        check(&picture, &expected[..each]);
        if times.is_empty() {
            continue;
        }
        let mut animation = Animation::open(&bytes, size).unwrap();
        for (expected, time) in expected.chunks_exact(each).zip(times) {
            let (picture, ms) = animation.next_picture().unwrap_or_else(|| panic!("{case}: it ends too early"));
            check(picture, expected);
            assert_eq!(ms, time, "{case}");
        }
        assert!(animation.next_picture().is_none(), "{case}: it does not end");
    }
    println!("{kind}: {} files with {pictures} pictures, off by {largest} at most", lines.lines().count());
    assert!(pictures > 0);
}

#[test]
fn png() {
    compare("png", 1, 1500);
}

#[test]
fn bmp() {
    compare("bmp", 1, 200);
}

/// Two programs may differ in what they make of a JPEG, because the standard leaves
/// room for rounding: a value may be off by one before it is turned from brightness
/// and hue into red, green and blue, which makes up to three of it. With
/// libjpeg-turbo there was no difference at all so far.
#[test]
fn jpeg() {
    compare("jpg", 1, 200);
}

#[test]
fn a_jpeg_in_passes_of_every_kind() {
    compare("passes", 1, 200);
}

#[test]
fn gif() {
    compare("gif", 1, 400);
}

#[test]
fn a_gif_that_moves() {
    compare("moving", 1, 60);
}

/// The same with others and more of them: about ten minutes.
#[test]
#[ignore = "takes about ten minutes"]
fn many_of_each_kind() {
    for seed in 2..12 {
        for (kind, count) in [("png", 5000), ("bmp", 400), ("jpg", 400), ("passes", 400), ("gif", 1000), ("moving", 100)] {
            compare(kind, seed, count);
        }
    }
}
