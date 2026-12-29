//! What is to be backed up.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{FileSystem, FsError, Listing, Metadata, path};

use crate::error::{BackupError, is_the_end};
use crate::restore::ON_ITS_WAY;

/// Bytes in the longest path. On a volume that is damaged a folder can be in itself,
/// and then there is no end to it.
const LONGEST_PATH: usize = 4096;
/// So much memory a plan takes at most: enough for a million files and more. A volume
/// that is damaged can seem to have any number of them.
const MOST_MEMORY: usize = 512 * 1024 * 1024;
/// Memory that a file or a folder takes, beside its path.
pub(crate) const THING_MEMORY: usize = 256;

/// Which files and folders are backed up.
#[derive(Debug, Clone, Copy)]
pub struct What<'a> {
    /// Folders, with everything in them, and files.
    pub paths: &'a [String],
    /// What is left out, with everything in it. `*` stands for one name:
    /// `/Home/AppData/*/cache`. If the backups are on the same volume, their folder
    /// belongs here.
    pub without: &'a [String],
}

/// What was found.
#[derive(Debug, Clone)]
pub struct Plan {
    /// Each folder before what is in it, and always in the same order.
    pub(crate) found: Vec<Found>,
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct Found {
    pub path: String,
    /// What is known of it, or why it is not.
    pub is: Result<Metadata, FsError>,
    /// Why there may be more in this folder than was found.
    pub missing: Option<FsError>,
}

/// Whether a volume takes the two names for the same.
pub(crate) fn is_same_name(one: &str, other: &str) -> bool {
    one.chars().flat_map(char::to_lowercase).eq(other.chars().flat_map(char::to_lowercase))
}

/// Whether something is left out. What is in a folder that is left out is not asked
/// about, because nobody looks into that folder.
pub(crate) fn is_left_out(path: &str, without: &[String]) -> bool {
    without.iter().any(|pattern| {
        let (mut names, mut wanted) = (path::components(path), path::components(pattern));
        loop {
            match (names.next(), wanted.next()) {
                (None, None) => return true,
                (Some(name), Some(wanted)) if wanted == "*" || is_same_name(name, wanted) => {}
                _ => return false,
            }
        }
    })
}

/// Looks up what there is to back up. Nothing is read but folders.
pub fn plan(source: &mut dyn FileSystem, what: &What<'_>) -> Result<Plan, BackupError> {
    plan_within(source, what, MOST_MEMORY)
}

pub(crate) fn plan_within(source: &mut dyn FileSystem, what: &What<'_>, mut memory: usize) -> Result<Plan, BackupError> {
    let mut plan = Plan { found: Vec::new(), files: 0, folders: 0, bytes: 0 };
    // What is still to be looked at, the next one last.
    let mut waiting: Vec<Found> = Vec::new();
    for path in what.paths {
        let path = path::normalize(path::ROOT, path);
        let is = match source.metadata(&path) {
            Ok(is) => is,
            // A backup without what somebody has asked for would look like a good
            // one.
            Err(FsError::NotFound | FsError::NotAFolder) => return Err(BackupError::NotThere(path)),
            Err(error) => return Err(BackupError::Source(path, error)),
        };
        // One that lies in another one is there already.
        let is_in = |folder: &String| {
            let folder = path::normalize(path::ROOT, folder);
            folder != path && path::components(&path).zip(path::components(&folder)).all(|(name, wanted)| is_same_name(name, wanted))
                && path::components(&path).count() > path::components(&folder).count()
        };
        let is_twice = waiting.iter().any(|found| is_same_name(&found.path, &path));
        if !is_twice && !what.paths.iter().any(is_in) && !is_left_out(&path, what.without) {
            waiting.push(Found { path, is: Ok(is), missing: None });
        }
    }
    waiting.sort_unstable_by(|one, other| other.path.cmp(&one.path));
    while let Some(mut found) = waiting.pop() {
        memory = memory.checked_sub(found.path.len() + THING_MEMORY).ok_or(BackupError::TooMany)?;
        if found.path.len() > LONGEST_PATH {
            found.is = Err(FsError::NameTooLong);
        }
        if found.is.as_ref().is_ok_and(|is| is.is_dir) {
            // What can be read of a folder is saved, and the rest is told.
            match source.list_readable(&found.path) {
                Ok(Listing { entries: mut inside, missing }) => {
                    found.missing = missing;
                    inside.sort_unstable_by(|one, other| other.name.cmp(&one.name));
                    let inside = inside.into_iter().map(|is| Found { path: path::join(&found.path, &is.name), is: Ok(is), missing: None });
                    // Half a file that restoring has left behind is nobody's.
                    let is_wanted = |inside: &Found| {
                        !is_left_out(&inside.path, what.without) && path::file_name(&inside.path) != Some(ON_ITS_WAY)
                    };
                    waiting.extend(inside.filter(is_wanted));
                }
                // Somebody has removed it meanwhile.
                Err(FsError::NotFound) => continue,
                Err(error) if is_the_end(error) => return Err(BackupError::Source(found.path, error)),
                // The folder is there, and nobody knows how much was in it.
                Err(error) if error.is_of_one_place() => found.missing = Some(error),
                Err(error) => found.is = Err(error),
            }
        }
        match &found.is {
            // The top of the volume is there on every volume.
            Ok(_) if found.path == path::ROOT && found.missing.is_none() => continue,
            Ok(_) if found.path == path::ROOT => {}
            Ok(is) if is.is_dir => plan.folders += 1,
            Ok(is) => {
                plan.files += 1;
                plan.bytes = plan.bytes.saturating_add(is.size);
            }
            Err(_) => {}
        }
        plan.found.push(found);
    }
    Ok(plan)
}
