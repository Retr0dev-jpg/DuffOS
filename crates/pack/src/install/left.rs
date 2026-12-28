//! What a program has kept in the home folders, and whose that is when the program is gone.
//!
//! A program has a folder for its files in the home folder of everybody who uses it, `AppData/<its id>`, which the
//! system opens to it without a question. Nothing of that goes with the program, unless the user says so: he may
//! install it again. But an id says nothing about who has made a program, and the next one with this id may
//! be of somebody else. So a program that is taken off leaves a note behind, in the registry:
//!
//! ```text
//! system/left/clock = "ed25519 9c1f..."
//! ```
//!
//! That is the key its package was signed with, or [`NOBODY`]. A package of the same maker gets the files back. For any
//! other they are put aside in the moment in which it is installed ([`Aside`]): nothing is lost, and nothing is
//! handed to a stranger. That holds as well for files of which nobody knows whose they are.
//!
//! As long as the note and the folder of anybody are there, the kernel gives neither the files nor a new folder to a
//! program that was not installed and only says that it has this id ([`has_left`]). While one is installed the note says
//! nothing: it is written anew when that one goes.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_lang::{Plain, said};

use super::{Failure, System};
use crate::is_id;

/// The first names of the keys of these notes. An id stands behind them.
pub const LEFT: &str = "system/left";
/// What a note says of a program that nobody has signed.
pub(super) const NOBODY: &str = "nobody";
/// The folder in a home folder that the programs have theirs in.
pub const DATA: &str = "AppData";
/// What the name of a folder ends with that was put aside. No id has a full stop in it, so no program gets the folder.
const ASIDE: &str = ".old";
/// More folders of this kind there are not to be beside each other.
const MOST: usize = 1000;

/// The key of the note about the program with this id.
pub fn note_of(id: &str) -> String {
    format!("{LEFT}/{id}")
}

/// The folder that the program with this id has in a home folder.
pub fn folder_in(home: &str, id: &str) -> String {
    format!("{home}/{DATA}/{id}")
}

/// A folder with files of an earlier program that another one is not to get.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aside {
    /// Where it was.
    pub from: String,
    /// Where it is.
    pub to: String,
}

impl Aside {
    /// What was put aside for the program with this id, by where it is now.
    pub(super) fn read(to: &str, id: &str) -> Option<Self> {
        let (from, _) = to.rsplit_once(ASIDE)?;
        let (home, _) = from.rsplit_once('/')?.0.rsplit_once('/')?;
        let is_one = home.starts_with('/') && folder_in(home, id) == from && !to.contains("/../");
        is_one.then(|| Self { from: String::from(from), to: String::from(to) })
    }
}

/// The folders in which there are files of a program with this id, of everybody who has some.
pub(super) fn folders(system: &mut impl System, id: &str) -> Result<Vec<String>, Failure> {
    let mut found = Vec::new();
    for home in system.homes() {
        let folder = folder_in(&home, id);
        if system.find(&folder)? == Some(true) && !system.list(&folder)?.is_empty() {
            found.push(folder);
        }
    }
    Ok(found)
}

/// Where the folders with files of an earlier program are to go that another one with this id is not to get.
pub(super) fn to_put_aside(system: &mut impl System, id: &str) -> Result<Vec<Aside>, Failure> {
    let mut all = Vec::new();
    for from in folders(system, id)? {
        let names = (1..=MOST).map(|count| if count == 1 { format!("{from}{ASIDE}") } else { format!("{from}{ASIDE} {count}") });
        let mut free = None;
        for to in names {
            if system.find(&to)?.is_none() {
                free = Some(to);
                break;
            }
        }
        let to = free.ok_or_else(|| said!("There are too many folders beside {folder} already", folder = Plain(&from)))?;
        all.push(Aside { from, to });
    }
    Ok(all)
}

/// Moves a folder back that was put aside, for an installation that did not come to its end. The program has not run.
pub(super) fn put_back(system: &mut impl System, Aside { from, to }: &Aside) -> Result<(), Failure> {
    if system.find(to)?.is_some() && system.find(from)?.is_none() {
        system.rename(to, from)?;
    }
    Ok(())
}

/// Deletes a folder with everything in it, from the inside out. It goes down into the folders one by one, not by
/// calling itself: a program can have made them as deep as it liked. And it comes to an end while that program still runs
/// and makes new ones: what was not there when its folder was looked at is in the way of deleting that.
pub(super) fn delete(system: &mut impl System, folder: &str) -> Result<(), Failure> {
    if system.find(folder)?.is_none() {
        return Ok(());
    }
    // A folder is listed first and removed when it comes up again, by which time it is empty.
    let mut pending = Vec::from([(String::from(folder), false)]);
    while let Some((folder, is_emptied)) = pending.pop() {
        if is_emptied {
            system.remove(&folder)?;
            continue;
        }
        pending.push((folder.clone(), true));
        for entry in system.list(&folder)? {
            let path = format!("{folder}/{}", entry.name);
            if entry.is_folder {
                pending.push((path, false));
            } else {
                system.remove(&path)?;
            }
        }
    }
    Ok(())
}

/// Whether a program with this id was taken off and somebody still has the folder with its files: then the id is free for
/// no program that was not installed. It would get the files, or make itself a folder that is taken for one of them at its
/// next start. Once the last folder was deleted the note says nothing any more, and goes.
pub fn has_left(system: &mut impl System, id: &str) -> bool {
    if system.value(&note_of(id)).is_none() {
        return false;
    }
    // Where nobody can look there may be one. What is in it does not matter, and there can be very much.
    let has_left = system.homes().iter().any(|home| !matches!(system.find(&folder_in(home, id)), Ok(None | Some(false))));
    if !has_left {
        let _ = system.unset(&note_of(id));
    }
    has_left
}

/// Writes down whose the files are that the program with this id has left, `key` being that of its maker; or that
/// there are none.
pub(super) fn note(system: &mut impl System, id: &str, key: Option<&str>) -> Result<(), Failure> {
    if !is_id(id) {
        return Ok(());
    }
    // Where nobody can look there may be some.
    let has_left = folders(system, id).map_or(true, |folders| !folders.is_empty());
    if has_left { system.set(&note_of(id), key.unwrap_or(NOBODY)) } else { system.unset(&note_of(id)) }
}
