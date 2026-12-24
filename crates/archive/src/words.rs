//! The words the program Archive is started with.
//!
//! ```text
//! archive [<archive>]                            a window with what is in it
//! archive -l <archive>                           a list of what is in it
//! archive -c <archive> <path>...                 makes it, or adds to it
//! archive -x <archive> [<folder> [<name>...]]    unpacks all of it, or these
//! archive -e <archive>                           unpacks it where it lies
//! ```
//!
//! `-e` makes a folder with the name of the archive, unless everything in it
//! is in one folder already. Two more go in front of the archive: `-f <folder>`
//! is a folder in the archive, to which something is added or out of which it is
//! taken, and `-n <file>` a file with the paths or names, one on each line. The
//! File Explorer and the window of the program use that one: a program is not
//! started with more than a few thousand letters. The file is removed when it
//! was read.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::path;
use duffos_lang::{Plain, Say, Speaker, say, t};

use crate::volume::Kind;

/// What the program is to do. The paths are whole ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    /// Show an archive, or a window without one.
    Show(Option<String>),
    List(String),
    Do(Job),
}

/// Work with an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// Make it, or add to it.
    Pack {
        archive: String,
        /// The folder in the archive.
        folder: String,
        things: Vec<String>,
        /// The file with more of them.
        more: Option<String>,
    },
    Unpack {
        archive: String,
        /// Where to; where the archive lies, if nothing is said.
        into: Option<String>,
        /// The folder in the archive.
        folder: String,
        /// What of it, by the names in that folder; all of it if there are none.
        names: Vec<String>,
        /// The file with more of them.
        more: Option<String>,
    },
}

/// What is wrong with the words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrong {
    Option(String),
    /// Nothing stands behind the option.
    Value(char),
    /// Neither an archive nor anything else.
    Archive,
    /// Nothing that could be packed.
    Path,
    Extra(String),
}

impl Say for Wrong {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Wrong::Option(word) => say!(to, "unknown option \"{option}\"", option = Plain(word)),
            Wrong::Value(letter) => say!(to, "something is missing behind -{option}", option = Plain(letter)),
            Wrong::Archive => say!(to, "missing archive"),
            Wrong::Path => say!(to, "missing path"),
            Wrong::Extra(word) => say!(to, "unexpected argument \"{word}\"", word = Plain(word)),
        }
    }
}

impl fmt::Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// How the program is used, for whoever has got it wrong.
pub const USAGE: &str = t!(
    "archive [<archive>]                            show what is in it in a window
archive -l <archive>                           list what is in it
archive -c <archive> <path>...                 make it, or add to it
archive -x <archive> [<folder> [<name>...]]    unpack it into the folder
archive -e <archive>                           unpack it where it lies"
);

/// What these words mean, in this folder.
pub fn read(words: &[&str], here: &str) -> Result<Task, Wrong> {
    let whole = |word: &str| path::normalize(here, word);
    let [first, rest @ ..] = words else { return Ok(Task::Show(None)) };
    let letter = match first.strip_prefix('-') {
        None => {
            return match rest {
                [] => Ok(Task::Show(Some(whole(first)))),
                [extra, ..] => Err(Wrong::Extra(String::from(*extra))),
            };
        }
        Some("l") => 'l',
        Some("c") => 'c',
        Some("x") => 'x',
        Some("e") => 'e',
        Some(_) => return Err(Wrong::Option(String::from(*first))),
    };
    let mut folder = String::new();
    let mut more = None;
    let mut rest = rest;
    // What does not begin with a sign is the archive, and from there on
    // everything is a name, whatever it begins with.
    while let [word, behind @ ..] = rest
        && word.starts_with('-')
    {
        let option = match (*word, letter) {
            ("-f", 'c' | 'x') => 'f',
            ("-n", 'c' | 'x') => 'n',
            _ => return Err(Wrong::Option(String::from(*word))),
        };
        let [value, behind @ ..] = behind else { return Err(Wrong::Value(option)) };
        if option == 'f' {
            folder = String::from(value.trim_matches('/'));
        } else {
            more = Some(whole(value));
        }
        rest = behind;
    }
    let [archive, rest @ ..] = rest else { return Err(Wrong::Archive) };
    let archive = whole(archive);
    let owned = |words: &[&str]| words.iter().map(|word| String::from(*word)).collect::<Vec<_>>();
    match letter {
        'c' if rest.is_empty() && more.is_none() => Err(Wrong::Path),
        'c' => {
            let things = rest.iter().map(|word| whole(word)).collect();
            Ok(Task::Do(Job::Pack { archive: with_ending(archive), folder, things, more }))
        }
        'x' => {
            let (into, names) = rest.split_first().map_or((".", &[][..]), |(into, names)| (*into, names));
            Ok(Task::Do(Job::Unpack { archive, into: Some(whole(into)), folder, names: owned(names), more }))
        }
        _ if !rest.is_empty() => Err(Wrong::Extra(String::from(rest[0]))),
        'e' => Ok(Task::Do(Job::Unpack { archive, into: None, folder, names: Vec::new(), more: None })),
        _ => Ok(Task::List(archive)),
    }
}

/// The name of an archive that is made: a ZIP, if it does not say anything
/// else.
pub fn with_ending(archive: String) -> String {
    if Kind::of(&archive).is_some() { archive } else { archive + ".zip" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    /// Splits a line at its blanks.
    fn told(line: &str) -> Result<Task, Wrong> {
        read(&line.split_whitespace().collect::<Vec<_>>(), "/Home")
    }

    fn unpack(archive: &str, into: Option<&str>, names: &[&str]) -> Result<Task, Wrong> {
        Ok(Task::Do(Job::Unpack {
            archive: archive.to_string(),
            into: into.map(String::from),
            folder: String::new(),
            names: owned(names),
            more: None,
        }))
    }

    #[test]
    fn the_words_of_the_prompt_are_understood() {
        assert_eq!(told(""), Ok(Task::Show(None)));
        assert_eq!(told("a.zip"), Ok(Task::Show(Some("/Home/a.zip".to_string()))));
        assert_eq!(told("-l /docs/a.zip"), Ok(Task::List("/docs/a.zip".to_string())));
        assert_eq!(told("-x a.zip"), unpack("/Home/a.zip", Some("/Home"), &[]));
        assert_eq!(told("-x a.zip . notes.txt -x"), unpack("/Home/a.zip", Some("/Home"), &["notes.txt", "-x"]));
        assert_eq!(told("-x a.zip ../to"), unpack("/Home/a.zip", Some("/to"), &[]));
        assert_eq!(told("-e a.zip"), unpack("/Home/a.zip", None, &[]));
        let pack = |archive: &str, things: &[&str]| {
            Ok(Task::Do(Job::Pack { archive: archive.to_string(), folder: String::new(), things: owned(things), more: None }))
        };
        assert_eq!(told("-c a.zip notes.txt /docs"), pack("/Home/a.zip", &["/Home/notes.txt", "/docs"]));
        assert_eq!(told("-c a notes.txt"), pack("/Home/a.zip", &["/Home/notes.txt"]));
        assert_eq!(told("-c a.tgz -f"), pack("/Home/a.tgz", &["/Home/-f"]));
    }

    #[test]
    fn names_can_stand_in_a_file_and_folders_in_the_archive() {
        assert_eq!(
            told("-c -f photos/sea/ -n /tmp/names a.zip"),
            Ok(Task::Do(Job::Pack {
                archive: "/Home/a.zip".to_string(),
                folder: "photos/sea".to_string(),
                things: Vec::new(),
                more: Some("/tmp/names".to_string()),
            }))
        );
        assert_eq!(
            told("-x -n names -f photos a.zip to one"),
            Ok(Task::Do(Job::Unpack {
                archive: "/Home/a.zip".to_string(),
                into: Some("/Home/to".to_string()),
                folder: "photos".to_string(),
                names: owned(&["one"]),
                more: Some("/Home/names".to_string()),
            }))
        );
    }

    #[test]
    fn what_is_wrong_is_said() {
        for (line, words) in [
            ("-q a.zip", "unknown option \"-q\""),
            ("-l -f x a.zip", "unknown option \"-f\""),
            ("-x -f", "something is missing behind -f"),
            ("-c", "missing archive"),
            ("-c a.zip", "missing path"),
            ("a.zip b.zip", "unexpected argument \"b.zip\""),
            ("-l a.zip b.zip", "unexpected argument \"b.zip\""),
            ("-e a.zip b.zip", "unexpected argument \"b.zip\""),
        ] {
            assert_eq!(told(line).unwrap_err().to_string(), words, "{line}");
        }
    }
}
