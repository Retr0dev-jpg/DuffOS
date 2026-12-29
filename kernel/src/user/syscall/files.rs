//! Calls 16 to 31: files, folders and the volume they are on.
//!
//! A program names a file as it is shown ([`Named`]). Where that is on the disk, and whether the
//! program may do with it what it wants, is found out in one place ([`path_for`], and
//! [`rights::with_files`] for two files at once), and the file system is asked for the path that was
//! judged, as whoever is signed in ([`Files`]). Every call that takes a path goes this way, those in
//! other groups as well.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_abi::{DateTime, DirEntry, ENTRY_FOLDER, Error, VolumeInfo, call};
use duffos_fs::access::Want;
use duffos_fs::block::BlockError;
use duffos_fs::{FsError, Listing, Metadata, Timestamp, WriteMode, path, words};
use duffos_guard::rules::Need;
use duffos_guard::view::HOME;

use super::Outcome;
use crate::user::{Named, Process};
use crate::user::access::{bytes_in, check, copy_out, length, path_in};
use crate::fs::Files;
use crate::{fs, rights, room};

/// The most a single call writes to a file. Larger files are written in
/// pieces, the later ones added to the end.
const MAX_WRITE_BYTES: usize = 16 * 1024 * 1024;
/// Files are read through a buffer of this size, or of the second if there is no
/// memory for that. Every piece costs a few requests to the disk beside its own.
const READ_BUFFER_BYTES: usize = 1024 * 1024;
const SMALL_READ_BUFFER_BYTES: usize = 64 * 1024;

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::FS_LIST => fs_list(process, a[0], a[1], a[2], a[3]),
        call::FS_METADATA => fs_metadata(process, a[0], a[1], a[2], a[3]),
        call::FS_INFO => fs_info(process, a[0]),
        call::FS_READ => fs_read(process, a[0], a[1], a[2], a[3], a[4]),
        call::FS_WRITE => fs_write(process, a[0], a[1], a[2], a[3], a[4]),
        call::FS_CREATE_DIR => fs_create_dir(process, a[0], a[1]),
        call::FS_REMOVE => fs_remove(process, a[0], a[1]),
        call::FS_RENAME => take_to(process, [a[0], a[1], a[2], a[3]], |files, from, to| files.rename(from, to)),
        call::ERROR_DETAIL => error_detail(process, a[0], a[1]),
        call::FOLDER => folder(process, a[0], a[1]),
        call::SET_FOLDER => set_folder(process, a[0], a[1]),
        call::FS_GENERATION => Ok(fs::generation()),
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// The error of the file system as a program sees it, and the words that
/// go with it where it has some.
pub(in crate::user) fn file_error(error: FsError) -> (Error, &'static str) {
    match error {
        FsError::NotFound => (Error::NotFound, ""),
        FsError::NotAFolder => (Error::NotAFolder, ""),
        FsError::IsAFolder => (Error::IsAFolder, ""),
        FsError::AlreadyExists => (Error::AlreadyExists, ""),
        FsError::FolderNotEmpty => (Error::FolderNotEmpty, ""),
        FsError::InvalidName => (Error::InvalidName, ""),
        FsError::NameTooLong => (Error::NameTooLong, ""),
        FsError::RootFolder => (Error::RootFolder, ""),
        FsError::IntoItself => (Error::IntoItself, ""),
        FsError::NoSpace => (Error::NoSpace, ""),
        FsError::TooManyFiles => (Error::TooManyFiles, ""),
        FsError::FileTooLarge => (Error::FileTooLarge, ""),
        FsError::BeyondEnd => (Error::BadArgument, ""),
        FsError::NotAllowed(why) => (Error::NotAllowed, why),
        FsError::NoMemory => (Error::NoMemory, ""),
        FsError::Corrupt(what) => (Error::Corrupt, what),
        FsError::Unsupported(what) => (Error::Unsupported, what),
        FsError::Disk(BlockError::OutOfRange) => (Error::DiskOutOfRange, ""),
        FsError::Disk(BlockError::DeviceError) => (Error::DiskDeviceError, ""),
        FsError::Disk(BlockError::Timeout) => (Error::DiskTimeout, ""),
        FsError::Disk(BlockError::Removed) => (Error::DiskRemoved, ""),
        FsError::Disk(BlockError::Unsupported) => (Error::Unsupported, words::NOT_BY_ITS_DISK),
        FsError::Disk(BlockError::WriteProtected) => (Error::ReadOnlyVolume, words::WRITE_PROTECTED),
        FsError::Disk(BlockError::NoMemory) => (Error::NoMemory, ""),
        FsError::ReadOnly(why) => (Error::ReadOnlyVolume, why),
        FsError::NotMounted => (Error::NotMounted, ""),
        FsError::OtherVolume => (Error::OtherVolume, ""),
        FsError::InUse => (Error::InUse, ""),
        FsError::Locked => (Error::VolumeLocked, ""),
    }
}

/// Turns the error of a call on files into the code for the program and
/// keeps its words for [`call::ERROR_DETAIL`].
pub fn failed(process: &Process, error: FsError) -> Error {
    let (code, detail) = file_error(error);
    process.set_detail(format_args!("{detail}"));
    code
}

/// Does something with a file the program has named, if it may do that with it: `what` gets the
/// files as they are for whoever is signed in, and the path that this one has on the disk. The folder
/// with the data of a program is made here, and in [`take_to`], as soon as the program wants to put
/// something into it.
pub(super) fn path_for<T>(
    process: &Process,
    path: &Named,
    need: Need,
    mut what: impl FnMut(&Files<'_>, &str) -> Result<T, FsError>,
) -> Result<T, Error> {
    rights::with_files(process, |judge| {
        let (files, path) = (judge.files(), judge.file(path, need)?);
        let result = match what(&files, &path) {
            Err(FsError::NotFound) if matches!(need, Need::Write | Need::Change) && judge.makes_data_folder(&path)? => {
                what(&files, &path)
            }
            result => result,
        };
        judge.note_who_has(result, &[&path])
    })
}

/// A time as a program gets it, or that there is none.
pub(in crate::user) fn date_time(time: Option<Timestamp>) -> DateTime {
    time.map_or(DateTime::default(), |time| DateTime {
        year: time.year,
        month: time.month,
        day: time.day,
        hour: time.hour,
        minute: time.minute,
        second: time.second,
        valid: 1,
    })
}

/// Adds the record of one file or folder to `bytes`.
fn push_record(bytes: &mut Vec<u8>, entry: &Metadata) {
    let modified = date_time(entry.modified);
    let header = DirEntry {
        size: entry.size,
        modified,
        flags: if entry.is_dir { ENTRY_FOLDER } else { 0 },
        name_len: entry.name.len() as u32,
    };
    let end = bytes.len() + DirEntry::record_len(entry.name.len());
    bytes.extend_from_slice(duffos_abi::bytes_of(&header));
    bytes.extend_from_slice(entry.name.as_bytes());
    bytes.resize(end, 0);
}

/// Hands a row of records to the program, if its buffer holds them all.
/// Answers the number of bytes they take either way.
fn records_out(process: &Process, entries: &[Metadata], buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let total: usize = entries.iter().map(|entry| DirEntry::record_len(entry.name.len())).sum();
    if total as u64 <= buffer_len {
        let mut bytes = room::list(total).map_err(|_| Error::NoMemory)?;
        for entry in entries {
            push_record(&mut bytes, entry);
        }
        copy_out(process, buffer, &bytes)?;
    }
    Ok(total as u64)
}

fn fs_list(process: &Process, path: u64, path_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let found = listing(process, path, path_len)?;
    let entries = found.all().map_err(|error| failed(process, error))?;
    records_out(process, &entries, buffer, buffer_len)
}

/// The same for a program that says it to somebody when there may be more in the folder.
pub(super) fn fs_list_readable(process: &Process, a: [u64; 5]) -> Result<u64, Error> {
    let [path, path_len, buffer, buffer_len, why] = a;
    let Listing { entries, missing } = listing(process, path, path_len)?;
    let missing = missing.map_or(0, |missing| failed(process, missing) as u64);
    copy_out(process, why, &missing.to_ne_bytes())?;
    records_out(process, &entries, buffer, buffer_len)
}

fn listing(process: &Process, path: u64, path_len: u64) -> Result<Listing, Error> {
    let path = path_in(process, path, path_len)?;
    rights::with_files(process, |judge| {
        let mut listing = judge.files().list_readable(&judge.file(&path, Need::Read)?)?;
        judge.view.show_in(path.shown(), &mut listing.entries);
        Ok(listing)
    })
}

fn fs_metadata(process: &Process, path: u64, path_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let entry = rights::with_files(process, |judge| {
        let disk = judge.file(&path, Need::See)?;
        let mut found = judge.files().metadata(&disk)?;
        // What the folder of the user is called on the disk nobody has asked.
        if judge.view.home() == Some(disk.as_str()) {
            found.name = String::from(HOME.trim_start_matches(path::SEPARATOR));
        }
        Ok(found)
    })?;
    records_out(process, core::slice::from_ref(&entry), buffer, buffer_len)
}

fn fs_info(process: &Process, address: u64) -> Result<u64, Error> {
    let found = fs::info().map_err(|error| failed(process, error))?;
    let mut info = VolumeInfo {
        total_bytes: found.total_bytes,
        free_bytes: found.free_bytes,
        cluster_bytes: found.cluster_bytes,
        label_len: 0,
        label: [0; 32],
    };
    // As much of the label as fits, never half a character.
    let mut fits = found.label.len().min(info.label.len());
    while !found.label.is_char_boundary(fits) {
        fits -= 1;
    }
    info.label[..fits].copy_from_slice(&found.label.as_bytes()[..fits]);
    info.label_len = fits as u32;
    copy_out(process, address, duffos_abi::bytes_of(&info))?;
    Ok(0)
}

fn fs_read(process: &Process, path: u64, path_len: u64, offset: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let wanted = length(buffer_len)?;
    check(process, buffer, wanted, true)?;
    let mut piece = room::zeros(wanted.min(READ_BUFFER_BYTES))
        .or_else(|_| room::zeros(wanted.min(SMALL_READ_BUFFER_BYTES)))
        .map_err(|_| Error::NoMemory)?;
    let mut done = 0;
    while done < wanted {
        // A long file takes its time, and the program may end meanwhile.
        if process.is_killed() {
            return Err(Error::Interrupted);
        }
        let ask = (wanted - done).min(piece.len());
        let position = offset.checked_add(done as u64).ok_or(Error::BadArgument)?;
        let count = path_for(process, &path, Need::Read, |files, path| files.read_at(path, position, &mut piece[..ask]))?;
        copy_out(process, buffer + done as u64, &piece[..count])?;
        done += count;
        if count < ask {
            // The end of the file.
            break;
        }
    }
    Ok(done as u64)
}

fn fs_write(process: &Process, path: u64, path_len: u64, data: u64, data_len: u64, mode: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let mode = match mode {
        duffos_abi::WRITE_REPLACE => WriteMode::Replace,
        duffos_abi::WRITE_APPEND => WriteMode::Append,
        _ => return Err(Error::BadArgument),
    };
    // If the user has to be asked, he is asked before the kernel keeps all that for him.
    if !process.is_system() {
        path_for(process, &path, Need::Write, |_, _| Ok(()))?;
    }
    let _turn = process.turn_at_long_data()?;
    let data = bytes_in(process, data, data_len, MAX_WRITE_BYTES)?;
    path_for(process, &path, Need::Write, |files, path| files.write(path, &data, mode))?;
    Ok(0)
}

/// What takes a file or folder to another place.
type Take = fn(&Files<'_>, &str, &str) -> Result<(), FsError>;

fn fs_remove(process: &Process, path: u64, path_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    rights::with_files(process, |judge| {
        let path = judge.remove(&path)?;
        judge.note_who_has(judge.files().remove(&path), &[&path])
    })?;
    Ok(0)
}

/// Makes a folder. If it is one that the user has given the program before it was there, what comes into it is the
/// program's as well.
fn fs_create_dir(process: &Process, path: u64, path_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    path_for(process, &path, Need::Change, |files, path| files.create_dir(path))?;
    process.standing().has_made_folder(path.shown());
    Ok(0)
}

/// Takes a file or folder to another place in the way `how` does, if the program may.
pub(super) fn take_to(
    process: &Process,
    [from, from_len, to, to_len]: [u64; 4],
    how: Take,
) -> Result<u64, Error> {
    let from = path_in(process, from, from_len)?;
    let to = path_in(process, to, to_len)?;
    rights::with_files(process, |judge| {
        let (files, [from, to]) = (judge.files(), judge.rename(&from, &to)?);
        let result = match how(&files, &from, &to) {
            Err(FsError::NotFound) if judge.makes_data_folder(&to)? => how(&files, &from, &to),
            result => result,
        };
        judge.note_who_has(result, &[&from, &to])
    })?;
    Ok(0)
}

fn error_detail(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let detail = process.detail();
    let detail = detail.as_str();
    let fits = detail.len().min(length(buffer_len)?);
    copy_out(process, buffer, &detail.as_bytes()[..fits])?;
    Ok(detail.len() as u64)
}

fn folder(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let folder = process.folder();
    if folder.len() as u64 <= buffer_len {
        copy_out(process, buffer, folder.as_bytes())?;
    }
    Ok(folder.len() as u64)
}

fn set_folder(process: &Process, path: u64, path_len: u64) -> Result<u64, Error> {
    process.set_folder(folder_in(process, path, path_len)?);
    Ok(0)
}

/// The folder that a program has named to be in, or for another one to start in: one that is there, and
/// that it may look into.
pub(super) fn folder_in(process: &Process, path: u64, path_len: u64) -> Result<String, Error> {
    let path = path_in(process, path, path_len)?;
    let found = path_for(process, &path, Need::Read, |files, path| {
        files.ask(path, Want::Read)?;
        files.metadata(path)
    })?;
    if !found.is_dir {
        return Err(Error::NotAFolder);
    }
    Ok(String::from(path.shown()))
}
