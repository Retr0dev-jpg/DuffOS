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

/// Handles: numbers for what a program has open.
pub mod handle {
    /// What a program reads, what it writes, and where it says what went wrong: these are
    /// open when it starts.
    pub const INPUT: u32 = 0;
    pub const OUTPUT: u32 = 1;
    pub const ERRORS: u32 = 2;
    /// How many handles a program can have at a time, those three among them.
    pub const MAX_HANDLES: u32 = 64;

    // What [`crate::call::FILE_OPEN`] is asked for.
    /// The file is read.
    pub const READ: u32 = 1;
    /// It is written.
    pub const WRITE: u32 = 2;
    /// It is made if it is not there. This and those that follow, but for the last one, are
    /// for a file that is written.
    pub const CREATE: u32 = 4;
    /// It is made, and must not be there. Of two programs that want the same one, one gets it.
    pub const NEW: u32 = 8;
    /// What is in it is thrown away.
    pub const EMPTY: u32 = 16;
    /// Whatever is written goes to its end, wherever that is by then.
    pub const APPEND: u32 = 32;
    /// It is removed when nobody has it open any more, however the program ends.
    pub const REMOVE_WHEN_CLOSED: u32 = 64;

    /// In the place of an offset: from where the handle is, which moves on by what was read or
    /// written.
    pub const CURRENT: u64 = u64::MAX;
    /// In the place of a number: the lowest one that is free.
    pub const ANY: u64 = u64::MAX;

    // From where [`crate::call::HANDLE_SEEK`] counts.
    pub const FROM_START: u32 = 0;
    pub const FROM_HERE: u32 = 1;
    pub const FROM_END: u32 = 2;

    // How [`crate::call::HANDLE_LOCK`] keeps a part of a file.
    /// Not any more.
    pub const FREE: u32 = 0;
    /// Others may read there and keep it in this way as well.
    pub const SHARED: u32 = 1;
    pub const ALONE: u32 = 2;
    /// How many parts of one file a program can keep. Those that touch and are kept in the
    /// same way are one.
    pub const MAX_PARTS: u32 = 256;

    // What a handle can stand for.
    /// Nothing: whoever reads from it is at the end.
    pub const NOTHING: u32 = 0;
    pub const FILE: u32 = 1;
    /// What the program writes for whoever has started it.
    pub const WRITTEN: u32 = 2;
    /// One of the two ends of a pipe ([`crate::call::PIPE`]).
    pub const PIPE: u32 = 3;
    /// The same of a pipe that behaves like a terminal.
    pub const TERMINAL: u32 = 4;

    /// For [`crate::call::PIPE`]: it behaves like a terminal. Whoever reads gets one line at a
    /// time, and can tell that somebody may be sitting at the other end.
    pub const LIKE_A_TERMINAL: u64 = 1;
    /// How many bytes a pipe holds.
    pub const PIPE_BYTES: usize = 64 * 1024;
    /// So many bytes that are written to a pipe at a time stay together, whoever else writes to
    /// it. More than that can be cut.
    pub const PIPE_TOGETHER: usize = 4096;
}

/// What a handle stands for, as [`crate::call::HANDLE_STATE`] writes it. If that is not a file
/// everything behind the flags is zero, but for the size of a pipe. More may follow behind these
/// fields one day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct HandleState {
    /// [`handle::NOTHING`], [`handle::FILE`] and those behind them.
    pub kind: u32,
    /// How it was opened: [`handle::READ`], [`handle::WRITE`], [`handle::APPEND`] and
    /// [`handle::REMOVE_WHEN_CLOSED`].
    pub flags: u32,
    /// How long the file is, or how many bytes the pipe holds that nobody has read yet.
    pub size: u64,
    /// Where the handle is.
    pub position: u64,
    /// When the file was last changed; `valid` is zero if nothing is recorded.
    pub changed: DateTime,
    /// The volume it is on, by its number; 0 is the one the system runs from.
    pub volume: u32,
    pub reserved: u32,
    /// The number of the file. Everybody who has it open now gets the same one, and it is
    /// that of no other file that is open.
    pub file: u64,
}

// SAFETY: integers and a `DateTime`, which is `Plain` itself, one behind the other; the
// test `plain_structures_have_no_gaps` adds them up.
unsafe impl Plain for HandleState {}
