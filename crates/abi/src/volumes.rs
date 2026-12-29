//! Volumes: the ones that are open, and those that can be opened.

use crate::Plain;

/// Numbers of the calls about volumes, [`crate::call::VOLUME_LIST`] and those behind it.
pub mod volume {
    /// Flags of a [`crate::VolumeRecord`]: the system runs from it. Its path is `/`.
    pub const ROOT: u32 = 1 << 0;
    /// It is open: its files are at the path in the record.
    pub const OPEN: u32 = 1 << 1;
    /// Its disk is meant to be taken out, as a stick is.
    pub const REMOVABLE: u32 = 1 << 2;
    /// Nothing can be changed on it.
    pub const READ_ONLY: u32 = 1 << 3;
    /// Something on it was found to be damaged.
    pub const DAMAGED: u32 = 1 << 4;
    /// It is encrypted by DuffOS and wants its password.
    pub const LOCKED: u32 = 1 << 5;
    /// It is being looked at for damage, or repaired.
    pub const BUSY: u32 = 1 << 6;
    /// It is there for the start of the computer or for another system itself, and not
    /// for anybody's files. It cannot be opened.
    pub const SYSTEM: u32 = 1 << 7;
    /// What is on it is encrypted.
    pub const ENCRYPTED: u32 = 1 << 8;
    /// Its disk is write-protected. If it is open it is [`READ_ONLY`] as well.
    pub const WRITE_PROTECTED: u32 = 1 << 9;

    /// What is on a volume ([`crate::VolumeRecord::content`]): something without a mark
    /// that DuffOS knows, or nothing.
    pub const UNKNOWN: u32 = 0;
    pub const EMPTY: u32 = 1;
    /// The two that DuffOS can open: FAT32, and DuffFS, its own.
    pub const FAT32: u32 = 2;
    pub const DUFF: u32 = 3;
    /// A volume that DuffOS has encrypted.
    pub const ENCRYPTED_DUFF: u32 = 4;
    /// Those of other systems. FAT12 counts as FAT16.
    pub const FAT16: u32 = 5;
    pub const EXFAT: u32 = 6;
    pub const NTFS: u32 = 7;
    pub const BITLOCKER: u32 = 8;
    pub const EXT: u32 = 9;
    pub const LUKS: u32 = 10;
    /// Room for memory that was moved out.
    pub const SWAP: u32 = 11;

    /// [`crate::call::VOLUME_CONTROL`]: open it.
    pub const CONTROL_OPEN: u64 = 1;
    /// Close it, and get its disk ready to be taken out.
    pub const CONTROL_EJECT: u64 = 2;
    /// Look for damage on it.
    pub const CONTROL_CHECK: u64 = 3;
    /// Look for damage on it and repair it. For programs of the system.
    pub const CONTROL_REPAIR: u64 = 4;
    /// Look at the disks again, after a program has divided one. For programs of the
    /// system, and about no volume: the other argument is zero.
    pub const CONTROL_LOOK_AGAIN: u64 = 6;
    /// Close it, and leave its disk as it is: for a program that goes on to write there.
    pub const CONTROL_CLOSE: u64 = 7;

    /// The longest text that [`crate::call::VOLUME_REPORT`] writes, in bytes.
    pub const MAX_REPORT_BYTES: usize = 8 * 1024;
}

/// A volume, as [`crate::call::VOLUME_LIST`] and [`crate::call::FS_VOLUME`] write it: this,
/// then its name and its path in UTF-8, one behind the other, then zero bytes up to the
/// next multiple of eight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct VolumeRecord {
    /// The number the calls know it by. No other volume gets it before the next start.
    pub id: u32,
    /// The disk it is on, by its number in [`crate::call::DISK_LIST`].
    pub disk: u32,
    /// The partition, counted from one; zero if the disk has no table and is one volume.
    pub partition: u32,
    /// [`volume::UNKNOWN`] or one of those after it.
    pub content: u32,
    /// [`volume::ROOT`] and the ones after it.
    pub flags: u32,
    /// With [`volume::BUSY`]: how far that is, in thousandths.
    pub progress: u32,
    /// The room for files on it, or, if it is not open, the size of its place on the disk.
    pub total_bytes: u64,
    /// What of that is free. Zero if it is not open.
    pub free_bytes: u64,
    /// Where it is on its disk: its first sector and how many it has, in units of 512 bytes.
    pub first_sector: u64,
    pub sectors: u64,
    /// How many files and folders there are on it, and how many there can be. Both are zero
    /// if it is not open, or if there can be as many as there is room for.
    pub files: u32,
    pub most_files: u32,
    /// Bytes of the pieces it hands out to files. Zero if it is not open.
    pub cluster_bytes: u32,
    pub name_len: u16,
    /// Zero if it is not open.
    pub path_len: u16,
}

// SAFETY: integers, one behind the other; the test `plain_structures_have_no_gaps` adds
// them up.
unsafe impl Plain for VolumeRecord {}

impl VolumeRecord {
    /// Bytes in front of the two texts.
    pub const HEADER: usize = core::mem::size_of::<VolumeRecord>();

    /// Bytes one record takes with texts of these lengths together.
    pub const fn record_len(text_len: usize) -> usize {
        Self::HEADER + text_len.div_ceil(8) * 8
    }
}
