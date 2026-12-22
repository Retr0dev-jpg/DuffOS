//! `rm`: removes files and folders, with `-r` whole trees of them.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::{FsError, path};

use super::{Command, LINES_PER_CHECK, stored_path};
use crate::output::Output;
use crate::{Outcome, Shell};

/// `rm -r` gives up on folders nested deeper than this many levels. Sound
/// volumes never get there; a damaged one whose folders form a circle would
/// otherwise keep the command busy forever.
const MAX_DEPTH: usize = 64;

pub(super) const RM: Command = Command {
    name: "rm",
    arguments: "[-r] <path>...",
    summary: "remove files and empty folders (-r: also non-empty ones)",
    run: rm,
};

/// Why `rm` did not remove something.
enum RemoveError {
    Fs(FsError),
    CurrentFolder,
    ContainsCurrentFolder,
    TooDeep,
}

impl fmt::Display for RemoveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RemoveError::Fs(error) => error.fmt(f),
            RemoveError::CurrentFolder => f.write_str("is the current folder"),
            RemoveError::ContainsCurrentFolder => f.write_str("contains the current folder"),
            RemoveError::TooDeep => f.write_str("folders are nested too deeply"),
        }
    }
}

impl From<FsError> for RemoveError {
    fn from(error: FsError) -> Self {
        RemoveError::Fs(error)
    }
}

/// A failed removal: the path it failed on, and why.
type RemoveFailure = (String, RemoveError);

/// Removes the folder `root` with everything inside it.
fn remove_tree(output: &mut Output<'_>, root: &str) -> Result<(), RemoveFailure> {
    // The folders still to deal with. A folder is visited twice: first its
    // files are removed and its subfolders are put on top of it; when it
    // comes up again (marked `true`), it is empty and is removed itself.
    let mut pending: Vec<(String, bool)> = vec![(root.into(), false)];
    while let Some((folder, emptied)) = pending.pop() {
        if output.stopped() {
            return Ok(());
        }
        if emptied {
            if let Err(error) = output.env().remove(&folder) {
                return Err((folder, error.into()));
            }
            continue;
        }
        if path::components(&folder).count() > MAX_DEPTH {
            return Err((folder, RemoveError::TooDeep));
        }
        let entries = match output.env().list(&folder) {
            Ok(entries) => entries,
            Err(error) => return Err((folder, error.into())),
        };
        pending.push((folder.clone(), true));
        for (index, entry) in entries.iter().enumerate() {
            let child = path::join(&folder, &entry.name);
            if entry.is_dir {
                pending.push((child, false));
                continue;
            }
            if index % LINES_PER_CHECK == 0 && output.stopped() {
                return Ok(());
            }
            if let Err(error) = output.env().remove(&child) {
                return Err((child, error.into()));
            }
        }
    }
    Ok(())
}

/// Removes what the argument `shown` names.
fn remove(shell: &Shell, output: &mut Output<'_>, shown: &str, recursive: bool) -> Result<(), RemoveFailure> {
    let fail = |error: RemoveError| (String::from(shown), error);
    let path = shell.resolve(shown).map_err(|error| fail(error.into()))?;
    if path == path::ROOT {
        return Err(fail(FsError::RootFolder.into()));
    }
    let (path, is_dir) = stored_path(output.env(), &path).map_err(|error| fail(error.into()))?;
    if is_dir {
        // The current folder must stay: every relative path depends on it.
        if shell.cwd == path {
            return Err(fail(RemoveError::CurrentFolder));
        }
        if shell.cwd.strip_prefix(path.as_str()).is_some_and(|rest| rest.starts_with(path::SEPARATOR)) {
            return Err(fail(RemoveError::ContainsCurrentFolder));
        }
        if recursive {
            return remove_tree(output, &path);
        }
    }
    output.env().remove(&path).map_err(|error| fail(error.into()))
}

fn rm(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let mut recursive = false;
    let mut targets = Vec::new();
    for argument in arguments {
        match argument.as_str() {
            "-r" => recursive = true,
            // A name that starts with "-" can be given as "./-name".
            option if option.len() > 1 && option.starts_with('-') => {
                output.usage_error(format_args!("unknown option {option}"));
                return Outcome::Continue;
            }
            _ => targets.push(argument.as_str()),
        }
    }
    if targets.is_empty() {
        output.usage_error("missing path");
        return Outcome::Continue;
    }
    for target in targets {
        if output.stopped() {
            break;
        }
        if let Err((subject, error)) = remove(shell, output, target, recursive) {
            output.error(&subject, error);
        }
    }
    Outcome::Continue
}
