//! Users: who uses this computer, as [`crate::call::USERS_LIST`] and the calls after it
//! have them. No password is in here: they are typed into a panel of the system.

use crate::{Plain, SystemInfo};

/// Numbers of a [`crate::UserInfo`], and of the calls about users.
pub mod user {
    use duffos_lang::t;

    /// The most users a computer has.
    pub const MOST: usize = 16;
    /// The longest name of a user, in bytes.
    pub const MAX_NAME_BYTES: usize = 64;

    /// What a user may do: what concerns himself, or everything there is on the
    /// computer, once he has said so.
    pub const STANDARD: u32 = 0;
    pub const ADMINISTRATOR: u32 = 1;

    /// Flags of a user: he has a password; he is the one who is signed in.
    pub const HAS_PASSWORD: u32 = 1 << 0;
    pub const SIGNED_IN: u32 = 1 << 1;

    /// What [`crate::call::USER_CHANGE`] changes: the name, which is a text, the kind,
    /// or the number of the picture.
    pub const NAME: u64 = 0;
    pub const KIND: u64 = 1;
    pub const PICTURE: u64 = 2;

    /// What [`crate::call::ERROR_DETAIL`] has when something was refused because no
    /// administrator has allowed it. A program of the system can have him asked
    /// ([`crate::call::ELEVATE`]) and do it once more. It is a text and not an error of its
    /// own, because to every other program it says why, and that is all there is to it.
    pub const NEEDS_ADMINISTRATOR: &str = t!("only an administrator may do this");

    /// What becomes of the files of a user who is removed ([`crate::call::USER_REMOVE`]):
    /// the administrator who has allowed it gets them (another one if it is he who goes), or
    /// they are deleted. Those of the only user always stay: they become the files of the
    /// computer.
    pub const KEEP_FILES: u64 = 0;
    pub const DELETE_FILES: u64 = 1;
}

/// What [`crate::call::SESSION`] does.
pub mod session {
    /// The screen shows nothing until whoever is signed in has given the password.
    pub const LOCK: u64 = 0;
    /// All programs end, and somebody else can sign in. A program that holds work which
    /// is not saved is asked first, and the user can still think better of it there.
    pub const SIGN_OUT: u64 = 1;
}

/// A user, as [`crate::call::USERS_LIST`] writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct UserInfo {
    /// The number of the user, which stays the same whatever else changes.
    pub number: u32,
    /// [`user::STANDARD`] or [`user::ADMINISTRATOR`].
    pub kind: u32,
    /// Which of the drawn pictures stands for the user.
    pub picture: u32,
    /// Flags of [`user`]: [`user::HAS_PASSWORD`] and the one after it.
    pub flags: u32,
    /// The name, filled up with zeros.
    pub name: [u8; user::MAX_NAME_BYTES],
    /// The name of the folder in `/Users`, filled up with zeros.
    pub folder: [u8; 8],
}

// SAFETY: `repr(C)`, integers only, and no gaps: four of four bytes, then bytes, a
// multiple of four of them.
unsafe impl Plain for UserInfo {}

impl UserInfo {
    /// A record that says nothing, to be filled.
    pub const fn empty() -> Self {
        Self {
            number: 0,
            kind: user::STANDARD,
            picture: 0,
            flags: 0,
            name: [0; user::MAX_NAME_BYTES],
            folder: [0; 8],
        }
    }

    pub fn name(&self) -> &str {
        text(&self.name)
    }

    pub fn folder(&self) -> &str {
        text(&self.folder)
    }

    /// Puts the two names into the record.
    pub fn set_texts(&mut self, name: &str, folder: &str) {
        SystemInfo::put_text(&mut self.name, name);
        SystemInfo::put_text(&mut self.folder, folder);
    }
}

fn text(field: &[u8]) -> &str {
    let len = field.iter().position(|&byte| byte == 0).unwrap_or(field.len());
    core::str::from_utf8(&field[..len]).unwrap_or("")
}
