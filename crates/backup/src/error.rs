//! Why a backup, or what is done with one, came to nothing.

use alloc::string::String;
use core::fmt;

use duffos_fs::FsError;
use duffos_fs::block::BlockError;
use duffos_lang::{Plain, Say, Speaker, say};

/// What ended the work as a whole, as a sentence. What went wrong with one file
/// only is not among these: that stands in the result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupError {
    /// What was to be backed up is not there.
    NotThere(String),
    /// The volume with the files does not answer any more.
    Source(String, FsError),
    /// The volume with the backups cannot be read or written.
    Store(String, FsError),
    /// The volume that files are put back to cannot be written.
    Target(String, FsError),
    /// The volume that is written to is full.
    NoRoom,
    /// There are more files and folders than a backup takes.
    TooMany,
    NoMemory,
    /// Whoever is told how far it is does not want to go on.
    Stopped,
}

impl BackupError {
    /// An error of the volume with the backups.
    pub(crate) fn store(path: &str, error: FsError) -> Self {
        match error {
            FsError::NoSpace => BackupError::NoRoom,
            FsError::NoMemory => BackupError::NoMemory,
            error => BackupError::Store(path.into(), error),
        }
    }
}

/// Whether an error of a volume is one of all of it. After any other, the next file
/// may well be in order.
pub(crate) fn is_the_end(error: FsError) -> bool {
    // One that has as many files as it can have takes no other one either.
    matches!(error, FsError::NotMounted | FsError::Disk(BlockError::Removed) | FsError::TooManyFiles)
}

/// Whether an error of a volume is about the place that was read: what stands beside it
/// may be good.
pub(crate) fn is_damage(error: FsError) -> bool {
    matches!(error, FsError::Corrupt(_) | FsError::Disk(_)) && !is_the_end(error)
}

impl Say for BackupError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            BackupError::NotThere(path) => say!(to, "{path} is not there. Nothing was backed up.", path = Plain(path)),
            BackupError::Source(path, error) => say!(to, "{path} cannot be read: {error}.", path = Plain(path), error = error),
            BackupError::Store(path, error) => {
                say!(to, "The disk with the backups does not do what it is told ({path}): {error}.", path = Plain(path), error = error)
            }
            BackupError::Target(path, error) => say!(to, "{path} cannot be written: {error}.", path = Plain(path), error = error),
            BackupError::NoRoom => say!(to, "There is not enough room on the disk."),
            BackupError::TooMany => say!(to, "There are too many files and folders for one backup."),
            BackupError::NoMemory => say!(to, "There is not enough memory."),
            BackupError::Stopped => say!(to, "The work was stopped."),
        }
    }
}

impl fmt::Display for BackupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}
