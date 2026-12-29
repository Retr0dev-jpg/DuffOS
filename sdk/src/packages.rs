//! Packages: installing a program from one, listing the programs that
//! were installed, and taking one off again.
//!
//! This is [`duffos_pack::install`] with the volume and the registry
//! reached through the calls of a program ([`Here`]). Only a program of
//! the system gets anywhere with it: the folder of the installed programs
//! and the keys that tell of them are the system's, and any other program
//! is refused at the first change.
//!
//! A program that installs others needs the feature `signatures`: nothing is
//! installed without a look at who has signed it.
//!
//! ```ignore
//! let mut here = packages::Here;
//! let (keys, _) = packages::known_makers();
//! let (head, plan) = packages::check_file(&mut here, "/Home/clock-1.0.0.duff", &keys)?;
//! packages::install_file(&mut here, "/Home/clock-1.0.0.duff", &head, &plan, |_, _| {})?;
//! ```

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::Error;
use duffos_lang::{Catalogue, Plain, Said, said, t};
use duffos_pack::install::{self, Entry, Room, System, left};
use duffos_pack::needs::left_without;
#[cfg(feature = "signatures")]
use duffos_pack::keys;
pub use duffos_pack::install::{
    APPS, Aside, DOWNLOAD, Failure, InstallError, Installed, Plan, Recovered, Refusal, Removed, UninstallError, WORK,
};
#[cfg(feature = "signatures")]
pub use duffos_pack::keys::{Keyring, check_maker_name};
pub use duffos_pack::sign::{Key, fingerprint};
pub use duffos_pack::{Description, ENDING, Head, Maker, PackError, Sha256, compare_versions, has_signature};

use crate::appearance::look;
use crate::programs::{self, About, AboutError};
use crate::registry::{self, Value};
use crate::system::{self, Activity, LogLevel};
use crate::users::{self, User};
use crate::{env, fs, lang, time};

/// The volume and the registry as a program reaches them.
pub struct Here;

/// What could not be done with the file or folder at `path`: a text with
/// `{path}` and `{error}` in it.
pub(crate) fn failed(text: &'static str, path: &str, error: Error) -> Failure {
    Said::new(text, &[("path", &Plain(path)), ("error", &fs::describe(error))])
}

impl System for Here {
    fn find(&mut self, path: &str) -> Result<Option<bool>, Failure> {
        match fs::metadata(path) {
            Ok(found) => Ok(Some(found.is_folder)),
            Err(Error::NotFound) => Ok(None),
            Err(error) => Err(failed(t!("{path} cannot be looked at: {error}"), path, error)),
        }
    }

    fn list(&mut self, folder: &str) -> Result<Vec<Entry>, Failure> {
        let entries = fs::list(folder).map_err(|error| failed(t!("{path} cannot be listed: {error}"), folder, error))?;
        Ok(entries
            .into_iter()
            .map(|entry| Entry {
                name: entry.name,
                is_folder: entry.is_folder,
            })
            .collect())
    }

    fn create_dir(&mut self, path: &str) -> Result<(), Failure> {
        fs::create_dir(path).map_err(|error| failed(t!("{path} cannot be made: {error}"), path, error))
    }

    fn write(&mut self, path: &str, data: &[u8], append: bool) -> Result<(), Failure> {
        let written = if append { fs::append(path, data) } else { fs::write(path, data) };
        written.map_err(|error| failed(t!("{path} cannot be written: {error}"), path, error))
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, Failure> {
        fs::read(path).map_err(|error| failed(t!("{path} cannot be read: {error}"), path, error))
    }

    fn read_at(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, Failure> {
        fs::read_at(path, at, into).map_err(|error| failed(t!("{path} cannot be read: {error}"), path, error))
    }

    fn remove(&mut self, path: &str) -> Result<(), Failure> {
        fs::remove(path).map_err(|error| failed(t!("{path} cannot be removed: {error}"), path, error))
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), Failure> {
        fs::rename(from, to).map_err(|error| {
            said!(
                "{from} cannot be moved to {to}: {error}",
                from = Plain(from),
                to = Plain(to),
                error = fs::describe(error)
            )
        })
    }

    fn sync(&mut self) -> Result<(), Failure> {
        fs::sync("/").map_err(|error| said!("The disk cannot write down what was changed: {error}", error = fs::describe(error)))
    }

    fn room(&mut self) -> Result<Room, Failure> {
        let volume = fs::volume()
            .map_err(|error| said!("The volume does not say how much room it has: {error}", error = fs::describe(error)))?;
        Ok(Room {
            free_bytes: volume.free_bytes,
            cluster_bytes: volume.cluster_bytes,
        })
    }

    fn value(&mut self, key: &str) -> Option<String> {
        registry::read_text(key)
    }

    fn set(&mut self, key: &str, value: &str) -> Result<(), Failure> {
        registry::write(key, &Value::Text(String::from(value)))
            .map(|_| ())
            .map_err(|error| said!("{key} cannot be stored in the registry: {error}", key = Plain(key), error = error))
    }

    fn unset(&mut self, key: &str) -> Result<(), Failure> {
        registry::remove(key)
            .map(|_| ())
            .map_err(|error| said!("{key} cannot be taken out of the registry: {error}", key = Plain(key), error = error))
    }

    fn values(&mut self, below: &str) -> Vec<(String, String)> {
        registry::list(below)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(key, value)| match value {
                Value::Text(text) => Some((key, text)),
                _ => None,
            })
            .collect()
    }

    fn keys(&mut self, below: &str) -> Vec<String> {
        registry::list(below).unwrap_or_default().into_iter().map(|(key, _)| key).collect()
    }

    fn homes(&mut self) -> Vec<String> {
        let users = users::list().unwrap_or_default();
        if users.is_empty() { Vec::from([String::from(HOME)]) } else { users.iter().map(home_of).collect() }
    }
}

/// The home folder of whoever is signed in, as every program knows it.
const HOME: &str = "/Home";

/// Where the home folder of a user is on the volume.
fn home_of(user: &User) -> String {
    format!("/Users/{}", user.folder)
}

/// Reads the bytes of the file at `path` from `offset` on until `into` is
/// full; `false` if the file ends before that or cannot be read.
pub(crate) fn read_whole(path: &str, offset: u64, into: &mut [u8]) -> bool {
    let mut done = 0;
    while done < into.len() {
        match fs::read_at(path, offset + done as u64, &mut into[done..]) {
            Ok(0) | Err(_) => return false,
            Ok(count) => done += count,
        }
    }
    true
}

/// Reads the package in the file at `path` and says whether it can be
/// installed, and what installing it will do. Nothing is changed. `keys` are those
/// that count here ([`known_makers`]).
#[cfg(feature = "signatures")]
pub fn check_file(here: &mut Here, path: &str, keys: &Keyring) -> Result<(Head, Plan), Refusal> {
    let found = fs::metadata(path).map_err(|error| Refusal::System(failed(t!("{path} cannot be read: {error}"), path, error)))?;
    if found.is_folder {
        return Err(Refusal::Package(PackError::NotAPackage(t!("it is a folder"))));
    }
    install::check(here, keys, &crate::system::version(), found.size, |offset, into| read_whole(path, offset, into))
}

/// The most files that are read in the folder with the keys of makers.
#[cfg(feature = "signatures")]
const MAX_KEY_FILES: usize = 100;

/// The makers this computer has a name for: those that the system comes with, and
/// those that a user has said to trust ([`trust`]). A file with a key that is not
/// what it has to be is not believed; it is in the list, with the reason, for the
/// log.
#[cfg(feature = "signatures")]
pub fn known_makers() -> (Keyring, Vec<(String, &'static str)>) {
    let mut known = Keyring::of_the_system(crate::env::is_test());
    let mut left_out = Vec::new();
    let files = match fs::list(keys::FOLDER) {
        Ok(files) => files,
        Err(error) => {
            // The folder is there from the first maker on.
            if error != Error::NotFound {
                left_out.push((String::from(keys::FOLDER), "the folder cannot be read"));
            }
            return (known, left_out);
        }
    };
    for (index, file) in files.into_iter().filter(|entry| !entry.is_folder).enumerate() {
        let path = format!("{}/{}", keys::FOLDER, file.name);
        let mut read = || {
            if index >= MAX_KEY_FILES {
                return Err("there are too many files in this folder");
            }
            if file.size > keys::MAX_FILE_BYTES as u64 {
                return Err("it is too long");
            }
            let bytes = fs::read(&path).map_err(|_| "it cannot be read")?;
            let text = core::str::from_utf8(&bytes).map_err(|_| "it is not text")?;
            known.add(&file.name, text)
        };
        if let Err(why) = read() {
            left_out.push((path, why));
        }
    }
    (known, left_out)
}

/// From now on the holder of `key` is known on this computer, under this name
/// ([`check_maker_name`]): their packages are no longer those of somebody unknown.
/// It is what a user has said, and an administrator.
#[cfg(feature = "signatures")]
pub fn trust(name: &str, key: &Key) -> Result<(), Failure> {
    let here = &mut Here;
    if here.find(keys::FOLDER)?.is_none() {
        here.create_dir(keys::FOLDER)?;
    }
    here.write(&format!("{}/{}", keys::FOLDER, keys::file_name(key)), keys::file_text(name, key).as_bytes(), false)?;
    here.sync()
}

/// The longest file of texts that is read out of a package.
const MAX_TEXTS_BYTES: u64 = 256 * 1024;

/// What the package in the file at `path` says of its program, in the language
/// in use: the package brings the texts of the program, which nobody else
/// knows before it is installed. As it stands in the package if it has no such
/// text, and in English: also where the user has chosen a language that the
/// system does not have. `head` is what [`check_file`] returned, and the text is
/// held against it: the file may be another one by now.
pub fn about_program(path: &str, head: &Head) -> String {
    let about = &head.description.about;
    let translated = || {
        if *lang::locale() == lang::ENGLISH {
            return None;
        }
        let file = head.texts(look().language.tag()).filter(|file| file.size <= MAX_TEXTS_BYTES)?;
        let mut bytes = alloc::vec![0; file.size as usize];
        if !read_whole(path, file.offset, &mut bytes) || Sha256::of(&bytes) != file.sum {
            return None;
        }
        let text = core::str::from_utf8(&bytes).ok()?;
        Catalogue::new(duffos_lang::parse(text).0).get(about).map(String::from)
    };
    translated().unwrap_or_else(|| about.clone())
}

/// What the program says about itself that is in the package at `path`: `head` is what was read of that.
pub fn program_in(path: &str, head: &Head) -> Result<About, AboutError> {
    let file = head.program();
    programs::about_within(path, file.offset, file.size)
}

/// Installs the package in the file at `path`, which [`check_file`] found
/// good: `head` and `plan` are what it returned. `progress` is told the
/// file that is being copied and the bytes copied so far.
///
/// Another program can be installing something at that moment. This one waits some
/// seconds for its turn, and then does nothing.
///
/// Files that an earlier program of somebody else has left are put aside. Where those of the user are
/// says the answer, as every program knows the place; those of others are not his affair.
pub fn install_file(
    here: &mut Here,
    path: &str,
    head: &Head,
    plan: &Plan,
    progress: impl FnMut(&str, u64),
) -> Result<Option<Aside>, InstallError> {
    let _turn = Turn::wait_for(here).map_err(InstallError::Undone)?;
    let aside = install::install(here, head, plan, |offset, into| read_whole(path, offset, into), progress)?;
    if !aside.is_empty() {
        // Whose they are is not in it: everybody can read the log.
        let (id, folders) = (&head.description.id, if aside.len() == 1 { "folder" } else { "folders" });
        let _ = system::write_log(
            LogLevel::Info,
            &format!("Put aside what an earlier program with the id {id} had kept in AppData ({} {folders})", aside.len()),
        );
    }
    let home = users::signed_in().map_or_else(|| String::from(HOME), |user| home_of(&user));
    let shown = |path: &str| path.strip_prefix(&home).filter(|rest| rest.starts_with('/')).map(|rest| format!("{HOME}{rest}"));
    Ok(aside.iter().find_map(|aside| Some(Aside { from: shown(&aside.from)?, to: shown(&aside.to)? })))
}

/// The programs that were installed from packages, in the order of their
/// names.
pub fn installed() -> Vec<Installed> {
    install::installed(&mut Here)
}

/// The names of the installed programs that need the program with this id.
pub fn needed_by(id: &str) -> Vec<String> {
    let installed = installed();
    left_without(&installed, id, None).into_iter().map(|program| program.name.clone()).collect()
}

/// How deep the folders of an installed program are looked into.
const DEEPEST: usize = 8;

/// The files of a folder and of the folders in it, and the bytes they hold.
fn held(folder: &str, depth: usize) -> Option<(usize, u64)> {
    let (mut files, mut bytes) = (0, 0);
    for entry in fs::list(folder).ok()? {
        if !entry.is_folder {
            files += 1;
            bytes += entry.size;
        } else if depth < DEEPEST {
            let (more_files, more_bytes) = held(&format!("{folder}/{}", entry.name), depth + 1)?;
            files += more_files;
            bytes += more_bytes;
        }
    }
    Some((files, bytes))
}

/// What an installed program holds on the volume: the number of its files
/// and the bytes in them. `None` if its folder cannot be read.
pub fn size_of(program: &Installed) -> Option<(usize, u64)> {
    held(&program.folder, 0)
}

/// The files that the program with this id has kept for the user: the folder they are in, how many they are and
/// their bytes. `None` if there are none, or nobody can look.
pub fn kept_by(id: &str) -> Option<(String, usize, u64)> {
    let folder = left::folder_in(HOME, id);
    let (files, bytes) = held(&folder, 0).filter(|(files, _)| *files != 0)?;
    Some((folder, files, bytes))
}

/// What becomes of the files that a program has kept for the user when it is taken off the system. Those of others who
/// use the computer stay with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// They stay, for when the user installs it again. No program of anybody else gets them.
    Stay,
    Delete,
}

/// Takes an installed program off the system.
pub fn uninstall(id: &str, kept: Kept) -> Result<Removed, UninstallError> {
    install::uninstall(&mut Here, id, (kept == Kept::Delete).then_some(HOME))
}

/// Undoes an installation that did not end, if there is one. One that another program is
/// in the middle of is none of those: whoever puts right has the turn as well, so that nobody
/// begins to install in the same folders meanwhile.
pub fn recover() -> Result<Recovered, Failure> {
    let here = &mut Here;
    if !install::is_unfinished(here)? {
        return Ok(Recovered::Nothing);
    }
    let _turn = match install::take_turn(here, env::program(), runs) {
        Ok(true) => Some(Turn),
        Ok(false) => return Ok(Recovered::Nothing),
        // The volume may be full, of just what is taken away here.
        Err(_) => None,
    };
    install::recover(here)
}

/// How long a program waits for another one that installs something, and how often it
/// looks. A package is a few files: it takes a moment.
const TURN_MS: u64 = 10_000;
const PAUSE_MS: u64 = 100;

/// It is this program's turn to install, for as long as this is there.
struct Turn;

impl Turn {
    fn wait_for(here: &mut Here) -> Result<Self, Failure> {
        let began = time::uptime_ms();
        while !install::take_turn(here, env::program(), runs)? {
            let is_over = time::uptime_ms().saturating_sub(began) >= TURN_MS;
            if is_over || time::sleep_ms(PAUSE_MS).is_err() {
                return Err(said!("Another program is installing something just now"));
            }
        }
        Ok(Self)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        // One that stays is nobody's as soon as this program has ended.
        let _ = install::give_turn_back(&mut Here);
    }
}

/// Whether there is a program with this number that has not ended. If the system does not
/// say, there may be.
fn runs(number: u32) -> bool {
    system::tasks().map_or(true, |now| {
        now.tasks.iter().any(|task| task.program == Some(number) && task.activity != Activity::Ended)
    })
}
