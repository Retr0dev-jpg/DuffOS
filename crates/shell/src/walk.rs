//! Goes through a folder and everything in it, for `find` and `grep -r`.
//!
//! Nothing here calls itself for the folders inside a folder: what is still
//! to come is kept in a list.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{FsError, Listing, Metadata, path};
use duffos_lang::{Word, t};

use crate::Shell;
use crate::commands::stored_path;
use crate::output::{NotAll, Output};

/// Folders nested deeper than this are not gone into. Sound volumes never get
/// there; a damaged one whose folders form a circle has no end otherwise.
pub(crate) const MAX_DEPTH: usize = 64;
/// Why not.
pub(crate) const TOO_DEEP: Word = Word(t!("folders are nested too deeply"));

/// A folder that is gone through: its path, and the same as it is shown.
struct Folder {
    path: String,
    shown: String,
}

/// Something in a folder, or what the way has begun with.
#[derive(Clone)]
pub(crate) struct Thing {
    /// `None` for the beginning, which has its whole path as its name.
    folder: Option<Rc<Folder>>,
    /// As it was typed, for the beginning.
    shown: Option<Rc<str>>,
    pub entry: Rc<Metadata>,
    /// How many folders there are between the beginning and this.
    pub depth: usize,
}

impl Thing {
    /// Normalized absolute path, as it is stored.
    pub fn path(&self) -> String {
        match &self.folder {
            Some(folder) => path::join(&folder.path, &self.entry.name),
            None => self.entry.name.clone(),
        }
    }

    /// The path, beginning with what was typed.
    pub fn shown(&self) -> String {
        match (&self.folder, &self.shown) {
            (Some(folder), _) if folder.shown.is_empty() => self.entry.name.clone(),
            (Some(folder), _) => path::join(&folder.shown, &self.entry.name),
            (None, Some(shown)) => String::from(&**shown),
            (None, None) => self.entry.name.clone(),
        }
    }
}

/// The way through a folder: every folder comes before what is in it, or
/// behind it, and what is in one comes in the order of the alphabet.
pub(crate) struct Walk {
    /// What is still to come, the next one last. `true`: this is a folder
    /// that everything in it has come of.
    pending: Vec<(Thing, bool)>,
    /// The folder that came last: it is opened when the next thing is asked
    /// for, unless somebody has no use for what is in it.
    open: Option<Thing>,
    folders_last: bool,
    /// Folders so deep are not opened.
    pub most_depth: usize,
}

impl Walk {
    /// Begins with what was typed. `None` is the current folder, which
    /// nobody has named and nobody wants to see in front of every name. An
    /// empty name is not: `find "$folder" -delete` with a variable that has
    /// no value must not mean what happens to be here.
    pub fn new(shell: &Shell, shown: Option<&str>, folders_last: bool, output: &mut Output<'_>) -> Result<Self, FsError> {
        let path = shell.resolve(shown.unwrap_or("."))?;
        let (path, _) = stored_path(output.env(), &path)?;
        let mut entry = output.env().metadata(&path)?;
        entry.name = path;
        let thing = Thing {
            folder: None,
            shown: Some(shown.unwrap_or_default().into()),
            entry: Rc::new(entry),
            depth: 0,
        };
        Ok(Self {
            pending: alloc::vec![(thing, false)],
            open: None,
            folders_last,
            most_depth: usize::MAX,
        })
    }

    /// Leaves out what is in the folder that came last.
    pub fn skip(&mut self) {
        self.open = None;
    }

    /// The next thing. What cannot be read is told, and left out.
    pub fn next(&mut self, output: &mut Output<'_>) -> Option<Thing> {
        loop {
            if let Some(folder) = self.open.take() {
                self.open_folder(&folder, output);
            }
            let (thing, is_done) = self.pending.pop()?;
            if output.stopped() {
                return None;
            }
            if thing.entry.is_dir && !is_done && thing.depth < self.most_depth {
                if self.folders_last {
                    self.pending.push((thing.clone(), true));
                    self.open = Some(thing);
                    continue;
                }
                self.open = Some(thing.clone());
            }
            return Some(thing);
        }
    }

    fn open_folder(&mut self, thing: &Thing, output: &mut Output<'_>) {
        let folder = Rc::new(Folder {
            path: thing.path(),
            shown: thing.shown(),
        });
        if thing.depth >= MAX_DEPTH {
            output.error(&folder.shown, &TOO_DEEP);
            return;
        }
        let Listing { mut entries, missing } = match output.env().list_readable(&folder.path) {
            Ok(listing) => listing,
            Err(error) => {
                output.error(&folder.shown, &error);
                return;
            }
        };
        if let Some(why) = missing {
            output.error(&folder.shown, &NotAll(why));
        }
        let small = |name: &str| name.chars().flat_map(char::to_lowercase).collect::<String>();
        entries.sort_by_cached_key(|entry| (small(&entry.name), entry.name.clone()));
        self.pending.extend(entries.into_iter().rev().map(|entry| {
            let thing = Thing {
                folder: Some(folder.clone()),
                shown: None,
                entry: Rc::new(entry),
                depth: thing.depth + 1,
            };
            (thing, false)
        }));
    }
}
