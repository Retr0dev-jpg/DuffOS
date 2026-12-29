//! Calls 224 to 239: the users of the computer, who of them is signed in, and what a program
//! may do for one of them. For programs of the system only. What they do is in
//! [`crate::users`] and [`crate::rights`]; what is asked meanwhile the guard asks, so no
//! program ever sees a password. Two are for any program: the user chooses a file for it
//! ([`picking`]).

mod disklock;

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;

use duffos_abi::{Error, UserInfo, call, session, user};
use duffos_guard::users::Kind;
use duffos_lang::{Say, Speaker};

use super::Outcome;
use crate::rights;
use crate::user::{Process, picking};
use crate::user::access::{copy_out, text_in, unused};
use crate::users::change::{self, Change, picture};
use crate::users::session::{lock, request_sign_out};
use crate::users::{self};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::USERS_LIST => for_the_system(process, &a[2..]).and_then(|()| list(process, a[0], a[1])),
        call::USER_CREATE => for_the_system(process, &a[4..]).and_then(|()| create(process, a)),
        call::USER_CHANGE => for_the_system(process, &a[4..]).and_then(|()| change(process, a)),
        call::USER_PASSWORD => {
            for_the_system(process, &a[1..]).and_then(|()| change::set_password(process, whom(a[0])?)).map(|()| 0)
        }
        call::USER_REMOVE => for_the_system(process, &a[2..]).and_then(|()| remove(process, a[0], a[1])),
        call::SESSION => for_the_system(process, &a[1..]).and_then(|()| end(a[0])),
        call::ELEVATE => for_the_system(process, &a[4..]).and_then(|()| elevate(process, a)),
        call::PICK_FILE => unused(&a[2..]).and_then(|()| picking::begin(process, a[0], a[1])),
        call::PICK_DONE => unused(&a[2..]).and_then(|()| picking::chosen(process, a[0], a[1])),
        call::DISK_LOCK_CREATE..=call::DISK_LOCK_INFO => {
            for_the_system(process, &a[2..]).and_then(|()| disklock::call(process, number, a))
        }
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// Fails for a program that is not of the system, and if an argument is not zero that the
/// call does not have.
fn for_the_system(process: &Process, others: &[u64]) -> Result<(), Error> {
    if !process.is_system() {
        return Err(Error::NotAllowed);
    }
    // Nothing from an earlier call is to be taken for the reason of this one.
    process.set_detail(format_args!(""));
    unused(others)
}

/// The number of a user that a program has passed. Users are found by comparing it.
fn whom(number: u64) -> Result<u16, Error> {
    u16::try_from(number).map_err(|_| Error::NotFound)
}

fn kind(number: u64) -> Result<Kind, Error> {
    match u32::try_from(number) {
        Ok(user::STANDARD) => Ok(Kind::Standard),
        Ok(user::ADMINISTRATOR) => Ok(Kind::Administrator),
        _ => Err(Error::BadArgument),
    }
}

fn list(process: &Process, buffer: u64, holds: u64) -> Result<u64, Error> {
    let (all, signed_in) = users::all();
    let fits = usize::try_from(holds).unwrap_or(usize::MAX);
    let mut bytes = Vec::new();
    for found in all.iter().take(fits) {
        let mut info = UserInfo::empty();
        info.number = found.number.into();
        info.kind = if found.kind == Kind::Administrator { user::ADMINISTRATOR } else { user::STANDARD };
        info.picture = found.picture.into();
        for (flag, is_set) in
            [(user::HAS_PASSWORD, found.password.hash().is_some()), (user::SIGNED_IN, signed_in == Some(found.number))]
        {
            if is_set {
                info.flags |= flag;
            }
        }
        info.set_texts(&found.name, &found.folder);
        bytes.extend_from_slice(duffos_abi::bytes_of(&info));
    }
    if !bytes.is_empty() {
        copy_out(process, buffer, &bytes)?;
    }
    Ok(all.len() as u64)
}

fn create(process: &Process, [name, name_len, as_kind, as_picture, ..]: [u64; 6]) -> Result<u64, Error> {
    let name = text_in(process, name, name_len)?;
    change::create(process, &name, kind(as_kind)?, picture(as_picture)?).map(u64::from)
}

fn change(process: &Process, [number, what, value, value_len, ..]: [u64; 6]) -> Result<u64, Error> {
    let number = whom(number)?;
    let what = match what {
        user::NAME => Change::Name(text_in(process, value, value_len)?),
        user::KIND | user::PICTURE if value_len != 0 => return Err(Error::BadArgument),
        user::KIND => Change::Kind(kind(value)?),
        user::PICTURE => Change::Picture(picture(value)?),
        _ => return Err(Error::BadArgument),
    };
    change::change(process, number, what).map(|()| 0)
}

fn remove(process: &Process, number: u64, files: u64) -> Result<u64, Error> {
    let keep = match files {
        user::KEEP_FILES => true,
        user::DELETE_FILES => false,
        _ => return Err(Error::BadArgument),
    };
    change::remove(process, whom(number)?, keep).map(|()| 0)
}

/// What a program wants to change, in its own words.
struct Wish {
    shown: String,
    english: String,
}

impl Say for Wish {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        to.either(&self.english, &self.shown)
    }
}

fn elevate(process: &Process, [shown, shown_len, english, english_len, ..]: [u64; 6]) -> Result<u64, Error> {
    let shown = text_in(process, shown, shown_len)?;
    let english = text_in(process, english, english_len)?;
    if shown.is_empty() && english.is_empty() {
        process.allow_no_more();
        return Ok(0);
    }
    // One line of the log is one line, and nobody is asked with nothing.
    if shown.trim().is_empty() || english.trim().is_empty() || english.chars().any(char::is_control) {
        return Err(Error::BadText);
    }
    rights::elevate(process, &Wish { shown, english }).map(|()| 0)
}

/// Locks the screen or signs the user out. Without accounts there is neither.
fn end(what: u64) -> Result<u64, Error> {
    if users::signed_in().is_none() {
        return Err(Error::NotOffered);
    }
    match what {
        session::LOCK if lock() => Ok(0),
        session::LOCK => Err(Error::NoMemory),
        session::SIGN_OUT => {
            request_sign_out();
            Ok(0)
        }
        _ => Err(Error::BadArgument),
    }
}
