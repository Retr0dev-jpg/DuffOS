//! The files of the volume, in the terms of the `duffos-fs` crate.
//!
//! [`crate::fs`] is what a program is written against. This module is for
//! code that was written against the file system itself and moved out of
//! the kernel later, such as the logic of the File Explorer and of the
//! command prompt: the same calls, with the paths, the entries and the
//! errors of that crate. [`File`] is the one of the other module, with the errors of the
//! system.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::{DateTime, Error, user};
use duffos_fs::block::BlockError;
pub use duffos_fs::{Access, FsError, Listing, Metadata, Timestamp, VolumeInfo, WriteMode, path};

pub use crate::fs::File;
use crate::sync::Mutex;
use crate::{fs, time};

/// The words of the system about damaged and unusable volumes, and about what
/// it does not allow, that this program has come across. An error of the file
/// system carries its words as text that lives as long as the program; there
/// are only so many different ones, and each is kept once.
static DETAILS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// The words that go with the last error, as text that stays.
fn detail() -> &'static str {
    let words = fs::error_detail();
    let mut known = DETAILS.lock();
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
        Error::TooManyFiles => FsError::TooManyFiles,
        Error::FileTooLarge => FsError::FileTooLarge,
        Error::Corrupt => FsError::Corrupt(detail()),
        Error::Unsupported => FsError::Unsupported(detail()),
        Error::ReadOnlyVolume => FsError::ReadOnly(detail()),
        Error::NotMounted => FsError::NotMounted,
        Error::OtherVolume => FsError::OtherVolume,
        Error::InUse => FsError::InUse,
        Error::DiskOutOfRange => FsError::Disk(BlockError::OutOfRange),
        Error::DiskDeviceError => FsError::Disk(BlockError::DeviceError),
        Error::DiskTimeout => FsError::Disk(BlockError::Timeout),
        Error::DiskRemoved => FsError::Disk(BlockError::Removed),
        Error::NotAllowed => FsError::NotAllowed(detail()),
        Error::NoMemory => FsError::NoMemory,
        _ => FsError::NotAllowed("the system refused the call"),
    }
}

/// Whether an administrator could allow what was refused with this error
/// ([`crate::rights`]).
pub fn needs_administrator(error: FsError) -> bool {
    matches!(error, FsError::NotAllowed(why) if why == user::NEEDS_ADMINISTRATOR)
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

/// Lists a folder: all of it, or an error.
pub fn list(path: &str) -> Result<Vec<Metadata>, FsError> {
    Ok(fs::list(path).map_err(error)?.into_iter().map(entry).collect())
}

/// Lists what can be read of a folder, and says why there may be more in it
/// ([`fs::list_readable`]).
pub fn list_readable(path: &str) -> Result<Listing, FsError> {
    let listing = fs::list_readable(path).map_err(error)?;
    Ok(Listing { missing: listing.missing.map(error), entries: listing.entries.into_iter().map(entry).collect() })
}

/// Describes one file or folder.
pub fn metadata(path: &str) -> Result<Metadata, FsError> {
    fs::metadata(path).map(entry).map_err(error)
}

/// Whose a file or folder is and who may do what with it, where that is kept and counts
/// ([`fs::access()`]).
pub fn access(path: &str) -> Result<Access, FsError> {
    set_access(path, None, None)
}

/// Changes that, and answers what it was before ([`fs::set_access`]).
pub fn set_access(path: &str, owner: Option<u32>, mode: Option<u16>) -> Result<Access, FsError> {
    let before = fs::set_access(path, owner, mode.map(u32::from)).map_err(error)?;
    Ok(Access { owner: before.owner, mode: before.mode as u16 })
}

/// The volume.
pub fn info() -> Result<VolumeInfo, FsError> {
    let volume = fs::volume().map_err(error)?;
    Ok(VolumeInfo {
        label: volume.label,
        total_bytes: volume.total_bytes,
        free_bytes: volume.free_bytes,
        // [`crate::volumes::of`] knows it.
        files: None,
        cluster_bytes: volume.cluster_bytes,
    })
}

/// Reads from a file starting at `offset`; returns the number of bytes
/// read.
pub fn read_at(path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
    fs::read_at(path, offset, buffer).map_err(error)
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

/// Makes a folder together with those it is in, as far as they are not there yet.
pub fn create_dirs(path: &str) -> Result<(), FsError> {
    let make = |folder: &str| match create_dir(folder) {
        // It is there, or somebody else was quicker.
        Err(FsError::AlreadyExists) => Ok(()),
        // Nobody need be allowed to make what is there.
        Err(FsError::NotAllowed(_)) if metadata(folder).is_ok_and(|found| found.is_dir) => Ok(()),
        result => result,
    };
    // From below: a program that may use a folder need not be allowed to look at those it is in.
    let mut missing = Vec::new();
    let mut folder = path;
    loop {
        match make(folder) {
            Err(FsError::NotFound) if folder != path::ROOT => missing.push(folder),
            Ok(()) => break,
            Err(error) => return Err(error),
        }
        folder = path::parent(folder);
    }
    missing.into_iter().rev().try_for_each(make)
}

/// Removes a file or an empty folder.
pub fn remove(path: &str) -> Result<(), FsError> {
    fs::remove(path).map_err(error)
}

/// Gives a file or a folder another name or another place.
pub fn rename(from: &str, to: &str) -> Result<(), FsError> {
    fs::rename(from, to).map_err(error)
}

/// Puts the file at `from` in the place of the one at `to`, in one step.
pub fn replace(from: &str, to: &str) -> Result<(), FsError> {
    fs::replace(from, to).map_err(error)
}

/// Changes when a file or a folder is said to have been changed last.
pub fn set_modified(path: &str, time: Timestamp) -> Result<(), FsError> {
    let Timestamp { year, month, day, hour, minute, second } = time;
    fs::set_modified(path, DateTime { year, month, day, hour, minute, second, valid: 1 }).map_err(error)
}

/// Waits until every change made so far on the volume that holds `path` is on
/// the medium.
pub fn sync(path: &str) -> Result<(), FsError> {
    fs::sync(path).map_err(error)
}
