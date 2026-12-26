//! The files that the user gives a program while it runs.
//!
//! Whoever points at a file for a program gives him that file: the program may use it from then on,
//! until it ends, whatever else it may or may not do (`duffos_guard::grants`). These are the ways:
//!
//! | The user | gives when | |
//! |---|---|---|
//! | names a file behind the name of the program, or opens it with the program | it starts | [`name_at_start`] |
//! | lets files go over a window of it | the program reads which those are | [`hand_over`] |
//! | copies or cuts files and pastes them in a window of it | the same | [`hand_over`] |
//! | chooses a file in the panel of the system | he has chosen | [`choose`] |
//!
//! A folder is given with all that is in it. A name in a folder that is there, but which nothing has
//! yet, is given as well: the program may make a file of that name, or a folder and what is to be in it, and nothing
//! beside it.
//!
//! # Who gives
//!
//! In front of a program that does what the user wants sits the user, so it is he who gives, and he can
//! give what such a program may use itself. Any other program can hand on what it has itself. What it has by a
//! permission it hands on by that permission: the file goes from the one who got it when the
//! permission goes from the one who gave it. If it could keep such a file, a program would only
//! have to start itself with the names of all files behind it to be free of what the user says later.
//!
//! What the system starts by itself is given nothing: a program chooses what is behind the notices that it
//! shows, and nobody has pointed at that.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_abi::Error;
use duffos_fs::access::Want;
use duffos_fs::words::HOLDS_SUCH_A_FILE;
use duffos_fs::{FsError, path};
use duffos_guard::asks::{Asks, Rights};
use duffos_guard::grants::{self, Grant, Is};
use duffos_guard::rules::{self, Asker, Need};
use duffos_guard::view::View;

use super::standing::Holders;
use super::{Judge, look, with_files};
use crate::klog::{log_info, log_warn};
use crate::room::{self, NoMemory};
use crate::user::telling::About;
use crate::user::{Named, Process};
use crate::users;

/// So many files a program keeps. Every one of them costs a little at everything the program does with
/// files; the first ones go when there are more.
const MOST_FILES: usize = 1024;

/// A file, or a folder with what is in it, that a program was given.
#[derive(Clone)]
pub struct FileGiven {
    /// How the path is shown: when the home folder moves, the file goes with it.
    shown: String,
    tree: bool,
    write: bool,
    /// Whose permission it rests on: that of the program that has handed it on, as long as that one has it.
    /// `None` if the user has given it, or a program that was given it by the user.
    while_allowed: Option<Arc<Holders>>,
}

impl FileGiven {
    fn new(view: &View, grant: &Grant, while_allowed: Option<Arc<Holders>>) -> Self {
        Self { shown: view.to_shown(&grant.path), tree: grant.tree, write: grant.write, while_allowed }
    }

    /// What it comes to at this moment.
    pub(super) fn grant(&self, view: &View) -> Option<Grant> {
        let path = view.to_disk(&self.shown);
        let Some(giver) = &self.while_allowed else {
            return Some(Grant { path, tree: self.tree, write: self.write });
        };
        let asker = Asker { rights: giver.rights(), elevated: false, view, grants: &[] };
        let grant = Grant::by(&asker, &path, self.tree)?;
        Some(Grant { write: grant.write && self.write, ..grant })
    }

    /// The same as it is shown.
    fn as_shown(&self) -> Grant {
        Grant { path: self.shown.clone(), tree: self.tree, write: self.write }
    }

    /// The program that has it has made a folder at `path`, a shown path: if that is this one, what is in it
    /// belongs to it from now on.
    pub(super) fn is_folder_now(&mut self, path: &str) {
        self.tree |= self.write && self.as_shown().is_for(path);
    }

    /// Whether whoever has this one need not have `other` as well.
    fn holds(&self, other: &Self) -> bool {
        let rests_on_as_much = match (&self.while_allowed, &other.while_allowed) {
            (None, _) => true,
            (Some(one), Some(another)) => Arc::ptr_eq(one, another),
            (Some(_), None) => false,
        };
        rests_on_as_much && self.as_shown().holds(&other.as_shown())
    }
}

/// Enters `more` among the files that a program was given. Returns those that are new to it. Without memory for
/// them it is given none.
pub(super) fn enter(files: &mut Vec<FileGiven>, more: Vec<FileGiven>) -> Result<Vec<FileGiven>, NoMemory> {
    let mut new = room::list(more.len())?;
    files.try_reserve(more.len())?;
    for file in more {
        if !files.iter().any(|held| held.holds(&file)) {
            files.retain(|held| !file.holds(held));
            files.push(file.clone());
            new.push(file);
        }
    }
    let too_many = files.len().saturating_sub(MOST_FILES);
    files.drain(..too_many);
    Ok(new)
}

/// What a program can hand on of the file at `path`, a disk path: what it may do with it itself. If it can do
/// it in several ways, the one that lets others do the most, and of those one that needs no permission.
fn hand_on(judge: &Judge<'_>, path: &str, tree: bool) -> Result<Option<FileGiven>, NoMemory> {
    if judge.rights.system {
        return Ok(Grant::by(&judge.asker(), path, tree).map(|grant| FileGiven::new(judge.view, &grant, None)));
    }
    let standing = judge.process.standing();
    let nothing = Rights { system: false, may: Asks::NONE, unasked: Asks::NONE };
    let by_grant = |grant: &Grant| {
        let grants = core::slice::from_ref(grant);
        Grant::by(&Asker { rights: nothing, elevated: false, view: judge.view, grants }, path, tree)
    };
    let own = standing.own_files(judge.process, judge.view);
    let own = own.iter().filter_map(by_grant).map(|grant| (grant, None));
    let given = standing.files_given()?;
    let given = given.iter().filter_map(|file| Some((by_grant(&file.grant(judge.view)?)?, file.while_allowed.clone())));
    let allowed = Asker { grants: &[], ..judge.asker() };
    let allowed = Grant::by(&allowed, path, tree).map(|grant| (grant, Some(standing.holders().clone())));
    let mut best: Option<(Grant, Option<Arc<Holders>>)> = None;
    for (grant, while_allowed) in own.chain(given).chain(allowed) {
        let worth = |write: bool, rests: bool| (write, !rests);
        let is_better = best.as_ref().is_none_or(|(before, rests)| {
            worth(grant.write, while_allowed.is_some()) > worth(before.write, rests.is_some())
        });
        if is_better {
            best = Some((grant, while_allowed));
        }
    }
    Ok(best.map(|(grant, while_allowed)| FileGiven::new(judge.view, &grant, while_allowed)))
}

/// What a program can hand on of the files that `words` mean, seen from `folder`, a shown path. Words that
/// mean no file are left out, as is what every program may do anyway.
fn meant<'a>(
    judge: &Judge<'_>,
    folder: &str,
    words: impl Iterator<Item = &'a str>,
    new_ones: bool,
) -> Result<Vec<FileGiven>, NoMemory> {
    let mut found = Vec::new();
    for word in words {
        if found.len() == MOST_FILES || judge.process.is_killed() {
            break;
        }
        // What the volume cannot tell nobody has pointed at.
        let Ok(Some(named)) = grants::named(judge.view, folder, word, look) else {
            continue;
        };
        if named.is == Is::New && !new_ones {
            continue;
        }
        // Nor can anybody give what the volume keeps from him.
        if [Want::Read, Want::Write].iter().all(|want| judge.may(&named.path, &[*want]).is_err()) {
            continue;
        }
        let opens = |file: &FileGiven| file.grant(judge.view).is_some_and(|grant| grant.opens_something(judge.view));
        if let Some(file) = hand_on(judge, &named.path, named.is == Is::Folder)?.filter(opens) {
            room::push(&mut found, file)?;
        }
    }
    Ok(found)
}

/// Writes to the log which files a program was given.
fn tell(to: &Process, new: &[FileGiven], how: &str) {
    let Some(first) = new.first() else {
        return;
    };
    let others = match new.len() - 1 {
        0 => String::new(),
        others => alloc::format!(" and {others} more"),
    };
    let what = if first.tree { ", a folder with all that is in it" } else { "" };
    let (name, id) = (to.name(), to.id());
    log_info!("Given to {name} (program {id}): {}{others} ({how}{what})", users::in_log(&first.shown));
}

/// Gives a program that is about to run the files that are named behind its name: `arguments` are its
/// words, each ended by a zero byte, `folder` is the one it starts in, a shown path, and `starter` the program that
/// starts it.
pub fn name_at_start(to: &Process, starter: &Process, folder: &str, arguments: &[u8]) {
    let standing = to.standing();
    if standing.is_free() {
        return;
    }
    // A word that is no text means no file.
    let words = || arguments.split(|byte| *byte == 0).filter_map(|word| core::str::from_utf8(word).ok());
    let files = users::with_view(&|| starter.is_killed(), |view| {
        Ok(meant(&Judge::new(starter, view)?, folder, words(), true)?)
    });
    let new = match files {
        Err(FsError::NoMemory) => Err(NoMemory),
        // Whoever has started it is ending.
        Err(_) => return,
        Ok(files) => standing.give(files),
    };
    match new {
        Ok(mut new) => {
            // Nobody is told that a word could be the name of a file that there is not yet: most words could.
            new.retain(|file| users::on_disk(&file.shown, crate::fs::metadata).is_ok());
            // For this the user has pointed at nothing: a program can do it in a loop.
            if !new.is_empty() {
                to.tells(About::Files, || tell(to, &new, "it was named when the program was started"));
            }
        }
        Err(NoMemory) => to.tells(About::Files, || {
            log_warn!(
                "{} (program {}) — it is not given the files that are named behind its name: {}",
                to.name(),
                to.id(),
                FsError::NoMemory
            );
        }),
    }
}

/// What goes with files that lie on the clipboard, or that are carried from one window to another: who
/// has put them there.
#[derive(Clone, Default)]
pub enum HandedOn {
    /// A program that does what the user wants. What he can give is found out when somebody gets the files.
    #[default]
    ByTheUser,
    /// Another program, which can give these.
    By(Arc<Vec<FileGiven>>),
}

/// Fails unless the program may hand on the files at `paths`, each ended by a zero byte: whoever gets
/// them does with them what the user may, and not what this program may. `need` is what may be done with
/// them. Answers what is to be kept beside the paths.
///
/// Each has to begin at the root. Another one means one file here and a different one there, where it is
/// read from the folder in which that program is.
pub fn may_hand_on(process: &Process, paths: &str, need: Need) -> Result<HandedOn, Error> {
    if process.is_system() {
        return Ok(HandedOn::ByTheUser);
    }
    let mut files = Vec::new();
    for path in paths.split('\0').filter(|path| !path.is_empty()) {
        // There can be very many of them.
        if process.is_killed() {
            return Err(Error::Interrupted);
        }
        if !path.starts_with(path::SEPARATOR) {
            return Err(Error::InvalidName);
        }
        let named = Named::from(path::ROOT, path)?;
        with_files(process, |judge| {
            judge.handed_on(&named, need)?;
            for file in meant(judge, path::ROOT, core::iter::once(named.shown()), false)? {
                // As many as whoever gets them can keep.
                if files.len() < MOST_FILES {
                    room::push(&mut files, file)?;
                }
            }
            Ok(())
        })?;
    }
    Ok(HandedOn::By(Arc::new(files)))
}

/// Gives a program the files at `paths`, each ended by a zero byte, which the user has let go over a window
/// of it or has pasted there: `how` says which, for the log. `by` was kept beside them. Fails if there is no
/// memory for them: then it has not got them, and may ask for them again.
pub fn hand_over(to: &Process, paths: &str, by: &HandedOn, how: &str) -> Result<(), Error> {
    let standing = to.standing();
    if standing.is_free() {
        return Ok(());
    }
    let files = match by {
        HandedOn::By(files) => room::gather(files.iter().cloned()).map_err(FsError::from),
        HandedOn::ByTheUser => users::with_view(&|| to.is_killed(), |view| {
            let judge = Judge::of_the_user(to, view);
            Ok(meant(&judge, path::ROOT, paths.split('\0'), false)?)
        }),
    };
    let new = match files {
        Err(FsError::NoMemory) => Err(NoMemory),
        // The program is ending.
        Err(_) => return Ok(()),
        Ok(files) => standing.give(files),
    };
    tell(to, &new.map_err(|NoMemory| Error::NoMemory)?, how);
    Ok(())
}

/// What the user is to choose in the panel of the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// A file that is there.
    File,
    /// A folder.
    Folder,
    /// The name for a file, which may be there or not.
    Name,
}

/// Gives a program the file that the user has chosen for it in the panel of the system. `chooser` is the
/// program that shows the panel. The error says why that cannot be the one, for the panel to show.
pub fn choose(to: &Process, chooser: &Process, named: &Named, wanted: Wanted) -> Result<(), Error> {
    let file = with_files(chooser, |judge| {
        let path = judge.file(named, if wanted == Wanted::Name { Need::Write } else { Need::Read })?;
        match (look(&path)?, wanted) {
            (Some(found), Wanted::File | Wanted::Name) if found.is_dir => return Err(FsError::IsAFolder),
            (Some(found), Wanted::Folder) if !found.is_dir => return Err(FsError::NotAFolder),
            (None, Wanted::Name) if look(path::parent(&path))?.is_some_and(|parent| parent.is_dir) => {}
            (None, _) => return Err(FsError::NotFound),
            _ => {}
        }
        // What the volume does not let the user do he cannot have done by a program either.
        judge.may(&path, &[if wanted == Wanted::Name { Want::Write } else { Want::Read }])?;
        hand_on(judge, &path, wanted == Wanted::Folder)?.ok_or_else(|| {
            if rules::holds_volumes(&path) { FsError::RootFolder } else { FsError::NotAllowed(HOLDS_SUCH_A_FILE) }
        })
    })?;
    // One that does what the user wants has no need of it.
    if !to.standing().is_free() {
        let new = to.standing().give(Vec::from([file])).map_err(|NoMemory| Error::NoMemory)?;
        tell(to, &new, "it was chosen for the program");
    }
    Ok(())
}
