//! The users of the computer, for the programs of the system: which there are, making,
//! changing and removing them, locking the screen and signing out.
//!
//! No password comes by here. Where one is needed the system asks for it itself, in a panel
//! over everything else, and the calls that need one return when the user has answered. So
//! does the question for an administrator, which most changes need. If the user leaves a
//! question, the error is [`Error::Cancelled`]. For any other there is [`describe`].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::{Error, UserInfo, call, session, user};
use duffos_lang::{shown, tf, tr_name};

use crate::sys;

/// The most users a computer has.
pub use duffos_abi::user::MOST;

/// What a user may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// What concerns himself.
    Standard,
    /// Everything there is on the computer, once he has said so.
    Administrator,
}

impl Kind {
    fn number(self) -> u32 {
        match self {
            Kind::Standard => user::STANDARD,
            Kind::Administrator => user::ADMINISTRATOR,
        }
    }
}

/// What becomes of the files of a user who is removed. Those of the only one always stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Files {
    /// The administrator who has allowed it gets them, in a folder among his documents; another
    /// administrator if it is he who goes.
    Keep,
    Delete,
}

/// Somebody who uses this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    /// Stays the same whatever else changes.
    pub number: u32,
    pub name: String,
    /// The name of the folder in `/Users`.
    pub folder: String,
    pub kind: Kind,
    /// Which of [`duffos_gfx::icons::PEOPLE`] stands for the user.
    pub picture: u32,
    pub has_password: bool,
    /// It is the one before the computer.
    pub is_signed_in: bool,
}

impl From<&UserInfo> for User {
    fn from(info: &UserInfo) -> Self {
        Self {
            number: info.number,
            name: String::from(info.name()),
            folder: String::from(info.folder()),
            kind: if info.kind == user::ADMINISTRATOR { Kind::Administrator } else { Kind::Standard },
            picture: info.picture,
            has_password: info.flags & user::HAS_PASSWORD != 0,
            is_signed_in: info.flags & user::SIGNED_IN != 0,
        }
    }
}

/// The users of this computer. None of them: it is used without accounts.
pub fn list() -> Result<Vec<User>, Error> {
    let mut records = [UserInfo::empty(); MOST];
    // SAFETY: the kernel writes at most as many records as it is told there is room for, to
    // the row of this function.
    let count = unsafe { sys::ask(call::USERS_LIST, [records.as_mut_ptr() as u64, records.len() as u64, 0, 0, 0, 0]) }?;
    Ok(records.iter().take(usize::try_from(count).unwrap_or(MOST)).map(User::from).collect())
}

/// The numbers and the names of the users, for whoever says whose something is. None on a
/// computer without accounts.
pub fn names() -> Vec<(u32, String)> {
    list().unwrap_or_default().into_iter().map(|user| (user.number, user.name)).collect()
}

/// Who is signed in; nobody on a computer without accounts.
pub fn signed_in() -> Option<User> {
    list().ok()?.into_iter().find(|user| user.is_signed_in)
}

/// Whether this computer has users.
pub fn has_accounts() -> bool {
    sys::ask_plain(call::USERS_LIST, [0; 6]).is_ok_and(|count| count != 0)
}

/// Makes a user, for whom the system asks for a password, and returns the number. The first one
/// is an administrator, is signed in from then on, and has the files that are there.
pub fn create(name: &str, kind: Kind, picture: u32) -> Result<u32, Error> {
    let (name_at, name_len) = sys::span(name.as_bytes());
    // SAFETY: the kernel only reads the name.
    let number =
        unsafe { sys::ask(call::USER_CREATE, [name_at, name_len, kind.number().into(), picture.into(), 0, 0]) }?;
    Ok(number as u32)
}

/// Gives a user another name. The folder keeps the one it has.
pub fn rename(number: u32, name: &str) -> Result<(), Error> {
    let (name_at, name_len) = sys::span(name.as_bytes());
    // SAFETY: the kernel only reads the name.
    unsafe { sys::ask(call::USER_CHANGE, [number.into(), user::NAME, name_at, name_len, 0, 0]) }.map(|_| ())
}

pub fn set_kind(number: u32, kind: Kind) -> Result<(), Error> {
    sys::ask_plain(call::USER_CHANGE, [number.into(), user::KIND, kind.number().into(), 0, 0, 0]).map(|_| ())
}

pub fn set_picture(number: u32, picture: u32) -> Result<(), Error> {
    sys::ask_plain(call::USER_CHANGE, [number.into(), user::PICTURE, picture.into(), 0, 0, 0]).map(|_| ())
}

/// Has the system ask for another password for a user.
pub fn change_password(number: u32) -> Result<(), Error> {
    sys::ask_plain(call::USER_PASSWORD, [number.into(), 0, 0, 0, 0, 0]).map(|_| ())
}

/// Removes a user. Whoever is signed in stays, unless there is nobody else: then the computer
/// is used without accounts again, and the files are those of the computer.
pub fn remove(number: u32, files: Files) -> Result<(), Error> {
    let files = match files {
        Files::Keep => user::KEEP_FILES,
        Files::Delete => user::DELETE_FILES,
    };
    sys::ask_plain(call::USER_REMOVE, [number.into(), files, 0, 0, 0, 0]).map(|_| ())
}

/// What stands in the way of a change, in the language in use: "there is a user of that name
/// already". To be asked for right after the call that has failed with `error`.
pub fn describe(error: Error) -> String {
    match error {
        // Something about the volume, which goes behind the words of the error.
        Error::Corrupt | Error::Unsupported | Error::ReadOnlyVolume => format!("{}", shown(&crate::fs::describe(error))),
        _ => match crate::fs::error_detail() {
            nothing if nothing.is_empty() => format!("{}", shown(&error)),
            // The home folder would have to move, and cannot as long as that is so.
            program if error == Error::InUse => {
                tf!("{program} has a file in the home folder open", program = tr_name(&program))
            }
            words => String::from(tr_name(&words)),
        },
    }
}

/// Locks the screen. [`Error::NotOffered`] on a computer without accounts.
pub fn lock() -> Result<(), Error> {
    sys::ask_plain(call::SESSION, [session::LOCK, 0, 0, 0, 0, 0]).map(|_| ())
}

/// Has the user signed out. That ends all programs, this one as well, a moment later; one that
/// has something which is not saved asks the user first, who may think better of it.
pub fn sign_out() -> Result<(), Error> {
    sys::ask_plain(call::SESSION, [session::SIGN_OUT, 0, 0, 0, 0, 0]).map(|_| ())
}
