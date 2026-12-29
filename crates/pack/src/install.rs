//! Installing a package, taking a program off again, and putting right
//! what an installation that was cut off left behind.
//!
//! A program that was installed lies in a folder of its own, `/Apps/<its
//! name>`, and the registry says so:
//!
//! ```text
//! system/programs/clock = /Apps/Clock/clock.app
//! system/installed/clock/name = Clock
//! system/installed/clock/version = 1.0.0
//! system/installed/clock/folder = /Apps/Clock
//! system/installed/clock/key = ed25519 9c1f...
//! system/installed/clock/needs = "dictionary >= 1.0"
//! ```
//!
//! The first key is what puts the program into the Menu
//! ([`duffos_registry::programs`]); the next three are what the system
//! needs to take the program off again. Then comes one that is there if the package
//! was signed, and says with which key, and one that is there if the program needs
//! others.
//!
//! # What a program needs
//!
//! A package can say that other programs have to be there, or a DuffOS of some version
//! ([`crate::needs`]). [`check`] refuses it as long as they are not. The other way
//! round nothing is refused: who takes a program off that others need, or puts an older
//! version in its place, is told about them ([`Plan::leaves_without`],
//! [`left_without`](crate::needs::left_without)) and may do it.
//!
//! # A program stays its maker's
//!
//! Whoever has a program of one maker, with everything it keeps, is not to get
//! that of another one in its place. So once a package was signed, only a package
//! that the same maker has signed replaces it: not one of somebody else, however
//! well known, and not one that nobody has signed. [`check`] is the one place
//! where that is decided, whoever asks it to install something.
//!
//! What a program has kept in the home folders stays when it is taken off, and is no
//! other maker's either: [`left`].
//!
//! # Nothing is written before everything was checked
//!
//! [`check`] reads the whole package: its head, every file against its sum,
//! what the program in it says about itself. It asks the system whether
//! there is room, whether the folder is free and whether the id is. Up to
//! there nothing was changed, and a package that is refused leaves no
//! trace.
//!
//! # An installation happens whole or not at all
//!
//! [`install`] first writes down what it is about to do, in a file
//! ([`JOURNAL`]). The files of the program are copied to a folder beside
//! `/Apps` ([`NEW`]) and that folder is moved to its place when it is
//! complete; a version that was installed before is moved aside first
//! ([`OLD`]). Then the registry is written, and removing the journal ends
//! the installation. If anything fails on the way, or the computer goes off,
//! the journal is still there: [`recover`] reads it and puts everything
//! back as it was, the old version included. The system calls it when it
//! starts, [`install`] calls it itself when a step fails.
//!
//! A disk may keep what it is told to write in a cache and carry it out in
//! another order, so at three places the installer waits until everything is
//! on the medium ([`System::sync`]): once the journal is written, before it is
//! removed, and before the old version, which nobody could bring back then,
//! is removed.
//!
//! What is written here does not know how files and the registry are
//! reached: it is told through [`System`]. The Installer reaches them with
//! the calls of a program, the kernel with its own functions, and the
//! tests with a volume in memory that can be cut off at every step.

pub mod left;
mod turn;

use alloc::boxed::Box;
use alloc::collections::TryReserveError;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use duffos_lang::{Free, Name, Needed, Plain, Said, Say, Speaker, said, say};
use duffos_registry::programs;

#[cfg(any(test, feature = "signatures"))]
use crate::keys::Keyring;
use crate::needs::{Lack, Lacks, Need, lacking};
use crate::sign::{self, Maker};
use crate::{File, Head, PackError, Sha256, check_program_name, is_id};
pub use left::Aside;
pub use turn::{give_turn_back, take_turn};

/// The folder the programs are installed in, each in a folder of its own.
pub const APPS: &str = "/Apps";
/// Where the installer works.
pub const WORK: &str = "/System/Installer";
/// The folders of programs that are being installed. One is complete only
/// once it has been moved to [`APPS`].
pub const NEW: &str = "/System/Installer/new";
/// The folders of versions that are being replaced, kept until the new
/// version is in place.
pub const OLD: &str = "/System/Installer/old";
/// What is being installed: written before the first change, removed after
/// the last one.
pub const JOURNAL: &str = "/System/Installer/journal.txt";
/// Where packages and updates are kept that were fetched from the network, until they are
/// installed. Nothing in it is of use after the program that has fetched it.
pub const DOWNLOAD: &str = "/System/Installer/download";
/// The keys of what is installed begin with this.
pub const INSTALLED: &str = "system/installed";
/// The first name of the keys of the kinds of files.
const TYPES: &str = "types";
/// The first name of the keys of the programs' own settings.
const SETTINGS: &str = "apps";
/// What a user has said a program may do, and what an administrator has said for everybody. The kernel
/// writes it (`duffos_permits::identity`): of a signed program below the first key, the digits of the key
/// of its maker and its id; of any other one below the second and the digits of the sum of its file,
/// where [`FROM`] says where that was.
pub const PERMISSIONS: [(&str, &str); 2] =
    [("user/permissions/makers", "user/permissions/files"), ("system/permissions/makers", "system/permissions/files")];
pub const FROM: &str = "from";
/// Bytes that are copied at a time.
pub const PIECE_BYTES: usize = 64 * 1024;
/// Bytes of the volume that an installation leaves free in any case: for
/// its journal, for the folders it works in and for the registry, which is
/// written anew.
pub const RESERVE_BYTES: u64 = 32 * 1024;
/// Folders inside folders that are removed; a package has fewer.
const MAX_DEPTH: usize = 8;

/// Something the system could not do, in words.
pub type Failure = Said;

/// A file or folder, as a folder lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub is_folder: bool,
}

/// How much room the volume has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub free_bytes: u64,
    /// Bytes of the pieces the volume hands out to files.
    pub cluster_bytes: u32,
}

/// The volume and the registry, as the installer needs them. Paths begin
/// at the top of the volume; keys are whole keys of the registry.
pub trait System {
    /// What is at `path`: `Some(true)` for a folder, `Some(false)` for a
    /// file, `None` if nothing is there.
    fn find(&mut self, path: &str) -> Result<Option<bool>, Failure>;
    /// What a folder holds.
    fn list(&mut self, folder: &str) -> Result<Vec<Entry>, Failure>;
    /// Makes a folder in a folder that is there.
    fn create_dir(&mut self, path: &str) -> Result<(), Failure>;
    /// Writes a file anew, or adds to its end.
    fn write(&mut self, path: &str, data: &[u8], append: bool) -> Result<(), Failure>;
    /// The bytes of a file, all of them.
    fn read(&mut self, path: &str) -> Result<Vec<u8>, Failure>;
    /// Reads bytes of a file from `at` on, and says how many: none at its end.
    fn read_at(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, Failure>;
    /// Removes a file, or a folder that is empty.
    fn remove(&mut self, path: &str) -> Result<(), Failure>;
    /// Moves a file or folder to another name, in another folder too.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), Failure>;
    /// Waits until every change made so far is where a power cut does not
    /// take it away again.
    fn sync(&mut self) -> Result<(), Failure>;
    /// How much room the volume has.
    fn room(&mut self) -> Result<Room, Failure>;
    /// The text a key of the registry holds, if it holds a text.
    fn value(&mut self, key: &str) -> Option<String>;
    /// Stores a text under a key.
    fn set(&mut self, key: &str, value: &str) -> Result<(), Failure>;
    /// Removes a key. That it was not there is no failure.
    fn unset(&mut self, key: &str) -> Result<(), Failure>;
    /// The keys below a key that hold a text, each with its text.
    fn values(&mut self, below: &str) -> Vec<(String, String)>;
    /// Every key below a key, whatever it holds.
    fn keys(&mut self, below: &str) -> Vec<String>;
    /// The home folders of everybody who uses the computer, by their paths on the volume.
    fn homes(&mut self) -> Vec<String>;
}

/// A program that was installed from a package.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Installed {
    /// The name the system knows the program by.
    pub id: String,
    /// What the program is called.
    pub name: String,
    pub version: String,
    /// The folder that is the program's.
    pub folder: String,
    /// The file the Menu starts; empty if the registry names none.
    pub program: String,
    /// The key its package was signed with, as the registry has it
    /// ([`sign::read_key`]); nothing if it was not signed.
    pub key: Option<String>,
    /// What it needs, as the registry has it; empty if it needs nothing.
    pub needs: String,
}

impl Installed {
    /// What it needs. A list that nobody can read says nothing.
    pub fn needs(&self) -> Vec<Need> {
        Need::list(&self.needs).unwrap_or_default()
    }
}

fn installed_key(id: &str, what: &str) -> String {
    format!("{INSTALLED}/{id}/{what}")
}

/// The last name of a path.
fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The folder a program of this name is installed in.
pub fn folder_of(name: &str) -> String {
    format!("{APPS}/{name}")
}

/// Whether a path is the folder of an installed program: one folder in
/// [`APPS`], and nothing else. What the registry or the journal names is
/// held against this before anything is removed.
pub fn is_program_folder(path: &str) -> bool {
    path.strip_prefix(APPS)
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(|name| check_program_name(name).is_ok())
}

/// What follows `branch` and a separator in a key that lies below that
/// branch. Keys are held together without regard to large and small
/// letters, as the registry does.
fn below<'a>(key: &'a str, branch: &str) -> Option<&'a str> {
    let start = key.get(..branch.len())?;
    start.eq_ignore_ascii_case(branch).then(|| &key[branch.len()..])?.strip_prefix('/')
}

/// Whether `key` is the one called `name` right below `branch`.
fn is_named(key: &str, branch: &str, name: &str) -> bool {
    below(key, branch).is_some_and(|rest| rest.eq_ignore_ascii_case(name))
}

/// The programs that are installed, in the order of their names. A program
/// of which the registry does not say everything is not among them.
pub fn installed(system: &mut impl System) -> Vec<Installed> {
    // A program that finds no memory is over, here as everywhere else.
    let mut found = described_in(system.values(INSTALLED)).expect("no memory for the list of the programs");
    for program in &mut found {
        program.program = system.value(&programs::key_of(&program.id)).unwrap_or_default();
        // A value that is no text says all the same that the program was signed. It is
        // the key of nobody, so nobody replaces the program.
        if program.key.is_none() {
            let own = format!("{INSTALLED}/{}", program.id);
            program.key = system.keys(&own).iter().any(|key| is_named(key, &own, "key")).then(String::new);
        }
    }
    found.sort_by_key(|program| program.name.to_lowercase());
    found
}

/// The programs of which these `values` say everything that has to be known: the keys and texts below
/// [`INSTALLED`]. What stands in other places is left open, and that is the file which the Menu starts.
///
/// It is an error if there is no memory for them. Nobody may take an empty list for an answer: what
/// is in none was never installed, and its id is free for everybody.
pub fn described_in(values: impl IntoIterator<Item = (String, String)>) -> Result<Vec<Installed>, TryReserveError> {
    let mut found: Vec<Installed> = Vec::new();
    for (key, value) in values {
        let Some((id, what)) = below(&key, INSTALLED).and_then(|rest| rest.split_once('/')) else {
            continue;
        };
        let id = id.to_ascii_lowercase();
        if !is_id(&id) {
            continue;
        }
        let index = match found.iter().position(|program| program.id == id) {
            Some(index) => index,
            None => {
                found.try_reserve(1)?;
                found.push(Installed { id, ..Installed::default() });
                found.len() - 1
            }
        };
        match what.to_ascii_lowercase().as_str() {
            "name" => found[index].name = value,
            "version" => found[index].version = value,
            "folder" => found[index].folder = value,
            "key" => found[index].key = Some(value),
            "needs" => found[index].needs = value,
            _ => {}
        }
    }
    found.retain(|program| !program.name.is_empty() && !program.version.is_empty() && is_program_folder(&program.folder));
    Ok(found)
}

// --- Checking ---------------------------------------------------------------------

/// Why a package is not installed. The text reads on after "the package
/// cannot be installed: ", like the one of [`PackError`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The file is no package, or a damaged one.
    Package(PackError),
    /// It is signed, and a signature is not one of what is in it.
    WrongSignature,
    /// The program in it is none, or not the one the package describes.
    Program(Said),
    /// Its id is the one of a program of the system.
    OfTheSystem(String),
    /// The registry names a file for its id, and no package put it there.
    Registered { id: String, file: String },
    /// The program `name` that is installed was signed by `maker`, and this
    /// package was not. It is not known who it was if the registry has no key
    /// that can be read.
    OtherMaker { name: String, maker: Option<Maker> },
    /// The folder it would be installed in is something else's.
    FolderTaken(String),
    /// Programs that it needs are not installed, or too old, or DuffOS is.
    Needs(Vec<Lack>),
    /// The volume has not enough room.
    NoRoom { needs: u64, free: u64 },
    /// An installation is under way.
    Busy,
    /// The system could not be asked.
    System(Failure),
}

impl Say for Refusal {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Refusal::Package(error) => error.say(to),
            Refusal::WrongSignature => {
                say!(to, "its signature is wrong: it was changed after it was signed, or it is damaged")
            }
            Refusal::Program(why) => say!(to, "the program in it cannot be used: {why}", why = why),
            Refusal::OfTheSystem(id) => {
                say!(to, "its program calls itself \"{id}\", which is a program of the system", id = Plain(id))
            }
            Refusal::Registered { id, file } => say!(
                to,
                "the system knows a program \"{id}\" already that no package installed ({file}); it has to be taken out of the registry first",
                id = Plain(id),
                file = Plain(file)
            ),
            Refusal::OtherMaker { name, maker: None } => say!(
                to,
                "{name} was signed, and by whom cannot be read any more. Uninstall {name} first if you want this one",
                name = Name(name)
            ),
            Refusal::OtherMaker { name, maker: Some(maker) } => say!(
                to,
                "{name} was signed by {maker}, and this package is not. Uninstall {name} first if you want this one",
                name = Name(name),
                maker = maker
            ),
            Refusal::FolderTaken(folder) => {
                say!(to, "{folder} is there already and belongs to something else", folder = Plain(folder))
            }
            Refusal::Needs(lacks) => say!(to, "something it needs is missing: {what}", what = Lacks(lacks)),
            Refusal::NoRoom { needs, free } => say!(
                to,
                "it needs {needs} on the volume, and {free} are free",
                needs = Needed(*needs),
                free = Free(*free)
            ),
            Refusal::Busy => say!(to, "another installation has not ended yet"),
            Refusal::System(failure) => failure.say(to),
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// What an installation will do, once [`check`] has found that it can be
/// done. Nobody else can make one, so nothing is installed that was not checked.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Plan {
    /// The folder the program will be in.
    pub folder: String,
    /// The file of the program in that folder: what the Menu will start.
    pub program: String,
    /// The version that is installed now and that this one replaces.
    pub replaces: Option<Installed>,
    /// How the version of the package stands to the installed one:
    /// `Greater` if the package is the newer one.
    pub order: Ordering,
    /// The bytes the installation needs on the volume.
    pub needs_bytes: u64,
    /// Who has signed the package. The registry remembers the key.
    pub maker: Maker,
    /// The names of the installed programs for which this version is too old.
    pub leaves_without: Vec<String>,
    /// Whether it is the program that has kept what is in the home folders under its id: it is
    /// installed, or was, and is of the same maker. Otherwise that is put aside ([`left`]).
    pub knows_its_files: bool,
    /// The version of DuffOS that runs.
    runs: String,
}

/// The bytes that the files of a package take on a volume whose pieces are `cluster_bytes`
/// long: they themselves, each rounded up to whole pieces, its folders with the
/// entries of what is in them, and [`RESERVE_BYTES`].
pub fn needs_bytes(files: &[File], cluster_bytes: u32) -> u64 {
    let cluster = u64::from(cluster_bytes.max(1));
    let whole = |bytes: u64| bytes.div_ceil(cluster).saturating_mul(cluster);
    // An entry of a folder is 32 bytes; a name takes one for every 13
    // characters, and one more.
    let entries = |name: &str| 2 + name.chars().count() as u64 / 13;
    // The folders by their paths in small letters, each with the entries it
    // holds. The folder of the program is the first, and every folder has
    // two entries of its own.
    let mut folders: Vec<(String, u64)> = alloc::vec![(String::new(), 2)];
    let mut needs = 0u64;
    for file in files {
        needs = needs.saturating_add(whole(file.size));
        let mut parts = file.name.split('/').peekable();
        // The folder the next part lies in.
        let mut inside = 0;
        let mut path = String::new();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                folders[inside].1 += entries(part);
                break;
            }
            path.push('/');
            path.push_str(&part.to_ascii_lowercase());
            inside = match folders.iter().position(|(known, _)| *known == path) {
                Some(known) => known,
                None => {
                    folders[inside].1 += entries(part);
                    folders.push((path.clone(), 2));
                    folders.len() - 1
                }
            };
        }
    }
    for (_, held) in &folders {
        needs = needs.saturating_add(whole(held * 32).max(cluster));
    }
    needs.saturating_add(RESERVE_BYTES)
}

/// A part of a package: where it begins, and its bytes.
#[cfg(any(test, feature = "signatures"))]
type Part = (u64, Vec<u8>);

/// Whether what was read at `offset` is the same as in all the parts, as far as they
/// lie there.
#[cfg(any(test, feature = "signatures"))]
fn agrees(parts: &[Part], offset: u64, bytes: &[u8]) -> bool {
    parts.iter().all(|(start, part)| {
        let from = offset.max(*start);
        let to = (offset + bytes.len() as u64).min(start + part.len() as u64);
        from >= to || bytes[(from - offset) as usize..(to - offset) as usize] == part[(from - start) as usize..(to - start) as usize]
    })
}

/// Holds the program of a package against what the package says of it. What was read
/// for it comes to `parts`.
#[cfg(any(test, feature = "signatures"))]
fn check_program(
    head: &Head,
    read: &mut impl FnMut(u64, &mut [u8]) -> bool,
    parts: &mut Vec<Part>,
) -> Result<(), Refusal> {
    use duffos_exe::NoteError;

    let file = head.program();
    let (offset, size) = (file.offset, file.size);
    // Reads inside the file of the program, and nowhere else.
    let inside = |at: u64, into: &mut [u8]| {
        let done = at.checked_add(into.len() as u64).is_some_and(|end| end <= size) && read(offset + at, into);
        if done {
            parts.push((offset + at, into.to_vec()));
        }
        done
    };
    let mut room = alloc::vec![0u8; duffos_exe::MAX_NOTE_BYTES];
    let note = duffos_exe::read_note(size, inside, &mut room).map_err(|error| match error {
        NoteError::Unreadable => Refusal::Package(PackError::Unreadable),
        NoteError::NotAProgram(error) => Refusal::Program(said!(
            "{file} is not a DuffOS program ({error})",
            file = Plain(&file.name),
            error = error
        )),
    })?;
    // The system would not start it, and the version that is installed now
    // would be gone.
    duffos_exe::check_contract(&note).map_err(|error| Refusal::Program(Said::of(&error)))?;
    let description = &head.description;
    let said = |key: &str| note.get(key).map(str::trim).unwrap_or("");
    if said("id") != description.id {
        return Err(Refusal::Program(said!(
            "it says that its id is \"{program}\", and the package says \"{package}\"",
            program = Plain(said("id")),
            package = Plain(&description.id)
        )));
    }
    if said("name") != description.name {
        return Err(Refusal::Program(said!(
            "it says that its name is \"{program}\", and the package says \"{package}\"",
            program = Plain(said("name")),
            package = Plain(&description.name)
        )));
    }
    if said("version") != description.version {
        return Err(Refusal::Program(said!(
            "it says that its version is \"{program}\", and the package says \"{package}\"",
            program = Plain(said("version")),
            package = Plain(&description.version)
        )));
    }
    if !note.is_for_the_menu() {
        return Err(Refusal::Program(said!(
            "it has no window, and does not say that it belongs into the Command Prompt: the Menu cannot start it"
        )));
    }
    Ok(())
}

/// Whether a folder is free, or the one of the version that is replaced.
fn is_free(system: &mut impl System, folder: &str, replaces: Option<&Installed>) -> Result<(), Refusal> {
    let own = replaces.is_some_and(|old| old.folder.eq_ignore_ascii_case(folder));
    match own || system.find(folder).map_err(Refusal::System)?.is_none() {
        true => Ok(()),
        false => Err(Refusal::FolderTaken(String::from(folder))),
    }
}

/// Whether the system is as [`check`] has found it. The user may have taken long to
/// answer: what is installed now is what the package was held against, or nobody has
/// asked whose it is, and undoing an installation is only safe where the folder and the
/// journal were its own.
fn is_as_checked(system: &mut impl System, head: &Head, plan: &Plan) -> Result<(), Failure> {
    let refused = |refusal: Refusal| Said::of(&refusal);
    if system.find(JOURNAL)?.is_some() {
        return Err(refused(Refusal::Busy));
    }
    let installed = installed(system);
    let there = installed.iter().find(|program| program.id == head.description.id);
    if there != plan.replaces.as_ref() || !lacking(&head.description.needs, &installed, &plan.runs).is_empty() {
        return Err(said!("Another program was installed or taken off meanwhile"));
    }
    is_free(system, &plan.folder, plan.replaces.as_ref()).map_err(refused)
}

/// Reads a package and says whether it can be installed, without changing
/// anything. `len` is the length of the file; `read` fills the slice it is
/// given with the bytes of the file from an offset on, and returns `false`
/// if it could not. `keys` are those that count on this computer, `runs` is the
/// version of DuffOS that runs on it.
///
/// What comes back is the head of the package and what [`install`] will
/// do with it. A refusal says why in words for the user.
#[cfg(any(test, feature = "signatures"))]
pub fn check(
    system: &mut impl System,
    keys: &Keyring,
    runs: &str,
    len: u64,
    mut read: impl FnMut(u64, &mut [u8]) -> bool,
) -> Result<(Head, Plan), Refusal> {
    use crate::needs::left_without;
    use crate::{Kind, check_sum, compare_versions, read_head};

    let head = read_head(len, &mut read).map_err(Refusal::Package)?;
    let mut maker = keys.maker(Kind::Package, &head.sum, &head.signatures).map_err(|_| Refusal::WrongSignature)?;
    // The program is looked at first and its verdict comes last: what it was read from
    // has to be the file with the sum, and the package can change between two readings.
    let mut parts = Vec::new();
    let program = check_program(&head, &mut read, &mut parts);
    let mut room = alloc::vec![0u8; PIECE_BYTES];
    for file in &head.files {
        let mut is_same = true;
        let same_read = |offset, into: &mut [u8]| {
            let done = read(offset, into);
            is_same &= !done || agrees(&parts, offset, into);
            done
        };
        check_sum(file, same_read, &mut room).map_err(Refusal::Package)?;
        if !is_same {
            return Err(Refusal::Package(PackError::FileSum { name: file.name.clone() }));
        }
    }
    drop(room);
    program?;
    let description = &head.description;
    if programs::of_the_system(&description.id).is_some() {
        return Err(Refusal::OfTheSystem(description.id.clone()));
    }
    if system.find(JOURNAL).map_err(Refusal::System)?.is_some() {
        return Err(Refusal::Busy);
    }
    let folder = folder_of(&description.name);
    let installed = installed(system);
    let replaces = installed.iter().find(|program| program.id == description.id).cloned();
    if replaces.is_none()
        && let Some(file) = system.value(&programs::key_of(&description.id))
    {
        return Err(Refusal::Registered {
            id: description.id.clone(),
            file,
        });
    }
    // Once it was signed, only the same maker replaces it.
    if let Some(Installed { name, key: Some(old), .. }) = &replaces {
        let old = sign::read_key(old);
        let same = old.and_then(|old| keys.same_maker(Kind::Package, &old, &head.signatures));
        maker = same.ok_or_else(|| Refusal::OtherMaker {
            name: name.clone(),
            maker: old.map(|old| keys.holder(Kind::Package, &old)),
        })?;
    }
    let left_by = system.value(&left::note_of(&description.id)).and_then(|note| sign::read_key(&note));
    let is_back = left_by.is_some_and(|old| keys.same_maker(Kind::Package, &old, &head.signatures).is_some());
    is_free(system, &folder, replaces.as_ref())?;
    let lacks = lacking(&description.needs, &installed, runs);
    if !lacks.is_empty() {
        return Err(Refusal::Needs(lacks));
    }
    let room = system.room().map_err(Refusal::System)?;
    let needs = needs_bytes(&head.files, room.cluster_bytes);
    if needs > room.free_bytes {
        return Err(Refusal::NoRoom {
            needs,
            free: room.free_bytes,
        });
    }
    let order = match &replaces {
        Some(old) => compare_versions(&description.version, &old.version),
        None => Ordering::Greater,
    };
    let plan = Plan {
        program: format!("{folder}/{}", head.program().name),
        folder,
        knows_its_files: replaces.is_some() || is_back,
        replaces,
        order,
        needs_bytes: needs,
        maker,
        leaves_without: left_without(&installed, &description.id, Some(&description.version))
            .into_iter()
            .map(|program| program.name.clone())
            .collect(),
        runs: String::from(runs),
    };
    Ok((head, plan))
}

// --- The journal ------------------------------------------------------------------

/// What an installation that is under way is doing: enough to undo it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Journal {
    /// The id of the program that is being installed.
    pub id: String,
    /// The folder it is being installed in.
    pub folder: String,
    /// The version that was installed before, as the registry had it.
    pub old: Option<Installed>,
    /// The files of an earlier program that it is not to get.
    pub aside: Vec<Aside>,
}

impl Journal {
    /// The journal as the text of its file.
    pub fn text(&self) -> String {
        let mut text = format!("id = {}\nfolder = {}\n", self.id, self.folder);
        if let Some(old) = &self.old {
            text.push_str(&format!(
                "old-name = {}\nold-version = {}\nold-folder = {}\nold-program = {}\n",
                old.name, old.version, old.folder, old.program
            ));
            // Only where there is one: a DuffOS from before the signatures can be
            // started again, and puts nothing right after a line it does not know.
            if let Some(key) = &old.key {
                text.push_str(&format!("old-key = {key}\n"));
            }
            if !old.needs.is_empty() {
                text.push_str(&format!("old-needs = {}\n", old.needs));
            }
        }
        for Aside { to, .. } in &self.aside {
            text.push_str(&format!("aside = {to}\n"));
        }
        // What shows that the file was written to its end.
        text.push_str("end\n");
        text
    }

    /// Reads a journal. Nothing comes back for a text that was not written
    /// to its end or that names what no installation would: such a journal
    /// is not acted on.
    pub fn parse(text: &str) -> Option<Self> {
        let mut journal = Journal::default();
        let mut old = Installed::default();
        let mut aside = Vec::new();
        let mut ended = false;
        for line in text.lines() {
            let line = line.trim();
            if line == "end" {
                ended = true;
                break;
            }
            let (key, value) = line.split_once('=')?;
            let value = String::from(value.trim());
            match key.trim() {
                "id" => journal.id = value,
                "folder" => journal.folder = value,
                "old-name" => old.name = value,
                "old-version" => old.version = value,
                "old-folder" => old.folder = value,
                "old-program" => old.program = value,
                "old-key" => old.key = Some(value),
                "old-needs" => old.needs = value,
                "aside" => aside.push(value),
                _ => return None,
            }
        }
        if !ended || !is_id(&journal.id) || !is_program_folder(&journal.folder) {
            return None;
        }
        journal.aside = aside.iter().map(|to| Aside::read(to, &journal.id)).collect::<Option<_>>()?;
        if old != Installed::default() {
            if old.name.is_empty() || old.version.is_empty() || !is_program_folder(&old.folder) {
                return None;
            }
            old.id = journal.id.clone();
            journal.old = Some(old);
        }
        Some(journal)
    }
}

// --- Removing what lies around ----------------------------------------------------

/// Removes a file, or a folder with everything in it. That nothing is
/// there is no failure.
pub(crate) fn remove_tree(system: &mut impl System, path: &str, depth: usize) -> Result<(), Failure> {
    match system.find(path)? {
        None => Ok(()),
        Some(false) => system.remove(path),
        Some(true) => {
            if depth >= MAX_DEPTH {
                return Err(said!("{path} lies too deep in folders to be removed", path = Plain(path)));
            }
            for entry in system.list(path)? {
                remove_tree(system, &format!("{path}/{}", entry.name), depth + 1)?;
            }
            system.remove(path)
        }
    }
}

/// Removes everything a folder holds, and leaves the folder.
fn clear(system: &mut impl System, folder: &str) -> Result<(), Failure> {
    if system.find(folder)? != Some(true) {
        return Ok(());
    }
    for entry in system.list(folder)? {
        remove_tree(system, &format!("{folder}/{}", entry.name), 0)?;
    }
    Ok(())
}

/// Makes a folder unless it is there.
pub(crate) fn ensure_folder(system: &mut impl System, folder: &str) -> Result<(), Failure> {
    match system.find(folder)? {
        Some(true) => Ok(()),
        Some(false) => Err(said!(
            "{folder} is a file, and the installer needs a folder there",
            folder = Plain(folder)
        )),
        None => system.create_dir(folder),
    }
}

// --- Installing -------------------------------------------------------------------

/// Why an installation that was begun did not end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallError {
    /// A step failed, and what had been done was undone: everything is as
    /// it was before.
    Undone(Failure),
    /// A step failed, and undoing failed as well. The journal is still
    /// there: the system undoes the rest when it starts next.
    Left { why: Failure, undoing: Failure },
}

impl Say for InstallError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            InstallError::Undone(why) => say!(to, "{why}. Nothing was changed", why = why),
            InstallError::Left { why, undoing } => say!(
                to,
                "{why}. What had been done could not be undone ({undoing}); the system undoes it when it starts next",
                why = why,
                undoing = undoing
            ),
        }
    }
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// Writes the registry as it is with this program installed.
fn register(system: &mut impl System, installed: &Installed) -> Result<(), Failure> {
    let Installed { id, name, version, folder, program, key, needs } = installed;
    system.set(&installed_key(id, "name"), name)?;
    system.set(&installed_key(id, "version"), version)?;
    system.set(&installed_key(id, "folder"), folder)?;
    match key {
        Some(key) => system.set(&installed_key(id, "key"), key)?,
        None => system.unset(&installed_key(id, "key"))?,
    }
    if needs.is_empty() {
        system.unset(&installed_key(id, "needs"))?;
    } else {
        system.set(&installed_key(id, "needs"), needs)?;
    }
    // The Menu is told last, and anew: the file under this key may be
    // another one than before though it has the same path.
    system.unset(&programs::key_of(id))?;
    if program.is_empty() { Ok(()) } else { system.set(&programs::key_of(id), program) }
}

/// Why [`copy_files`] stopped.
pub(crate) enum CopyError {
    /// The file with the package ends too early, or cannot be read.
    Unreadable,
    /// This file in it does not have the sum any more that the head names.
    Changed(String),
    System(Failure),
}

impl From<Failure> for CopyError {
    fn from(failure: Failure) -> Self {
        CopyError::System(failure)
    }
}

/// Copies files out of a package, or out of an update of the system, into the folder
/// `into`, which it makes, with the folders they lie in. `progress` is told the name of
/// the file that is being copied and the bytes copied so far.
pub(crate) fn copy_files(
    system: &mut impl System,
    files: &[File],
    into: &str,
    read: &mut impl FnMut(u64, &mut [u8]) -> bool,
    progress: &mut impl FnMut(&str, u64),
) -> Result<(), CopyError> {
    let mut copied = 0u64;
    let mut made: Vec<String> = Vec::new();
    let mut buffer = alloc::vec![0u8; PIECE_BYTES];
    system.create_dir(into)?;
    for file in files {
        // The folders the file lies in.
        let mut path = String::from(into);
        let mut parts = file.name.split('/').peekable();
        while let Some(part) = parts.next() {
            path.push('/');
            path.push_str(part);
            if parts.peek().is_none() {
                break;
            }
            let lower = path.to_ascii_lowercase();
            if !made.contains(&lower) {
                system.create_dir(&path)?;
                made.push(lower);
            }
        }
        // Its bytes, summed up as they are copied: what is written is what
        // the package was made with, or the installation stops.
        progress(&file.name, copied);
        let mut sum = Sha256::new();
        let mut done = 0u64;
        if file.size == 0 {
            system.write(&path, &[], false)?;
        }
        while done < file.size {
            let piece = usize::try_from(file.size - done).unwrap_or(usize::MAX).min(buffer.len());
            if !read(file.offset + done, &mut buffer[..piece]) {
                return Err(CopyError::Unreadable);
            }
            sum.update(&buffer[..piece]);
            system.write(&path, &buffer[..piece], done > 0)?;
            done += piece as u64;
            copied += piece as u64;
            progress(&file.name, copied);
        }
        if sum.finish() != file.sum {
            return Err(CopyError::Changed(file.name.clone()));
        }
    }
    Ok(())
}

/// The steps of an installation, up to the removal of the journal.
fn run(
    system: &mut impl System,
    head: &Head,
    plan: &Plan,
    aside: &[Aside],
    read: &mut impl FnMut(u64, &mut [u8]) -> bool,
    progress: &mut impl FnMut(&str, u64),
) -> Result<(), Failure> {
    let description = &head.description;
    let staging = format!("{NEW}/{}", description.name);
    copy_files(system, &head.files, &staging, read, progress).map_err(|error| match error {
        CopyError::Unreadable => said!("The package could not be read to its end"),
        CopyError::Changed(name) => said!("The package changed while it was read ({file})", file = Plain(name)),
        CopyError::System(failure) => failure,
    })?;
    // The old version makes room, and the Menu forgets it for the moment.
    if let Some(old) = &plan.replaces {
        system.unset(&programs::key_of(&description.id))?;
        if system.find(&old.folder)?.is_some() {
            system.rename(&old.folder, &format!("{OLD}/{}", base(&old.folder)))?;
        }
    }
    system.rename(&staging, &plan.folder)?;
    // Before anybody can start it from the Menu.
    for Aside { from, to } in aside {
        system.rename(from, to)?;
    }
    let installed = Installed {
        id: description.id.clone(),
        name: description.name.clone(),
        version: description.version.clone(),
        folder: plan.folder.clone(),
        program: plan.program.clone(),
        key: plan.maker.key().map(sign::key_text),
        needs: Need::text(&description.needs),
    };
    register(system, &installed)?;
    system.sync()?;
    system.remove(JOURNAL)
}

/// Installs a package that [`check`] has found good: `head` and `plan` are
/// what it returned, `read` reads the same file. `progress` is told the
/// name of the file that is being copied and the bytes copied so far, of
/// [`Head::bytes`]. Answers which files of an earlier program with the same id were
/// put aside: the user is to be told where they are.
///
/// When this returns, the program is installed whole, or nothing has
/// changed, or (if the system could not even undo) the journal is left for
/// [`recover`] at the next start.
pub fn install(
    system: &mut impl System,
    head: &Head,
    plan: &Plan,
    mut read: impl FnMut(u64, &mut [u8]) -> bool,
    mut progress: impl FnMut(&str, u64),
) -> Result<Vec<Aside>, InstallError> {
    is_as_checked(system, head, plan).map_err(InstallError::Undone)?;
    // Not earlier, for the check: whoever only looks at a package may not look into the home folders
    // of others.
    let aside = if plan.knows_its_files { Vec::new() } else { left::to_put_aside(system, &head.description.id).map_err(InstallError::Undone)? };
    // Before the journal is there, nothing has to be undone. What lies in
    // the working folders now is left over from earlier and belongs to
    // nothing: it goes, so that whatever is there later is this
    // installation's.
    let prepared = (|| {
        for folder in [APPS, WORK, NEW, OLD] {
            ensure_folder(system, folder)?;
        }
        clear(system, NEW)?;
        clear(system, OLD)?;
        let journal = Journal {
            id: head.description.id.clone(),
            folder: plan.folder.clone(),
            old: plan.replaces.clone(),
            aside: aside.clone(),
        };
        system.write(JOURNAL, journal.text().as_bytes(), false)?;
        system.sync()
    })();
    if let Err(why) = prepared {
        // A journal that was written in part says nothing, and goes.
        return match remove_tree(system, JOURNAL, 0) {
            Ok(()) => Err(InstallError::Undone(why)),
            Err(undoing) => Err(InstallError::Left { why, undoing }),
        };
    }
    match run(system, head, plan, &aside, &mut read, &mut progress) {
        Ok(()) => {
            // The old version is of no use any more, once nothing can bring
            // the journal back. If it cannot be removed now, the next start
            // removes it.
            let _ = system.sync().and_then(|()| clear(system, OLD));
            Ok(aside)
        }
        Err(why) => match recover(system) {
            Ok(_) => Err(InstallError::Undone(why)),
            Err(undoing) => Err(InstallError::Left { why, undoing }),
        },
    }
}

// --- Putting right ----------------------------------------------------------------

/// What [`recover`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recovered {
    /// No installation was under way.
    Nothing,
    /// An installation had not ended. It was undone: nothing of it is
    /// left, and the version that was installed before is back.
    Undone { id: String, folder: String, back: Option<Box<Installed>> },
    /// There was a journal that could not be read. What it stood for is
    /// not known; the versions that had been moved aside are back where
    /// their place was free.
    Unreadable,
}

impl fmt::Display for Recovered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Recovered::Nothing => f.write_str("no installation was under way"),
            Recovered::Undone { id, folder, back: None } => write!(
                f,
                "the installation of {id} in {folder} had not ended; it was undone, and nothing of it is left"
            ),
            Recovered::Undone {
                id,
                folder,
                back: Some(old),
            } => write!(
                f,
                "the installation of {id} in {folder} had not ended; it was undone, and {} {} is back",
                old.name, old.version
            ),
            Recovered::Unreadable => {
                f.write_str("an installation had not ended, and what it was doing cannot be read; what it left was removed")
            }
        }
    }
}

/// Whether there is something for [`recover`] to do: a journal, or something in the working
/// folders. Changes nothing. A program asks this before it takes the turn for putting right.
pub fn is_unfinished(system: &mut impl System) -> Result<bool, Failure> {
    if system.find(JOURNAL)?.is_some() {
        return Ok(true);
    }
    for folder in [NEW, OLD] {
        if system.find(folder)? == Some(true) && !system.list(folder)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Undoes an installation that did not end: the one the journal tells of.
/// Without a journal it removes what lies in the working folders, which
/// belongs to nothing then. It can be called again after it failed or was
/// cut off itself: it goes on where the volume shows that it stopped.
pub fn recover(system: &mut impl System) -> Result<Recovered, Failure> {
    let journal = match system.find(JOURNAL)? {
        None => None,
        Some(true) => {
            remove_tree(system, JOURNAL, 0)?;
            None
        }
        Some(false) => {
            let bytes = system.read(JOURNAL)?;
            Some(core::str::from_utf8(&bytes).ok().and_then(Journal::parse))
        }
    };
    clear(system, NEW)?;
    let found = match journal {
        None => {
            clear(system, OLD)?;
            return Ok(Recovered::Nothing);
        }
        Some(None) => {
            // Nobody knows what was being done. A version that was moved
            // aside goes back if its place is free; the rest is removed
            // below.
            if system.find(OLD)? == Some(true) {
                for entry in system.list(OLD)? {
                    let place = folder_of(&entry.name);
                    if entry.is_folder && is_program_folder(&place) && system.find(&place)?.is_none() {
                        system.rename(&format!("{OLD}/{}", entry.name), &place)?;
                    }
                }
            }
            Recovered::Unreadable
        }
        Some(Some(journal)) => {
            match &journal.old {
                Some(old) => {
                    // If the old version was moved aside, what is in the
                    // folder now is the new one, or nothing.
                    let aside = format!("{OLD}/{}", base(&old.folder));
                    if system.find(&aside)?.is_some() {
                        remove_tree(system, &journal.folder, 0)?;
                        system.rename(&aside, &old.folder)?;
                    }
                    register(system, old)?;
                }
                None => {
                    remove_tree(system, &journal.folder, 0)?;
                    system.unset(&programs::key_of(&journal.id))?;
                    for what in ["name", "version", "folder", "key", "needs"] {
                        system.unset(&installed_key(&journal.id, what))?;
                    }
                }
            }
            for aside in &journal.aside {
                left::put_back(system, aside)?;
            }
            Recovered::Undone {
                id: journal.id,
                folder: journal.folder,
                back: journal.old.map(Box::new),
            }
        }
    };
    system.sync()?;
    system.remove(JOURNAL)?;
    clear(system, OLD)?;
    Ok(found)
}

/// Removes what is of no use after a start of the system: what a download has left behind
/// that the power cut off, and the turn of a program that does not run any more
/// ([`take_turn`]). For the start alone, after [`recover`]: a program can be fetching
/// something later. Returns whether there was a download.
pub fn tidy(system: &mut impl System) -> Result<bool, Failure> {
    turn::forget(system)?;
    let is_there = system.find(DOWNLOAD)?.is_some();
    remove_tree(system, DOWNLOAD, 0)?;
    Ok(is_there)
}

// --- Taking a program off ---------------------------------------------------------

/// Why a program was not taken off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UninstallError {
    /// No program with this id was installed from a package.
    NotInstalled(String),
    /// An installation is under way.
    Busy,
    /// A step failed. What was done so far stays done; taking the program
    /// off again goes on from there.
    Failed(Failure),
}

impl Say for UninstallError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            UninstallError::NotInstalled(id) => say!(to, "no program \"{id}\" was installed from a package", id = Plain(id)),
            UninstallError::Busy => say!(to, "an installation has not ended yet"),
            UninstallError::Failed(failure) => failure.say(to),
        }
    }
}

impl fmt::Display for UninstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// A program that was taken off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removed {
    /// What the registry said of the program.
    pub program: Installed,
    /// Why files of it are still in [`OLD`], if some are: the system
    /// removes them when it starts next.
    pub left: Option<Failure>,
    /// Why the files it has kept in the home folder could not all be deleted, if they were to be.
    pub kept: Option<Failure>,
}

/// Takes an installed program off: out of the Menu, off the volume, and
/// out of the registry, with its own settings, what it was allowed, and every kind of file
/// that was set to open with it. A copy of the program that is running
/// goes on running until it is closed.
///
/// What it has kept in the home folders stays, and there is a note whose that is ([`left`]). If
/// `delete_in` names one of those, its files there are deleted.
///
/// If this is cut off, the program is partly gone and still listed as
/// installed; doing it again finishes it.
pub fn uninstall(system: &mut impl System, id: &str, delete_in: Option<&str>) -> Result<Removed, UninstallError> {
    let failed = UninstallError::Failed;
    let own = format!("{INSTALLED}/{id}");
    let keys: Vec<String> = if is_id(id) {
        system.keys(&own).into_iter().filter(|key| below(key, &own).is_some()).collect()
    } else {
        Vec::new()
    };
    if keys.is_empty() {
        return Err(UninstallError::NotInstalled(String::from(id)));
    }
    let held = system.values(&own);
    if system.find(JOURNAL).map_err(failed)?.is_some() {
        return Err(UninstallError::Busy);
    }
    let said = |what: &str| held.iter().find(|(key, _)| is_named(key, &own, what)).map(|(_, value)| value.clone());
    let program = Installed {
        id: String::from(id),
        name: said("name").unwrap_or_default(),
        version: said("version").unwrap_or_default(),
        folder: said("folder").unwrap_or_default(),
        program: system.value(&programs::key_of(id)).unwrap_or_default(),
        key: said("key"),
        needs: said("needs").unwrap_or_default(),
    };
    // Out of the Menu first: from here on nobody starts it.
    system.unset(&programs::key_of(id)).map_err(failed)?;
    // Its folder leaves its place in one step. What the registry names is
    // only removed if it is the folder of a program.
    if is_program_folder(&program.folder) && system.find(&program.folder).map_err(failed)?.is_some() {
        for folder in [WORK, OLD] {
            ensure_folder(system, folder).map_err(failed)?;
        }
        clear(system, OLD).map_err(failed)?;
        system
            .rename(&program.folder, &format!("{OLD}/{}", base(&program.folder)))
            .map_err(failed)?;
    }
    // Out of the registry: the kinds of files that open with it, its own
    // settings, and last what says that it is installed.
    for (key, value) in system.values(TYPES) {
        let names_it = key.rsplit('/').next().is_some_and(|what| what.eq_ignore_ascii_case("program")) && value == id;
        if names_it {
            system.unset(&key).map_err(failed)?;
        }
    }
    let settings = format!("{SETTINGS}/{id}");
    for key in system.keys(&settings) {
        if below(&key, &settings).is_some() {
            system.unset(&key).map_err(failed)?;
        }
    }
    // Whoever installs it again is asked again. An id is one program's at a time, so whoever its
    // maker is, no other one is meant.
    for (makers, files) in PERMISSIONS {
        for key in system.keys(makers) {
            let about = below(&key, makers).and_then(|rest| rest.split('/').nth(1));
            if about.is_some_and(|about| about.eq_ignore_ascii_case(id)) {
                system.unset(&key).map_err(failed)?;
            }
        }
        // One that nobody has signed is known by its file, which was in this folder.
        for (from, file) in system.values(files) {
            let was_here = is_program_folder(&program.folder) && below(&file, &program.folder).is_some();
            let Some((record, _)) = from.rsplit_once('/').filter(|(_, what)| was_here && what.eq_ignore_ascii_case(FROM)) else {
                continue;
            };
            // Where it was goes last: whoever has to do this again finds the rest by it.
            for key in system.keys(record).iter().filter(|key| **key != from).chain([&from]) {
                system.unset(key).map_err(failed)?;
            }
        }
    }
    let kept = delete_in.and_then(|home| left::delete(system, &left::folder_in(home, id)).err());
    left::note(system, id, program.key.as_deref()).map_err(failed)?;
    for key in &keys {
        system.unset(key).map_err(failed)?;
    }
    let left = clear(system, OLD).err();
    Ok(Removed { program, left, kept })
}

#[cfg(test)]
pub(crate) mod tests;
