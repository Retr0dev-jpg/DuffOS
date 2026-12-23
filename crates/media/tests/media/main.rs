//! Sounds that other programs have made (samples/make.py), and sounds made by the rules
//! of each format, whole and damaged, read here.

mod damage;
mod device;
mod flac;
mod memory;
mod mp3;
mod programs;
mod samples;
mod vorbis;
mod wav;

use std::fs;
use std::path::PathBuf;

use duffos_media::{Frame, MediaError, Source, open};

pub fn sample(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/samples").join(name);
    fs::read(path).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// The names of all samples that can be played.
pub fn names() -> Vec<String> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/samples");
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| [".wav", ".flac", ".mp3", ".ogg"].iter().any(|end| name.ends_with(end)) && !name.starts_with("refused"))
        .collect();
    names.sort();
    assert!(names.len() > 15, "{}", names.len());
    names
}

/// Everything that is heard from here to the end.
pub fn rest(source: &mut dyn Source) -> Result<Vec<Frame>, MediaError> {
    let mut frames = Vec::new();
    while source.read(&mut frames)? {}
    Ok(frames)
}

/// The whole sound in a file, and what is known about it.
pub fn heard(bytes: &[u8]) -> Result<(duffos_media::Info, Vec<Frame>), MediaError> {
    let mut source = open(Box::new(bytes.to_vec()))?;
    let frames = rest(&mut *source)?;
    Ok((source.info().clone(), frames))
}

/// The largest difference between two sounds that have to be as long as each other. Where
/// numbers with a point are calculated, the last bit may be another one.
pub fn difference(one: &[Frame], two: &[Frame]) -> u16 {
    assert_eq!(one.len(), two.len());
    one.as_flattened().iter().zip(two.as_flattened()).map(|(one, two)| one.abs_diff(*two)).max().unwrap_or(0)
}

/// Numbers that look like chance and are the same every time (xorshift).
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn any(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// One below `end`.
    pub fn below(&mut self, end: usize) -> usize {
        ((self.any() >> 32) as usize * end) >> 32
    }

    pub fn is_one_in(&mut self, count: usize) -> bool {
        self.below(count) == 0
    }
}
