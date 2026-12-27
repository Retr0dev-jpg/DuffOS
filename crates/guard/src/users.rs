//! Who uses this computer: the list of the users, and the text it is kept as.
//!
//! ```text
//! DuffOS users 1
//! last = 2
//!
//! user = 1
//! name = Anna
//! folder = anna
//! kind = administrator
//! picture = 3
//! password = $argon2id$v=19$m=19456,t=2,p=1$...
//! wrong = 0
//!
//! user = 2
//! ...
//!
//! end = 2 users, sum 1b2f00c4
//! ```
//!
//! The text is kept twice ([`crate::homes`]), and the sum at its end says
//! whether one of the two is whole. It has to: one letter that changed in the
//! line with the password keeps somebody out of his own computer while the
//! second copy would have let him in, and one in the name of the folder shows
//! him an empty home.
//!
//! No users at all is a list like any other, and it is written down like one.
//! It says that the computer is used without accounts, which a file that is
//! not there does not.
//!
//! A list of one user or more has an administrator in it. Nothing here takes
//! the last one away.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::crc::crc32;
use duffos_lang::t;

use crate::view::same;

/// The most users a computer has.
pub const MAX_USERS: usize = 16;
/// The longest name of a user, in bytes.
pub const MAX_NAME_BYTES: usize = 64;
/// The longest name of the folder of a user. Names of up to eight letters and
/// digits have no second name on FAT32, so none slips past a comparison.
const MAX_FOLDER_BYTES: usize = 8;
/// The largest number of a user: the key area of an encrypted disk has one
/// byte for it.
const MAX_NUMBER: u16 = 255;
/// The longest text of a password.
const MAX_HASH_BYTES: usize = 256;

/// What a user may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Everything, once he has said so with his password.
    Administrator,
    /// What concerns himself. For the rest he asks an administrator.
    Standard,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Administrator => "administrator",
            Kind::Standard => "standard",
        }
    }
}

/// What is kept of the password of a user.
#[derive(Clone, PartialEq, Eq)]
pub enum Password {
    /// He has none and gets in with a click.
    None,
    /// The text that tells the right one from others. What is in it is the
    /// business of `duffos-secrets`.
    Hash(String),
    /// Nobody knows it any more, because the list was damaged. It lets nobody
    /// in, until an administrator gives him another.
    Lost,
}

impl Password {
    const NONE: &str = "none";
    const LOST: &str = "lost";

    /// What the typed password is to be held against. For [`Self::Lost`] it is
    /// no hash at all, which fits nothing; `None` if there is no password.
    pub fn hash(&self) -> Option<&str> {
        match self {
            Password::None => None,
            Password::Hash(hash) => Some(hash),
            Password::Lost => Some(Self::LOST),
        }
    }

    fn text(&self) -> &str {
        self.hash().unwrap_or(Self::NONE)
    }

    fn parse(text: &str) -> Option<Self> {
        let is_hash = text.starts_with('$') && text.len() <= MAX_HASH_BYTES && text.bytes().all(|byte| byte.is_ascii_graphic());
        match text {
            Self::NONE => Some(Password::None),
            Self::LOST => Some(Password::Lost),
            hash if is_hash => Some(Password::Hash(String::from(hash))),
            _ => None,
        }
    }

    /// Whether it is read again as it is. One that is not would spoil the whole
    /// list, and at the next start nobody would get in.
    fn can_be_kept(&self) -> bool {
        Self::parse(self.text()).as_ref() == Some(self)
    }
}

/// Says nothing of what is in it.
impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Password::None => "None",
            Password::Hash(_) => "Hash(..)",
            Password::Lost => "Lost",
        })
    }
}

/// What becomes of the files of a user who goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Files {
    Delete,
    /// The user with this number gets them.
    KeepFor(u16),
}

/// What is still to be done for a user who goes. As long as it is, he stands
/// in the list, so that whatever a power cut left undone is done at the next
/// start, and so that nobody is given his number or his folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leaving {
    Files(Files),
    /// He was the only one: his folder becomes `/Home` again, and the computer
    /// is used without accounts.
    Home,
}

impl Leaving {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "delete" => Some(Leaving::Files(Files::Delete)),
            "home" => Some(Leaving::Home),
            _ => Some(Leaving::Files(Files::KeepFor(number(text.strip_prefix("keep for ")?)?))),
        }
    }
}

impl fmt::Display for Leaving {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Leaving::Files(Files::Delete) => f.write_str("delete"),
            Leaving::Files(Files::KeepFor(user)) => write!(f, "keep for {user}"),
            Leaving::Home => f.write_str("home"),
        }
    }
}

/// Somebody who uses this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    /// Never that of somebody else, and not soon that of one who is gone.
    pub number: u16,
    /// What he is called, as he likes to be. It can change.
    pub name: String,
    /// The name of his folder. It stays what it was.
    pub folder: String,
    pub kind: Kind,
    /// Which of [`duffos_gfx::icons::PEOPLE`] stands for him.
    pub picture: u8,
    pub password: Password,
    /// Wrong passwords in a row ([`crate::delay`]).
    pub wrong: u32,
    pub(crate) leaving: Option<Leaving>,
}

/// Somebody who is to become a user.
#[derive(Clone, Debug)]
pub struct New {
    pub name: String,
    pub kind: Kind,
    pub picture: u8,
    pub password: Password,
}

/// Why the list was not changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserError {
    NoName,
    NameTooLong,
    /// The name has a line break in it, or something else that is no
    /// character.
    BadName,
    NameTaken,
    TooManyUsers,
    NoSuchUser,
    /// Nobody could do anything for the whole computer any more.
    LastAdministrator,
    /// His files are still being moved, or he is to get those of somebody
    /// else; or the last user is still on his way out, and a first one cannot
    /// come yet.
    Unfinished,
    /// What is to be kept of the password is no such text.
    BadPassword,
}

impl UserError {
    /// The reason, as it stands behind the error. To be translated where it is
    /// shown.
    pub fn words(self) -> &'static str {
        match self {
            UserError::NoName => t!("a user needs a name"),
            UserError::NameTooLong => t!("name is too long"),
            UserError::BadName => t!("the name has something in it that is no character"),
            UserError::NameTaken => t!("there is a user with this name already"),
            UserError::TooManyUsers => t!("there are as many users as a computer can have"),
            UserError::NoSuchUser => t!("there is no such user"),
            UserError::LastAdministrator => t!("this is the only administrator"),
            UserError::Unfinished => t!("the files of a user are still being moved; restart the computer first"),
            UserError::BadPassword => t!("this password cannot be kept"),
        }
    }
}

/// What is wrong with a text that is no list of users. For the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damage {
    /// A part of it is missing, or not what was written.
    NotWhole,
    /// A later DuffOS has written it.
    OtherVersion,
    /// It is whole and still says something that cannot be.
    NoSense,
}

impl fmt::Display for Damage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Damage::NotWhole => "it is not whole",
            Damage::OtherVersion => "it was written by a later version of DuffOS",
            Damage::NoSense => "what it says cannot be",
        })
    }
}

/// The users of a computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Users {
    pub(crate) list: Vec<User>,
    /// The number that was given last. Numbers are not given again at once: an
    /// encrypted disk may still have a password of the one who had it.
    pub(crate) last: u16,
    /// The user whom the files of the computer still have to be moved to: the
    /// first one, until that is done.
    pub(crate) moving: Option<u16>,
}

/// The number of a user, as it stands in the text, and as his folder is called:
/// without a sign or a zero before it.
pub(crate) fn number(text: &str) -> Option<u16> {
    text.parse().ok().filter(|number: &u16| (1..=MAX_NUMBER).contains(number) && number.to_string() == text)
}

/// The name of a user without the blanks around it, if it can be one.
fn check_name(name: &str) -> Result<&str, UserError> {
    let name = name.trim();
    if name.is_empty() {
        Err(UserError::NoName)
    } else if name.len() > MAX_NAME_BYTES {
        Err(UserError::NameTooLong)
    } else if name.chars().any(char::is_control) {
        Err(UserError::BadName)
    } else {
        Ok(name)
    }
}

pub(crate) fn is_folder(name: &str) -> bool {
    (1..=MAX_FOLDER_BYTES).contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// The name of the folder for somebody who is called `name`: its letters and
/// digits, as far as they are plain ones, and a number if that is `taken`.
fn folder_for(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let plain: String = name.chars().filter(char::is_ascii_alphanumeric).take(MAX_FOLDER_BYTES).collect();
    let plain = if plain.is_empty() { String::from("user") } else { plain.to_ascii_lowercase() };
    let mut folder = plain.clone();
    let mut more = 2u32;
    while taken(&folder) {
        let digits = more.to_string();
        folder.clone_from(&plain);
        folder.truncate(MAX_FOLDER_BYTES - digits.len());
        folder.push_str(&digits);
        more += 1;
    }
    folder
}

impl Users {
    /// The users there are. One whose files are still being cleared away is no
    /// user any more.
    pub fn iter(&self) -> impl Iterator<Item = &User> {
        self.list.iter().filter(|user| user.leaving.is_none())
    }

    /// Those who are no users any more, and whose files are still being cleared away.
    pub fn going(&self) -> impl Iterator<Item = &User> {
        self.list.iter().filter(|user| user.leaving.is_some())
    }

    /// Whether this computer is used without accounts.
    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }

    pub fn len(&self) -> usize {
        self.iter().count()
    }

    pub fn get(&self, number: u16) -> Option<&User> {
        self.iter().find(|user| user.number == number)
    }

    fn get_mut(&mut self, number: u16) -> Result<&mut User, UserError> {
        let found = self.list.iter_mut().find(|user| user.number == number && user.leaving.is_none());
        found.ok_or(UserError::NoSuchUser)
    }

    pub fn administrators(&self) -> impl Iterator<Item = &User> {
        self.iter().filter(|user| user.kind == Kind::Administrator)
    }

    /// Who gets the files of the user `leaving`, if they are to be kept: the administrator who has
    /// allowed it, and if that is the one who goes, another administrator. Never whoever just sits
    /// there. `None` only for the last administrator, who cannot go.
    pub fn heir(&self, leaving: u16, allowed_by: Option<u16>) -> Option<u16> {
        let others = || self.administrators().map(|user| user.number).filter(|number| *number != leaving);
        others().find(|number| Some(*number) == allowed_by).or_else(|| others().next())
    }

    fn is_last_administrator(&self, number: u16) -> bool {
        self.administrators().all(|user| user.number == number)
    }

    /// Whether the files of the computer are still to become those of its first user.
    pub fn is_moving(&self) -> bool {
        self.moving.is_some()
    }

    /// Those files are where the first user has them.
    pub fn has_moved(&mut self) {
        self.moving = None;
    }

    /// The user who is signed in without a question: the only one there is, if
    /// he has no password.
    pub fn signs_in_by_himself(&self) -> Option<&User> {
        self.iter().next().filter(|user| self.len() == 1 && user.password == Password::None)
    }

    /// The number for somebody new.
    pub(crate) fn next_number(&self) -> u16 {
        let mut number = self.last;
        loop {
            number = if number >= MAX_NUMBER { 1 } else { number + 1 };
            if self.list.iter().all(|user| user.number != number) {
                return number;
            }
        }
    }

    /// Adds a user and answers his number. The first one is an administrator
    /// whatever he was to be, and the files of the computer become his.
    /// `taken` tells whether there is something of that name in the folder of
    /// the homes.
    pub fn add(&mut self, new: New, taken: impl Fn(&str) -> bool) -> Result<u16, UserError> {
        let name = check_name(&new.name)?;
        if self.iter().any(|user| same(&user.name, name)) {
            return Err(UserError::NameTaken);
        }
        if self.list.len() >= MAX_USERS {
            return Err(UserError::TooManyUsers);
        }
        if !new.password.can_be_kept() {
            return Err(UserError::BadPassword);
        }
        // The files of the last user become those of the computer, and those
        // become the ones of the first user. In the other order they would be
        // nobody's.
        if self.list.iter().any(|user| user.leaving == Some(Leaving::Home)) {
            return Err(UserError::Unfinished);
        }
        let is_first = self.is_empty();
        let user = User {
            number: self.next_number(),
            name: String::from(name),
            folder: folder_for(name, |folder| taken(folder) || self.list.iter().any(|user| user.folder == folder)),
            kind: if is_first { Kind::Administrator } else { new.kind },
            picture: new.picture,
            password: new.password,
            wrong: 0,
            leaving: None,
        };
        self.last = user.number;
        if is_first {
            self.moving = Some(user.number);
        }
        self.list.push(user);
        Ok(self.last)
    }

    /// Gives a user another name. His folder keeps its own.
    pub fn rename(&mut self, number: u16, name: &str) -> Result<(), UserError> {
        let name = check_name(name)?;
        if self.iter().any(|user| user.number != number && same(&user.name, name)) {
            return Err(UserError::NameTaken);
        }
        self.get_mut(number)?.name = String::from(name);
        Ok(())
    }

    pub fn set_picture(&mut self, number: u16, picture: u8) -> Result<(), UserError> {
        self.get_mut(number)?.picture = picture;
        Ok(())
    }

    pub fn set_kind(&mut self, number: u16, kind: Kind) -> Result<(), UserError> {
        if kind != Kind::Administrator && self.is_last_administrator(number) {
            return Err(UserError::LastAdministrator);
        }
        self.get_mut(number)?.kind = kind;
        Ok(())
    }

    /// Gives a user another password. The wrong ones are forgotten with the
    /// one they were wrong for.
    pub fn set_password(&mut self, number: u16, password: Password) -> Result<(), UserError> {
        let user = self.get_mut(number)?;
        if !password.can_be_kept() {
            return Err(UserError::BadPassword);
        }
        user.password = password;
        user.wrong = 0;
        Ok(())
    }

    /// Keeps how many wrong passwords were typed in a row.
    pub fn set_wrong(&mut self, number: u16, wrong: u32) -> Result<(), UserError> {
        self.get_mut(number)?.wrong = wrong;
        Ok(())
    }

    /// Lets a user go. From here on he is none any more;
    /// [`crate::homes::finish`] does the rest. If he is the only one, the
    /// computer is used without accounts again, and nothing of his is deleted,
    /// whatever `files` says.
    pub fn leave(&mut self, number: u16, files: Files) -> Result<(), UserError> {
        let is_only = self.len() == 1;
        if self.get(number).is_none() {
            return Err(UserError::NoSuchUser);
        }
        if !is_only {
            if self.is_last_administrator(number) {
                return Err(UserError::LastAdministrator);
            }
            if let Files::KeepFor(other) = files
                && (other == number || self.get(other).is_none())
            {
                return Err(UserError::NoSuchUser);
            }
        }
        let gets_files = Some(Leaving::Files(Files::KeepFor(number)));
        if self.moving == Some(number) || self.list.iter().any(|user| user.leaving == gets_files) {
            return Err(UserError::Unfinished);
        }
        self.get_mut(number)?.leaving = Some(if is_only { Leaving::Home } else { Leaving::Files(files) });
        Ok(())
    }

    /// Takes a user out of the list for whom everything was done.
    pub(crate) fn forget(&mut self, number: u16) {
        self.list.retain(|user| user.number != number);
    }

    /// Whether this is a list there can be.
    fn makes_sense(&self) -> bool {
        let differ = |same: fn(&User, &User) -> bool| {
            let is_first = |(index, user): (usize, &User)| !self.list[..index].iter().any(|other| same(other, user));
            self.list.iter().enumerate().all(is_first)
        };
        self.list.len() <= MAX_USERS
            && differ(|a, b| a.number == b.number)
            && differ(|a, b| a.folder == b.folder)
            && (self.is_empty() || self.administrators().next().is_some())
            && self.moving.is_none_or(|number| self.get(number).is_some())
    }
}

// --- The text ------------------------------------------------------------------

/// How the text begins, before the number of its version.
const TITLE: &str = "DuffOS users ";
/// The version that is written here. One with something in it that an older
/// system must not pass over has another number.
const VERSION: &str = "1";

/// The last line: how many users are in the list, those who go included, and
/// the sum of everything before the line.
fn end_line(users: usize, before: &str) -> String {
    format!("end = {users} users, sum {:08x}\n", crc32(before.as_bytes()))
}

/// One line, taken apart at its first `=`.
fn line(line: &str) -> Option<(&str, &str)> {
    line.split_once('=').map(|(name, value)| (name.trim(), value.trim()))
}

/// What the one line with this name says.
fn value<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut values = text.lines().filter_map(line).filter(|(found, _)| *found == name);
    values.next().filter(|_| values.next().is_none()).map(|(_, value)| value)
}

/// The names of the lines about a user. Each is there once, except that the last
/// is only there for one who goes.
const LINES: [&str; 8] = ["user", "name", "folder", "kind", "picture", "password", "wrong", "leaving"];

impl User {
    fn write(&self, text: &mut String) {
        let Self { number, name, folder, kind, picture, password, wrong, leaving } = self;
        *text += &format!(
            "\nuser = {number}\nname = {name}\nfolder = {folder}\nkind = {}\npicture = {picture}\n\
             password = {}\nwrong = {wrong}\n",
            kind.name(),
            password.text()
        );
        if let Some(leaving) = leaving {
            *text += &format!("leaving = {leaving}\n");
        }
    }

    /// Reads the lines about one user. With `damaged`, as much as has to be
    /// right for him to be found again: who he is and which folder is his.
    pub(crate) fn read(text: &str, damaged: bool) -> Option<Self> {
        let known = LINES.iter().filter(|name| value(text, name).is_some()).count();
        if !damaged && text.lines().filter(|line| !line.is_empty()).count() != known {
            return None;
        }
        let kind = value(text, "kind").and_then(|kind| {
            [Kind::Administrator, Kind::Standard].into_iter().find(|known| known.name() == kind)
        });
        let name = value(text, "name").filter(|name| check_name(name) == Ok(name))?;
        let leaving = match value(text, "leaving") {
            Some(leaving) => Some(Leaving::parse(leaving)?),
            None => None,
        };
        Some(Self {
            number: number(value(text, "user")?)?,
            name: String::from(name),
            folder: value(text, "folder").filter(|folder| is_folder(folder)).map(String::from)?,
            kind: kind.or(damaged.then_some(Kind::Standard))?,
            picture: value(text, "picture").and_then(|picture| picture.parse().ok()).or(damaged.then_some(0))?,
            password: value(text, "password").and_then(Password::parse).or(damaged.then_some(Password::Lost))?,
            wrong: value(text, "wrong").and_then(|wrong| wrong.parse().ok()).or(damaged.then_some(0))?,
            leaving,
        })
    }
}

/// The parts of the text: what stands before the first user, and then one for
/// each.
pub(crate) fn parts(text: &str) -> (&str, impl Iterator<Item = &str>) {
    const FIRST: &str = "\nuser = ";
    let head = text.find(FIRST).unwrap_or(text.len());
    let mut rest = &text[head..];
    let users = core::iter::from_fn(move || {
        let inside = rest.strip_prefix('\n')?;
        let end = inside.find(FIRST).unwrap_or(inside.len());
        let user = &inside[..end];
        rest = &inside[end..];
        Some(user)
    });
    (&text[..head], users)
}

impl Users {
    /// The text the list is kept as.
    pub fn to_text(&self) -> String {
        let mut text = format!("{TITLE}{VERSION}\nlast = {}\n", self.last);
        if let Some(number) = self.moving {
            text += &format!("moving = {number}\n");
        }
        for user in &self.list {
            user.write(&mut text);
        }
        text.push('\n');
        let end = end_line(self.list.len(), &text);
        text + &end
    }

    /// Reads that text. It is the list that was written, or an error: a text
    /// that is damaged in any way is not taken for another list, and never for
    /// an empty one.
    pub fn parse(text: &[u8]) -> Result<Self, Damage> {
        let text = core::str::from_utf8(text).map_err(|_| Damage::NotWhole)?;
        let version = text.lines().next().and_then(|line| line.strip_prefix(TITLE)).ok_or(Damage::NotWhole)?;
        let last_line = text.strip_suffix('\n').and_then(|text| text.rfind('\n')).ok_or(Damage::NotWhole)? + 1;
        let (body, end) = text.split_at(last_line);
        let (head, users) = parts(body);
        let users: Vec<&str> = users.collect();
        // Another version may end in another way. It still is no list for this
        // system, and what is wrong with it is not that it is damaged.
        if version != VERSION && !version.is_empty() && version.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(Damage::OtherVersion);
        }
        if version != VERSION || end != end_line(users.len(), body) {
            return Err(Damage::NotWhole);
        }
        let read = || {
            let moving = match value(head, "moving") {
                None => None,
                Some(moving) => Some(number(moving)?),
            };
            let users = Self {
                list: users.iter().map(|user| User::read(user, false)).collect::<Option<_>>()?,
                last: value(head, "last")?.parse().ok().filter(|last| *last <= MAX_NUMBER)?,
                moving,
            };
            users.makes_sense().then_some(users)
        };
        read().ok_or(Damage::NoSense)
    }
}

#[cfg(test)]
mod tests;
