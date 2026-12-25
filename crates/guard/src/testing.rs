//! A volume for the tests: FAT32 as the system has it, in the memory. What
//! names lead to a file is its business, and no test makes that up.

use std::collections::BTreeMap;
use std::string::String;
use std::sync::{Arc, OnceLock};
use std::vec;
use std::vec::Vec;

use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, SECTOR_SIZE};
use duffos_fs::fat32::{self, Fat32, Format};
use duffos_fs::{FileSystem, FsError, Metadata, Timestamp, WriteMode, path};

pub const MADE: Timestamp = Timestamp { year: 2026, month: 1, day: 1, hour: 0, minute: 0, second: 0 };
/// FAT32 begins at 65525 clusters.
const SECTORS: u64 = 70_000;

pub type TestVolume = Fat32<TestDisk>;

/// The disk of an empty volume and what was written to it since, so that a copy
/// costs nothing.
#[derive(Clone)]
pub struct TestDisk {
    empty: Arc<Vec<u8>>,
    pub changed: BTreeMap<u64, Vec<u8>>,
    /// So many writes are still carried out, and none after that.
    pub writes_left: usize,
    /// What was in the sectors that were written since the last flush.
    before: BTreeMap<u64, Option<Vec<u8>>>,
}

impl TestDisk {
    /// Takes back some of the writes since the last flush, as `lost` says: a
    /// disk carries them out in the order it likes, and tells nobody.
    pub fn lose(&mut self, mut lost: impl FnMut() -> bool) {
        for (lba, bytes) in core::mem::take(&mut self.before) {
            match bytes {
                _ if !lost() => {}
                Some(bytes) => drop(self.changed.insert(lba, bytes)),
                None => drop(self.changed.remove(&lba)),
            }
        }
    }
}

impl BlockDevice for TestDisk {
    fn sector_count(&self) -> u64 {
        SECTORS
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        for (lba, sector) in (lba..).zip(buffer.chunks_mut(SECTOR_SIZE)) {
            let from = lba as usize * SECTOR_SIZE;
            sector.copy_from_slice(self.changed.get(&lba).map_or(&self.empty[from..from + SECTOR_SIZE], |bytes| bytes));
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.writes_left = self.writes_left.checked_sub(1).ok_or(BlockError::Timeout)?;
        for (lba, sector) in (lba..).zip(data.chunks(SECTOR_SIZE)) {
            let before = self.changed.insert(lba, sector.to_vec());
            self.before.entry(lba).or_insert(before);
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.before.clear();
        Ok(())
    }
}

pub fn mount(disk: TestDisk) -> TestVolume {
    Fat32::mount(disk, || MADE).unwrap()
}

/// An empty volume.
pub fn volume() -> TestVolume {
    static EMPTY: OnceLock<Arc<Vec<u8>>> = OnceLock::new();
    let empty = EMPTY.get_or_init(|| {
        let mut disk = MemoryDisk::new(SECTORS);
        let format = Format { label: "TEST", serial: 1, hidden_sectors: 0, cluster_bytes: Some(512), made: MADE };
        fat32::format(&mut disk, &format, &mut |_, _| {}).unwrap();
        Arc::new(disk.into_vec())
    });
    mount(TestDisk { empty: empty.clone(), changed: BTreeMap::new(), writes_left: usize::MAX, before: BTreeMap::new() })
}

/// What the next start finds on the disk after the power went, once the volume
/// was checked.
pub fn after_power_cut(volume: TestVolume) -> TestVolume {
    let mut volume = mount(TestDisk { writes_left: usize::MAX, ..volume.into_device() });
    assert_eq!(volume.check().unwrap().damage, None);
    volume
}

/// Makes a file with its own path in it, or a folder if `path` ends with `/`,
/// and every folder on the way.
pub fn put(volume: &mut (impl FileSystem + ?Sized), path: &str) {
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

/// Reads a file from its beginning.
pub fn read(volume: &mut (impl FileSystem + ?Sized), path: &str) -> Result<Vec<u8>, FsError> {
    let mut bytes = vec![0; volume.metadata(path)?.size as usize];
    let length = volume.read_at(path, 0, &mut bytes)?;
    assert_eq!(length, bytes.len(), "{path}");
    Ok(bytes)
}

/// Every file there is, and every folder with nothing in it.
pub fn everything(volume: &mut TestVolume) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let mut folders = vec![String::from(path::ROOT)];
    while let Some(folder) = folders.pop() {
        let entries = volume.list(&folder).unwrap();
        if entries.is_empty() {
            found.insert(folder.clone() + "/", String::new());
        }
        for entry in entries {
            let path = path::join(&folder, &entry.name);
            if entry.is_dir {
                folders.push(path);
            } else {
                let text = String::from_utf8(read(volume, &path).unwrap()).unwrap();
                found.insert(path, text);
            }
        }
    }
    found
}

/// What the kernel tells about a path. In a file there is nothing.
pub fn look(volume: &mut (impl FileSystem + ?Sized), path: &str) -> Result<Option<Metadata>, FsError> {
    match volume.metadata(path) {
        Ok(found) => Ok(Some(found)),
        Err(FsError::NotFound | FsError::NotAFolder) => Ok(None),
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
