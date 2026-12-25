//! The kinds of files, as the registry holds them.
//!
//! What a file is called ends, behind its last dot, with a few letters
//! that say what kind of file it is: `notes.txt`, `clock.app`. For each
//! such ending the system knows what the kind is called, which picture
//! stands for it, what a file of that kind has to hold, and which program
//! opens it. What it knows by itself is in this module ([`of`] without a
//! registry); the branch `types` of the registry changes it and adds to
//! it:
//!
//! ```text
//! types/txt/program = peek
//! types/txt/programs = [notepad, peek]
//! types/dat/kind = Measurements
//! types/dat/icon = text-file
//! ```
//!
//! * `kind`: what the kind is called,
//! * `icon`: the picture that stands for it, as a program's note would
//!   name one,
//! * `program`: the id of the program that opens files of the kind,
//! * `programs`: the ids of other programs that can.
//!
//! Four kinds are the system's own, and what a file of them holds is
//! checked before it is opened ([`Content`]): a text file holds text, a
//! program is an executable with the note of DuffOS, a package begins with
//! its signature, and so does a shortcut. The registry cannot change that,
//! and it cannot make a program open programs or shortcuts: a program is
//! started, and a shortcut leads to what it points to.
//!
//! A value that is not what its key is for stays in the registry as it is
//! and is passed over, as with the settings of the system.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, Word, say, t};

use crate::{Value, key, programs};

/// The first name of the keys of the kinds of files.
pub const BRANCH: &str = key::TYPES;
/// The ending of the file of a program.
pub const PROGRAM: &str = "app";
/// The ending of the file of a package.
pub const PACKAGE: &str = "duff";
/// The ending of the file a new version of the system comes in.
pub const UPDATE: &str = "dsu";
/// The ending of the file of a shortcut: a small text that points to a
/// program, a folder or a file (the crate `duffos-desk` reads it).
pub const SHORTCUT: &str = "link";
/// What a folder is called where the kinds of files are named.
pub const FOLDER: Name = Name::Known(t!("Folder"));

/// What a file of a kind has to hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    /// Anything.
    Any,
    /// Text.
    Text,
    /// A program of DuffOS.
    Program,
    /// A package of DuffOS.
    Package,
    /// A shortcut: what it points to is opened in its place.
    Shortcut,
}

impl Content {
    /// What a file with this in it is, in words that fit behind "what it
    /// holds is": in English, for whoever shows them to hand to `tr`.
    pub fn words(self) -> &'static str {
        match self {
            Content::Any => t!("something else"),
            Content::Text => t!("text"),
            Content::Program => t!("a program"),
            Content::Package => t!("a package"),
            Content::Shortcut => t!("a shortcut"),
        }
    }
}

/// What a kind of file is called: "Text file". Its `Display` is English, and
/// `duffos_lang::shown` is what the user reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Name {
    /// The name the system has for a kind it knows.
    Known(&'static str),
    /// The kind of the files with this ending, of which nothing else is known:
    /// "XYZ file".
    Ending(String),
    /// The name the registry gives it: somebody's own words, and the same in
    /// every language.
    Stored(String),
}

impl Say for Name {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Name::Known(name) => Word(name).say(to),
            Name::Ending(ending) => say!(to, "{ending} file", ending = Plain(ending.to_ascii_uppercase())),
            Name::Stored(name) => Plain(name).say(to),
        }
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// A kind of file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kind {
    /// What the kind is called.
    pub name: Name,
    /// The picture that stands for it, as a program's note would name one.
    pub icon: String,
    /// What a file of the kind has to hold.
    pub content: Content,
    /// The id of the program that opens files of the kind, if one does.
    pub program: Option<String>,
    /// The ids of other programs that can open them.
    pub others: Vec<String>,
}

/// The endings of the files that hold text, as far as the system knows.
const TEXT: [&str; 12] = [
    "txt", "md", "log", "cfg", "ini", "csv", "rs", "toml", "json", "xml", "htm", "html",
];
/// The endings of pictures.
const PICTURES: [&str; 5] = ["bmp", "png", "jpg", "jpeg", "gif"];
/// The endings of music, and of every other sound.
const SOUNDS: [&str; 5] = ["wav", "flac", "mp3", "ogg", "oga"];
/// The endings of archives, and what each kind is called. A `.tar.gz` ends with
/// `gz`, like every file that is packed with gzip.
const ARCHIVES: [(&str, &str); 4] =
    [("zip", t!("ZIP archive")), ("tar", t!("TAR archive")), ("gz", t!("GZ archive")), ("tgz", t!("TGZ archive"))];
/// The ending of documents that look the same everywhere.
const PDF: &str = "pdf";
/// The program that opens text files if nothing else is set.
const TEXT_PROGRAM: &str = "notepad";
/// The program that opens packages if nothing else is set.
const PACKAGE_PROGRAM: &str = "installer";
/// The program that opens pictures if nothing else is set.
const PICTURE_PROGRAM: &str = "pictures";
/// The program that plays sounds if nothing else is set.
const SOUND_PROGRAM: &str = "player";
/// The program that opens archives if nothing else is set.
const ARCHIVE_PROGRAM: &str = "archive";

/// The ending of a file's name: what follows its last dot, in small
/// letters. Nothing for a name without a dot, for one that begins with its
/// only dot, and for one that ends with a dot.
pub fn ending(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((before, ending)) if !before.is_empty() => ending.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// The key that holds `what` (`kind`, `icon`, `program`, `programs`) for
/// the files with this ending. `None` for an ending that cannot be a name
/// in a key: nothing can be set for such files.
pub fn key_of(ending: &str, what: &str) -> Option<String> {
    key::check_name(ending).ok()?;
    Some(format!("{BRANCH}/{ending}/{what}"))
}

/// What the system knows of the files with this ending without a registry.
fn known(ending: &str) -> Kind {
    let (name, icon, content, program) = if ending == PROGRAM {
        (Name::Known(t!("Program")), "program", Content::Program, None)
    } else if ending == PACKAGE {
        (Name::Known(t!("Package")), "package", Content::Package, Some(PACKAGE_PROGRAM))
    } else if ending == UPDATE {
        // The program says what is wrong with a file that is none.
        (Name::Known(t!("Update")), programs::UPDATE_ICON, Content::Any, Some(programs::UPDATE))
    } else if ending == SHORTCUT {
        (Name::Known(t!("Shortcut")), "shortcut", Content::Shortcut, None)
    } else if TEXT.contains(&ending) {
        (Name::Known(t!("Text file")), "text-file", Content::Text, Some(TEXT_PROGRAM))
    } else if PICTURES.contains(&ending) {
        (Name::Known(t!("Picture")), "pictures", Content::Any, Some(PICTURE_PROGRAM))
    } else if SOUNDS.contains(&ending) {
        (Name::Known(t!("Sound file")), "music", Content::Any, Some(SOUND_PROGRAM))
    } else if let Some((_, name)) = ARCHIVES.iter().find(|(known, _)| *known == ending) {
        (Name::Known(name), "archive", Content::Any, Some(ARCHIVE_PROGRAM))
    } else if ending == PDF {
        (Name::Ending(String::from(ending)), "pdf-file", Content::Any, Some(programs::PDF))
    } else if ending.is_empty() {
        (Name::Known(t!("File")), "file", Content::Any, None)
    } else {
        (Name::Ending(String::from(ending)), "file", Content::Any, None)
    };
    Kind {
        name,
        icon: String::from(icon),
        content,
        program: program.map(String::from),
        others: Vec::new(),
    }
}

/// The kind of the files with this ending (as [`ending`] gives it).
/// `lookup` gives the value at a key of the registry, if one is stored
/// there.
pub fn of(ending: &str, mut lookup: impl FnMut(&str) -> Option<Value>) -> Kind {
    let mut kind = known(ending);
    let mut stored = |what: &str| key_of(ending, what).and_then(|key| lookup(&key));
    let text = |value: Option<Value>| {
        value
            .as_ref()
            .and_then(Value::as_text)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(String::from)
    };
    if let Some(name) = text(stored("kind")) {
        kind.name = Name::Stored(name);
    }
    if let Some(icon) = text(stored("icon")) {
        kind.icon = icon;
    }
    // A program is started, and a shortcut leads somewhere; no program
    // opens either.
    if !matches!(kind.content, Content::Program | Content::Shortcut) {
        if let Some(program) = text(stored("program")) {
            kind.program = Some(program.to_ascii_lowercase());
        }
        let others = match stored("programs") {
            Some(Value::List(others)) => others,
            Some(Value::Text(other)) => alloc::vec![other],
            _ => Vec::new(),
        };
        // Each once, and not the one that opens the files anyway.
        for other in others {
            let other = other.trim().to_ascii_lowercase();
            if !other.is_empty()
                && Some(&other) != kind.program.as_ref()
                && !kind.others.contains(&other)
            {
                kind.others.push(other);
            }
        }
    }
    kind
}

/// Whether a program that says `opens` in its note opens files with this
/// ending. The note names endings with commas or blanks between them; `*`
/// stands for every file.
pub fn claims(opens: &str, ending: &str) -> bool {
    opens
        .split([',', ' '])
        .map(|claimed| claimed.trim().trim_start_matches('.'))
        .any(|claimed| {
            claimed == "*" || (!claimed.is_empty() && claimed.eq_ignore_ascii_case(ending))
        })
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;
    use alloc::string::ToString;
    use alloc::vec;

    use super::*;

    fn stored(values: &[(&str, Value)]) -> BTreeMap<String, Value> {
        values
            .iter()
            .map(|(key, value)| (key.to_string(), value.clone()))
            .collect()
    }

    #[test]
    fn the_ending_is_what_follows_the_last_dot() {
        for (name, wanted) in [
            ("notes.txt", "txt"),
            ("NOTES.TXT", "txt"),
            ("archive.tar.gz", "gz"),
            ("clock.app", "app"),
            ("README", ""),
            (".hidden", ""),
            ("ends.", ""),
            ("", ""),
            ("a.b c", "b c"),
        ] {
            assert_eq!(ending(name), wanted, "{name}");
        }
    }

    #[test]
    fn what_the_system_knows_by_itself() {
        let nothing = |_: &str| None;
        let text = of("txt", nothing);
        assert_eq!(
            text,
            Kind {
                name: Name::Known("Text file"),
                icon: "text-file".into(),
                content: Content::Text,
                program: Some("notepad".into()),
                others: vec![],
            }
        );
        assert_eq!(of("md", nothing), text);
        assert_eq!(of("html", nothing), text);

        let program = of(PROGRAM, nothing);
        assert_eq!(
            (program.name, program.content, program.program),
            (Name::Known("Program"), Content::Program, None)
        );
        let package = of(PACKAGE, nothing);
        assert_eq!(
            (package.name, package.content, package.program.as_deref()),
            (Name::Known("Package"), Content::Package, Some("installer"))
        );
        let update = of("dsu", nothing);
        assert_eq!(
            (update.name, update.icon.as_str(), update.content, update.program.as_deref()),
            (Name::Known("Update"), programs::UPDATE_ICON, Content::Any, Some("update"))
        );
        let shortcut = of(SHORTCUT, nothing);
        assert_eq!(
            (shortcut.name, shortcut.icon.as_str(), shortcut.content, shortcut.program),
            (Name::Known("Shortcut"), "shortcut", Content::Shortcut, None)
        );
        assert_eq!(ending("Command Prompt.LINK"), SHORTCUT);
        let picture = of("png", nothing);
        assert_eq!(
            (picture.name, picture.icon.as_str(), picture.content, picture.program.as_deref()),
            (Name::Known("Picture"), "pictures", Content::Any, Some("pictures"))
        );

        let sound = of("mp3", nothing);
        assert_eq!(
            (sound.name, sound.icon.as_str(), sound.content, sound.program.as_deref()),
            (Name::Known("Sound file"), "music", Content::Any, Some("player"))
        );

        let archive = of("tgz", nothing);
        assert_eq!(
            (archive.name, archive.icon.as_str(), archive.content, archive.program.as_deref()),
            (Name::Known("TGZ archive"), "archive", Content::Any, Some("archive"))
        );

        let unknown = of("xyz", nothing);
        assert_eq!(
            (unknown.name.to_string().as_str(), unknown.icon.as_str(), unknown.content, unknown.program),
            ("XYZ file", "file", Content::Any, None)
        );
        let bare = of("", nothing);
        assert_eq!((bare.name, bare.program), (Name::Known("File"), None));
        assert_eq!(FOLDER.to_string(), "Folder");
    }

    #[test]
    fn the_registry_changes_and_adds() {
        let values = stored(&[
            ("types/txt/program", Value::from("Peek")),
            (
                "types/txt/programs",
                Value::List(vec![
                    "notepad".into(),
                    " Peek ".into(),
                    "hex".into(),
                    "hex".into(),
                    "".into(),
                ]),
            ),
            ("types/dat/kind", Value::from("Measurements")),
            ("types/dat/icon", Value::from("text-file")),
            ("types/dat/program", Value::from("notepad")),
            ("types/dat/programs", Value::from("peek")),
        ]);
        let lookup = |key: &str| values.get(key).cloned();

        let text = of("txt", lookup);
        assert_eq!(text.name.to_string(), "Text file");
        assert_eq!(text.program.as_deref(), Some("peek"));
        // Without the one that opens them, and each once.
        assert_eq!(text.others, ["notepad", "hex"]);
        // What a text file holds is still checked.
        assert_eq!(text.content, Content::Text);

        assert_eq!(
            of("dat", lookup),
            Kind {
                name: Name::Stored("Measurements".into()),
                icon: "text-file".into(),
                content: Content::Any,
                program: Some("notepad".into()),
                others: vec!["peek".into()],
            }
        );
        // Other endings are as they were.
        assert_eq!(of("md", lookup).program.as_deref(), Some("notepad"));
    }

    #[test]
    fn a_value_of_the_wrong_kind_is_passed_over() {
        let values = stored(&[
            ("types/txt/kind", Value::Number(7)),
            ("types/txt/icon", Value::YesNo(true)),
            ("types/txt/program", Value::List(vec!["peek".into()])),
            ("types/txt/programs", Value::Number(3)),
            ("types/log/kind", Value::from("  ")),
        ]);
        let lookup = |key: &str| values.get(key).cloned();
        assert_eq!(of("txt", lookup), of("txt", |_| None));
        assert_eq!(of("log", lookup), of("log", |_| None));
    }

    #[test]
    fn no_program_opens_programs() {
        let values = stored(&[
            ("types/app/program", Value::from("notepad")),
            ("types/app/programs", Value::List(vec!["peek".into()])),
            ("types/app/kind", Value::from("Application")),
        ]);
        let program = of(PROGRAM, |key: &str| values.get(key).cloned());
        assert_eq!(program.program, None);
        assert!(program.others.is_empty());
        assert_eq!(program.content, Content::Program);
        // What it is called can be changed like that of every kind.
        assert_eq!(program.name.to_string(), "Application");
    }

    #[test]
    fn no_program_opens_shortcuts() {
        let values = stored(&[
            ("types/link/program", Value::from("notepad")),
            ("types/link/programs", Value::List(vec!["peek".into()])),
            ("types/link/icon", Value::from("file")),
        ]);
        let shortcut = of(SHORTCUT, |key: &str| values.get(key).cloned());
        assert_eq!(shortcut.program, None);
        assert!(shortcut.others.is_empty());
        assert_eq!(shortcut.content, Content::Shortcut);
        assert_eq!(shortcut.icon, "file");
        assert_eq!(Content::Shortcut.words(), "a shortcut");
    }

    #[test]
    fn an_ending_that_cannot_be_in_a_key_has_no_keys() {
        assert_eq!(
            key_of("txt", "program").as_deref(),
            Some("types/txt/program")
        );
        assert_eq!(key_of("c++", "program"), None);
        assert_eq!(key_of("", "program"), None);
        // Nothing is looked up for it, and nothing goes wrong.
        let asked = core::cell::Cell::new(0);
        let kind = of("c++", |_| {
            asked.set(asked.get() + 1);
            None
        });
        assert_eq!(asked.get(), 0);
        assert_eq!(kind.name.to_string(), "C++ file");
    }

    #[test]
    fn what_a_program_says_it_opens() {
        assert!(claims("txt, md, log", "md"));
        assert!(claims("txt md", "TXT"));
        assert!(claims(".txt", "txt"));
        assert!(claims("*", "xyz"));
        assert!(claims("duff, *", ""));
        assert!(!claims("txt, md", "log"));
        assert!(!claims("", "txt"));
        assert!(!claims("txt", ""));
        assert!(!claims(" , ", ""));
    }
}
