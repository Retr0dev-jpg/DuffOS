//! What DuffOS has on the EFI partition, and how it is written.
//!
//! ```text
//! /EFI/DUFFOS/bootmgr.efi          the boot manager
//! /EFI/DUFFOS/start.txt            the boot record
//! /EFI/DUFFOS/kernel-0.7.0.efi     the kernels, named by their version
//! /EFI/BOOT/BOOTX64.EFI            the boot manager again, where nobody else has one
//! /DUFFOS/OPTIONS.TXT              what a person has to say to a kernel without a boot manager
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
use duffos_pack::is_version;

use crate::record::{RECORD_BYTES, Record, RecordError};

/// The folder of DuffOS on the EFI partition, and the one it is in.
const FOLDERS: [&str; 2] = ["/EFI", "/EFI/DUFFOS"];
/// The boot manager.
pub const BOOT_MANAGER: &str = "/EFI/DUFFOS/bootmgr.efi";
/// The boot record.
pub const RECORD: &str = "/EFI/DUFFOS/start.txt";
/// What the firmware starts from a disk it has no entry for.
pub const WITHOUT_ENTRY: &str = "/EFI/BOOT/BOOTX64.EFI";
/// The file with `Options::from_file`.
pub const OPTIONS: &str = "/DUFFOS/OPTIONS.TXT";

/// The name a kernel has until it is whole.
const NEW_KERNEL: &str = "/EFI/DUFFOS/kernel.new";

/// What the name of a kernel has around its version.
const KERNEL: (&str, &str) = ("kernel-", ".efi");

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

/// Whether a program, or a part of it, says somewhere that it is of DuffOS. Every
/// program that starts DuffOS does, as text or as the firmware writes text.
pub fn names_duffos(contents: &[u8]) -> bool {
    const NAMES: [&[u8]; 2] = [b"DuffOS", b"D\0u\0f\0f\0O\0S\0"];
    NAMES.iter().any(|name| contents.windows(name.len()).any(|text| text == *name))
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
    let bytes = record.bytes();
    match volume.metadata(RECORD) {
        Ok(file) if !file.is_dir && file.size == RECORD_BYTES as u64 => volume.overwrite(RECORD, 0, &bytes)?,
        Ok(_) | Err(FsError::NotFound) => {
            make_folder(volume)?;
            volume.write(RECORD, &bytes, WriteMode::Replace)?;
        }
        Err(error) => return Err(error),
    }
    volume.sync()
}

fn make_folder(volume: &mut dyn FileSystem) -> Result<(), FsError> {
    for folder in FOLDERS {
        match volume.create_dir(folder) {
            Ok(()) | Err(FsError::AlreadyExists) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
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

/// Why a kernel could not be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelError {
    File(FsError),
    /// The disk gives back something else than was written.
    Differs,
    /// It is not for a version.
    NoVersion,
}

impl From<FsError> for KernelError {
    fn from(error: FsError) -> Self {
        KernelError::File(error)
    }
}

impl fmt::Display for KernelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KernelError::File(error) => error.fmt(f),
            KernelError::Differs => f.write_str("the disk gives back something else than was written"),
            KernelError::NoVersion => f.write_str("the name of the version cannot be used"),
        }
    }
}

/// Puts the kernel of a version there. It gets its name when it is whole and
/// has been read back, so a file with the name of a kernel is one, whatever
/// happens in between. The record is written only after this.
pub fn write_kernel(volume: &mut dyn FileSystem, version: &str, contents: &[u8]) -> Result<(), KernelError> {
    if !is_version(version) {
        return Err(KernelError::NoVersion);
    }
    make_folder(volume)?;
    let written = write_and_compare(volume, contents);
    if let Err(error) = written {
        // It is of no use and may take the last room of a small partition. If
        // it cannot be removed, the next kernel is written over it.
        let _ = volume.remove(NEW_KERNEL);
        return Err(error);
    }
    volume.replace(NEW_KERNEL, &kernel_path(version))?;
    volume.sync()?;
    Ok(())
}

fn write_and_compare(volume: &mut dyn FileSystem, contents: &[u8]) -> Result<(), KernelError> {
    volume.write(NEW_KERNEL, contents, WriteMode::Replace)?;
    volume.sync()?;
    if volume.metadata(NEW_KERNEL)?.size != contents.len() as u64 {
        return Err(KernelError::Differs);
    }
    let mut piece = vec![0; 64 * 1024];
    for (index, expected) in contents.chunks(piece.len()).enumerate() {
        let found = &mut piece[..expected.len()];
        let read = volume.read_at(NEW_KERNEL, (index * 64 * 1024) as u64, found)?;
        if read != expected.len() || found != expected {
            return Err(KernelError::Differs);
        }
    }
    Ok(())
}

/// Removes the kernels the record does not name, to make room for another, and
/// what is left of one that was not finished. Says how many files there were.
///
/// The kernel of `running`, the version that runs now, stays in any case. The
/// record does not name it if it was started because the one that is used
/// cannot be; it may then be the only one that works.
pub fn remove_other_kernels(volume: &mut dyn FileSystem, record: &Record, running: &str) -> Result<usize, FsError> {
    let mut removed = 0;
    match volume.remove(NEW_KERNEL) {
        Ok(()) => removed += 1,
        Err(FsError::NotFound) => {}
        Err(error) => return Err(error),
    }
    for version in kernels(volume)?.iter().filter(|version| !record.needs(version) && !version.eq_ignore_ascii_case(running)) {
        volume.remove(&kernel_path(version))?;
        removed += 1;
    }
    volume.sync()?;
    Ok(removed)
}

#[cfg(test)]
mod tests;
