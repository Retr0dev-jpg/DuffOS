//! Which program may do what.
//!
//! The rules are in `duffos_guard::rules`, where they are tested one by one. Here is what
//! they are asked with: what the kernel knows of a program that wants something. Every call
//! that reaches a file, a key of the registry or anything that is not the user's alone comes
//! by here, and a refusal carries its reason ([`duffos_abi::call::ERROR_DETAIL`]).
//!
//! # As administrator
//!
//! Some things concern everybody who uses the computer: its users, its disks, its network,
//! the settings that hold for all, the files of the system and of others. A program of the
//! system may change them once an administrator has said so, with his password, and then until
//! it ends, or he is no administrator any more ([`elevate`]). Without accounts there is nobody to
//! be asked, and every program of the system may.
//!
//! A change to the users is asked about each time ([`allow_for_users`]): an administrator who
//! has allowed somebody another size of the screen has not made him one.
//!
//! # With a permission
//!
//! Any other program is held to what it asks for in its note and the user has allowed
//! ([`standing`]). Where a rule says that he has to be asked first, he is asked here, and then the rule
//! is asked again: nobody else has to know that there was a question. That can take as long as the
//! user likes, so whoever comes here holds no lock that somebody else needs meanwhile.
//!
//! For a file it goes like this ([`with_files`]): the call hands in what it wants to do, and gets a
//! [`Judge`], who knows whose files are shown at this moment. He turns the path that the program has named
//! ([`Named`]) into the one on the disk, if the program may use that. After a question everything is
//! done once more from the beginning, because by then the files may lie elsewhere. A file that is
//! opened goes this way once, for all that the program wants to do with it. What it has open is
//! its own from then on, whatever is allowed later ([`crate::user::files`]).
//!
//! What the user has pointed at for the program needs no permission ([`files`]).
//!
//! What the program may do is one question, and what the user may whom it works for is another: the
//! volume answers that one, if it keeps rights, for each file by itself. So whatever is done with a file for a
//! program is done with the [`Judge::files`] of whoever is signed in, and both have to say yes.

pub mod entrance;
pub mod files;
pub mod reach;
pub mod standing;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;

use duffos_abi::Error;
use duffos_abi::user::NEEDS_ADMINISTRATOR;
use duffos_fs::access::{Want, Who};
use duffos_fs::opened::Program;
use duffos_fs::{FsError, Metadata, path};
use duffos_guard::asks::{Asks, Rights, Word};
use duffos_guard::grants::{self, Grant};
use duffos_guard::panel::{Answer, Question, Verdict as Judged};
use duffos_guard::rules::{self, Asker, Handed, Need, Verdict};
use duffos_guard::users::{Kind, User};
use duffos_guard::view::View;
use duffos_lang::{Say, Speaker, shown, tr_name};

use crate::fs::{self, opened};
use crate::gui::desktop::guard;
use crate::klog::log_info;
use crate::room::NoMemory;
use crate::user::{Named, Process};
use crate::user::syscall::failed;
use crate::users::{self, Checked};

/// What the rules are asked with, for a program and whose files are shown at this moment.
pub struct Judge<'a> {
    process: &'a Process,
    /// Whose files these are.
    pub view: &'a View,
    rights: Rights,
    grants: Vec<Grant>,
    /// What the user has to be asked about before the program may go on.
    asks_first: Cell<Asks>,
    /// The file that was refused last, as it is shown.
    refused: Cell<Option<String>>,
    /// The program that has a file open with which something was to be done that cannot be done
    /// then, by its name.
    in_the_way: Cell<Option<String>>,
}

impl<'a> Judge<'a> {
    /// Fails if there is no memory for the files that the program was given: it can be given very many.
    fn new(process: &'a Process, view: &'a View) -> Result<Self, NoMemory> {
        let standing = process.standing();
        let (rights, grants) = (standing.rights(), standing.grants(process, view)?);
        let (asks_first, refused, in_the_way) = (Cell::new(Asks::NONE), Cell::new(None), Cell::new(None));
        Ok(Self { process, view, rights, grants, asks_first, refused, in_the_way })
    }

    /// One who knows what the user may do himself, with the programs of the system, where he gives
    /// `process` something.
    fn of_the_user(process: &'a Process, view: &'a View) -> Self {
        let rights = Rights::of_system(None);
        let (asks_first, refused, in_the_way) = (Cell::new(Asks::NONE), Cell::new(None), Cell::new(None));
        Self { process, view, rights, grants: Vec::new(), asks_first, refused, in_the_way }
    }

    fn asker(&self) -> Asker<'_> {
        Asker {
            rights: self.rights,
            elevated: elevated_by(self.process).is_some(),
            view: self.view,
            grants: &self.grants,
        }
    }

    /// What a rule has said about the file that is shown at `path`, for whoever goes on with it if it is
    /// yes.
    fn go_on(&self, verdict: Verdict, path: &str) -> Result<(), FsError> {
        let why = match verdict {
            Verdict::Yes => return Ok(()),
            Verdict::AskFirst(asks) => {
                self.asks_first.set(asks);
                ""
            }
            Verdict::No(why) => why,
        };
        self.refused.set(Some(String::from(path)));
        Err(FsError::NotAllowed(why))
    }

    /// The files as they are for whoever is signed in. What he is and is not let at the volume
    /// says, if it keeps rights, for each file by itself; [`Self::file`] goes by the program and by
    /// where a file is.
    pub fn files(&self) -> fs::Files<'_> {
        let who = Who {
            user: self.view.owner(),
            is_administrator: rules::administrator(&self.asker()) == Verdict::Yes,
            is_alone: !self.view.has_accounts(),
            home: self.view.home(),
            bin: self.view.bin(),
            refusal: if self.process.is_system() { NEEDS_ADMINISTRATOR } else { rules::ANOTHER_USER },
        };
        fs::Files::new(who, Program { number: self.process.id(), name: self.process.name() })
    }

    /// Fails if the volume does not let him do one of these things with the file at `path` on the
    /// disk. That there is no such file, or that it cannot be read, is for whoever uses it to find.
    fn may(&self, path: &str, wants: &[Want]) -> Result<(), FsError> {
        for want in wants {
            if let Err(refusal @ FsError::NotAllowed(_)) = self.files().ask(path, *want) {
                return Err(refusal);
            }
        }
        Ok(())
    }

    /// Where the file is on the disk that the program has named, and what it is really called
    /// there: if the program may do this with it.
    pub fn file(&self, named: &Named, need: Need) -> Result<String, FsError> {
        let (path, verdict) = rules::place(&self.asker(), path::ROOT, named.shown(), need, look)?;
        self.go_on(verdict, named.shown())?;
        Ok(path)
    }

    /// Where the file is that the program hands to another one, which does with it what the user
    /// may, and not what this program may: if it may do this with it itself.
    pub fn handed_on(&self, named: &Named, need: Need) -> Result<String, FsError> {
        let path = self.file(named, need)?;
        let wants: &[Want] = if need == Need::Read { &[Want::Read] } else { &[Want::Read, Want::Change] };
        self.may(&path, wants)?;
        Ok(path)
    }

    /// Where the file or folder is on the disk that the program has named, if it may say whose it
    /// is and who may do what with it.
    pub fn to_be_given(&self, named: &Named) -> Result<String, FsError> {
        let path = rules::resolve(self.view, &self.view.to_disk(named.shown()), look)?;
        if path == path::ROOT {
            return Err(FsError::RootFolder);
        }
        self.go_on(rules::rights(&self.asker(), &path), named.shown())?;
        Ok(path)
    }

    /// The same as [`Self::file`] for a file or a folder that is to be deleted.
    pub fn remove(&self, named: &Named) -> Result<String, FsError> {
        let path = rules::resolve(self.view, &self.view.to_disk(named.shown()), look)?;
        self.go_on(rules::remove(&self.asker(), &path, look)?, named.shown())?;
        Ok(path)
    }

    /// The same as [`Self::file`] for two files, the second of which the first is to become.
    pub fn rename(&self, from: &Named, to: &Named) -> Result<[String; 2], FsError> {
        let find = |named: &Named| rules::resolve(self.view, &self.view.to_disk(named.shown()), look);
        let (disk_from, disk_to) = (find(from)?, find(to)?);
        let verdict = rules::rename(&self.asker(), &disk_from, &disk_to, look)?;
        // The log names the one that it is about: the second one only if the first has nothing to do with it.
        let is_about = |disk: &str| rules::file(&self.asker(), disk, Need::Write) == verdict;
        let named = if is_about(&disk_to) && !is_about(&disk_from) { to } else { from };
        self.go_on(verdict, named.shown())?;
        Ok([disk_from, disk_to])
    }

    /// Where the program is that this one has named, as it is shown and by the names it really has,
    /// if this one may start it with these `arguments`, each ended by a zero byte.
    pub fn start(&self, named: &Named, arguments: &[u8]) -> Result<String, FsError> {
        let find = |shown: &str| rules::resolve(self.view, &self.view.to_disk(shown), look);
        let program = find(named.shown())?;
        // One that is not text is none that a program of the system understands.
        let words = arguments.split(|byte| *byte == 0).filter_map(|word| core::str::from_utf8(word).ok());
        let handed_on;
        let handed = match rules::handed(&program, words) {
            Handed::File(file) => {
                handed_on = find(&path::normalize(path::ROOT, file))?;
                Handed::File(&handed_on)
            }
            handed => handed,
        };
        self.go_on(rules::start(&self.asker(), &program, handed), named.shown())?;
        // Whether it can be read at all is for the one that starts it to find: it says so in the
        // log, and has a copy of the prompt for a volume that is damaged or missing.
        self.may(&program, &[Want::Read])?;
        if let Handed::File(file) = handed
            && !self.process.is_system()
        {
            // It is gone when it was printed.
            self.may(file, &[Want::Read, Want::Change])?;
        }
        Ok(self.view.to_shown(&program))
    }

    /// Notes who has one of these files open, by their paths on the disk, if that is why `result` is an
    /// error: the program is told his name.
    pub fn note_who_has<T>(&self, result: Result<T, FsError>, paths: &[&str]) -> Result<T, FsError> {
        if let Err(FsError::InUse) = result {
            self.in_the_way.set(paths.iter().find_map(|path| opened::who_has(path, self.process.id())));
        }
        result
    }

    /// Makes the folder with the data of the program if it was not there, for a file in it that the
    /// program may write and that has no folder. `path` is that of the file on the disk. Returns whether it
    /// is worth another try.
    pub fn makes_data_folder(&self, path: &str) -> Result<bool, FsError> {
        let standing = self.process.standing();
        let id = (!standing.is_free() && standing.has_own_id()).then_some(self.process.registry_id());
        let mut has_made_one = false;
        for folder in &id.map(|id| grants::folders_for_data(self.view, id, path)).unwrap_or_default() {
            match fs::create_dir(folder) {
                Ok(()) => has_made_one = true,
                Err(FsError::AlreadyExists) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(has_made_one)
    }
}

/// What the volume has at a disk path, for the rules that need to know what a file is
/// really called.
fn look(path: &str) -> Result<Option<Metadata>, FsError> {
    match fs::metadata(path) {
        Ok(found) => Ok(Some(found)),
        Err(FsError::NotFound | FsError::NotAFolder) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Does something with files a program has named, as whoever is signed in has them. `what` asks the
/// judge for each of them before it does anything, and does nothing if he refuses. If the user
/// has to be asked first, that happens here, and then `what` begins again.
pub fn with_files<T>(process: &Process, mut what: impl FnMut(&Judge<'_>) -> Result<T, FsError>) -> Result<T, Error> {
    loop {
        let (mut asks, mut refused, mut in_the_way) = (Asks::NONE, None, None);
        let result = users::with_view(&|| process.is_killed(), |view| {
            let judge = Judge::new(process, view)?;
            let result = what(&judge);
            (asks, refused, in_the_way) = (judge.asks_first.get(), judge.refused.take(), judge.in_the_way.take());
            result
        });
        let result = match result {
            Err(FsError::NotAllowed(_)) if asks != Asks::NONE => match process.standing().ask(process, asks) {
                Ok(()) => continue,
                Err(why) => Err(FsError::NotAllowed(why)),
            },
            result => result,
        };
        if let (Err(FsError::NotAllowed(why)), Some(path)) = (&result, refused) {
            process.standing().tell(process, why, Some(&path));
        }
        return result.map_err(|error| refused_by(process, error, in_the_way));
    }
}

/// The administrator whose yes the program has, as long as he is one. The list of the users is looked at each time: with
/// somebody who was removed, or is a standard user by now, goes what he has allowed.
fn elevated_by(process: &Process) -> Option<u16> {
    process.allowed_by().filter(|number| users::is_administrator(*number))
}

/// Turns the error of a call on files into the code for the program, and keeps its words. If
/// `program` is in the way, these are its name.
pub fn refused_by(process: &Process, error: FsError, program: Option<String>) -> Error {
    let code = failed(process, error);
    if let Some(name) = program.filter(|_| error == FsError::InUse) {
        process.set_detail(format_args!("{name}"));
    }
    code
}

/// What the rules are to know of a program that wants something that is no file.
fn asker<'a>(process: &Process, view: &'a View) -> Asker<'a> {
    Asker { rights: process.standing().rights(), elevated: elevated_by(process).is_some(), view, grants: &[] }
}

/// Fails unless a rule lets the program do something that is not about a file. If the user has to be
/// asked first, he is.
fn allowed(process: &Process, rule: impl Fn(&Asker<'_>) -> Verdict) -> Result<(), Error> {
    loop {
        let why = match rule(&asker(process, &users::view())) {
            Verdict::Yes => return Ok(()),
            Verdict::No(why) => why,
            Verdict::AskFirst(asks) => match process.standing().ask(process, asks) {
                Ok(()) => continue,
                Err(why) => why,
            },
        };
        process.standing().tell(process, why, None);
        return Err(failed(process, FsError::NotAllowed(why)));
    }
}

/// Fails unless the program may do what this word stands for.
pub fn permission(process: &Process, word: Word) -> Result<(), Error> {
    allowed(process, |asker| rules::word(asker, word))
}

/// Fails unless the program may still do what this word stands for, in the middle of doing it.
/// The user is not asked: a moment ago he had allowed it, and has taken that back.
pub fn still(process: &Process, word: Word) -> Result<(), Error> {
    let why = match rules::word(&asker(process, &users::view()), word) {
        Verdict::Yes => return Ok(()),
        Verdict::No(why) => why,
        Verdict::AskFirst(_) => word.refusal(),
    };
    process.standing().tell(process, why, None);
    Err(failed(process, FsError::NotAllowed(why)))
}

/// Fails unless the program may have a socket.
pub fn socket(process: &Process) -> Result<(), Error> {
    allowed(process, |asker| match rules::socket(asker) {
        // To have one is nothing yet. He is asked when it wants to go somewhere with it.
        Verdict::AskFirst(asks) if reach::is_left_to_the_firewall(process, asks) => Verdict::Yes,
        verdict => verdict,
    })
}

/// Fails unless the program may take whoever has come to a port where it waits.
pub fn accept(process: &Process) -> Result<(), Error> {
    allowed(process, |asker| match rules::word(asker, Word::NetworkListen) {
        // The firewall has let nobody in before somebody has said something about that.
        Verdict::AskFirst(asks) if reach::is_left_to_the_firewall(process, asks) => Verdict::Yes,
        verdict => verdict,
    })
}

/// Fails unless the program may use the clipboard. `has_keyboard` says whether the user works in
/// one of its windows.
pub fn clipboard(process: &Process, has_keyboard: bool) -> Result<(), Error> {
    allowed(process, |asker| rules::clipboard(asker, has_keyboard))
}

/// The name of the branch of the registry that is the program's own.
fn own_branch(process: &Process) -> Option<&str> {
    let standing = process.standing();
    Some(process.registry_id()).filter(|id| !id.is_empty() && (standing.is_free() || standing.has_own_id()))
}

/// Fails unless the program may do this with a key of the registry.
pub fn key(process: &Process, key: &str, need: Need) -> Result<(), Error> {
    if process.is_system() && rules::is_its_task(process.file(), key) {
        return Ok(());
    }
    allowed(process, |asker| rules::key(asker, own_branch(process), key, need))
}

/// Hands `work` the question whether the program may read a key of the registry, for one that
/// goes over many of them.
pub fn with_readable<T>(process: &Process, work: impl FnOnce(&dyn Fn(&str) -> bool) -> T) -> T {
    let view = users::view();
    let asker = asker(process, &view);
    work(&|key| rules::key(&asker, own_branch(process), key, Need::Read) == Verdict::Yes)
}

/// Fails unless the program may change what is not the user's alone.
pub fn administrator(process: &Process) -> Result<(), Error> {
    allowed(process, rules::administrator)
}

/// Has the system ask whether the program may change what is not the user's alone, if nobody
/// has said so yet. `reason` is what it wants to do, for the one who is asked. The answer
/// holds until the program ends, or whoever gave it is no administrator any more.
pub fn elevate(process: &Process, reason: &dyn Say) -> Result<(), Error> {
    if !process.is_system() || rules::administrator(&asker(process, &users::view())) == Verdict::Yes {
        return administrator(process);
    }
    let by = ask_an_administrator(process, reason, true)?;
    process.allow(by.number);
    log_info!("{} has administrator rights (allowed by {}: {})", process.name(), by.name, English(reason));
    Ok(())
}

/// Like [`elevate`], for a change to the users: who there is, who is an administrator, with which
/// password somebody else signs in. That stays when the program has ended. So for somebody who is
/// no administrator himself an earlier yes is not enough, whatever it was for, and this one is for
/// the one change only. Answers the number of the administrator, if there are accounts.
pub fn allow_for_users(process: &Process, reason: &dyn Say) -> Result<Option<u16>, Error> {
    if !process.is_system() || users::signed_in().is_none_or(|user| user.kind == Kind::Administrator) {
        return elevate(process, reason).map(|()| elevated_by(process));
    }
    let by = ask_an_administrator(process, reason, false)?;
    log_info!("{} may do one thing (allowed by {}: {})", process.name(), by.name, English(reason));
    Ok(Some(by.number))
}

/// Has the guard ask for an administrator, and says which one has said yes. The panel says whether
/// that holds until the program ends.
fn ask_an_administrator(process: &Process, reason: &dyn Say, holds: bool) -> Result<User, Error> {
    let (list, signed_in) = users::all();
    let reason = format!("{}", shown(reason));
    let question = Question::elevate(&list, signed_in.unwrap_or_default(), tr_name(process.name()), &reason, holds);
    let mut by = None;
    guard::ask(question, &|| process.is_killed(), |answer| {
        let Answer::Password { user, text } = answer else {
            return Judged::Taken;
        };
        match users::check(*user, text) {
            Checked::Right => {
                by = users::all().0.administrators().find(|administrator| administrator.number == *user).cloned();
                Judged::Taken
            }
            Checked::Wrong { until_ms } => Judged::Wrong { until_ms },
            Checked::Unknown(why) => Judged::Say(why),
        }
    });
    by.ok_or(if process.is_killed() { Error::Interrupted } else { Error::Cancelled })
}

/// What is asked for, as the log says it.
struct English<'a>(&'a dyn Say);

impl core::fmt::Display for English<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.0.say(&mut Speaker::english(f))
    }
}
