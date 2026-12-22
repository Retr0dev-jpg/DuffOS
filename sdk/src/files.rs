//! The files of the volume, in the terms of the `duffos-fs` crate.
//!
//! [`crate::fs`] is what a program is written against. This module is for
//! code that was written against the file system itself and moved out of
//! the kernel later, such as the logic of the File Explorer and of the
//! command prompt: the same calls, with the paths, the entries and the
//! errors of that crate.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use duffos_abi::{DateTime, Error};
use duffos_fs::block::BlockError;
pub use duffos_fs::{FsError, Metadata, Timestamp, VolumeInfo, WriteMode, path};

use crate::{fs, time};

/// The words of the system about damaged and unusable volumes that this
/// program has come across. An error of the file system carries its words
/// as text that lives as long as the program; there are only so many
/// different ones, and each is kept once.
struct Details(RefCell<Vec<&'static str>>);

// SAFETY: a program has one thread.
unsafe impl Sync for Details {}

static DETAILS: Details = Details(RefCell::new(Vec::new()));

/// The words that go with the last error, as text that stays.
fn detail() -> &'static str {
    let words = fs::error_detail();
    let mut known = DETAILS.0.borrow_mut();
    if let Some(same) = known.iter().find(|known| **known == words) {
        return same;
    }
    let kept: &'static str = String::leak(words);
    known.push(kept);
    kept
}

/// A number that changes whenever what is on the volume may have changed.
pub fn generation() -> u64 {
    fs::generation()
}

/// The error of a system call as the file system names it.
pub fn error(error: Error) -> FsError {
    match error {
        Error::NotFound => FsError::NotFound,
        Error::NotAFolder => FsError::NotAFolder,
        Error::IsAFolder => FsError::IsAFolder,
        Error::AlreadyExists => FsError::AlreadyExists,
        Error::FolderNotEmpty => FsError::FolderNotEmpty,
        Error::InvalidName | Error::BadText => FsError::InvalidName,
        Error::NameTooLong => FsError::NameTooLong,
        Error::RootFolder => FsError::RootFolder,
        Error::IntoItself => FsError::IntoItself,
        Error::NoSpace => FsError::NoSpace,
        Error::FileTooLarge => FsError::FileTooLarge,
        Error::Corrupt => FsError::Corrupt(detail()),
        Error::Unsupported => FsError::Unsupported(detail()),
        Error::NotMounted => FsError::NotMounted,
        Error::DiskOutOfRange => FsError::Disk(BlockError::OutOfRange),
        Error::DiskDeviceError => FsError::Disk(BlockError::DeviceError),
        Error::DiskTimeout => FsError::Disk(BlockError::Timeout),
        Error::DiskRemoved => FsError::Disk(BlockError::Removed),
        Error::NotAllowed => FsError::Unsupported("only programs of the system may change this folder"),
        Error::NoMemory => FsError::Unsupported("not enough memory"),
        _ => FsError::Unsupported("the system refused the call"),
    }
}

fn timestamp(time: DateTime) -> Timestamp {
    Timestamp {
        year: time.year,
        month: time.month,
        day: time.day,
        hour: time.hour,
        minute: time.minute,
        second: time.second,
    }
}

fn entry(entry: fs::Entry) -> Metadata {
    Metadata {
        name: entry.name,
        is_dir: entry.is_folder,
        size: entry.size,
        modified: entry.modified.map(timestamp),
    }
}

/// The time of the clock of the computer, for the time stamps of files.
pub fn clock() -> Timestamp {
    time::now().map_or(Timestamp::EPOCH, timestamp)
}

/// Lists a folder.
pub fn list(path: &str) -> Result<Vec<Metadata>, FsError> {
    Ok(fs::list(path).map_err(error)?.into_iter().map(entry).collect())
}

/// Describes one file or folder.
pub fn metadata(path: &str) -> Result<Metadata, FsError> {
    fs::metadata(path).map(entry).map_err(error)
}

/// The volume.
pub fn info() -> Result<VolumeInfo, FsError> {
    let volume = fs::volume().map_err(error)?;
    Ok(VolumeInfo {
        label: volume.label,
        total_bytes: volume.total_bytes,
        free_bytes: volume.free_bytes,
        cluster_bytes: volume.cluster_bytes,
    })
}

/// Reads from a file starting at `offset`; returns the number of bytes
/// read.
pub fn read_at(path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
    fs::read_at(path, offset, buffer).map_err(|refused| match refused {
        // What a program may not change it may still read, with one exception.
        Error::NotAllowed => FsError::Unsupported("no program may read this file"),
        other => error(other),
    })
}

/// Writes `data` to a file, creating it if necessary.
pub fn write(path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
    match mode {
        WriteMode::Replace => fs::write(path, data),
        WriteMode::Append => fs::append(path, data),
    }
    .map_err(error)
}

/// Creates an empty folder.
pub fn create_dir(path: &str) -> Result<(), FsError> {
    fs::create_dir(path).map_err(error)
}

/// Removes a file or an empty folder.
pub fn remove(path: &str) -> Result<(), FsError> {
    fs::remove(path).map_err(error)
}

/// Gives a file or a folder another name or another place.
pub fn rename(from: &str, to: &str) -> Result<(), FsError> {
    fs::rename(from, to).map_err(error)
}

/// Waits until every change made so far on the volume that holds `path` is on
/// the medium.
pub fn sync(path: &str) -> Result<(), FsError> {
    fs::sync(path).map_err(error)
}
