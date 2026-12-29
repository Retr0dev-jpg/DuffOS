//! The copies of files that a window has opened out of an archive.
//!
//! They lie in a folder of the window, which goes with it. Somebody may have changed one of them
//! since, or have saved something beside it, for that is where a program offers to save what it
//! has opened from there. Neither goes without a word: this says what there is.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_explorer::Files;
use duffos_explorer::names::numbered;
use duffos_fs::name::names_equal;
use duffos_fs::{FsError, Metadata, Timestamp, path};

/// How long a file is, and when it was changed.
type State = (u64, Option<Timestamp>);

fn state(found: &Metadata) -> State {
    (found.size, found.modified)
}

/// What a window has opened.
pub struct Copies {
    folder: String,
    /// Each as it was made; `None` if it was not made to its end and nothing of it is there.
    made: Vec<(String, Option<State>)>,
}

/// What somebody has in the folder that is not as it came out of the archive, by the names of the
/// files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Own {
    /// Copies that were changed.
    pub changed: Vec<String>,
    /// Files that are none.
    pub added: Vec<String>,
}

impl Own {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.added.is_empty()
    }
}

impl Copies {
    /// For a window that has this folder. It is there as soon as something is in it.
    pub fn new(folder: String) -> Self {
        Self { folder, made: Vec::new() }
    }

    /// The folder of the window.
    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// Whether nothing was opened yet, and so nothing can be in the folder.
    pub fn is_empty(&self) -> bool {
        self.made.is_empty()
    }

    /// Where a copy goes of the file `name` out of an archive whose name without its ending is
    /// `stem`: into a folder that is called so. It takes the place of one that is as it was made,
    /// and of nothing else that is there.
    pub fn folder_for(&self, files: &mut dyn Files, stem: &str, name: &str) -> Result<String, FsError> {
        let mut number = 1;
        loop {
            let folder = path::join(&self.folder, &numbered(stem, number));
            let copy = path::join(&folder, name);
            match files.metadata(&copy) {
                Err(FsError::NotFound) => return Ok(folder),
                Err(error) => return Err(error),
                Ok(found) if !found.is_dir && self.is_as_made(&copy, &found) => return Ok(folder),
                Ok(_) => number += 1,
            }
        }
    }

    /// Notes a copy that was just made, or as much of it as there is.
    pub fn note(&mut self, files: &mut dyn Files, copy: &str) {
        self.made.retain(|(known, _)| !names_equal(known, copy));
        self.made.push((copy.into(), files.metadata(copy).ok().as_ref().map(state)));
    }

    /// Looks for what would be lost with the folder. What cannot be listed is passed over.
    pub fn own(&self, files: &mut dyn Files) -> Own {
        self.own_and_follow(files, &mut |_| {})
    }

    /// The same for whoever follows the folder. `looks_into` hears of each folder before it is
    /// looked into.
    pub fn own_and_follow(&self, files: &mut dyn Files, looks_into: &mut dyn FnMut(&str)) -> Own {
        let mut own = Own::default();
        if self.is_empty() {
            return own;
        }
        let mut folders = vec![self.folder.clone()];
        while let Some(folder) = folders.pop() {
            looks_into(&folder);
            for found in files.list(&folder).unwrap_or_default() {
                let file = path::join(&folder, &found.name);
                if found.is_dir {
                    folders.push(file);
                } else if !self.made.iter().any(|(copy, _)| names_equal(copy, &file)) {
                    own.added.push(found.name);
                } else if !self.is_as_made(&file, &found) {
                    own.changed.push(found.name);
                }
            }
        }
        own
    }

    fn is_as_made(&self, copy: &str, found: &Metadata) -> bool {
        self.made.iter().any(|(known, made)| names_equal(known, copy) && *made == Some(state(found)))
    }
}
