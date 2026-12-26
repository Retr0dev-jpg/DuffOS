//! What a person hears when something was given up.

use core::fmt;

use duffos_fs::FsError;
use duffos_fs::block::BlockError;
use duffos_fs::gpt::GptError;
use duffos_lang::{Plain, Say, Speaker, say};

/// A change that was given up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub why: Why,
    pub left: Left,
}

/// Why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The disk is not what it was when the person was asked.
    Changed,
    /// The disk failed at this sector.
    Disk { sector: u64, error: BlockError },
    /// The disk gives back another partition table than was written.
    Table,
    /// The partition table has no entry left.
    TableFull,
    /// The disk gives back something else than was written, at this sector.
    Differs { sector: u64 },
    /// There is no memory for it.
    NoMemory,
    /// There are no random numbers to make identifiers of.
    NoRandom,
    /// The new volume cannot be opened, or is not what it was to be.
    Volume(FsError),
    /// The file with the image cannot be read.
    From(FsError),
    /// The file for the image cannot be written.
    To(FsError),
    /// The person has stopped it.
    Stopped,
}

/// What a change that was given up has left on the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    Untouched,
    /// The partition that was to be made is not there.
    NotMade,
    /// The partition has lost what was on it, and has no volume that can be used.
    Emptied,
    /// It has its new volume. Only the partition table may not know yet.
    NotNamed,
    /// The table is the one from before or the new one.
    EitherTable,
    /// The first copy of the table is damaged as before, or both are in order.
    NotMended,
    /// There is nothing left on the disk, and no partition table.
    Erased,
    /// The same, with a part of an image somewhere on it.
    HalfImage,
}

impl Say for Why {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Why::Changed => say!(to, "The disk has changed since you were asked."),
            Why::Disk { sector, error } => {
                say!(to, "The disk failed at sector {sector}: {error}.", sector = Plain(sector), error = error)
            }
            Why::Table => say!(to, "The partition table that the disk gives back is not the one that was written."),
            Why::TableFull => say!(to, "The partition table of the disk has no room for another partition."),
            Why::Differs { sector } => {
                say!(to, "The disk gives back something else than was written to sector {sector}.", sector = Plain(sector))
            }
            Why::NoMemory => say!(to, "There is not enough memory for it."),
            Why::NoRandom => say!(to, "The system gave no random numbers, which the new partitions need."),
            Why::Volume(error) => say!(to, "The new volume cannot be used: {error}.", error = error),
            Why::From(error) => say!(to, "The file with the image cannot be read: {error}.", error = error),
            Why::To(error) => say!(to, "The file for the image cannot be written: {error}.", error = error),
            Why::Stopped => say!(to, "It was stopped."),
        }
    }
}

impl Say for Left {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Left::Untouched => say!(to, "Nothing on the disk was changed."),
            Left::NotMade => {
                say!(to, "Nothing that was on the disk is lost, and the new partition is not made.")
            }
            Left::Emptied => say!(
                to,
                "What was on the partition is gone, and it has no new volume yet. Format it again. The other partitions are as they were."
            ),
            Left::NotNamed => say!(
                to,
                "The partition has its new volume, with nothing on it. The partition table may still have the old name for it. The other partitions are as they were."
            ),
            Left::EitherTable => say!(
                to,
                "The disk has the partition table from before or the new one. What is in the other partitions was not touched."
            ),
            Left::NotMended => {
                say!(to, "The partition table may still be damaged. Nothing on the partitions was changed.")
            }
            Left::Erased => {
                say!(to, "What was on the disk is gone, and it has no partition table. Make a new one.")
            }
            Left::HalfImage => say!(
                to,
                "What was on the disk is gone, and only a part of the image is on it. Nothing starts from it. Write the image once more, or make a new partition table."
            ),
        }
    }
}

impl Say for Failed {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        say!(to, "{why} {left}", why = self.why, left = self.left)
    }
}

/// For the log.
impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl From<BlockError> for Why {
    fn from(error: BlockError) -> Self {
        // The disk that is watched knows the sector.
        Why::Disk { sector: 0, error }
    }
}

impl From<GptError> for Why {
    fn from(error: GptError) -> Self {
        match error {
            GptError::Disk(error) => error.into(),
            // It was in order a moment ago.
            GptError::NoTable | GptError::Corrupt(_) => Why::Table,
            GptError::NoMemory => Why::NoMemory,
        }
    }
}
