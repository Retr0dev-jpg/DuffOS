//! Calls 16 to 31: files, folders and the volume they are on.

use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_abi::{DateTime, DirEntry, ENTRY_FOLDER, Error, VolumeInfo, call};
use duffos_fs::block::BlockError;
use duffos_fs::path::{self, LeadsTo};
use duffos_fs::{FsError, Metadata, WriteMode, words};

use super::Outcome;
use crate::user::Process;
use crate::user::access::{bytes_in, check, copy_out, length, path_in};
use crate::{fs, random};

/// The most a single call writes to a file. Larger files are written in
/// pieces, the later ones added to the end.
const MAX_WRITE_BYTES: usize = 16 * 1024 * 1024;
/// Files are read through a buffer of this size, or of the second if there is no
/// memory for that. Every piece costs a few requests to the disk beside its own.
const READ_BUFFER_BYTES: usize = 1024 * 1024;
const SMALL_READ_BUFFER_BYTES: usize = 64 * 1024;
/// The folders at the top of the volume that only programs of the system
/// may change anything in.
const PROTECTED_FOLDERS: [&str; 2] = ["System", "Apps"];

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::FS_LIST => fs_list(process, a[0], a[1], a[2], a[3]),
        call::FS_METADATA => fs_metadata(process, a[0], a[1], a[2], a[3]),
        call::FS_INFO => fs_info(process, a[0]),
        call::FS_READ => fs_read(process, a[0], a[1], a[2], a[3], a[4]),
        call::FS_WRITE => fs_write(process, a[0], a[1], a[2], a[3], a[4]),
        call::FS_CREATE_DIR => fs_change(process, a[0], a[1], fs::create_dir),
        call::FS_REMOVE => fs_change(process, a[0], a[1], fs::remove),
        call::FS_RENAME => fs_rename(process, a[0], a[1], a[2], a[3]),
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
        FsError::NotMounted => (Error::NotMounted, ""),
    }
}

/// Turns the error of a call on files into the code for the program and
/// keeps its words for [`call::ERROR_DETAIL`].
pub(in crate::user) fn failed(process: &Process, error: FsError) -> Error {
    let (code, detail) = file_error(error);
    process.set_detail(format_args!("{detail}"));
    code
}

/// Refuses something to a program and keeps the reason for it.
fn refused(process: &Process, why: &'static str) -> Error {
    failed(process, FsError::NotAllowed(why))
}

/// Whether `path` leads to or through one of the folders `names` at the top of
/// the volume. One on FAT32 can have a short name beside its own (`SYSTEM~1`),
/// and either leads to it. The volume is only asked where it has to be: this
/// comes up at every piece of a file that is read. If it does not answer, nobody
/// knows, and the call fails with what the volume has said.
fn is_under(process: &Process, path: &str, names: &[&str]) -> Result<bool, Error> {
    let Some(typed) = path::components(path).next() else {
        return Ok(false);
    };
    let is_one = |typed: &str| names.iter().any(|name| path::leads_to(typed, name) == LeadsTo::Yes);
    if is_one(typed) {
        return Ok(true);
    }
    if names.iter().all(|name| path::leads_to(typed, name) == LeadsTo::No) {
        return Ok(false);
    }
    match fs::metadata(&path::join(path::ROOT, typed)) {
        Ok(found) => Ok(is_one(&found.name)),
        Err(FsError::NotFound) => Ok(false),
        Err(error) => Err(failed(process, error)),
    }
}

/// Fails unless the program may change the file or folder at `path`.
fn may_change(process: &Process, path: &str) -> Result<(), Error> {
    if !process.is_system() && is_under(process, path, &PROTECTED_FOLDERS)? {
        return Err(refused(process, words::ONLY_THE_SYSTEM));
    }
    Ok(())
}

/// Fails if `path` is the file that the random numbers of the next start are
/// made from, or where it would be. No program may read it, or write one: what
/// is in it counts as something nobody knows. (It may be deleted. That tells
/// nobody anything, and the next start does without.)
fn not_the_seed(process: &Process, path: &str) -> Result<(), Error> {
    if path::components(path).count() != 2 || !is_under(process, path, &PROTECTED_FOLDERS[..1])? {
        return Ok(());
    }
    let is_its_name = |name: Option<&str>| {
        name.zip(path::file_name(random::SEED_FILE)).is_some_and(|(name, seed)| path::leads_to(name, seed) == LeadsTo::Yes)
    };
    // Few files are that close to the top, so here the volume is always asked
    // what the file is really called.
    let is_the_seed = is_its_name(path::file_name(path))
        || match fs::metadata(path) {
            Ok(found) => is_its_name(Some(&found.name)),
            Err(FsError::NotFound) => false,
            Err(error) => return Err(failed(process, error)),
        };
    if is_the_seed { Err(refused(process, words::NO_PROGRAM)) } else { Ok(()) }
}

/// Fails if `path` is the folder that file is in, on a volume that has one:
/// under another name of the folder it could be read.
fn not_the_folder_of_the_seed(process: &Process, path: &str) -> Result<(), Error> {
    if path::components(path).count() != 1 || !is_under(process, path, &PROTECTED_FOLDERS[..1])? {
        return Ok(());
    }
    match fs::metadata(random::SEED_FILE) {
        Ok(_) => Err(refused(process, words::HOLDS_SUCH_A_FILE)),
        Err(FsError::NotFound) => Ok(()),
        Err(error) => Err(failed(process, error)),
    }
}

/// Adds the record of one file or folder to `bytes`.
fn push_record(bytes: &mut Vec<u8>, entry: &Metadata) {
    let modified = entry.modified.map_or(DateTime::default(), |time| DateTime {
        year: time.year,
        month: time.month,
        day: time.day,
        hour: time.hour,
        minute: time.minute,
        second: time.second,
        valid: 1,
    });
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
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(total).map_err(|_| Error::NoMemory)?;
        for entry in entries {
            push_record(&mut bytes, entry);
        }
        copy_out(process, buffer, &bytes)?;
    }
    Ok(total as u64)
}

fn fs_list(process: &Process, path: u64, path_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let entries = fs::list(&path).map_err(|error| failed(process, error))?;
    records_out(process, &entries, buffer, buffer_len)
}

fn fs_metadata(process: &Process, path: u64, path_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let entry = fs::metadata(&path).map_err(|error| failed(process, error))?;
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
    not_the_seed(process, &path)?;
    let wanted = length(buffer_len)?;
    check(process, buffer, wanted, true)?;
    let mut piece = Vec::new();
    let mut fits = wanted.min(READ_BUFFER_BYTES);
    if piece.try_reserve_exact(fits).is_err() {
        fits = fits.min(SMALL_READ_BUFFER_BYTES);
        piece.try_reserve_exact(fits).map_err(|_| Error::NoMemory)?;
    }
    piece.resize(fits, 0);
    let mut done = 0;
    while done < wanted {
        // A long file takes its time, and the program may end meanwhile.
        if process.is_killed() {
            return Err(Error::Interrupted);
        }
        let ask = (wanted - done).min(piece.len());
        let position = offset.checked_add(done as u64).ok_or(Error::BadArgument)?;
        let count = fs::read_at(&path, position, &mut piece[..ask]).map_err(|error| failed(process, error))?;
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
    may_change(process, &path)?;
    not_the_seed(process, &path)?;
    let _turn = process.turn_at_long_data()?;
    let data = bytes_in(process, data, data_len, MAX_WRITE_BYTES)?;
    fs::write(&path, &data, mode).map_err(|error| failed(process, error))?;
    Ok(0)
}

/// A call that changes one file or folder and has nothing to answer.
fn fs_change(process: &Process, path: u64, path_len: u64, change: fn(&str) -> Result<(), FsError>) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    may_change(process, &path)?;
    change(&path).map_err(|error| failed(process, error))?;
    Ok(0)
}

/// Fails unless the program may take the file or folder at `from` to `to`.
pub(super) fn may_move(process: &Process, from: &str, to: &str) -> Result<(), Error> {
    may_change(process, from)?;
    may_change(process, to)?;
    not_the_seed(process, from)?;
    not_the_seed(process, to)?;
    not_the_folder_of_the_seed(process, from)
}

fn fs_rename(process: &Process, from: u64, from_len: u64, to: u64, to_len: u64) -> Result<u64, Error> {
    let from = path_in(process, from, from_len)?;
    let to = path_in(process, to, to_len)?;
    may_move(process, &from, &to)?;
    fs::rename(&from, &to).map_err(|error| failed(process, error))?;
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
    let path = path_in(process, path, path_len)?;
    let found = fs::metadata(&path).map_err(|error| failed(process, error))?;
    if !found.is_dir {
        return Err(Error::NotAFolder);
    }
    process.set_folder(path);
    Ok(0)
}
