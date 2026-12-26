//! What DuffOS has on the EFI partition, and how it is written.
//!
//! ```text
//! /EFI/DUFFOS/bootmgr.efi          the boot manager
//! /EFI/DUFFOS/start.txt            the boot record
//! /EFI/DUFFOS/kernel-0.7.0.efi     the kernels, named by their version
//! /EFI/DUFFOS/duffos.cer           whose signature they have, for the firmware (`signature`)
//! /EFI/BOOT/BOOTX64.EFI            the boot manager again, where nobody else has one
//! /DUFFOS/OPTIONS.TXT              what a person has to say to a kernel without a boot manager
//! /DUFFOS/SETTINGS.TXT             the settings a start has to know before it can read the registry
//! /DUFFOS/NEXT.TXT                 what the next start was asked for, where there is no boot manager
//! ```
//!
//! The folder `\EFI` belongs to all systems on the computer; only what is
//! called DuffOS in it is touched. The boot manager reads and writes with the
//! file system of the firmware and needs the names; the kernel, the installer
//! and the updates use the functions, over their own file system. They check a
//! volume that was not left clean before they change anything on it, like every
//! other volume.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::{FileSystem, FsError, WriteMode};
use duffos_pack::{MAX_VERSION_BYTES, is_version};

use crate::next;
use crate::record::{Once, RECORD_BYTES, Record, RecordError};
use crate::sector::SECTOR_BYTES;
use crate::settings::StartSettings;
use crate::signature::{CERTIFICATE, Parts};

/// The folder of DuffOS on the EFI partition, and the one it is in.
const FOLDERS: [&str; 2] = ["/EFI", "/EFI/DUFFOS"];
/// The boot manager.
pub const BOOT_MANAGER: &str = "/EFI/DUFFOS/bootmgr.efi";
/// The boot record.
pub const RECORD: &str = "/EFI/DUFFOS/start.txt";
/// What the firmware starts from a disk it has no entry for, and the folder it is in.
pub const WITHOUT_ENTRY: &str = "/EFI/BOOT/BOOTX64.EFI";
const BOOT_FOLDER: &str = "/EFI/BOOT";
/// The file with `Options::from_file`.
pub const OPTIONS: &str = "/DUFFOS/OPTIONS.TXT";
/// The file with [`StartSettings`], and the folder of both.
pub const SETTINGS: &str = "/DUFFOS/SETTINGS.TXT";
/// What the next start was asked for, where there is no boot manager: [`crate::next`].
pub const NEXT: &str = "/DUFFOS/NEXT.TXT";
const SETTINGS_FOLDER: &str = "/DUFFOS";

/// The name a kernel has until it is whole.
const NEW_KERNEL: &str = "/EFI/DUFFOS/kernel.new";

/// What the name of a kernel has around its version.
const KERNEL: (&str, &str) = ("kernel-", ".efi");

/// Bytes that are read at once.
const PIECE: usize = 64 * 1024;

/// The path of the kernel of a version.
pub fn kernel_path(version: &str) -> String {
    format!("{}/{}{version}{}", FOLDERS[1], KERNEL.0, KERNEL.1)
}

/// The version of the kernel a file of the folder is by its name.
pub fn kernel_version(file: &str) -> Option<&str> {
    // The file system of the firmware may say everything in capitals.
    let start = file.get(..KERNEL.0.len())?;
    let version = file.get(KERNEL.0.len()..file.len().checked_sub(KERNEL.1.len())?)?;
    let end = &file[file.len() - KERNEL.1.len()..];
    (start.eq_ignore_ascii_case(KERNEL.0) && end.eq_ignore_ascii_case(KERNEL.1) && is_version(version)).then_some(version)
}

/// A path as the firmware writes it, with `\`.
pub fn firmware_path(path: &str) -> String {
    path.replace('/', "\\")
}

/// Whether a part of a program says that it is of DuffOS. Every program that starts
/// DuffOS does somewhere, as text or as the firmware writes text.
fn names_duffos(contents: &[u8]) -> bool {
    const NAMES: [&[u8]; 2] = [b"DuffOS", b"D\0u\0f\0f\0O\0S\0"];
    NAMES.iter().any(|name| contents.windows(name.len()).any(|text| text == *name))
}

/// Where a program ends and its signatures begin, by its first bytes. `None` if nobody
/// has signed it.
///
/// Who has signed a program is something else than whose it is: the owner of a computer
/// can sign every system on it with one key, whatever that is called.
fn signed_from(head: &[u8]) -> Option<u64> {
    Parts::of(head).map(|parts| parts.signatures).filter(|signatures| !signatures.is_empty()).map(|signatures| signatures.start)
}

/// Whether a program is of DuffOS.
pub fn is_of_duffos(program: &[u8]) -> bool {
    let end = signed_from(program).and_then(|end| usize::try_from(end).ok()).unwrap_or(program.len());
    names_duffos(&program[..end.min(program.len())])
}

/// Why there is no record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoRecord {
    /// The file is not there or cannot be read.
    File(FsError),
    /// What is in it is no record that can be used.
    Contents(RecordError),
}

impl fmt::Display for NoRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoRecord::File(error) => error.fmt(f),
            NoRecord::Contents(error) => error.fmt(f),
        }
    }
}

/// Reads the boot record.
pub fn read_record(volume: &mut dyn FileSystem) -> Result<Record, NoRecord> {
    let size = volume.metadata(RECORD).map_err(NoRecord::File)?.size;
    let mut bytes = [0; RECORD_BYTES];
    let read = volume.read_at(RECORD, 0, &mut bytes).map_err(NoRecord::File)?;
    if size != RECORD_BYTES as u64 || read != RECORD_BYTES {
        return Err(NoRecord::Contents(RecordError::Length(usize::try_from(size).unwrap_or(usize::MAX))));
    }
    Record::parse(&bytes).map_err(NoRecord::Contents)
}

/// Writes the boot record, in place: a power cut leaves the old one or the new
/// one. It is on the medium afterwards and not in the cache of the disk; the
/// boot manager, which writes with the file system of the firmware, has to see
/// to that as well before it starts a kernel.
///
/// Only where there is no file of the right length is it written like any
/// other file. If the power goes then, there is no record that can be used, as
/// before; giving it its name when it is whole would not help, because after a
/// power cut a volume may take back the change of a name.
pub fn write_record(volume: &mut dyn FileSystem, record: &Record) -> Result<(), FsError> {
    write_sector(volume, &FOLDERS, RECORD, &record.bytes())
}

/// Writes the settings for the start in the same way as the boot record.
pub fn write_settings(volume: &mut dyn FileSystem, settings: &StartSettings) -> Result<(), FsError> {
    write_sector(volume, &[SETTINGS_FOLDER], SETTINGS, &settings.bytes())
}

/// Writes down what the next start is asked for, where there is no boot manager to tell.
pub fn write_next(volume: &mut dyn FileSystem, once: Option<Once>) -> Result<(), FsError> {
    if once.is_none() && volume.metadata(NEXT) == Err(FsError::NotFound) {
        return Ok(());
    }
    write_sector(volume, &[SETTINGS_FOLDER], NEXT, &next::bytes(once))
}

/// Writes a file of one sector, whose folder is the last one of `folders`.
fn write_sector(volume: &mut dyn FileSystem, folders: &[&str], path: &str, bytes: &[u8; SECTOR_BYTES]) -> Result<(), FsError> {
    match volume.metadata(path) {
        Ok(file) if !file.is_dir && file.size == SECTOR_BYTES as u64 => volume.overwrite(path, 0, bytes)?,
        Ok(_) | Err(FsError::NotFound) => {
            folders.iter().try_for_each(|folder| create_dir(volume, folder))?;
            volume.write(path, bytes, WriteMode::Replace)?;
        }
        Err(error) => return Err(error),
    }
    volume.sync()
}

fn make_folder(volume: &mut dyn FileSystem) -> Result<(), FsError> {
    FOLDERS.into_iter().try_for_each(|folder| create_dir(volume, folder))
}

/// Makes a folder unless it is there.
fn create_dir(volume: &mut dyn FileSystem, folder: &str) -> Result<(), FsError> {
    match volume.create_dir(folder) {
        Err(FsError::AlreadyExists) => Ok(()),
        done => done,
    }
}

/// The versions whose kernel is there, in the order of the folder. None at all
/// if there is no folder either.
pub fn kernels(volume: &mut dyn FileSystem) -> Result<Vec<String>, FsError> {
    let files = match volume.list(FOLDERS[1]) {
        Err(FsError::NotFound) => return Ok(Vec::new()),
        files => files?,
    };
    Ok(files.iter().filter(|file| !file.is_dir).filter_map(|file| kernel_version(&file.name)).map(String::from).collect())
}

/// Whose `\EFI\BOOT\BOOTX64.EFI` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WithoutEntry {
    Nobody,
    DuffOs,
    Another,
}

/// Looks whose the program is that the firmware starts from the disk when it has no
/// entry for it.
pub fn without_entry(volume: &mut dyn FileSystem) -> Result<WithoutEntry, FsError> {
    /// Bytes that are looked at again with the next piece, so that a name
    /// which is cut in two is found.
    const AGAIN: usize = 11;
    /// No boot program is larger than this, and nobody wants to wait for more.
    const MOST: u64 = 64 * 1024 * 1024;

    match volume.metadata(WITHOUT_ENTRY) {
        Ok(found) if !found.is_dir => {}
        Ok(_) | Err(FsError::NotFound | FsError::NotAFolder) => return Ok(WithoutEntry::Nobody),
        Err(error) => return Err(error),
    }
    let mut piece = vec![0; PIECE];
    let mut at = 0;
    let mut end = MOST;
    while at < end {
        let read = volume.read_at(WITHOUT_ENTRY, at, &mut piece)?;
        if at == 0 {
            end = signed_from(&piece[..read]).map_or(MOST, |end| end.min(MOST));
        }
        let looked_at = read.min((end - at) as usize);
        if names_duffos(&piece[..looked_at]) {
            return Ok(WithoutEntry::DuffOs);
        }
        if read < piece.len() {
            break;
        }
        at += (read - AGAIN) as u64;
    }
    Ok(WithoutEntry::Another)
}

/// What a boot manager has in itself in front of its version. The version ends with
/// the line.
const MANAGER_LINE: &[u8] = b"DuffOS boot manager ";

/// The version of a boot manager. `None` for a program that is none.
pub fn manager_version(contents: &[u8]) -> Option<&str> {
    contents.windows(MANAGER_LINE.len()).enumerate().filter(|(_, text)| *text == MANAGER_LINE).find_map(|(at, _)| {
        let rest = &contents[at + MANAGER_LINE.len()..];
        let version = &rest[..rest.iter().take(MAX_VERSION_BYTES + 1).position(|&byte| byte == b'\n')?];
        str::from_utf8(version).ok().filter(|version| is_version(version))
    })
}

/// Why a kernel or a boot manager could not be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramError {
    File(FsError),
    /// The disk gives back something else than was written.
    Differs,
    /// It is not for a version.
    NoVersion,
}

impl From<FsError> for ProgramError {
    fn from(error: FsError) -> Self {
        ProgramError::File(error)
    }
}

impl fmt::Display for ProgramError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProgramError::File(error) => error.fmt(f),
            ProgramError::Differs => f.write_str("the disk gives back something else than was written"),
            ProgramError::NoVersion => f.write_str("the name of the version cannot be used"),
        }
    }
}

/// Puts the kernel of a version there. It gets its name when it is whole and
/// has been read back, so a file with the name of a kernel is one, whatever
/// happens in between. The record is written only after this.
pub fn write_kernel(volume: &mut dyn FileSystem, version: &str, contents: &[u8]) -> Result<(), ProgramError> {
    if !is_version(version) {
        return Err(ProgramError::NoVersion);
    }
    make_folder(volume)?;
    put(volume, NEW_KERNEL, &kernel_path(version), contents)
}

/// Puts a boot manager there, as [`BOOT_MANAGER`] or as [`WITHOUT_ENTRY`]. At every
/// moment there is one that is whole: the one before, until the new one has been read
/// back. One that is the same already is left alone.
pub fn write_program(volume: &mut dyn FileSystem, path: &str, contents: &[u8]) -> Result<(), ProgramError> {
    if is_same(volume, path, contents)? {
        return Ok(());
    }
    make_folder(volume)?;
    if path == WITHOUT_ENTRY {
        create_dir(volume, BOOT_FOLDER)?;
    }
    let new = [path.rsplit_once('.').map_or(path, |(name, _)| name), ".new"].concat();
    put(volume, &new, path, contents)
}

/// Puts the certificate that a boot manager is signed with beside it, where the setup of a
/// firmware can read it. This comes before the boot manager itself. With `None` nobody has
/// signed that one, and a certificate that is there goes: it belongs to the one before, and
/// a firmware that is given it would not start this one any more than without it.
pub fn write_certificate(volume: &mut dyn FileSystem, certificate: Option<&[u8]>) -> Result<(), ProgramError> {
    if let Some(certificate) = certificate {
        return write_program(volume, CERTIFICATE, certificate);
    }
    match volume.remove(CERTIFICATE) {
        Ok(()) => Ok(volume.sync()?),
        Err(FsError::NotFound | FsError::NotAFolder) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Writes a file as `new`, reads it back, and has it take the place of `path`.
fn put(volume: &mut dyn FileSystem, new: &str, path: &str, contents: &[u8]) -> Result<(), ProgramError> {
    if let Err(error) = write_and_compare(volume, new, contents) {
        // It is of no use and may take the last room of a small partition. If
        // it cannot be removed, the next one is written over it.
        let _ = volume.remove(new);
        return Err(error);
    }
    volume.replace(new, path)?;
    volume.sync()?;
    Ok(())
}

fn write_and_compare(volume: &mut dyn FileSystem, path: &str, contents: &[u8]) -> Result<(), ProgramError> {
    volume.write(path, contents, WriteMode::Replace)?;
    volume.sync()?;
    if compare(volume, path, contents)? { Ok(()) } else { Err(ProgramError::Differs) }
}

/// Whether a file has exactly these contents. `false` if there is none, and also if the
/// disk does not give out what is in it any more: that is as good as none, and whoever asks
/// is about to write it again. If the disk is not there at all, he hears of it then.
pub fn is_same(volume: &mut dyn FileSystem, path: &str, contents: &[u8]) -> Result<bool, FsError> {
    match compare(volume, path, contents) {
        Err(FsError::Disk(_)) => Ok(false),
        compared => compared,
    }
}

/// The same, with the error if the file cannot be read.
fn compare(volume: &mut dyn FileSystem, path: &str, contents: &[u8]) -> Result<bool, FsError> {
    match volume.metadata(path) {
        Ok(found) if !found.is_dir && found.size == contents.len() as u64 => {}
        Ok(_) | Err(FsError::NotFound | FsError::NotAFolder) => return Ok(false),
        Err(error) => return Err(error),
    }
    let mut piece = vec![0; PIECE];
    let mut at = 0;
    for expected in contents.chunks(PIECE) {
        let read = volume.read_at(path, at, &mut piece[..expected.len()])?;
        if piece[..read] != *expected {
            return Ok(false);
        }
        at += read as u64;
    }
    Ok(true)
}

/// The files of kernels that nobody needs, each with its size: those the record does
/// not name, and what is left of one that was not finished.
///
/// The kernel of `running`, the version that runs now, is not among them. The
/// record does not name it if it was started because the one that is used
/// cannot be; it may then be the only one that works.
pub(crate) fn removable(volume: &mut dyn FileSystem, record: &Record, running: &str) -> Result<Vec<(String, u64)>, FsError> {
    let files = match volume.list(FOLDERS[1]) {
        Err(FsError::NotFound) => return Ok(Vec::new()),
        files => files?,
    };
    let is_removable = |name: &str| match kernel_version(name) {
        Some(version) => !record.needs(version) && !version.eq_ignore_ascii_case(running),
        None => NEW_KERNEL.rsplit('/').next().is_some_and(|new| new.eq_ignore_ascii_case(name)),
    };
    let files = files.into_iter().filter(|file| !file.is_dir && is_removable(&file.name));
    Ok(files.map(|file| (format!("{}/{}", FOLDERS[1], file.name), file.size)).collect())
}

/// Removes the kernels that nobody needs, to make room for another. Says how many
/// files there were.
pub fn remove_other_kernels(volume: &mut dyn FileSystem, record: &Record, running: &str) -> Result<usize, FsError> {
    let files = removable(volume, record, running)?;
    for (path, _) in &files {
        volume.remove(path)?;
    }
    volume.sync()?;
    Ok(files.len())
}

#[cfg(test)]
mod tests;
