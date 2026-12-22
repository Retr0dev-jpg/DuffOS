//! The file system service.
//!
//! Holds the mounted root volume and is the only way the rest of the kernel
//! (the command prompt and the file explorer) reaches files. Every call
//! takes an absolute path; see [`duffos_fs::FileSystem`] for the semantics.
//!
//! Calls are serialized by a lock that leaves interrupts enabled, so a slow
//! disk does not stop the clock.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_fs::block::Partition;
use duffos_fs::fat32::Fat32;
use duffos_fs::{FileSystem, FsError, Metadata, Timestamp, VolumeInfo, WriteMode};

use crate::drivers::disk::{DiskRef, InUse};
use crate::sync::Mutex;

/// The root volume: FAT32 on a partition of one of the disks.
pub type RootVolume = Fat32<Partition<DiskRef>>;

/// The root volume, and what keeps its sectors from being used by anybody
/// else.
static ROOT: Mutex<Option<(RootVolume, InUse)>> = Mutex::new("root-volume", None);
/// Counts the calls that may have changed something on the volume.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The time for the time stamps of files: from the network if a time
/// server has answered, else from the real-time clock.
pub fn clock() -> Timestamp {
    match crate::net::clock::now() {
        Ok(now) => Timestamp {
            year: now.year,
            month: now.month,
            day: now.day,
            hour: now.hour,
            minute: now.minute,
            second: now.second,
        },
        Err(_) => Timestamp::EPOCH,
    }
}

/// Makes `volume`, whose sectors are `in_use`, the root file system. Returns
/// `false`, and leaves things as they are, if there already is one.
pub fn set_root(volume: RootVolume, in_use: InUse) -> bool {
    let mut root = ROOT.lock();
    if root.is_some() {
        return false;
    }
    *root = Some((volume, in_use));
    true
}

/// The file system service is in the middle of a call that does not end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StillInUse;

/// Takes the root volume out of service, for unmounting at shutdown.
/// Afterwards every call fails with [`FsError::NotMounted`]. Its sectors stay
/// in use until what comes with it is dropped.
///
/// A call that is under way is waited for, but not for longer than
/// `timeout_ms` milliseconds.
pub fn take_root(timeout_ms: u64) -> Result<Option<(RootVolume, InUse)>, StillInUse> {
    let volume = ROOT.lock_timeout(timeout_ms).ok_or(StillInUse)?.take();
    GENERATION.fetch_add(1, Ordering::Relaxed);
    Ok(volume)
}

/// Whether there is a root volume.
pub fn is_mounted() -> bool {
    ROOT.lock().is_some()
}

/// A number that changes whenever the contents of the volume may have
/// changed. Lets a view of a folder notice that it is out of date.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

fn read_only<R>(f: impl FnOnce(&mut RootVolume) -> Result<R, FsError>) -> Result<R, FsError> {
    let mut root = ROOT.lock();
    let (volume, _) = root.as_mut().ok_or(FsError::NotMounted)?;
    f(volume)
}

fn modifying<R>(f: impl FnOnce(&mut RootVolume) -> Result<R, FsError>) -> Result<R, FsError> {
    let result = read_only(f);
    // A failed operation counts too: it may have been carried out in part.
    GENERATION.fetch_add(1, Ordering::Relaxed);
    result
}

/// Lists a folder.
pub fn list(path: &str) -> Result<Vec<Metadata>, FsError> {
    read_only(|root| root.list(path))
}

/// Describes one file or folder.
pub fn metadata(path: &str) -> Result<Metadata, FsError> {
    read_only(|root| root.metadata(path))
}

/// Says how large the volume is and how much of it is free.
pub fn info() -> Result<VolumeInfo, FsError> {
    read_only(|root| root.info())
}

/// Reads from a file starting at `offset`; returns the number of bytes read.
pub fn read_at(path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
    read_only(|root| root.read_at(path, offset, buffer))
}

/// Writes `data` to a file, creating it if necessary.
pub fn write(path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
    modifying(|root| root.write(path, data, mode))
}

/// Creates an empty folder.
pub fn create_dir(path: &str) -> Result<(), FsError> {
    modifying(|root| root.create_dir(path))
}

/// Removes a file or an empty folder.
pub fn remove(path: &str) -> Result<(), FsError> {
    modifying(|root| root.remove(path))
}

/// Gives a file or a folder another name, another folder, or both.
pub fn rename(from: &str, to: &str) -> Result<(), FsError> {
    modifying(|root| root.rename(from, to))
}
