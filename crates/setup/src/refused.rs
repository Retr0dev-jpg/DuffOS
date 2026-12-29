//! The disks that nothing is written to.

use core::fmt;

use duffos_fs::block::BlockError;
use duffos_lang::{Say, Speaker, say};

use crate::look::{Closed, DiskView};

/// Why nothing is written to a disk, whatever the person would like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The volume of the system that runs is on it.
    Running,
    /// The computer was started from it. If something went wrong, nothing would be left
    /// that starts.
    StartedFrom,
    /// It is one of several that Windows uses together.
    Spread,
    /// Its medium has a switch for that, and it is on.
    WriteProtected,
    Unread(BlockError),
}

impl Refused {
    /// Whether that is so for a disk on which `view` was found; `None` as long as nobody has
    /// looked at it.
    pub fn of(
        holds_root: bool,
        started_from: bool,
        is_write_protected: bool,
        view: Option<&Result<DiskView, BlockError>>,
    ) -> Option<Self> {
        match view {
            _ if holds_root => Some(Refused::Running),
            _ if started_from => Some(Refused::StartedFrom),
            Some(Err(error)) => Some(Refused::Unread(*error)),
            _ if is_write_protected => Some(Refused::WriteProtected),
            Some(Ok(view)) if view.closed == Some(Closed::Spread) => Some(Refused::Spread),
            _ => None,
        }
    }
}

impl Say for Refused {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Refused::Running => say!(to, "DuffOS is running from this disk."),
            Refused::StartedFrom => say!(to, "The computer was started from this disk."),
            Refused::Spread => say!(to, "Windows uses it together with other disks."),
            Refused::WriteProtected => say!(to, "The disk is write-protected."),
            Refused::Unread(error) => say!(to, "The disk cannot be read: {error}.", error = error),
        }
    }
}
