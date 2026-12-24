//! Where the bytes of a volume come from.

use std::io::{Read, Seek, SeekFrom};

/// What a volume is read from: its first byte is the first of the partition.
/// There is no way to write in it, and the reader has no use for one.
pub trait Source {
    /// How many bytes there are.
    fn bytes(&self) -> u64;

    /// Fills `into` with what begins at the byte `at`. An error says why the
    /// disk could not read it.
    fn read_at(&mut self, at: u64, into: &mut [u8]) -> Result<(), String>;
}

/// A volume that is in memory as a whole.
impl Source for &[u8] {
    fn bytes(&self) -> u64 {
        self.len() as u64
    }

    fn read_at(&mut self, at: u64, into: &mut [u8]) -> Result<(), String> {
        let from = usize::try_from(at).ok().and_then(|at| self.get(at..)?.get(..into.len()));
        into.copy_from_slice(from.ok_or("behind the end")?);
        Ok(())
    }
}

/// A part of a file, such as a partition in the image of a disk.
pub struct Part<F> {
    file: F,
    first: u64,
    bytes: u64,
}

impl<F: Read + Seek> Part<F> {
    /// The `bytes` bytes of `file` from the byte `first` on.
    pub fn new(file: F, first: u64, bytes: u64) -> Self {
        Self { file, first, bytes }
    }
}

impl<F: Read + Seek> Source for Part<F> {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn read_at(&mut self, at: u64, into: &mut [u8]) -> Result<(), String> {
        if at.checked_add(into.len() as u64).is_none_or(|end| end > self.bytes) {
            return Err("behind the end".into());
        }
        self.file
            .seek(SeekFrom::Start(self.first + at))
            .and_then(|_| self.file.read_exact(into))
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_of_a_file_has_nothing_of_what_is_beside_it() {
        let file = std::io::Cursor::new((0..100).collect::<Vec<u8>>());
        let mut part = Part::new(file, 10, 20);
        let mut four = [0; 4];
        assert_eq!(part.bytes(), 20);
        part.read_at(16, &mut four).unwrap();
        assert_eq!(four, [26, 27, 28, 29]);
        assert!(part.read_at(17, &mut four).is_err());
        assert!(part.read_at(u64::MAX, &mut four).is_err());

        let all: Vec<u8> = (0..100).collect();
        let mut all = &all[..];
        all.read_at(96, &mut four).unwrap();
        assert_eq!(four, [96, 97, 98, 99]);
        assert!(all.read_at(97, &mut four).is_err());
    }
}
