//! Files, folders and the volume they are on.

use crate::{DateTime, Plain};

/// [`crate::call::FS_WRITE`]: make the file, or replace all it holds.
pub const WRITE_REPLACE: u64 = 0;
/// [`crate::call::FS_WRITE`]: make the file, or add to its end.
pub const WRITE_APPEND: u64 = 1;

/// One entry of a folder, as [`crate::call::FS_LIST`] and
/// [`crate::call::FS_METADATA`] write it: this header, then the name in UTF-8,
/// then zero bytes up to the next multiple of eight.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct DirEntry {
    /// Size in bytes; zero for a folder.
    pub size: u64,
    /// When it was last changed; `valid` is zero if nothing is recorded.
    pub modified: DateTime,
    /// [`ENTRY_FOLDER`].
    pub flags: u32,
    /// Length of the name that follows, in bytes.
    pub name_len: u32,
}

// SAFETY: integers and a `DateTime`, which is `Plain` itself, one behind the
// other; the test `plain_structures_have_no_gaps` adds them up.
unsafe impl Plain for DirEntry {}

/// [`DirEntry::flags`]: the entry is a folder.
pub const ENTRY_FOLDER: u32 = 1 << 0;

impl DirEntry {
    /// Bytes of the header.
    pub const HEADER: usize = core::mem::size_of::<DirEntry>();

    /// Bytes one record takes for a name of this length.
    pub const fn record_len(name_len: usize) -> usize {
        Self::HEADER + name_len.div_ceil(8) * 8
    }
}

/// The volume, as [`crate::call::FS_INFO`] writes it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct VolumeInfo {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub cluster_bytes: u32,
    /// Length of the label, in bytes.
    pub label_len: u32,
    pub label: [u8; 32],
}

// SAFETY: as above.
unsafe impl Plain for VolumeInfo {}

/// [`crate::call::FS_ACCESS`]: whose something is, and who may do what with it.
pub mod access {
    /// Leaves the owner, or the mode, as it is.
    pub const KEEP: u64 = u64::MAX;
    /// The owner of what belongs to the system. The others have the numbers of the
    /// users ([`crate::call::USERS_LIST`]); on a computer without accounts there is
    /// one user, 1.
    pub const SYSTEM: u32 = 0;
    /// The bits of the mode: what the owner may do, and what all others may.
    pub const OWNER_READS: u32 = 1;
    pub const OWNER_WRITES: u32 = 2;
    pub const OTHERS_READ: u32 = 4;
    pub const OTHERS_WRITE: u32 = 8;
}
