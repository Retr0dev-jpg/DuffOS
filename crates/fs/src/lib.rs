//! Storage stack of DuffOS above the disk driver.
//!
//! * [`block`]: the block device interface a disk driver implements,
//! * [`gpt`] and [`mbr`]: the partition tables of today and of older disks,
//! * [`probe`]: what is on a partition,
//! * [`fat32`]: the FAT32 file system driver (read and write, long names),
//! * [`path`]: path syntax (`/` separated, `.` and `..`),
//! * [`crc`]: the checksum of what is on a disk.
//!
//! The crate knows nothing about the kernel: it only needs an allocator. That
//! lets `cargo test` run it on the host, where the FAT32 driver is checked
//! against an independent implementation.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod block;
mod bytes;
pub mod crc;
pub mod fat32;
pub mod gpt;
pub mod mbr;
pub mod path;
pub mod probe;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use block::BlockError;

/// A calendar date and time, as stored with files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl Timestamp {
    /// The earliest time FAT can express; used when no clock is available.
    pub const EPOCH: Self = Self {
        year: 1980,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
    };
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute
        )
    }
}

/// Errors reported by file system operations. The `Display` text is what the
/// user sees in the command prompt and the file explorer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsError {
    /// The path does not name an existing file or folder.
    NotFound,
    /// A folder was required but the path names a file.
    NotAFolder,
    /// A file was required but the path names a folder.
    IsAFolder,
    /// The name is already taken.
    AlreadyExists,
    /// The folder still has contents.
    FolderNotEmpty,
    /// The name contains characters that are not allowed, or is empty.
    InvalidName,
    /// The name is longer than 255 characters.
    NameTooLong,
    /// The operation is not possible on the root folder.
    RootFolder,
    /// A folder cannot be moved into itself or into a folder inside it.
    IntoItself,
    /// The volume or the folder is full.
    NoSpace,
    /// The file would exceed the 4 GiB limit of FAT32.
    FileTooLarge,
    /// The on-disk structures are inconsistent.
    Corrupt(&'static str),
    /// The volume is not something this driver can use.
    Unsupported(&'static str),
    /// The disk reported an error.
    Disk(BlockError),
    /// There is no volume to work on.
    NotMounted,
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FsError::NotFound => f.write_str("no such file or folder"),
            FsError::NotAFolder => f.write_str("not a folder"),
            FsError::IsAFolder => f.write_str("is a folder"),
            FsError::AlreadyExists => f.write_str("already exists"),
            FsError::FolderNotEmpty => f.write_str("folder is not empty"),
            FsError::InvalidName => f.write_str("invalid name"),
            FsError::NameTooLong => f.write_str("name is too long"),
            FsError::RootFolder => f.write_str("not possible for the root folder"),
            FsError::IntoItself => f.write_str("a folder cannot be moved into itself"),
            FsError::NoSpace => f.write_str("no space left"),
            FsError::FileTooLarge => f.write_str("file would be larger than 4 GiB"),
            FsError::Corrupt(what) => write!(f, "file system is damaged ({what})"),
            FsError::Unsupported(what) => write!(f, "unsupported volume ({what})"),
            FsError::Disk(error) => write!(f, "disk error ({error})"),
            FsError::NotMounted => f.write_str("no file system is mounted"),
        }
    }
}

impl From<BlockError> for FsError {
    fn from(error: BlockError) -> Self {
        FsError::Disk(error)
    }
}

/// What a folder listing says about one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metadata {
    pub name: String,
    pub is_dir: bool,
    /// Size in bytes; zero for folders.
    pub size: u64,
    /// Time of the last modification, if the entry records a valid one.
    pub modified: Option<Timestamp>,
}

/// How [`FileSystem::write`] treats existing contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    /// Create the file, or replace everything it contains.
    Replace,
    /// Create the file, or add to the end of it.
    Append,
}

/// Facts about a mounted volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeInfo {
    pub label: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub cluster_bytes: u32,
}

/// The operations DuffOS needs from a file system.
///
/// Paths are absolute and use `/` as separator; `.` and `..` components are
/// resolved lexically. Names are matched without regard to case. There are no
/// file handles: every call names the file it works on, which keeps the
/// interface (and the driver) small.
pub trait FileSystem {
    /// Lists a folder. The entries `.` and `..` are not included.
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError>;

    /// Describes one file or folder.
    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError>;

    /// Reads from a file starting at `offset`. Returns the number of bytes
    /// read, which is less than the buffer length only at the end of the file.
    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError>;

    /// Writes `data` to a file, creating it if necessary.
    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError>;

    /// Creates an empty folder.
    fn create_dir(&mut self, path: &str) -> Result<(), FsError>;

    /// Removes a file or an empty folder.
    fn remove(&mut self, path: &str) -> Result<(), FsError>;

    /// Gives a file or a folder another name, another folder, or both: what
    /// is at `from` is at `to` afterwards, with everything it contains.
    /// Fails with [`FsError::AlreadyExists`] if there is something at `to`
    /// already, unless that is the thing itself in another spelling.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError>;

    /// Writes everything that is still cached to the disk.
    fn sync(&mut self) -> Result<(), FsError>;

    /// Syncs and marks the volume as cleanly unmounted.
    fn unmount(&mut self) -> Result<(), FsError>;

    /// Reports label, size and free space.
    fn info(&mut self) -> Result<VolumeInfo, FsError>;
}

/// Puts a folder listing into the order in which DuffOS shows it: folders
/// first, then files, each group sorted by name without regard to case.
pub fn sort_entries(entries: &mut [Metadata]) {
    fn folded(name: &str) -> impl Iterator<Item = char> + '_ {
        name.chars().flat_map(char::to_lowercase)
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| folded(&a.name).cmp(folded(&b.name)))
            .then_with(|| a.name.cmp(&b.name))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listings_are_sorted_folders_first() {
        let entry = |name: &str, is_dir| Metadata {
            name: name.into(),
            is_dir,
            size: 0,
            modified: None,
        };
        let mut entries = [
            entry("zebra.txt", false),
            entry("Beta", true),
            entry("apple.txt", false),
            entry("alpha", true),
            entry("Apple.txt", false),
            entry("10.txt", false),
        ];
        sort_entries(&mut entries);
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["alpha", "Beta", "10.txt", "Apple.txt", "apple.txt", "zebra.txt"]);
    }
}
