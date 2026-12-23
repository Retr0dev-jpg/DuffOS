//! A shortcut: a small file that stands for a program, a file or a folder.
//!
//! The name of a shortcut ends with `.link`, and what it holds is a few
//! lines of text:
//!
//! ```text
//! DuffOS shortcut 1
//! program = clock
//! ```
//!
//! ```text
//! DuffOS shortcut 1
//! target = /Home/Documents
//! icon = documents-folder
//! ```
//!
//! The first line says that the file is a shortcut ([`SIGNATURE`]); a text
//! that is merely called `.link` does not have it. `program` names a
//! program by the id the registry knows it by, `target` a file or a folder
//! by its path: a shortcut has one of the two. `icon` is the picture that
//! stands for the shortcut, the way the note of a program names one; a
//! shortcut without it shows the picture of what it points to. Lines that
//! are empty or begin with `#` say nothing, and a line with a word this
//! version does not know is passed over, so that a later version may add
//! words.
//!
//! Besides reading and writing the text, this puts a shortcut into a
//! folder under a name that is free ([`place`]), reads the shortcuts a
//! folder holds ([`those_in`]) and removes those that lead to a program
//! ([`remove_those_to`]): what the desktop needs when a program comes and
//! goes.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_explorer::{Files, names};
use duffos_fs::{FsError, WriteMode, path};
use duffos_lang::{Plain, Say, Speaker, say, tr_name};
use duffos_registry::programs;

/// What the name of a shortcut ends with, behind its last dot.
pub const ENDING: &str = duffos_registry::types::SHORTCUT;
/// The first line of every shortcut.
pub const SIGNATURE: &str = "DuffOS shortcut 1";
/// The longest a shortcut can be, in bytes.
pub const MAX_BYTES: usize = 4096;
/// The longest path a shortcut can name, in bytes.
pub const MAX_TARGET_BYTES: usize = 1024;
/// The longest description of a picture, in bytes: as long as the one in
/// the note of a program can be.
pub const MAX_ICON_BYTES: usize = 1024;

/// What a shortcut stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Points {
    /// A program, by the id the registry knows it by. Such a shortcut goes
    /// on working when a newer version of the program is installed.
    Program(String),
    /// A file or a folder, by its path.
    Target(String),
}

/// A shortcut, as its file says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    /// What it stands for.
    pub points: Points,
    /// The picture that stands for it: the name of a picture of the
    /// system, or a drawing. `None` for the picture of what it points to.
    pub icon: Option<String>,
}

/// Why a file is no shortcut that can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// It does not begin with the line every shortcut begins with: it is
    /// something else that is called a shortcut.
    NotAShortcut,
    /// It is longer than a shortcut can be.
    TooLong,
    /// It names neither a program nor a target.
    PointsNowhere,
    /// It names a program and a target, or one of them twice.
    PointsTwice,
    /// What it names as a program cannot be the id of one.
    BadProgram,
    /// What it names as a target is no path from the top of the volume.
    BadTarget,
    /// Its picture is described twice, or at too great a length.
    BadIcon,
}

impl Say for Trouble {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Trouble::NotAShortcut => say!(to, "it does not begin with the line \"{line}\"", line = Plain(SIGNATURE)),
            Trouble::TooLong => say!(to, "it is longer than {most} bytes", most = Plain(MAX_BYTES)),
            Trouble::PointsNowhere => say!(to, "it names neither a program nor a target"),
            Trouble::PointsTwice => say!(to, "it names more than one thing to open"),
            Trouble::BadProgram => say!(to, "what it names as a program cannot be the id of a program"),
            Trouble::BadTarget => say!(to, "its target is not a path that begins with /"),
            Trouble::BadIcon => say!(to, "its picture is described twice, or at too great a length"),
        }
    }
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// Whether a file begins like a shortcut. `sample` is the beginning of the
/// file, [`SIGNATURE`] and a byte more at least if the file is that long.
pub fn has_signature(sample: &[u8]) -> bool {
    match sample.strip_prefix(SIGNATURE.as_bytes()) {
        // The line ends there: with the file, or with the end of a line.
        Some(rest) => matches!(rest.first(), None | Some(b'\n' | b'\r')),
        None => false,
    }
}

/// What an icon is called that stands for the file `name`: the name without
/// the ending of a shortcut, if it has that ending, and the whole name of
/// everything else.
pub fn label(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((before, ending)) if !before.is_empty() && ending.eq_ignore_ascii_case(ENDING) => before,
        _ => name,
    }
}

/// What the user reads as the name of a shortcut. `label` is what it is
/// called ([`label`]), and `thing` what the system calls the thing it leads to.
/// A shortcut that has the name of its thing, or that name and a number because
/// another one had it before, shows the name in the language in use, as the
/// Menu does. One the user has called something else is called that.
pub fn shown_label(label: &str, thing: &str) -> String {
    let number = |rest: &str| {
        rest.strip_prefix(' ').is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
    };
    match label.strip_prefix(thing) {
        Some(rest) if rest.is_empty() || number(rest) => format!("{}{rest}", tr_name(thing)),
        _ => String::from(label),
    }
}

/// Whether the name of a file is that of a shortcut.
pub fn is_named_one(name: &str) -> bool {
    label(name).len() != name.len()
}

/// The name of the file of a shortcut that is called `label`.
pub fn file_name(label: &str) -> String {
    format!("{label}.{ENDING}")
}

impl Shortcut {
    /// A shortcut to the program with this id.
    pub fn to_program(id: &str) -> Shortcut {
        Shortcut {
            points: Points::Program(String::from(id)),
            icon: None,
        }
    }

    /// A shortcut to the file or the folder at this path.
    pub fn to_target(path: &str) -> Shortcut {
        Shortcut {
            points: Points::Target(String::from(path)),
            icon: None,
        }
    }

    /// The same shortcut with a picture of its own.
    pub fn with_icon(mut self, icon: &str) -> Shortcut {
        self.icon = Some(String::from(icon));
        self
    }

    /// Reads what the file of a shortcut holds.
    pub fn parse(bytes: &[u8]) -> Result<Shortcut, Trouble> {
        if !has_signature(bytes) {
            return Err(Trouble::NotAShortcut);
        }
        if bytes.len() > MAX_BYTES {
            return Err(Trouble::TooLong);
        }
        // Something that begins like a shortcut and goes on as something
        // that is no text is none.
        let text = core::str::from_utf8(bytes).map_err(|_| Trouble::NotAShortcut)?;
        let mut points = None;
        let mut icon = None;
        for line in text.lines().skip(1) {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((word, value)) = line.split_once('=') else {
                continue;
            };
            let (word, value) = (word.trim(), value.trim());
            match word {
                "program" | "target" if points.is_some() => return Err(Trouble::PointsTwice),
                "program" => {
                    if !programs::is_id(value) {
                        return Err(Trouble::BadProgram);
                    }
                    points = Some(Points::Program(String::from(value)));
                }
                "target" => {
                    if !value.starts_with('/') || value.len() > MAX_TARGET_BYTES {
                        return Err(Trouble::BadTarget);
                    }
                    points = Some(Points::Target(String::from(value)));
                }
                "icon" => {
                    if icon.is_some() || value.is_empty() || value.len() > MAX_ICON_BYTES {
                        return Err(Trouble::BadIcon);
                    }
                    icon = Some(String::from(value));
                }
                _ => {}
            }
        }
        Ok(Shortcut {
            points: points.ok_or(Trouble::PointsNowhere)?,
            icon,
        })
    }

    /// The text of the file that holds this shortcut.
    pub fn text(&self) -> String {
        let mut text = format!("{SIGNATURE}\n");
        match &self.points {
            Points::Program(id) => text.push_str(&format!("program = {id}\n")),
            Points::Target(path) => text.push_str(&format!("target = {path}\n")),
        }
        if let Some(icon) = &self.icon {
            text.push_str(&format!("icon = {icon}\n"));
        }
        text
    }
}

/// Whether two shortcuts lead to the same thing. A path is the same
/// whether its letters are large or small, as it is for the volume.
pub fn same_thing(first: &Points, second: &Points) -> bool {
    match (first, second) {
        (Points::Program(first), Points::Program(second)) => first == second,
        (Points::Target(first), Points::Target(second)) => first.eq_ignore_ascii_case(second),
        _ => false,
    }
}

/// Reads the shortcut in a file; `None` for a file that cannot be read or
/// that holds something else.
fn read(files: &mut dyn Files, file: &str) -> Option<Shortcut> {
    // One byte more than a shortcut may have, so that one that is too long
    // is seen to be.
    let mut bytes = alloc::vec![0u8; MAX_BYTES + 1];
    let mut count = 0;
    while count < bytes.len() {
        match files.read_at(file, count as u64, &mut bytes[count..]) {
            Ok(0) => break,
            Ok(read) => count += read,
            Err(_) => return None,
        }
    }
    Shortcut::parse(&bytes[..count]).ok()
}

/// The shortcuts in a folder: the name of each file and what it holds. A
/// file that is called a shortcut and is none is not among them, and
/// neither is a folder with such a name.
pub fn those_in(files: &mut dyn Files, folder: &str) -> Result<Vec<(String, Shortcut)>, FsError> {
    let mut found = Vec::new();
    for entry in files.list(folder)? {
        if entry.is_dir || !is_named_one(&entry.name) {
            continue;
        }
        if let Some(shortcut) = read(files, &path::join(folder, &entry.name)) {
            found.push((entry.name, shortcut));
        }
    }
    Ok(found)
}

/// Writes a shortcut into a folder, as a file called `label` with the
/// ending of shortcuts; where that name is taken, under the next one that
/// is free ("Clock 2.link"). Returns the name of the file.
pub fn place(files: &mut dyn Files, folder: &str, label: &str, shortcut: &Shortcut) -> Result<String, FsError> {
    let mut failed = None;
    let name = names::free(&file_name(label), &mut |name| match files.metadata(&path::join(folder, name)) {
        Ok(_) => true,
        Err(FsError::NotFound) => false,
        // The volume does not say: the search ends here, and nothing is
        // written.
        Err(error) => {
            failed = Some(error);
            false
        }
    });
    if let Some(error) = failed {
        return Err(error);
    }
    files.write(&path::join(folder, &name), shortcut.text().as_bytes(), WriteMode::Replace)?;
    Ok(name)
}

/// Removes the shortcuts in a folder that lead to the program with this
/// id: what becomes of the icons of a program that is taken off the
/// system. Returns the names of the files that are gone. One that cannot
/// be removed stays, and is shown as a shortcut that leads nowhere.
pub fn remove_those_to(files: &mut dyn Files, folder: &str, id: &str) -> Vec<String> {
    let mut gone = Vec::new();
    for (name, shortcut) in those_in(files, folder).unwrap_or_default() {
        let leads_there = matches!(&shortcut.points, Points::Program(program) if program == id);
        if leads_there && files.remove(&path::join(folder, &name)).is_ok() {
            gone.push(name);
        }
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn a_shortcut_is_put_into_a_folder_under_a_name_that_is_free() {
        let mut disk = testing::volume(&["/Home", "/Home/Desktop"]);
        let clock = Shortcut::to_program("clock");
        assert_eq!(place(&mut disk, "/Home/Desktop", "Clock", &clock).unwrap(), "Clock.link");
        assert_eq!(testing::read(&mut disk, "/Home/Desktop/Clock.link"), "DuffOS shortcut 1\nprogram = clock\n");
        // The name is taken now, whatever took it and however it is
        // written: the next one gets a number.
        assert_eq!(place(&mut disk, "/Home/Desktop", "Clock", &clock).unwrap(), "Clock 2.link");
        assert_eq!(place(&mut disk, "/Home/Desktop", "clock", &clock).unwrap(), "clock 3.link");
        // The name of a file is the label as it is, with its ending.
        let notes = Shortcut::to_target("/Home/notes.txt");
        assert_eq!(place(&mut disk, "/Home/Desktop", "notes.txt", &notes).unwrap(), "notes.txt.link");
        assert_eq!(place(&mut disk, "/Home/Desktop", "notes.txt", &notes).unwrap(), "notes.txt 2.link");
        assert_eq!(label("notes.txt 2.link"), "notes.txt 2");
        assert_eq!(testing::read(&mut disk, "/Home/Desktop/notes.txt 2.link"), notes.text());
        // A folder that is not there takes nothing.
        assert!(place(&mut disk, "/Home/Nowhere", "Clock", &clock).is_err());
        assert_eq!(
            testing::names(&mut disk, "/Home/Desktop"),
            ["Clock 2.link", "clock 3.link", "Clock.link", "notes.txt 2.link", "notes.txt.link"]
        );
    }

    #[test]
    fn the_shortcuts_of_a_folder_are_read_and_those_to_a_program_removed() {
        let mut disk = testing::volume(&["/Home", "/Home/Desktop", "/Home/Desktop/Folder.link"]);
        testing::write(&mut disk, "/Home/Desktop/Clock.link", &Shortcut::to_program("clock").text());
        testing::write(&mut disk, "/Home/Desktop/Time.LINK", "DuffOS shortcut 1\r\nprogram = clock\r\n");
        testing::write(&mut disk, "/Home/Desktop/Notepad.link", &Shortcut::to_program("notepad").text());
        testing::write(&mut disk, "/Home/Desktop/Home.link", &Shortcut::to_target("/Home").text());
        // To the file of the program, by its path: that is not the program
        // the system knows by its id.
        testing::write(&mut disk, "/Home/Desktop/File.link", &Shortcut::to_target("/Apps/Clock/clock.app").text());
        // Called a shortcut, and none; a text that says what a shortcut
        // says; a shortcut that is longer than one can be.
        testing::write(&mut disk, "/Home/Desktop/Fake.link", "program = clock\n");
        testing::write(&mut disk, "/Home/Desktop/clock.txt", &Shortcut::to_program("clock").text());
        let long = format!("{SIGNATURE}\nprogram = clock\n{}", "#".repeat(MAX_BYTES));
        testing::write(&mut disk, "/Home/Desktop/Long.link", &long);

        let mut found: Vec<String> = those_in(&mut disk, "/Home/Desktop").unwrap().into_iter().map(|(name, _)| name).collect();
        found.sort();
        assert_eq!(found, ["Clock.link", "File.link", "Home.link", "Notepad.link", "Time.LINK"]);
        assert!(those_in(&mut disk, "/Home/Nowhere").is_err());

        let mut gone = remove_those_to(&mut disk, "/Home/Desktop", "clock");
        gone.sort();
        assert_eq!(gone, ["Clock.link", "Time.LINK"]);
        assert_eq!(
            testing::names(&mut disk, "/Home/Desktop"),
            ["clock.txt", "Fake.link", "File.link", "Folder.link", "Home.link", "Long.link", "Notepad.link"]
        );
        // Once more, for a program nothing leads to, and in a folder that
        // is not there: nothing goes.
        assert!(remove_those_to(&mut disk, "/Home/Desktop", "clock").is_empty());
        assert!(remove_those_to(&mut disk, "/Home/Desktop", "peek").is_empty());
        assert!(remove_those_to(&mut disk, "/Home/Nowhere", "clock").is_empty());
        assert_eq!(testing::names(&mut disk, "/Home/Desktop").len(), 7);
    }

    #[test]
    fn two_shortcuts_lead_to_the_same_thing_or_not() {
        let program = |id: &str| Points::Program(String::from(id));
        let target = |path: &str| Points::Target(String::from(path));
        assert!(same_thing(&program("clock"), &program("clock")));
        assert!(!same_thing(&program("clock"), &program("notepad")));
        assert!(same_thing(&target("/Home/Documents"), &target("/home/documents")));
        assert!(!same_thing(&target("/Home/Documents"), &target("/Home")));
        assert!(!same_thing(&program("clock"), &target("/Apps/Clock/clock.app")));
    }

    #[test]
    fn a_shortcut_to_a_program_is_read_and_written() {
        let text = "DuffOS shortcut 1\nprogram = clock\n";
        let shortcut = Shortcut::parse(text.as_bytes()).unwrap();
        assert_eq!(shortcut, Shortcut::to_program("clock"));
        assert_eq!(shortcut.text(), text);
    }

    #[test]
    fn a_shortcut_to_a_folder_with_a_picture_is_read_and_written() {
        let text = "DuffOS shortcut 1\ntarget = /Home/Documents\nicon = documents-folder\n";
        let shortcut = Shortcut::parse(text.as_bytes()).unwrap();
        assert_eq!(shortcut, Shortcut::to_target("/Home/Documents").with_icon("documents-folder"));
        assert_eq!(shortcut.text(), text);
    }

    #[test]
    fn what_is_written_is_read_back_the_same() {
        let drawing = "#2C6CB0 block 2 2 60 60 14; #FFFFFF ring 32 32 18 5, line 32 32 32 20 5";
        for shortcut in [
            Shortcut::to_program("notepad"),
            Shortcut::to_target("/"),
            Shortcut::to_target("/Home/a file with = in its name.txt"),
            Shortcut::to_program("clock").with_icon(drawing),
        ] {
            assert_eq!(Shortcut::parse(shortcut.text().as_bytes()), Ok(shortcut));
        }
    }

    #[test]
    fn lines_may_end_either_way_and_spaces_do_not_count() {
        let text = "DuffOS shortcut 1\r\n\r\n# made by hand\r\n  target=/Home/Pictures  \r\nicon   =   pictures\r\n";
        assert_eq!(
            Shortcut::parse(text.as_bytes()),
            Ok(Shortcut::to_target("/Home/Pictures").with_icon("pictures"))
        );
        // The last line needs no end.
        assert_eq!(Shortcut::parse(b"DuffOS shortcut 1\nprogram = prompt"), Ok(Shortcut::to_program("prompt")));
    }

    #[test]
    fn words_of_a_later_version_are_passed_over() {
        let text = "DuffOS shortcut 1\nprogram = clock\nargument = --seconds\na line without the sign\n";
        assert_eq!(Shortcut::parse(text.as_bytes()), Ok(Shortcut::to_program("clock")));
    }

    #[test]
    fn a_text_that_is_called_a_shortcut_is_none() {
        for text in ["", "Dear diary\n", "DuffOS shortcut 12\nprogram = clock\n", "duffos shortcut 1\nprogram = clock\n", " DuffOS shortcut 1\n"] {
            assert!(!has_signature(text.as_bytes()), "{text:?}");
            assert_eq!(Shortcut::parse(text.as_bytes()), Err(Trouble::NotAShortcut), "{text:?}");
        }
        // The signature alone is a shortcut that names nothing.
        assert!(has_signature(b"DuffOS shortcut 1"));
        assert!(has_signature(b"DuffOS shortcut 1\r\n"));
        assert_eq!(Shortcut::parse(b"DuffOS shortcut 1\n"), Err(Trouble::PointsNowhere));
        // It begins like one and goes on as something that is no text.
        assert_eq!(Shortcut::parse(b"DuffOS shortcut 1\nprogram = \xFF\xFE\n"), Err(Trouble::NotAShortcut));
    }

    #[test]
    fn a_shortcut_names_one_thing() {
        let both = "DuffOS shortcut 1\nprogram = clock\ntarget = /Home\n";
        assert_eq!(Shortcut::parse(both.as_bytes()), Err(Trouble::PointsTwice));
        let twice = "DuffOS shortcut 1\ntarget = /Home\ntarget = /Home\n";
        assert_eq!(Shortcut::parse(twice.as_bytes()), Err(Trouble::PointsTwice));
        let none = "DuffOS shortcut 1\nicon = folder\n";
        assert_eq!(Shortcut::parse(none.as_bytes()), Err(Trouble::PointsNowhere));
    }

    #[test]
    fn what_a_shortcut_names_has_to_be_a_name() {
        for program in ["", "Clock", "two words", "../clock", "/Apps/Clock/clock.app"] {
            let text = format!("DuffOS shortcut 1\nprogram = {program}\n");
            assert_eq!(Shortcut::parse(text.as_bytes()), Err(Trouble::BadProgram), "{program:?}");
        }
        for target in ["", "Home", "samples/hello.txt", "C:/Home"] {
            let text = format!("DuffOS shortcut 1\ntarget = {target}\n");
            assert_eq!(Shortcut::parse(text.as_bytes()), Err(Trouble::BadTarget), "{target:?}");
        }
        let long = format!("DuffOS shortcut 1\ntarget = /{}\n", "a".repeat(MAX_TARGET_BYTES));
        assert_eq!(Shortcut::parse(long.as_bytes()), Err(Trouble::BadTarget));
        let icons = "DuffOS shortcut 1\nprogram = clock\nicon = folder\nicon = file\n";
        assert_eq!(Shortcut::parse(icons.as_bytes()), Err(Trouble::BadIcon));
        let empty = "DuffOS shortcut 1\nprogram = clock\nicon =\n";
        assert_eq!(Shortcut::parse(empty.as_bytes()), Err(Trouble::BadIcon));
    }

    #[test]
    fn a_shortcut_cannot_be_longer_than_its_limit() {
        let mut text = String::from("DuffOS shortcut 1\nprogram = clock\n");
        while text.len() <= MAX_BYTES {
            text.push_str("# a remark that says nothing\n");
        }
        assert_eq!(Shortcut::parse(text.as_bytes()), Err(Trouble::TooLong));
    }

    #[test]
    fn an_icon_is_called_what_the_file_is_called_without_the_ending() {
        assert_eq!(label("Notepad.link"), "Notepad");
        assert_eq!(label("Command Prompt.LINK"), "Command Prompt");
        assert_eq!(label("notes.txt"), "notes.txt");
        assert_eq!(label("archive.link.txt"), "archive.link.txt");
        assert_eq!(label("a.b.link"), "a.b");
        // A name that is nothing but the ending is no shortcut's name.
        assert_eq!(label(".link"), ".link");
        assert_eq!(label("link"), "link");
        assert!(is_named_one("Home.link"));
        assert!(!is_named_one("Home"));
        assert!(!is_named_one(".link"));
        assert_eq!(file_name("Recycle Bin"), "Recycle Bin.link");
        assert_eq!(label(&file_name("Clock")), "Clock");
    }

    /// The language is one for the whole program, and tests run side by side:
    /// no other one here asks for a translation.
    #[test]
    fn a_shortcut_is_shown_by_the_name_its_thing_has_in_the_language() {
        assert_eq!(shown_label("Notepad", "Notepad"), "Notepad");
        assert_eq!(shown_label("Notes", "Notepad"), "Notes");
        let texts = [("Notepad", "Blocco note"), ("Recycle Bin", "Cestino"), ("Open", "Apri")];
        let texts = texts.map(|(english, italian)| (String::from(english), String::from(italian)));
        let texts: &'static duffos_lang::Catalogue = Box::leak(Box::new(duffos_lang::Catalogue::new(texts.into())));
        duffos_lang::set(Some(texts), &duffos_lang::ENGLISH);
        for (label, thing, shown) in [
            ("Notepad", "Notepad", "Blocco note"),
            ("Recycle Bin", "Recycle Bin", "Cestino"),
            // The name was taken.
            ("Notepad 2", "Notepad", "Blocco note 2"),
            ("Notepad 14", "Notepad", "Blocco note 14"),
            // A name that somebody has given, also where it is a word the
            // language has, or the name of another thing.
            ("Open", "Notepad", "Open"),
            ("Recycle Bin", "Notepad", "Recycle Bin"),
            ("notepad", "Notepad", "notepad"),
            ("Notepad of mine", "Notepad", "Notepad of mine"),
            ("Notepad 2nd", "Notepad", "Notepad 2nd"),
            ("Notepad ", "Notepad", "Notepad "),
            ("Notepad2", "Notepad", "Notepad2"),
            // One nobody has translated.
            ("Curves 2", "Curves", "Curves 2"),
        ] {
            assert_eq!(shown_label(label, thing), shown, "{label:?}, which leads to {thing:?}");
        }
        duffos_lang::set(None, &duffos_lang::ENGLISH);
    }

    #[test]
    fn every_trouble_has_words() {
        for trouble in [
            Trouble::NotAShortcut,
            Trouble::TooLong,
            Trouble::PointsNowhere,
            Trouble::PointsTwice,
            Trouble::BadProgram,
            Trouble::BadTarget,
            Trouble::BadIcon,
        ] {
            let words = alloc::format!("{trouble}");
            // They go into a sentence: no capital, no full stop.
            assert!(words.starts_with(|first: char| first.is_ascii_lowercase()) && !words.ends_with('.'), "{words}");
        }
    }
}
