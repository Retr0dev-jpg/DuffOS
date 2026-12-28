//! `rm`: removes files and folders, with `-r` whole trees of them.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::{FsError, path, words};
use duffos_lang::{Say, Speaker, Word, say, t, tf};

use super::{Command, More, LINES_PER_CHECK, ended, stored_path};
use crate::Shell;
use crate::options::{Options, Told, refused, wrong};
use crate::output::Output;
use crate::walk::{MAX_DEPTH, TOO_DEEP};

pub(super) const RM: Command = Command {
    name: "rm",
    arguments: t!("[-rf] <path>..."),
    summary: t!("remove files and empty folders (-r: also full ones)"),
    more: &[
        More::Option(
            "-r",
            t!("remove folders with everything in them; at the prompt you are asked whether you mean it"),
        ),
        More::Option(
            "-f",
            t!("do not ask, and say nothing about what is not there, or if there is nothing to remove"),
        ),
        More::Text(t!("What is removed is gone: it does not come to the Recycle Bin.")),
    ],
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

impl Say for RemoveError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            RemoveError::Fs(error) => error.say(to),
            RemoveError::CurrentFolder => say!(to, "is the current folder"),
            RemoveError::ContainsCurrentFolder => say!(to, "contains the current folder"),
            RemoveError::NoName => say!(to, "it has to be called by its name"),
            RemoveError::TooDeep => TOO_DEEP.say(to),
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
    // One that has to stay where it is says so while everything in it is still there. One that is
    // empty is gone with this.
    match output.env().remove(root) {
        Err(FsError::FolderNotEmpty) => {}
        answer => return answer.map_err(|error| (root.into(), error.into())),
    }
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
        // All that is on it would be gone before it turned out that a volume is no folder.
        if way.recursive && path::is_a_volume(&path) {
            return Err(fail(FsError::NotAllowed(words::FOLDER_OF_VOLUMES).into()));
        }
        if has_no_name(shown) {
            return Err(fail(RemoveError::NoName));
        }
        if way.recursive {
            let asks = !way.force && output.can_ask();
            let is_empty = asks && output.env().list(&path).is_ok_and(|entries| entries.is_empty());
            if asks && !is_empty && !output.ask(&tf!("remove \"{path}\" with everything in it?", path = shown)) {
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
        return Err(wrong(output, &Word(t!("missing path"))));
    }
    for target in options.words {
        if output.stopped() {
            break;
        }
        match remove(shell, output, target, &way) {
            Ok(()) => {}
            Err((subject, RemoveError::Fs(error))) => _ = refused(output, &subject, error),
            Err((subject, error)) => output.error(&subject, &error),
        }
    }
    Ok(())
}
