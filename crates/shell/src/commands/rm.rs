//! `rm`: removes files and folders, with `-r` whole trees of them.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::{FsError, path};

use super::{Command, LINES_PER_CHECK, ended, stored_path};
use crate::Shell;
use crate::options::{Options, Told, wrong};
use crate::output::Output;
use crate::walk::{MAX_DEPTH, TOO_DEEP};

pub(super) const RM: Command = Command {
    name: "rm",
    arguments: "[-rf] <path>...",
    summary: "remove files and empty folders (-r: also non-empty ones)
  -r  remove folders with everything in them; at the prompt you are asked
      whether you mean it
  -f  do not ask, and say nothing about what is not there, or if there is
      nothing to remove
  What is removed is gone: it does not come to the Recycle Bin.",
    run: |shell, arguments, output| ended(rm(shell, arguments, output)),
};

/// Why something was not removed.
pub(super) enum RemoveError {
    Fs(FsError),
    CurrentFolder,
    /// The path ends in `.` or `..`.
    NoName,
    ContainsCurrentFolder,
    TooDeep,
}

impl fmt::Display for RemoveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RemoveError::Fs(error) => error.fmt(f),
            RemoveError::CurrentFolder => f.write_str("is the current folder"),
            RemoveError::ContainsCurrentFolder => f.write_str("contains the current folder"),
            RemoveError::NoName => f.write_str("it has to be called by its name"),
            RemoveError::TooDeep => f.write_str(TOO_DEEP),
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

/// Why a folder has to stay, if that is so: every relative path depends on
/// the current one.
pub(super) fn must_stay(shell: &Shell, path: &str) -> Option<RemoveError> {
    let rest = shell.cwd.strip_prefix(path)?;
    if path == path::ROOT {
        Some(FsError::RootFolder.into())
    } else if rest.is_empty() {
        Some(RemoveError::CurrentFolder)
    } else {
        rest.starts_with(path::SEPARATOR).then_some(RemoveError::ContainsCurrentFolder)
    }
}

/// Whether a path ends in `.` or `..`. `rm -r $folder/..` is seldom what
/// somebody has meant.
pub(super) fn has_no_name(shown: &str) -> bool {
    matches!(shown.rsplit(path::SEPARATOR).next(), Some("." | ".."))
}

/// How things are removed.
struct Way {
    recursive: bool,
    /// Without a question.
    force: bool,
}

/// Removes what the argument `shown` names.
fn remove(shell: &Shell, output: &mut Output<'_>, shown: &str, way: &Way) -> Result<(), RemoveFailure> {
    let fail = |error: RemoveError| (String::from(shown), error);
    let path = shell.resolve(shown).map_err(|error| fail(error.into()))?;
    if path == path::ROOT {
        return Err(fail(FsError::RootFolder.into()));
    }
    let (path, is_dir) = match stored_path(output.env(), &path) {
        Err(FsError::NotFound | FsError::NotAFolder) if way.force => return Ok(()),
        found => found.map_err(|error| fail(error.into()))?,
    };
    if is_dir {
        if let Some(why) = must_stay(shell, &path) {
            return Err(fail(why));
        }
        if has_no_name(shown) {
            return Err(fail(RemoveError::NoName));
        }
        if way.recursive {
            let asks = !way.force && output.can_ask();
            let is_empty = asks && output.env().list(&path).is_ok_and(|entries| entries.is_empty());
            if asks && !is_empty && !output.ask(format_args!("remove \"{shown}\" with everything in it?")) {
                return Ok(());
            }
            return remove_tree(output, &path);
        }
    }
    output.env().remove(&path).map_err(|error| fail(error.into()))
}

fn rm(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    // A name that begins with "-" can be given as "./-name".
    let mut options = Options::new(arguments, "rRf");
    let mut way = Way {
        recursive: false,
        force: false,
    };
    while let Some((letter, _)) = options.next(output)? {
        match letter {
            'f' => way.force = true,
            _ => way.recursive = true,
        }
    }
    // A script can have a list of files that is empty: with -f that is not
    // worth a word either.
    if options.words.is_empty() && !way.force {
        return Err(wrong(output, "missing path"));
    }
    for target in options.words {
        if output.stopped() {
            break;
        }
        if let Err((subject, error)) = remove(shell, output, target, &way) {
            output.error(&subject, error);
        }
    }
    Ok(())
}
