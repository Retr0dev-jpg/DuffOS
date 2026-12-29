//! The programs the system knows, what the file of a program says about
//! the program, and which program opens which kind of file.
//!
//! A program is known to the system by an id: the five of the system
//! itself, and those the registry names below `system/programs`. What a
//! program is called and which picture stands for it is not stored there:
//! it is in the note of the program's file, and [`about`] reads it without
//! loading the program.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_abi::Error;
use duffos_exe::{ExeError, NoteError};
use duffos_lang::{Say, Speaker, say};
pub use duffos_registry::programs::{
    BRANCH, DISKS, EXPLORER, Known, LICENCES, NOTEPAD, PROMPT, SETTINGS, TASK_MANAGER, UPDATE_ICON,
};
pub use duffos_registry::types::{self, Content, Kind};

use crate::{fs, registry};

/// What the file of a program says about the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    /// What the program is called.
    pub name: String,
    /// The name the program gives itself for the system; empty if it gives
    /// none.
    pub id: String,
    /// Its version; empty if the file names none.
    pub version: String,
    /// The picture the program asks for, as its note names or draws it;
    /// empty if it asks for none.
    pub icon: String,
    /// The endings of the files the program offers to open, as its note
    /// lists them; [`types::claims`] reads them.
    pub opens: String,
    /// The program shows itself in a window.
    pub window: bool,
    /// It asks for no window and says that it belongs into the Command Prompt (`prompt = yes`): whoever opens it for
    /// the user starts [`PROMPT`] with its path and its arguments.
    pub is_for_the_prompt: bool,
    /// What it asks for: the words of `asks` in its note. Nothing if the note has no such line, which means that
    /// the program was made before there were permissions.
    pub asks: Option<String>,
    /// The servers it names: the words of `reaches` in its note.
    pub reaches: Option<String>,
}

/// Why a file told nothing about a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AboutError {
    /// The file could not be read.
    File(Error),
    /// It is a folder.
    Folder,
    /// What is in the file is no program of DuffOS.
    NotAProgram(ExeError),
}

impl Say for AboutError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            AboutError::File(error) => say!(to, "the file cannot be read ({error})", error = fs::describe(*error)),
            AboutError::Folder => say!(to, "it is a folder"),
            AboutError::NotAProgram(why) => say!(to, "it is not a DuffOS program: {error}", error = why),
        }
    }
}

impl fmt::Display for AboutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// The name of a program whose file does not say one: the name of the
/// file without `.app`.
fn name_from_path(path: &str) -> &str {
    let name = path.rsplit('/').find(|name| !name.is_empty()).unwrap_or("program");
    match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() && ending.eq_ignore_ascii_case(types::PROGRAM) => stem,
        _ => name,
    }
}

/// Reads what the file at `path` says about its program. Only the parts of
/// the file that lead to its note are read, so this is quick for a large
/// program too. That the note is there does not mean that the program can
/// be started: the system says so when it is asked to start it.
pub fn about(path: &str) -> Result<About, AboutError> {
    let found = fs::metadata(path).map_err(AboutError::File)?;
    if found.is_folder {
        return Err(AboutError::Folder);
    }
    about_within(path, 0, found.size)
}

/// The same for a program that lies in another file, as in a package: from the byte at `begin` on, `size` of them.
pub(crate) fn about_within(path: &str, begin: u64, size: u64) -> Result<About, AboutError> {
    let mut room = alloc::vec![0u8; duffos_exe::MAX_NOTE_BYTES];
    let mut failed = None;
    let read = |offset: u64, into: &mut [u8]| {
        let mut done = 0;
        while done < into.len() {
            match fs::read_at(path, begin + offset + done as u64, &mut into[done..]) {
                // The file became shorter while it was read.
                Ok(0) => return false,
                Ok(count) => done += count,
                Err(error) => {
                    failed = Some(error);
                    return false;
                }
            }
        }
        true
    };
    match duffos_exe::read_note(size, read, &mut room) {
        Ok(manifest) => {
            let said = |key: &str| String::from(manifest.get(key).unwrap_or("").trim());
            let name = manifest.name().filter(|name| !name.chars().any(char::is_control));
            Ok(About {
                name: String::from(name.unwrap_or_else(|| name_from_path(path))),
                id: said("id"),
                version: said("version"),
                icon: said("icon"),
                opens: said("opens"),
                window: manifest.get("window").is_some(),
                is_for_the_prompt: manifest.is_for_the_prompt(),
                asks: manifest.get("asks").map(|asks| String::from(asks.trim())),
                reaches: manifest.get("reaches").map(|reaches| String::from(reaches.trim())),
            })
        }
        Err(NoteError::NotAProgram(error)) => Err(AboutError::NotAProgram(error)),
        Err(NoteError::Unreadable) => Err(AboutError::File(failed.unwrap_or(Error::Corrupt))),
    }
}

/// Whether the start of a file is the start of a program's file. A file
/// that begins like one may still be none; [`about`] finds out.
pub fn begins_like_one(start: &[u8]) -> bool {
    duffos_exe::has_signature(start)
}

/// The programs the system knows, in the order of its Menu: its own, then
/// those the registry names. Each with its id and the path of its file.
pub fn known() -> Vec<Known> {
    let (known, _) = duffos_registry::programs::list(registry::list(BRANCH).unwrap_or_default()).unwrap_or_default();
    known
}

/// The file of the program the system knows by this id.
pub fn file_of(id: &str) -> Option<String> {
    known().into_iter().find(|known| known.id.eq_ignore_ascii_case(id)).map(|known| known.file)
}

/// The kind of the files whose names end with `ending` (as
/// [`types::ending`] gives it): what the system knows of it, and what the
/// registry says otherwise below `types`.
pub fn kind_of(ending: &str) -> Kind {
    types::of(ending, |key| registry::read(key).ok().flatten())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_without_a_name_is_called_like_its_file() {
        assert_eq!(name_from_path("/Apps/Clock/clock.app"), "clock");
        assert_eq!(name_from_path("/samples/Hello.APP"), "Hello");
        assert_eq!(name_from_path("/samples/hello"), "hello");
        assert_eq!(name_from_path("/samples/hello.txt"), "hello.txt");
        assert_eq!(name_from_path("/samples/.app"), ".app");
        assert_eq!(name_from_path("/samples/tool.app/"), "tool");
        assert_eq!(name_from_path("/"), "program");
        assert_eq!(name_from_path(""), "program");
    }
}
