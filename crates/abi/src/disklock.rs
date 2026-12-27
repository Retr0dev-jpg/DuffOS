//! The lock of an encrypted disk, for the programs of the system that install it and that
//! change who can open it.

use crate::Plain;

/// Numbers of the calls about the lock of a disk.
pub mod disk_lock {
    /// What [`crate::call::DISK_LOCK_CHANGE`] changes: the password. The system asks for the one
    /// there is, or for the recovery key in its place, and for the new one twice. There is no value.
    pub const PASSWORD: u64 = 0;
    /// The recovery key: the value is the address of a text of [`RECOVERY_TEXT_BYTES`], the new
    /// key as it is written down. The system asks for the password of the disk. The key there
    /// was before opens the disk no more.
    pub const RECOVERY_KEY: u64 = 1;

    /// A recovery key as it is written down, 47 signs, and a zero.
    pub const RECOVERY_TEXT_BYTES: usize = 48;
    /// The key that everything on the disk is encrypted with.
    pub const KEY_BYTES: usize = 64;
    /// One of the two copies of the key area in front of an encrypted volume.
    pub const AREA_BYTES: usize = 4096;

    /// [`super::DiskLockInfo::flags`]: the volume of the system is encrypted.
    pub const ENCRYPTED: u32 = 1;
    /// There is a recovery key.
    pub const HAS_RECOVERY_KEY: u32 = 2;
}

/// The lock of a new encrypted volume, for [`crate::call::DISK_LOCK_CREATE`]. The program fills in
/// the first two, and the system the others.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct NewDiskLock {
    /// How many bytes the partition has in which the volume is made, with both copies of the key
    /// area.
    pub bytes: u64,
    /// What opens the volume besides the password, as it is written down, and zeros.
    pub recovery: [u8; disk_lock::RECOVERY_TEXT_BYTES],
    /// The key that the volume is to be encrypted with. Whoever has made the volume wipes it.
    pub key: [u8; disk_lock::KEY_BYTES],
    /// What is to be written in front of the volume, twice.
    pub area: [u8; disk_lock::AREA_BYTES],
}

// SAFETY: `repr(C)`, integers only, and no gaps: one of eight bytes, then bytes, a multiple of
// eight of them.
unsafe impl Plain for NewDiskLock {}

impl NewDiskLock {
    pub const fn empty() -> Self {
        Self {
            bytes: 0,
            recovery: [0; disk_lock::RECOVERY_TEXT_BYTES],
            key: [0; disk_lock::KEY_BYTES],
            area: [0; disk_lock::AREA_BYTES],
        }
    }
}

/// What there is to know about the lock of the disk of this system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct DiskLockInfo {
    /// Flags of [`disk_lock`].
    pub flags: u32,
    /// How many passwords open the disk.
    pub passwords: u32,
}

// SAFETY: `repr(C)`, two integers of four bytes.
unsafe impl Plain for DiskLockInfo {}
