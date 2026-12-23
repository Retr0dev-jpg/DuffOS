//! A volume for the tests: FAT32 as the system has it, in the memory. What
//! names lead to a file is its business, and no test makes that up.

use std::sync::OnceLock;
use std::vec::Vec;

use duffos_fs::block::MemoryDisk;
use duffos_fs::fat32::{self, Fat32, Format};
use duffos_fs::{FileSystem, FsError, Metadata, Timestamp, WriteMode};

const MADE: Timestamp = Timestamp { year: 2026, month: 1, day: 1, hour: 0, minute: 0, second: 0 };
/// FAT32 begins at 65525 clusters.
const SECTORS: u64 = 70_000;

pub type TestVolume = Fat32<MemoryDisk>;

/// An empty volume.
pub fn volume() -> TestVolume {
    static EMPTY: OnceLock<Vec<u8>> = OnceLock::new();
    let empty = EMPTY.get_or_init(|| {
        let mut disk = MemoryDisk::new(SECTORS);
        let format = Format { label: "TEST", serial: 1, hidden_sectors: 0, cluster_bytes: Some(512), made: MADE };
        fat32::format(&mut disk, &format, &mut |_, _| {}).unwrap();
        disk.into_vec()
    });
    Fat32::mount(MemoryDisk::from_vec(empty.clone()), || MADE).unwrap()
}

/// Makes a file with its own path in it, or a folder if `path` ends with `/`,
/// and every folder on the way.
pub fn put(volume: &mut TestVolume, path: &str) {
    for (end, _) in path.match_indices('/').skip(1) {
        match volume.create_dir(&path[..end]) {
            Ok(()) | Err(FsError::AlreadyExists) => {}
            Err(error) => panic!("{path}: {error}"),
        }
    }
    if !path.ends_with('/') {
        volume.write(path, path.as_bytes(), WriteMode::Replace).unwrap();
    }
}

/// What the kernel tells about a path.
pub fn look(volume: &mut TestVolume, path: &str) -> Result<Option<Metadata>, FsError> {
    match volume.metadata(path) {
        Ok(found) => Ok(Some(found)),
        Err(FsError::NotFound) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Numbers that look like chance and are the same in every run.
pub struct Chance(u64);

impl Chance {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    /// A number below `limit`.
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % limit as u64) as usize
    }

    pub fn one_of<'a, T>(&mut self, things: &'a [T]) -> &'a T {
        &things[self.below(things.len())]
    }
}
