//! A volume in memory, for the tests that put files on one.

use std::io::Cursor;

use duffos_fs::block::{MemoryDisk, SECTOR_SIZE};
use duffos_fs::fat32::Fat32;
use duffos_fs::{FileSystem, Timestamp, WriteMode};

pub type Disk = Fat32<MemoryDisk>;

fn clock() -> Timestamp {
    Timestamp {
        year: 2026,
        month: 12,
        day: 8,
        hour: 12,
        minute: 0,
        second: 0,
    }
}

/// A new volume with these folders, made in this order.
pub fn volume(folders: &[&str]) -> Disk {
    // Just large enough to count as FAT32 with clusters of 512 bytes.
    let mut image = vec![0u8; 72 * 1024 * SECTOR_SIZE];
    let options = fatfs::FormatVolumeOptions::new()
        .fat_type(fatfs::FatType::Fat32)
        .bytes_per_cluster(512);
    fatfs::format_volume(Cursor::new(&mut image[..]), options).unwrap();
    let mut disk = Fat32::mount(MemoryDisk::from_vec(image), clock).unwrap();
    for folder in folders {
        FileSystem::create_dir(&mut disk, folder).unwrap();
    }
    disk
}

pub fn write(disk: &mut Disk, file: &str, text: &str) {
    FileSystem::write(disk, file, text.as_bytes(), WriteMode::Replace).unwrap();
}

/// What a file holds, as text.
pub fn read(disk: &mut Disk, file: &str) -> String {
    let size = FileSystem::metadata(disk, file).unwrap().size as usize;
    let mut bytes = vec![0u8; size];
    let mut done = 0;
    while done < size {
        let count = FileSystem::read_at(disk, file, done as u64, &mut bytes[done..]).unwrap();
        assert!(count > 0, "{file} ends after {done} of {size} bytes");
        done += count;
    }
    String::from_utf8(bytes).unwrap()
}

/// The names of what a folder holds, in the order of the names, large and
/// small letters being the same.
pub fn names(disk: &mut Disk, folder: &str) -> Vec<String> {
    let mut names: Vec<String> = FileSystem::list(disk, folder).unwrap().into_iter().map(|entry| entry.name).collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}
