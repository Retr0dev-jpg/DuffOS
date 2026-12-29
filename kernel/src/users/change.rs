//! Users who come, go, and become different ones, at the wish of a program of the system.
//!
//! What concerns others than the one who is signed in takes an administrator: the system
//! asks for him ([`rights::allow_for_users`]). So it does for every password, in its own panel: no
//! program gets to see one.
//!
//! # The first user, and the last
//!
//! From the moment the first user is in the list this computer has accounts, and the home
//! folder, the Recycle Bin and what programs have noted move to him. Whatever runs goes on:
//! programs know paths as they are shown, and those stay the same. For the moment of the move
//! nobody writes to the registry, and whoever does not find a file looks again
//! ([`super::with_view`]). The way back, when the last one goes, is the same.
//!
//! Only a file that a program has open stays where it is, and the folder it is in with it. So
//! there is no first user, and the last one does not go, before it is closed ([`can_move`]).

use alloc::string::String;
use core::fmt;
use core::sync::atomic::Ordering;

use duffos_abi::Error;
use duffos_fs::{FsError, path};
use duffos_gfx::icons::PEOPLE;
use duffos_guard::delay::Delay;
use duffos_guard::homes::{self, Failure};
use duffos_guard::panel::{Answer, Question, Secret as Typed, Verdict, Whose};
use duffos_guard::users::{Files, Kind, New, Password, UserError, Users};
use duffos_guard::view::{BIN, HOME, KEPT_REGISTRY, View, home_of, kept_of};
use duffos_lang::{Plain, Say, Speaker, say, tr};

use super::volume::StepByStep;
use super::{
    CHANGE, Checked, FILES, MOVES, STATE, Session, all, check, clear_away, finish, session, set_delay, set_session, set_users,
};
use crate::fs::{self, opened};
use crate::gui::desktop::guard;
use crate::klog::{log_ok, log_warn};
use crate::registry;
use crate::rights;
use crate::user::Process;
use crate::user::syscall::failed;
use crate::{disklock, first_start, password, settings};

/// What an administrator is asked for, with the name of the user it is about.
enum Wish<'a> {
    Create(&'a str),
    Change(&'a str),
    Remove(&'a str),
    SetPassword(&'a str),
}

impl Say for Wish<'_> {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Wish::Create(name) => say!(to, "Create the user {name}", name = Plain(name)),
            Wish::Change(name) => say!(to, "Change the user {name}", name = Plain(name)),
            Wish::Remove(name) => say!(to, "Remove the user {name}", name = Plain(name)),
            Wish::SetPassword(name) => say!(to, "Give the user {name} another password", name = Plain(name)),
        }
    }
}

/// What about a user is to be different.
pub enum Change {
    Name(String),
    Kind(Kind),
    Picture(u8),
}

/// The error for the program, whose words are kept for it.
fn refused(process: &Process, failure: Failure) -> Error {
    let error = match failure {
        Failure::Volume(error) => return failed(process, error),
        Failure::User(error) => error,
    };
    process.set_detail(format_args!("{}", tr(error.words())));
    match error {
        UserError::NoName | UserError::BadName => Error::InvalidName,
        UserError::NameTooLong => Error::NameTooLong,
        UserError::NameTaken => Error::AlreadyExists,
        UserError::NoSuchUser => Error::NotFound,
        UserError::TooManyUsers | UserError::LastAdministrator => Error::NotAllowed,
        UserError::Unfinished => Error::Busy,
        UserError::BadPassword => Error::BadArgument,
    }
}

fn no(process: &Process, error: UserError) -> Error {
    refused(process, Failure::User(error))
}

/// The user has not answered: he has left the question, or the program was ended.
fn cancelled(process: &Process) -> Error {
    if process.is_killed() { Error::Interrupted } else { Error::Cancelled }
}

/// Fails if a program has a file open in one of these folders, which are about to move, and tells
/// `process` which one it is.
fn can_move(process: &Process, folders: [&str; 2]) -> Result<(), Error> {
    match folders.into_iter().find_map(|folder| opened::who_has(folder, process.id())) {
        Some(program) => Err(rights::refused_by(process, FsError::InUse, Some(program))),
        None => Ok(()),
    }
}

/// The same for what the only user has, before it is that of the computer again.
fn can_leave(process: &Process, users: &Users, number: u16) -> Result<(), Error> {
    let user = users.get(number).ok_or_else(|| no(process, UserError::NoSuchUser))?;
    can_move(process, [&home_of(&user.folder), &kept_of(number)])
}

/// The picture of a user, if there is one with this number.
pub fn picture(number: u64) -> Result<u8, Error> {
    u8::try_from(number).ok().filter(|&number| usize::from(number) < PEOPLE.len()).ok_or(Error::BadArgument)
}

/// Has the user type a new password for `name` twice, and before it the present one of the
/// user `own`, if there is one. The answer has both as they were typed, if there was one before.
fn new_password(process: &Process, name: &str, own: Option<u16>) -> Result<(Password, Option<[Typed; 2]>), Error> {
    let mut made = None;
    let mut both = None;
    let question = Question::NewPassword { whose: Whose::User(String::from(name)), old: own.is_some() };
    guard::ask(question, &|| process.is_killed(), |answer| {
        let Answer::NewPassword { old, new } = answer else {
            return Verdict::Taken;
        };
        if let (Some(own), Some(old)) = (own, old) {
            match check(own, old) {
                Checked::Right => {}
                Checked::Wrong { until_ms } => return Verdict::Wrong { until_ms },
                Checked::Unknown(why) => return Verdict::Say(why),
            }
        }
        both = old.as_ref().map(|old| [old.clone(), new.clone()]);
        if new.text().is_empty() {
            made = Some(Password::None);
            return Verdict::Taken;
        }
        match password::make(new) {
            Ok(kept) => {
                made = Some(Password::Hash(kept));
                Verdict::Taken
            }
            Err(trouble) => Verdict::Say(String::from(tr(trouble.words()))),
        }
    });
    Ok((made.ok_or_else(|| cancelled(process))?, both))
}

/// Makes a user, and answers his number. The first one is an administrator, has the files
/// that are there, and is signed in.
pub fn create(process: &Process, name: &str, kind: Kind, picture: u8) -> Result<u16, Error> {
    let name = name.trim();
    let user = |password| New { name: String::from(name), kind, picture, password };
    // Nobody types a password twice for a user there cannot be.
    all().0.add(user(Password::None), |_| false).map_err(|error| no(process, error))?;
    if session() == Session::NoUsers {
        can_move(process, [HOME, BIN])?;
    }
    let allowed_by = rights::allow_for_users(process, &Wish::Create(name))?;
    let (password, _) = new_password(process, name, None)?;

    let _files = FILES.lock();
    let _change = CHANGE.lock();
    // Without accounts nobody had to allow this. Another program may have made the first user
    // since then. (A yes for this one change gives the program no rights, so it is not looked for
    // where somebody has said it.)
    if allowed_by.is_none() {
        rights::administrator(process)?;
    }
    let (mut users, _) = all();
    if session() == Session::NoUsers {
        if !users.is_empty() {
            // The files of the first one could not be moved, and he is not there yet.
            return Err(no(process, UserError::Unfinished));
        }
        return create_first(process, &mut users, user(password));
    }
    let number = homes::create(&mut StepByStep, &mut users, user(password)).map_err(|failure| refused(process, failure))?;
    if !finish(&mut users) {
        // What of his folders is missing now he gets when he signs in.
        STATE.lock().is_unfinished = true;
    }
    set_users(users);
    log_ok!("Created the user {name} ({})", if kind == Kind::Administrator { "administrator" } else { "standard user" });
    Ok(number)
}

/// The home folder is about to move; when this goes, it has.
struct Moving;

impl Moving {
    /// For whoever holds [`FILES`] and [`CHANGE`]. Fails if somebody is signing out: his programs end, and the
    /// one that wants this is among them. From here on nobody signs out until it has moved.
    fn begin() -> Result<Self, Error> {
        let state = STATE.lock();
        if !matches!(state.session, Session::NoUsers | Session::SignedIn(_)) {
            return Err(Error::Interrupted);
        }
        MOVES.fetch_add(1, Ordering::AcqRel);
        Ok(Self)
    }
}

impl Drop for Moving {
    fn drop(&mut self) {
        MOVES.fetch_add(1, Ordering::AcqRel);
    }
}

/// Does what follows from the list on the disk, and once more if the disk has failed: the
/// files are under way, and nobody finds them where they are not.
fn move_files(users: &mut Users) -> bool {
    finish(users) || finish(users)
}

/// Whether the files are still in the home folder of a computer without accounts. Where a
/// disk does not say, they are.
fn are_at_home() -> bool {
    !matches!(fs::metadata(HOME), Err(duffos_fs::FsError::NotFound))
}

/// Makes the first user. Accounts are on afterwards.
fn create_first(process: &Process, users: &mut Users, new: New) -> Result<u16, Error> {
    // Once more: the user has typed a password since it was asked. Until he is in the list there
    // is nothing to put right.
    can_move(process, [HOME, BIN])?;
    let moving = Moving::begin()?;
    let name = new.name.clone();
    let number = registry::while_moving(|_| {
        let number = match homes::create(&mut StepByStep, users, new) {
            Ok(number) => number,
            Err(failure) => return (Err(refused(process, failure)), registry::Whose::Everybody),
        };
        let is_done = move_files(users);
        set_users(users.clone());
        STATE.lock().is_unfinished = !is_done;
        if users.is_moving() && are_at_home() {
            // He is in the list, and his files are not his yet. Until the next start, which goes
            // on from here, the computer is used as it was.
            log_warn!("Users — the files of the computer cannot be moved to {name} before the next start");
            return (Err(no(process, UserError::Unfinished)), registry::Whose::Everybody);
        }
        let folder = users.get(number).map(|user| user.folder.clone()).unwrap_or_default();
        set_session(Session::SignedIn(number), View::of_user(number, &folder));
        (Ok(number), registry::Whose::User(path::join(&kept_of(number), KEPT_REGISTRY)))
    })?;
    drop(moving);
    // The numbers begin anew: this one may have been that of somebody who has typed wrong
    // passwords.
    set_delay(number, Delay::default());
    log_ok!("Created the user {name} (administrator, the first one, signed in): this computer has accounts from now on");
    if first_start::asks_in(process) {
        process.allow(number);
    }
    // The settings that only a user has hold now.
    settings::refresh();
    Ok(number)
}

/// Changes something about a user. The own name and picture are everybody's own business.
pub fn change(process: &Process, number: u16, change: Change) -> Result<(), Error> {
    let apply = |users: &mut Users| match &change {
        Change::Name(name) => users.rename(number, name),
        Change::Kind(kind) => users.set_kind(number, *kind),
        Change::Picture(picture) => users.set_picture(number, *picture),
    };
    let (mut users, signed_in) = all();
    let name = users.get(number).ok_or_else(|| no(process, UserError::NoSuchUser))?.name.clone();
    apply(&mut users).map_err(|error| no(process, error))?;
    if signed_in != Some(number) || matches!(change, Change::Kind(_)) {
        rights::allow_for_users(process, &Wish::Change(&name))?;
    }
    let _change = CHANGE.lock();
    let (mut users, _) = all();
    homes::change(&mut StepByStep, &mut users, apply).map_err(|failure| refused(process, failure))?;
    match (&change, users.get(number)) {
        (Change::Name(_), Some(user)) => log_ok!("Changed the name of a user ({name} is called {} now)", user.name),
        (Change::Kind(kind), _) => log_ok!(
            "Changed what {name} may do ({})",
            if *kind == Kind::Administrator { "an administrator now" } else { "a standard user now" }
        ),
        _ => log_ok!("Changed the picture of {name}"),
    }
    set_users(users);
    Ok(())
}

/// Gives a user another password, which he or an administrator types.
pub fn set_password(process: &Process, number: u16) -> Result<(), Error> {
    let (users, signed_in) = all();
    let user = users.get(number).ok_or_else(|| no(process, UserError::NoSuchUser))?;
    let own = signed_in.filter(|own| *own == number && user.password.hash().is_some());
    if signed_in != Some(number) {
        rights::allow_for_users(process, &Wish::SetPassword(&user.name))?;
    }
    let (password, both) = new_password(process, &user.name, own)?;
    let has_one = password != Password::None;
    let change = CHANGE.lock();
    let (mut users, _) = all();
    homes::change(&mut StepByStep, &mut users, |users| users.set_password(number, password))
        .map_err(|failure| refused(process, failure))?;
    set_users(users);
    set_delay(number, Delay::default());
    log_ok!("Changed the password of {}{}", user.name, if has_one { "" } else { ", who has none now" });
    drop(change);
    if let Some([old, new]) = both {
        disklock::follow_the_user(number, &old, &new);
    }
    Ok(())
}

/// Whether this user is the only one there is. Fails if he may not go: whoever is signed in
/// stays, unless he is the only one.
fn may_go(process: &Process, users: &Users, signed_in: Option<u16>, number: u16) -> Result<bool, Error> {
    let is_only = users.len() == 1;
    if signed_in == Some(number) && !is_only {
        process.set_detail(format_args!("{}", tr("somebody who is signed in cannot be removed")));
        return Err(Error::NotAllowed);
    }
    Ok(is_only)
}

/// Removes a user. With `keep`, the administrator who has allowed it gets the files, or another
/// one if it is he who goes. Whoever is signed in cannot go himself, unless he is the only one:
/// then the computer is used without accounts again, and everything of his stays.
pub fn remove(process: &Process, number: u16, keep: bool) -> Result<(), Error> {
    let (mut users, signed_in) = all();
    let name = users.get(number).ok_or_else(|| no(process, UserError::NoSuchUser))?.name.clone();
    if may_go(process, &users, signed_in, number)? {
        can_leave(process, &users, number)?;
    }
    let files = |users: &Users, by: Option<u16>| match users.heir(number, by).filter(|_| keep) {
        Some(heir) => Files::KeepFor(heir),
        None => Files::Delete,
    };
    let as_it_seems = files(&users, signed_in);
    users.leave(number, as_it_seems).map_err(|error| no(process, error))?;
    let allowed_by = rights::allow_for_users(process, &Wish::Remove(&name))?;

    let _files = FILES.lock();
    let change = CHANGE.lock();
    // While the administrator was asked, others may have come. The files of somebody who is
    // signed in and not the only one any more are not to go.
    let (mut users, signed_in) = all();
    if may_go(process, &users, signed_in, number)? {
        return remove_last(process, &mut users, number, &name);
    }
    let files = files(&users, allowed_by);
    // Without anybody who gets them they are not deleted because of it.
    if keep && files == Files::Delete {
        return Err(no(process, UserError::NoSuchUser));
    }
    homes::change(&mut StepByStep, &mut users, |users| users.leave(number, files))
        .map_err(|failure| refused(process, failure))?;
    // He is no user any more, also after a power cut. His files may take a while, and nobody is to wait
    // for them.
    set_users(users);
    drop(change);
    clear_away(number);
    log_ok!("Removed the user {name}");
    Ok(())
}

/// The last user goes: his files become those of the computer.
fn remove_last(process: &Process, users: &mut Users, number: u16, name: &str) -> Result<(), Error> {
    can_leave(process, users, number)?;
    {
        let _moving = Moving::begin()?;
        registry::while_moving(|whose| {
            let left = homes::change(&mut StepByStep, users, |users| users.leave(number, Files::Delete));
            if let Err(failure) = left {
                return (Err(refused(process, failure)), whose);
            }
            let is_done = move_files(users);
            set_users(users.clone());
            STATE.lock().is_unfinished = !is_done;
            if !are_at_home() {
                // His folder is where it was. He goes on with it until the next start.
                return (Err(no(process, UserError::Unfinished)), whose);
            }
            set_session(Session::NoUsers, View::without_accounts());
            (Ok(()), registry::Whose::Everybody)
        })?;
    }
    log_ok!("Removed the user {name}, the last one: this computer has no accounts from now on");
    registry::settle();
    settings::refresh();
    Ok(())
}
