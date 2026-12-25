//! Who may do what: section 6 of the document.

use crate::nodes::Node;
use crate::{Volume, name};

/// The bits of a mode.
const OWNER_READS: u16 = 1;
const OWNER_WRITES: u16 = 2;
const OTHERS_READ: u16 = 4;
const OTHERS_WRITE: u16 = 8;

/// Who asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Person<'a> {
    /// The number of the user. The system has 0.
    pub number: u32,
    pub is_administrator: bool,
    /// The home folder: everything in it is his.
    pub home: Option<&'a str>,
}

/// What somebody may do with something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allowed {
    pub see: bool,
    pub read: bool,
    pub write: bool,
    /// To make it, to remove it, or to give it another name.
    pub rename: bool,
}

impl Person<'_> {
    /// Whether the thing at `path` is at `folder` or in it.
    fn is_in(path: &str, folder: &str) -> bool {
        let names = |path: &str| path.split('/').filter(|part| !part.is_empty()).map(name::lower).collect::<Vec<_>>();
        names(path).starts_with(&names(folder))
    }

    fn is_at_home(&self, path: &str) -> bool {
        self.home.is_some_and(|home| Self::is_in(path, home))
    }

    fn may_read(&self, path: &str, node: &Node) -> bool {
        if self.number == 0 || self.is_administrator {
            return true;
        }
        let is_his = node.owner == self.number || self.is_at_home(path);
        node.mode & if is_his { OWNER_READS } else { OTHERS_READ } != 0
    }

    fn may_write(&self, path: &str, node: &Node) -> bool {
        if self.number == 0 {
            true
        } else if node.owner == self.number || self.is_at_home(path) {
            node.mode & OWNER_WRITES != 0
        } else {
            self.is_administrator || node.mode & OTHERS_WRITE != 0
        }
    }
}

impl Volume {
    /// What somebody may do with what is at `path`. `None` if nothing is there.
    pub fn allowed(&self, path: &str, who: Person<'_>) -> Option<Allowed> {
        let thing = self.find(path)?;
        let ends: Vec<usize> = path.match_indices('/').map(|(at, _)| at).filter(|&at| at > 0).collect();
        // All folders it is in, the root folder first. The way to his own home is open; the home
        // folder is his own, and closed if he has closed it.
        let folders: Vec<&str> = std::iter::once("/").chain(ends.iter().map(|&end| &path[..end])).collect();
        let folders = if thing.number == crate::ROOT { Vec::new() } else { folders };
        let is_open = |folder: &str| {
            let is_above = who.home.is_some_and(|home| who.is_at_home(path) && Person::is_in(home, folder) && !who.is_at_home(folder));
            is_above || self.find(folder).is_some_and(|node| who.may_read(folder, node))
        };
        let see = folders.iter().all(|folder| is_open(folder));
        let folder = folders.last().and_then(|&folder| Some((folder, self.find(folder)?)));
        Some(Allowed {
            see,
            read: see && who.may_read(path, thing),
            write: see && who.may_write(path, thing),
            rename: see && folder.is_some_and(|(folder, node)| who.may_write(folder, node)),
        })
    }
}
