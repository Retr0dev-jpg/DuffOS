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
//! it ends ([`elevate`]). Without accounts there is nobody to be asked, and every program of
//! the system may.
//!
//! A change to the users is asked about each time ([`allow_for_users`]): an administrator who
//! has allowed somebody another size of the screen has not made him one.

use alloc::format;
use alloc::string::String;

use duffos_abi::Error;
use duffos_fs::{FsError, Metadata};
use duffos_guard::asks::{Asks, Rights};
use duffos_guard::panel::{Answer, Question, Verdict as Judged};
use duffos_guard::rules::{self, Asker, Need, Verdict};
use duffos_guard::users::{Kind, User};
use duffos_guard::view::View;
use duffos_lang::{Say, Speaker, shown, tr_name};

use crate::fs;
use crate::gui::desktop::guard;
use crate::klog::log_info;
use crate::user::Process;
use crate::user::syscall::failed;
use crate::users::{self, Checked};

/// What the rules are to know of a program.
///
/// Nobody asks yet what one that is not of the system may do: it may what every program
/// always could.
fn asker<'a>(process: &Process, view: &'a View) -> Asker<'a> {
    let rights = if process.is_system() {
        Rights::of_system(None)
    } else {
        Rights { system: false, may: Asks::BEFORE_PERMISSIONS, unasked: Asks::NONE }
    };
    Asker { rights, elevated: process.allowed_by().is_some(), view, grants: &[] }
}

/// What a rule has said, for whoever goes on with a file if it is yes.
fn go_on(verdict: Verdict) -> Result<(), FsError> {
    match verdict {
        Verdict::Yes => Ok(()),
        Verdict::No(why) => Err(FsError::NotAllowed(why)),
        // Nobody is asked for a permission yet, and none is missing ([`asker`]).
        Verdict::AskFirst(asks) => {
            Err(FsError::NotAllowed(asks.words().next().map_or("", |word| word.refusal())))
        }
    }
}

/// What a rule has said, for a call that is not about a file.
fn answer(process: &Process, verdict: Verdict) -> Result<(), Error> {
    go_on(verdict).map_err(|error| failed(process, error))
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

/// Where the file is on the disk that the program calls `path`, an absolute path as it is
/// shown, and what it is really called there: if the program may do this with it.
pub fn file(process: &Process, view: &View, path: &str, need: Need) -> Result<String, FsError> {
    let (path, verdict) = rules::place(&asker(process, view), duffos_fs::path::ROOT, path, need, look)?;
    go_on(verdict)?;
    Ok(path)
}

/// The same for two files, the second of which the first is to become.
pub fn rename(process: &Process, view: &View, from: &str, to: &str) -> Result<[String; 2], FsError> {
    let asker = asker(process, view);
    let find = |path: &str| rules::resolve(view, &view.to_disk(path), look);
    let (from, to) = (find(from)?, find(to)?);
    go_on(rules::rename(&asker, &from, &to, look)?)?;
    Ok([from, to])
}

/// Where the program at `path` is, as it is shown and by the names it really has, if this one
/// may start it.
pub fn start(process: &Process, view: &View, path: &str) -> Result<String, FsError> {
    let path = rules::resolve(view, &view.to_disk(path), look)?;
    go_on(rules::start(&asker(process, view), &path, core::iter::empty()))?;
    Ok(view.to_shown(&path))
}

/// The name of the branch of the registry that is the program's own.
fn own_branch(process: &Process) -> Option<&str> {
    Some(process.registry_id()).filter(|id| !id.is_empty())
}

/// Fails unless the program may do this with a key of the registry.
pub fn key(process: &Process, key: &str, need: Need) -> Result<(), Error> {
    if process.is_system() && rules::is_its_task(process.file(), key) {
        return Ok(());
    }
    answer(process, rules::key(&asker(process, &users::view()), own_branch(process), key, need))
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
    answer(process, rules::administrator(&asker(process, &users::view())))
}

/// Has the system ask whether the program may change what is not the user's alone, if nobody
/// has said so yet. `reason` is what it wants to do, for the one who is asked. The answer
/// holds until the program ends.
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
        return elevate(process, reason).map(|()| process.allowed_by());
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
