//! What happens on the disk when users come and go.
//!
//! ```text
//! /System/Users/users.txt     the list of the users, and once more in users.old
//! /System/Users/1/Registry    the settings of the user with the number 1
//! /System/Users/1/Recycle     his Recycle Bin
//! /Users/anna                 his home folder
//! ```
//!
//! # The list decides
//!
//! Whatever is to happen is written into the list first; that is the moment at
//! which it has happened. What follows from it on the disk, folders that are
//! moved and files that are deleted, [`finish`] does, and it can be done again
//! from any point: the power may go after every single step. The system calls
//! it at each start before anybody signs in, and after each change.
//!
//! * **The first user.** From the moment he is in the list there are accounts.
//!   `/Home` becomes his folder by a rename, nothing is copied; so do the
//!   Recycle Bin and the settings of the programs.
//! * **A user goes.** His files are deleted or go to somebody else, and his
//!   number stays taken until that is done.
//! * **The last user goes.** The way of the first one back.
//!
//! # A list that cannot be read
//!
//! It never lets anybody in. There are three ways back for whoever owns the
//! computer, and he needs the next one only if the one before does not help:
//!
//! 1. The second copy, without a word but for a line in the log ([`load`]).
//! 2. If there is no list, or the volume cannot find its way to it, and there is
//!    nothing on the disk that a user would have left behind, then there never
//!    were any: the computer is used without accounts, as it was.
//! 3. The installation medium. The panel does not say so: only that nobody can
//!    sign in, and that the files are still there. What starts from the medium
//!    makes a new list of what is left of the old one and of the folders on the
//!    disk ([`rebuild`]), and gives one administrator another password. Whoever
//!    can start the computer from another medium holds everything on its disk
//!    anyway; if the disk is encrypted, he has to open it first.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::{Access, FileSystem, FsError, Metadata, WriteMode, path};
use duffos_lang::tf;

use crate::users::{Damage, Files, Kind, Leaving, MAX_USERS, New, Password, User, UserError, Users, is_folder, number, parts};
use crate::view::{BIN, HOME, HOMES, KEPT, KEPT_BIN, KEPT_REGISTRY, home_of, kept_of, same};

/// The list of the users.
pub const FILE: &str = "/System/Users/users.txt";
/// The same once more.
pub const COPY: &str = "/System/Users/users.old";
/// A list that is not written to its end. It says nothing.
const UNFINISHED: &str = "/System/Users/users.new";
/// A larger file is no list of users.
const MAX_FILE_BYTES: u64 = 32 * 1024;
/// The registry of a computer without accounts, and what in it goes with the
/// first user: how files are opened, what is noted for whoever uses the computer, and
/// the settings of the programs.
const REGISTRY: &str = "/System/Registry";
const PERSONAL: [&str; 3] = ["types.txt", "user.txt", "apps"];
/// The folder of a home that the files of somebody who went are put into.
const DOCUMENTS: &str = "Documents";

/// What is needed of the volume the system is on. Paths are disk paths. Every file
/// system is one, also where nobody says which it is (`dyn FileSystem`).
pub trait Volume {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError>;
    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError>;
    /// The bytes of a small file from its beginning, as many as `buffer` holds.
    fn read(&mut self, path: &str, buffer: &mut [u8]) -> Result<usize, FsError>;
    /// Writes a file anew.
    fn write(&mut self, path: &str, data: &[u8]) -> Result<(), FsError>;
    fn create_dir(&mut self, path: &str) -> Result<(), FsError>;
    /// Removes a file or an empty folder.
    fn remove(&mut self, path: &str) -> Result<(), FsError>;
    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError>;
    /// Puts a file in the place of another one, without a moment at which
    /// neither is there.
    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError>;
    /// Waits until every change made so far is where a power cut does not take
    /// it away again.
    fn sync(&mut self) -> Result<(), FsError>;
    /// Whose a file or folder is, where the volume keeps that.
    fn access(&mut self, path: &str) -> Result<Access, FsError>;
    fn set_access(&mut self, path: &str, access: Access) -> Result<(), FsError>;
}

impl<T: FileSystem + ?Sized> Volume for T {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        FileSystem::list(self, path)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        FileSystem::metadata(self, path)
    }

    fn read(&mut self, path: &str, buffer: &mut [u8]) -> Result<usize, FsError> {
        FileSystem::read_at(self, path, 0, buffer)
    }

    fn write(&mut self, path: &str, data: &[u8]) -> Result<(), FsError> {
        FileSystem::write(self, path, data, WriteMode::Replace)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        FileSystem::create_dir(self, path)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        FileSystem::remove(self, path)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        FileSystem::rename(self, from, to)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        FileSystem::replace(self, from, to)
    }

    fn sync(&mut self) -> Result<(), FsError> {
        FileSystem::sync(self)
    }

    fn access(&mut self, path: &str) -> Result<Access, FsError> {
        FileSystem::access(self, path)
    }

    fn set_access(&mut self, path: &str, access: Access) -> Result<(), FsError> {
        FileSystem::set_access(self, path, access)
    }
}

// --- Small steps ---------------------------------------------------------------

/// What is at a path, if anything is. In a file there is nothing.
fn find(volume: &mut (impl Volume + ?Sized), path: &str) -> Result<Option<Metadata>, FsError> {
    match volume.metadata(path) {
        Ok(found) => Ok(Some(found)),
        Err(FsError::NotFound | FsError::NotAFolder) => Ok(None),
        Err(error) => Err(error),
    }
}

/// What is in a folder; nothing if it is not there.
fn list(volume: &mut (impl Volume + ?Sized), folder: &str) -> Result<Vec<Metadata>, FsError> {
    match volume.list(folder) {
        Err(FsError::NotFound | FsError::NotAFolder) => Ok(Vec::new()),
        listed => listed,
    }
}

/// Makes sure that a folder is there, in one that is there.
fn make_folder(volume: &mut (impl Volume + ?Sized), path: &str) -> Result<(), FsError> {
    match find(volume, path)? {
        Some(found) if found.is_dir => Ok(()),
        Some(_) => Err(FsError::NotAFolder),
        None => volume.create_dir(path),
    }
}

/// Makes sure that a home folder belongs to its user, where the volume keeps whose
/// things are. What is in it counts as his by its place, whatever number it has.
fn give(volume: &mut (impl Volume + ?Sized), home: &str, user: u16) -> Result<(), FsError> {
    let owner = u32::from(user);
    match volume.access(home) {
        Ok(access) if access.owner != owner => volume.set_access(home, Access { owner, ..access }),
        Ok(_) | Err(FsError::Unsupported(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

fn remove_if_there(volume: &mut (impl Volume + ?Sized), path: &str) -> Result<(), FsError> {
    match volume.remove(path) {
        Err(FsError::NotFound) => Ok(()),
        removed => removed,
    }
}

/// Removes a folder if nothing is in it.
fn remove_if_empty(volume: &mut (impl Volume + ?Sized), folder: &str) -> Result<(), FsError> {
    match remove_if_there(volume, folder) {
        Err(FsError::FolderNotEmpty) => Ok(()),
        removed => removed,
    }
}

/// Removes a folder with everything in it, from the inside out. It goes down
/// into the folders one by one, not by calling itself: nobody knows how deep
/// they are.
fn remove_tree(volume: &mut (impl Volume + ?Sized), folder: &str) -> Result<(), FsError> {
    let mut open = Vec::from([String::from(folder)]);
    while let Some(folder) = open.last().cloned() {
        let before = open.len();
        for entry in list(volume, &folder)? {
            let path = path::join(&folder, &entry.name);
            if entry.is_dir {
                open.push(path);
            } else {
                volume.remove(&path)?;
            }
        }
        if open.len() == before {
            remove_if_there(volume, &folder)?;
            open.pop();
        }
    }
    Ok(())
}

/// Moves what is at `from` to `to`, if there is something at `from` and nothing
/// in its way: that is how a move looks that is still to be made. An empty
/// folder is not in the way.
fn move_over(volume: &mut (impl Volume + ?Sized), from: &str, to: &str) -> Result<bool, FsError> {
    if find(volume, from)?.is_none() {
        return Ok(false);
    }
    if let Some(taken) = find(volume, to)? {
        if !taken.is_dir {
            return Ok(false);
        }
        match volume.remove(to) {
            Err(FsError::FolderNotEmpty) => return Ok(false),
            removed => removed?,
        }
    }
    volume.rename(from, to)?;
    Ok(true)
}

// --- The two copies of the list ------------------------------------------------

/// What was wrong with a copy of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unread {
    Missing,
    Volume(FsError),
    Damage(Damage),
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unread::Missing => f.write_str("it is not there"),
            Unread::Volume(error) => write!(f, "it cannot be read ({error})"),
            Unread::Damage(damage) => write!(f, "{damage}"),
        }
    }
}

/// The bytes of a copy.
fn read_file(volume: &mut (impl Volume + ?Sized), file: &str) -> Result<Vec<u8>, Unread> {
    let found = find(volume, file).map_err(Unread::Volume)?.ok_or(Unread::Missing)?;
    if found.is_dir || found.size > MAX_FILE_BYTES {
        return Err(Unread::Damage(Damage::NotWhole));
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(found.size as usize).map_err(|_| Unread::Volume(FsError::NoMemory))?;
    bytes.resize(found.size as usize, 0);
    let length = volume.read(file, &mut bytes).map_err(Unread::Volume)?;
    bytes.truncate(length);
    Ok(bytes)
}

fn read_list(volume: &mut (impl Volume + ?Sized), file: &str) -> Result<Users, Unread> {
    Users::parse(&read_file(volume, file)?).map_err(Unread::Damage)
}

/// The numbers of the users for whom something is kept. A folder with another
/// name is none of a user, and says nothing about whether there are any.
fn kept_numbers(volume: &mut (impl Volume + ?Sized)) -> Result<BTreeSet<u16>, FsError> {
    let folders = list(volume, KEPT)?.into_iter().filter(|entry| entry.is_dir);
    Ok(folders.filter_map(|entry| number(&entry.name)).collect())
}

/// Whether there is something on the disk that says that this computer has had
/// users: what is kept for one, or homes where there is no `/Home`. A folder
/// `/Users` beside `/Home` is one that somebody has made: that name had no
/// meaning before there were users.
fn has_traces(volume: &mut (impl Volume + ?Sized)) -> Result<bool, FsError> {
    Ok(!kept_numbers(volume)?.is_empty()
        || (find(volume, HOME)?.is_none() && list(volume, HOMES)?.iter().any(|entry| entry.is_dir)))
}

/// Whether the files are where they are on a computer without accounts: in
/// `/Home`, and nobody has a home of his own.
fn is_without_homes(volume: &mut (impl Volume + ?Sized)) -> Result<bool, FsError> {
    Ok(find(volume, HOME)?.is_some() && !list(volume, HOMES)?.iter().any(|entry| entry.is_dir))
}

/// What [`load`] has found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    /// The users; an empty list for a computer without accounts. `None` if
    /// nobody can say who they are: then nobody is let in.
    pub users: Option<Users>,
    /// What the log has to warn of.
    pub trouble: Option<String>,
    /// The two copies are not the same, and the list is to be saved: what one
    /// of them says is not true any more. It may be a password that was
    /// changed.
    pub save: bool,
}

/// Reads the list of the users. The first copy is always the newer one.
pub fn load(volume: &mut (impl Volume + ?Sized)) -> Loaded {
    let first = read_list(volume, FILE);
    let second = read_list(volume, COPY);
    let nobody_knows = |trouble| Loaded { users: None, trouble: Some(trouble), save: false };
    match (first, second) {
        (Ok(users), second) => {
            let trouble = second.as_ref().err().map(|unread| format!("{COPY}: {unread}; the other copy is good"));
            Loaded { save: second.as_ref() != Ok(&users), users: Some(users), trouble }
        }
        (Err(unread), Ok(users)) => Loaded {
            users: Some(users),
            trouble: Some(format!("{FILE}: {unread}; the second copy was used")),
            save: true,
        },
        (Err(Unread::Missing), Err(Unread::Missing)) => match has_traces(volume) {
            Ok(false) => Loaded { users: Some(Users::default()), trouble: None, save: false },
            Ok(true) => nobody_knows(format!("neither {FILE} nor its copy is there, and there are folders of users")),
            Err(error) => nobody_knows(format!(
                "neither {FILE} nor its copy is there, and nobody knows whether there were users ({error})"
            )),
        },
        (Err(first), Err(second)) => {
            // The power went while the folder of the list was made or taken
            // away, and the volume has it half. A list that can be read and is
            // damaged is another matter: there was one.
            let has_list = [first, second].iter().any(|unread| matches!(unread, Unread::Damage(_)));
            let there_were_none = !has_list && is_without_homes(volume) == Ok(true);
            let trouble = format!("{FILE}: {first}; {COPY}: {second}");
            if there_were_none {
                let trouble = format!("{trouble}; {HOME} is there and no home of a user, so there are none");
                Loaded { users: Some(Users::default()), trouble: Some(trouble), save: false }
            } else {
                nobody_knows(trouble)
            }
        }
    }
}

/// Writes the list, both copies of it. Whenever the power goes, one of them is
/// whole, and the first is as new as the second or newer.
pub fn save(volume: &mut (impl Volume + ?Sized), users: &Users) -> Result<(), FsError> {
    let text = users.to_text();
    make_folder(volume, KEPT)?;
    for file in [FILE, COPY] {
        volume.write(UNFINISHED, text.as_bytes())?;
        // What takes the place of a whole list has to be whole on the disk, and
        // not only in its cache.
        volume.sync()?;
        volume.replace(UNFINISHED, file)?;
        volume.sync()?;
    }
    Ok(())
}

/// Why a change to the list was not made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    User(UserError),
    Volume(FsError),
}

impl From<UserError> for Failure {
    fn from(error: UserError) -> Self {
        Failure::User(error)
    }
}

impl From<FsError> for Failure {
    fn from(error: FsError) -> Self {
        Failure::Volume(error)
    }
}

/// Changes the list of the users, in the memory and on the disk. If it cannot
/// be written, it stays what it was.
pub fn change<T>(
    volume: &mut (impl Volume + ?Sized),
    users: &mut Users,
    change: impl FnOnce(&mut Users) -> Result<T, UserError>,
) -> Result<T, Failure> {
    let mut changed = users.clone();
    let answer = change(&mut changed)?;
    if let Err(error) = save(volume, &changed) {
        // One of the copies may have the change. The next start would find it
        // there, and nobody has been told of it.
        let _ = save(volume, users);
        return Err(error.into());
    }
    *users = changed;
    Ok(answer)
}

/// Adds a user and answers his number. [`finish`] is to be called next: it
/// makes his folders, or makes those of the computer his.
pub fn create(volume: &mut (impl Volume + ?Sized), users: &mut Users, new: New) -> Result<u16, Failure> {
    // Somebody has made a file of that name while there were no accounts. No
    // user could have a home, and once the list says that there are users it
    // would be too late to say so.
    if find(volume, HOMES)?.is_some_and(|found| !found.is_dir) {
        return Err(FsError::NotAFolder.into());
    }
    let there = list(volume, HOMES)?;
    let taken = |folder: &str| there.iter().any(|entry| same(&entry.name, folder));
    change(volume, users, |users| users.add(new, taken))
}

// --- What follows from the list ------------------------------------------------

/// Something that [`finish`] has done, for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Did {
    /// The home folder of the computer is that of this user now.
    Moved { name: String, home: String },
    /// Everything of this user is gone, except for what is in the folder
    /// `kept`, if there is one.
    Removed { name: String, kept: Option<String> },
    /// The last user is gone, and the computer is used without accounts. His
    /// files are in the folder named, mostly `/Home`.
    WithoutAccounts { name: String, home: String },
}

/// Makes the files of the computer those of its first user. Answers whether
/// there was a home folder to move.
fn move_to(volume: &mut (impl Volume + ?Sized), user: &User) -> Result<bool, FsError> {
    let kept = kept_of(user.number);
    let registry = path::join(&kept, KEPT_REGISTRY);
    for folder in [HOMES, KEPT, &kept, &registry] {
        make_folder(volume, folder)?;
    }
    let moved = move_over(volume, HOME, &home_of(&user.folder))?;
    move_over(volume, BIN, &path::join(&kept, KEPT_BIN))?;
    for name in PERSONAL {
        move_over(volume, &path::join(REGISTRY, name), &path::join(&registry, name))?;
    }
    volume.sync()?;
    Ok(moved)
}

/// Makes the files of the last user those of the computer. Answers where his
/// home folder is now.
fn move_back(volume: &mut (impl Volume + ?Sized), user: &User) -> Result<String, FsError> {
    let (home, kept) = (home_of(&user.folder), kept_of(user.number));
    move_over(volume, &home, HOME)?;
    move_over(volume, &path::join(&kept, KEPT_BIN), BIN)?;
    make_folder(volume, REGISTRY)?;
    for name in PERSONAL {
        move_over(volume, &path::join(&path::join(&kept, KEPT_REGISTRY), name), &path::join(REGISTRY, name))?;
    }
    // Somebody has made a folder /Home and put something into it: both stay.
    Ok(keep(volume, user, HOME)?.unwrap_or(String::from(HOME)))
}

/// Puts the home folder of a user into the documents in another one, `home`,
/// if it is still there. Answers where it is then.
fn keep(volume: &mut (impl Volume + ?Sized), user: &User, home: &str) -> Result<Option<String>, FsError> {
    let from = home_of(&user.folder);
    if find(volume, &from)?.is_none() {
        return Ok(None);
    }
    make_folder(volume, home)?;
    let documents = path::join(home, DOCUMENTS);
    make_folder(volume, &documents)?;
    let named = |name: &str| tf!("Files of {name}", name = name);
    let (mut name, mut more) = (if user.name.contains(path::SEPARATOR) { named(&user.folder) } else { named(&user.name) }, 1);
    loop {
        let to = path::join(&documents, &if more == 1 { name.clone() } else { format!("{name} {more}") });
        match volume.rename(&from, &to) {
            Ok(()) => return Ok(Some(to)),
            Err(FsError::AlreadyExists) if more < 100 => more += 1,
            // What somebody is called need not be the name of a folder.
            Err(FsError::InvalidName | FsError::NameTooLong) if name != named(&user.folder) => name = named(&user.folder),
            Err(error) => return Err(error),
        }
    }
}

/// Does what follows from the list and is not done yet, whatever the power cut
/// left: moves the files of the computer to its first user, and back from its
/// last, clears away what users have left who are gone, makes the folders of
/// those who are there. `done` is told of what the log should know.
///
/// To be called at each start before anybody signs in, and after each change.
/// Until it has moved `/Home`, nobody may make the folder of the first user:
/// its place would be taken. If there is an error, the next call goes on from
/// there; the list is as it says in the meantime. Somebody whose files cannot be
/// cleared away is in nobody's way: everything else is done, and the error is
/// told in the end.
pub fn finish(volume: &mut (impl Volume + ?Sized), users: &mut Users, mut done: impl FnMut(Did)) -> Result<(), FsError> {
    if let Some(user) = users.moving.and_then(|number| users.get(number)).cloned() {
        let moved = move_to(volume, &user)?;
        users.has_moved();
        save(volume, users)?;
        if moved {
            done(Did::Moved { name: user.name, home: home_of(&user.folder) });
        }
    }
    let mut trouble = Ok(());
    let going: Vec<User> = users.going().cloned().collect();
    for user in going {
        match clear_away(volume, users, &user) {
            Ok(did) => done(did),
            Err(error) => trouble = trouble.and(Err(error)),
        }
    }
    if users.is_empty() {
        // As long as somebody stands in the list, it is needed.
        trouble?;
        *users = Users::default();
        return clear(volume);
    }
    if find(volume, UNFINISHED)?.is_some() {
        volume.remove(UNFINISHED)?;
    }
    for user in users.iter() {
        let (home, kept) = (home_of(&user.folder), kept_of(user.number));
        for folder in [HOMES, &home, &kept, &path::join(&kept, KEPT_REGISTRY), &path::join(&kept, KEPT_BIN)] {
            make_folder(volume, folder)?;
        }
        give(volume, &home, user.number)?;
    }
    trouble
}

/// Does what is still to be done for a user who goes, and takes him out of the
/// list.
fn clear_away(volume: &mut (impl Volume + ?Sized), users: &mut Users, user: &User) -> Result<Did, FsError> {
    let did = take_files(volume, users, user)?;
    forget(volume, users, user.number)?;
    Ok(did)
}

/// Does on the disk what is still to be done for a user who goes: his files are
/// deleted, or somebody else gets them. That can take long, and nothing in the list
/// changes meanwhile. He stands in it until [`forget`] takes him out, so nobody gets
/// his number or his folder.
///
/// It is not to be done twice at the same time, nor together with [`finish`].
pub fn take_files(volume: &mut (impl Volume + ?Sized), users: &Users, user: &User) -> Result<Did, FsError> {
    let name = user.name.clone();
    let did = match user.leaving {
        Some(Leaving::Home) => Did::WithoutAccounts { home: move_back(volume, user)?, name },
        Some(Leaving::Files(Files::KeepFor(number))) => {
            // Whoever is to get them cannot go before he has them. If the list
            // says something else, they are not deleted for it.
            let home = users.get(number).map_or(String::from(HOME), |user| home_of(&user.folder));
            Did::Removed { kept: keep(volume, user, &home)?, name }
        }
        _ => {
            remove_tree(volume, &home_of(&user.folder))?;
            Did::Removed { kept: None, name }
        }
    };
    volume.sync()?;
    remove_tree(volume, &kept_of(user.number))?;
    Ok(did)
}

/// Takes a user out of the list of whom nothing is left on the disk ([`take_files`]).
pub fn forget(volume: &mut (impl Volume + ?Sized), users: &mut Users, number: u16) -> Result<(), FsError> {
    users.forget(number);
    save(volume, users)
}

/// Removes the folder with the list, once that says that there are no users.
/// First goes whatever is there of a user, and only when it is gone for good the
/// list: without that it would mean that there are users, and nobody would get
/// in.
fn clear(volume: &mut (impl Volume + ?Sized)) -> Result<(), FsError> {
    if find(volume, KEPT)?.is_none() {
        return Ok(());
    }
    for number in kept_numbers(volume)? {
        remove_tree(volume, &kept_of(number))?;
    }
    remove_if_empty(volume, HOMES)?;
    volume.sync()?;
    for file in [UNFINISHED, COPY, FILE] {
        remove_if_there(volume, file)?;
    }
    remove_if_empty(volume, KEPT)?;
    volume.sync()
}

// --- A list out of nothing ------------------------------------------------------

/// Makes a list out of what is left of a damaged one, and of the folders that
/// are there: each home folder has a user again. Whoever cannot be read any
/// more is called like his folder, and his password lets nobody in
/// ([`Password::Lost`]). There is an administrator among them.
///
/// Nothing is written. It is for the program that repairs a system from
/// another medium: it asks who the owner is, makes him an administrator
/// ([`Users::set_kind`]), gives him a password ([`Users::set_password`]) and saves
/// the list.
pub fn rebuild(volume: &mut (impl Volume + ?Sized)) -> Result<Users, FsError> {
    let mut homes: BTreeSet<String> = list(volume, HOMES)?
        .into_iter()
        .filter(|entry| entry.is_dir)
        .map(|entry| entry.name.to_ascii_lowercase())
        .filter(|name| is_folder(name))
        .collect();
    let mut numbers = kept_numbers(volume)?;
    let mut users = Users::default();
    let texts = [FILE, COPY].map(|file| {
        let mut text = String::from_utf8_lossy(&read_file(volume, file).unwrap_or_default()).into_owned();
        // The line at the end belongs to nobody, or the last user would never be
        // a whole one.
        text.truncate(text.rfind("\nend = ").unwrap_or(text.len()));
        text
    });
    // First whoever is whole in one of the two, then what is left of the rest.
    for (damaged, text) in [false, true].into_iter().flat_map(|damaged| texts.iter().map(move |text| (damaged, text))) {
        for user in parts(text).1.filter_map(|part| User::read(part, damaged)) {
            // Somebody whose folder is not there is somebody whose lines cannot
            // be trusted. Only the first user has none, as long as the files of
            // the computer were not moved to him.
            let is_new = users.list.len() < MAX_USERS && users.list.iter().all(|other| other.number != user.number);
            let is_moving = homes.is_empty() && users.list.is_empty() && find(volume, HOME)?.is_some();
            if is_new && (is_moving || homes.remove(&user.folder)) {
                users.moving = is_moving.then_some(user.number);
                numbers.remove(&user.number);
                users.last = users.last.max(user.number);
                // Whoever was to go is there again, with his files. He does not
                // get in.
                let password = if user.leaving.is_some() { Password::Lost } else { user.password };
                users.list.push(User { password, leaving: None, ..user });
            }
        }
    }
    users.list.sort_by_key(|user| user.number);
    // One folder and one number that belong to nobody belong together.
    let mut spare = numbers.first().copied().filter(|_| numbers.len() == 1 && homes.len() == 1);
    users.last = numbers.last().copied().unwrap_or_default().max(users.last);
    for folder in homes.into_iter().take(MAX_USERS - users.list.len()) {
        let number = spare.take().unwrap_or_else(|| users.next_number());
        users.last = users.last.max(number);
        users.list.push(User {
            number,
            name: folder.clone(),
            folder,
            kind: Kind::Standard,
            picture: 0,
            password: Password::Lost,
            wrong: 0,
            leaving: None,
        });
    }
    if users.administrators().next().is_none()
        && let Some(first) = users.list.first_mut()
    {
        first.kind = Kind::Administrator;
    }
    Ok(users)
}

#[cfg(test)]
mod tests;
