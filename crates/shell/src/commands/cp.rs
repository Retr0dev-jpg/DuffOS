//! `cp`: copies files and folders.
//!
//! How a file is copied, and a folder with everything in it, is what the File
//! Explorer does (`duffos-explorer`). What is here is what the words of the
//! command mean, and what becomes of files that are there already: the copy
//! is made beside such a file and then takes its place, so that there is
//! always a whole one, whatever comes in between.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use duffos_explorer::ops::{self, Halt, LeftOut, UNFINISHED};
use duffos_explorer::Files;
use duffos_fs::{Access, FsError, Listing, Metadata, WriteMode, path};
use duffos_lang::{Plain, Word, said, t, tf};

use super::rm::has_no_name;
use super::{Command, More, ended, stored_path};
use crate::Shell;
use crate::options::{Options, Told, failed, wrong};
use crate::output::{NotAll, Output};

pub(super) const CP: Command = Command {
    name: "cp",
    arguments: t!("[-rinv] <path>... <to>"),
    summary: t!("copy files (-r: also folders, with what is in them)"),
    more: &[
        More::Text(t!(
            "If the last path is a folder, the copies go into it. A file that is there already is replaced."
        )),
        More::Option("-r", t!("copy folders too; what is in one that is there already is added to it")),
        More::Option("-i", t!("ask before a file is replaced")),
        More::Option("-n", t!("replace none")),
        More::Option("-v", t!("print what is copied")),
    ],
    run: |shell, arguments, output| ended(cp(shell, arguments, output)),
};

/// What becomes of a file that is in the way.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Replace {
    Yes,
    Ask,
    No,
}

/// What `cp` and `mv` were asked for.
pub(super) struct Wish<'a> {
    pub sources: Vec<&'a str>,
    pub to: Destination<'a>,
    pub replace: Replace,
    pub verbose: bool,
    pub recursive: bool,
}

/// Where things go.
pub(super) struct Destination<'a> {
    shown: &'a str,
    /// Normalized absolute path, as far as it is there as it is stored.
    path: String,
    /// The last name in it as it was typed.
    name: String,
    /// It is a folder, and the things go into it.
    is_folder: bool,
    /// What went there already, in small letters.
    taken: BTreeSet<String>,
}

/// One thing that is to go somewhere.
pub(super) struct Way {
    /// Normalized absolute paths, the first one as it is stored.
    pub from: String,
    pub to: String,
    pub to_shown: String,
    pub is_folder: bool,
    /// What there is at `to`, and whether it is this very thing.
    pub there: Option<Metadata>,
    pub is_the_same: bool,
}

/// Reads the words behind `cp` and `mv`.
pub(super) fn read_wish<'a>(
    shell: &Shell,
    arguments: &'a [String],
    known: &'static str,
    output: &mut Output<'_>,
) -> Result<Wish<'a>, Told> {
    let mut options = Options::new(arguments, known);
    let (mut replace, mut verbose, mut recursive) = (Replace::Yes, false, false);
    while let Some((letter, _)) = options.next(output)? {
        match letter {
            'i' => replace = Replace::Ask,
            'n' => replace = Replace::No,
            'f' => replace = Replace::Yes,
            'v' => verbose = true,
            _ => recursive = true,
        }
    }
    let mut sources = options.words;
    let Some(to) = sources.pop() else {
        return Err(wrong(output, &Word(t!("missing path"))));
    };
    if sources.is_empty() {
        return Err(wrong(output, &said!("missing the path that \"{to}\" is to go to", to = Plain(to))));
    }
    let path = shell.resolve(to).map_err(|error| failed(output, to, &error))?;
    let name = String::from(path::file_name(&path).unwrap_or_default());
    // Only as they are stored do two paths say whether one of the things is
    // in the other.
    let (path, is_folder) = match stored_path(output.env(), &path) {
        Ok((path, true)) => (path, true),
        Ok((_, false)) if sources.len() == 1 && !to.ends_with(path::SEPARATOR) => (path, false),
        Ok(_) => return Err(failed(output, to, &FsError::NotAFolder)),
        Err(FsError::NotFound) if sources.len() == 1 => match stored_path(output.env(), path::parent(&path)) {
            Ok((folder, true)) => (path::join(&folder, &name), false),
            // Otherwise it would seem as if what is to go there was missing.
            Ok(_) => return Err(failed(output, to, &FsError::NotAFolder)),
            Err(error) => return Err(failed(output, to, &error)),
        },
        Err(error) => return Err(failed(output, to, &error)),
    };
    Ok(Wish {
        sources,
        to: Destination {
            shown: to,
            path,
            name,
            is_folder,
            taken: BTreeSet::new(),
        },
        replace,
        verbose,
        recursive,
    })
}

impl Destination<'_> {
    /// Finds out where a thing comes from and where it goes. If that leads
    /// nowhere, it has been told why.
    pub fn way(&self, shell: &Shell, shown: &str, output: &mut Output<'_>) -> Result<Way, Told> {
        let found = shell.resolve(shown).and_then(|path| stored_path(output.env(), &path));
        let (from, is_folder) = found.map_err(|error| failed(output, shown, &error))?;
        // "folder/." is what is in the folder.
        let only_inside = has_no_name(shown);
        let (to, to_shown) = match path::file_name(&from) {
            // A folder does not go into itself: it gets another name, in which
            // some letters are large that were small.
            Some(_) if is_folder && self.path == from => (path::join(path::parent(&from), &self.name), self.shown.into()),
            Some(name) if self.is_folder && !only_inside => (path::join(&self.path, name), path::join(self.shown, name)),
            _ => (self.path.clone(), self.shown.into()),
        };
        // Both ways to write a path say that it is a folder.
        let is_meant_as_folder = has_no_name(self.shown) || self.shown.ends_with(path::SEPARATOR) && !is_folder;
        if !self.is_folder && is_meant_as_folder {
            return Err(failed(output, self.shown, &FsError::NotFound));
        }
        let there = match output.env().metadata(&to) {
            Ok(entry) => Some(entry),
            Err(FsError::NotFound) => None,
            Err(error) => return Err(failed(output, &to_shown, &error)),
        };
        let is_the_same = there.is_some() && stored_path(output.env(), &to).is_ok_and(|(path, _)| path == from);
        Ok(Way {
            from,
            to,
            to_shown,
            is_folder,
            there,
            is_the_same,
        })
    }
}

impl Wish<'_> {
    /// Refuses the second of two things with one name: it would take the
    /// place of the first, which nobody can have meant.
    pub fn refuse_second(&self, way: &Way, shown: &str, output: &mut Output<'_>) -> Result<(), Told> {
        if self.replace == Replace::No || !self.to.taken.contains(&way.to.to_lowercase()) {
            return Ok(());
        }
        Err(failed(output, shown, &said!("something else has just become {path}", path = Plain(&way.to_shown))))
    }

    /// Remembers what has got to its place.
    pub fn done(&mut self, way: &Way) {
        self.to.taken.insert(way.to.to_lowercase());
    }
}

/// Whether a file may take the place of the one that is there.
pub(super) fn may_replace(replace: Replace, to: &str, output: &mut Output<'_>) -> bool {
    match replace {
        Replace::Yes => true,
        Replace::No => false,
        Replace::Ask => output.ask(&tf!("replace \"{path}\"?", path = to)),
    }
}

/// Says why something did not get to `to`. That it was stopped needs no
/// words.
pub(super) fn tell(shown: &str, to: &str, halt: Halt, output: &mut Output<'_>) -> Told {
    match halt {
        Halt::Error(FsError::InvalidName) => output.error(to, &FsError::InvalidName),
        Halt::Error(FsError::IntoItself) => output.error(shown, &Word(t!("a folder cannot be copied into itself"))),
        Halt::Error(error) => output.error(shown, &error),
        Halt::Stopped => {}
    }
    Told
}

/// The files of the system for what the File Explorer does with them. The
/// second one is asked whether to go on.
pub(super) struct Through<'a, 'b, 'c>(pub &'a RefCell<&'b mut Output<'c>>);

impl Files for Through<'_, '_, '_> {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        self.0.borrow_mut().env().list(path)
    }

    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        self.0.borrow_mut().env().list_readable(path)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        self.0.borrow_mut().env().metadata(path)
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        self.0.borrow_mut().env().read_at(path, offset, buffer)
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        self.0.borrow_mut().env().write(path, data, mode)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        self.0.borrow_mut().env().create_dir(path)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        self.0.borrow_mut().env().remove(path)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.0.borrow_mut().env().rename(from, to)
    }

    fn sync(&mut self, path: &str) -> Result<(), FsError> {
        self.0.borrow_mut().env().sync(path)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.0.borrow_mut().env().replace(from, to)
    }

    fn access(&mut self, path: &str) -> Result<Access, FsError> {
        self.0.borrow_mut().env().access(path)
    }

    fn set_access(&mut self, path: &str, owner: Option<u32>, mode: Option<u16>) -> Result<(), FsError> {
        self.0.borrow_mut().env().set_access(path, owner, mode)
    }
}

/// Says of each thing that could not be read what it is and why. `shown` is what was typed for
/// the thing at `from` that they are in.
pub(super) fn tell_of_unread(left_out: &LeftOut, from: &str, shown: &str, output: &mut Output<'_>) {
    for thing in left_out.first() {
        let inside = thing.path.strip_prefix(from).unwrap_or_default().trim_start_matches(path::SEPARATOR);
        let subject = if inside.is_empty() { shown.into() } else { path::join(shown, inside) };
        if thing.is_folder {
            output.error(&subject, &NotAll(thing.why));
        } else {
            output.error(&subject, &thing.why);
        }
    }
    match left_out.count() - left_out.first().len() {
        0 => {}
        more => output.error(shown, &said!("{count} more things in it cannot be read", count = Plain(more))),
    }
}

/// Copies a thing to a place where there is nothing. What is not whole in the
/// end is taken away again. What cannot be read is told, and left out: returns
/// whether there is a copy.
fn copy_new(from: &str, to: &str, shown: &str, output: &mut Output<'_>) -> Result<bool, Halt> {
    let mut left_out = LeftOut::default();
    let copied = {
        let output = RefCell::new(&mut *output);
        let files = &mut Through(&output);
        ops::copy(files, from, to, &mut left_out, &mut || !output.borrow_mut().stopped()).inspect_err(|_| {
            // A folder that cannot be copied into itself has not begun.
            if ops::exists(files, to) {
                let _ = ops::remove(files, to, &mut || true);
            }
        })
    };
    tell_of_unread(&left_out, from, shown, output);
    copied
}

/// Copies a file over another one. If it cannot be read the other one stays.
fn copy_over(from: &str, to: &str, shown: &str, output: &mut Output<'_>) -> Result<bool, Halt> {
    let beside = ops::free_path(&mut Through(&RefCell::new(&mut *output)), &path::join(path::parent(to), UNFINISHED))?;
    if !copy_new(from, &beside, shown, output)? {
        return Ok(false);
    }
    output.env().replace(&beside, to).map(|()| true).map_err(|error| {
        let _ = output.env().remove(&beside);
        Halt::Error(error)
    })
}

fn cp(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut wish = read_wish(shell, arguments, "rRinfv", output)?;
    for shown in core::mem::take(&mut wish.sources) {
        if output.stopped() {
            break;
        }
        // What is wrong with one is no reason to leave out the others.
        let _ = copy(shell, shown, &mut wish, output);
    }
    Ok(())
}

fn copy(shell: &Shell, shown: &str, wish: &mut Wish<'_>, output: &mut Output<'_>) -> Result<(), Told> {
    let way = wish.to.way(shell, shown, output)?;
    if way.is_folder && !wish.recursive {
        return Err(failed(output, shown, &Word(t!("is a folder (-r copies it with everything in it)"))));
    }
    if way.is_the_same && wish.replace == Replace::No {
        return Ok(());
    }
    if way.is_the_same {
        return Err(failed(output, shown, &Word(t!("a copy of it cannot have the same name"))));
    }
    // Two folders with one name become one. What is in the second one takes
    // the place of what is in the first: whoever writes "cp -r all/. mine/. to"
    // means just that.
    if way.is_folder && way.there.is_some() {
        add_to_folder(&way, shown, wish, output)?;
    } else {
        wish.refuse_second(&way, shown, output)?;
        if !copy_one(&way.from, &way.to, &way.to_shown, way.there.as_ref(), wish, output, shown)? {
            return Ok(());
        }
    }
    wish.done(&way);
    Ok(())
}

/// Copies a file, or a folder to a place where there is none. Tells whether
/// it did: the file that is there may be one to keep.
fn copy_one(
    from: &str,
    to: &str,
    to_shown: &str,
    there: Option<&Metadata>,
    wish: &Wish<'_>,
    output: &mut Output<'_>,
    shown: &str,
) -> Result<bool, Told> {
    let copied = match there {
        None => copy_new(from, to, shown, output),
        Some(entry) if entry.is_dir => return Err(failed(output, to_shown, &FsError::IsAFolder)),
        Some(_) if !may_replace(wish.replace, to_shown, output) => return Ok(false),
        Some(_) => copy_over(from, to, shown, output),
    };
    let is_copied = copied.map_err(|halt| tell(shown, to_shown, halt, output))?;
    if is_copied && wish.verbose {
        output.text(&format!("{shown} -> {to_shown}\n"));
    }
    Ok(is_copied)
}

/// Copies what is in a folder into one that is there already, and what is in
/// the folders in it that are on both sides. What does not work with one
/// thing is no reason to leave out the others.
fn add_to_folder(way: &Way, shown: &str, wish: &Wish<'_>, output: &mut Output<'_>) -> Result<(), Told> {
    if !way.there.as_ref().is_some_and(|entry| entry.is_dir) {
        return Err(failed(output, &way.to_shown, &FsError::NotAFolder));
    }
    if way.to.strip_prefix(&*way.from).is_some_and(|rest| rest.starts_with(path::SEPARATOR)) || way.from == path::ROOT {
        return Err(tell(shown, &way.to_shown, FsError::IntoItself.into(), output));
    }
    let mut pending = alloc::vec![String::new()];
    while let Some(inside) = pending.pop() {
        let at = |folder: &str, name: &str| if name.is_empty() { String::from(folder) } else { path::join(folder, name) };
        let shown_folder = at(shown, &inside);
        let Listing { entries, missing } = match output.env().list_readable(&at(&way.from, &inside)) {
            Ok(listing) => listing,
            Err(error) => {
                output.error(&shown_folder, &error);
                continue;
            }
        };
        if let Some(why) = missing {
            output.error(&shown_folder, &NotAll(why));
        }
        for entry in entries {
            if output.stopped() {
                return Ok(());
            }
            let inside = if inside.is_empty() { entry.name } else { path::join(&inside, &entry.name) };
            let (to, to_shown) = (path::join(&way.to, &inside), path::join(&way.to_shown, &inside));
            let there = match output.env().metadata(&to) {
                Ok(there) if there.is_dir && entry.is_dir => {
                    pending.push(inside);
                    continue;
                }
                Ok(_) if entry.is_dir => {
                    output.error(&to_shown, &FsError::NotAFolder);
                    continue;
                }
                Ok(there) => Some(there),
                Err(FsError::NotFound) => None,
                Err(error) => {
                    output.error(&to_shown, &error);
                    continue;
                }
            };
            let shown = path::join(shown, &inside);
            let _ = copy_one(&path::join(&way.from, &inside), &to, &to_shown, there.as_ref(), wish, output, &shown);
        }
    }
    Ok(())
}
