//! What the things in an archive are called on the volume.
//!
//! The names in an archive are only text. Some systems allow what others do
//! not, and an archive can be made on purpose so that its files land somewhere
//! else than whoever unpacks it thinks. Two things are told apart here:
//!
//! * A name that leads out of the folder the archive is unpacked into has no
//!   good reason to be there. It is refused: `../x`, `/x`, `C:x`, and all of it
//!   with `\` as well, which archives from Windows sometimes have for `/`.
//! * A name that is only not possible on this volume is changed where it has
//!   to be, with a `_`: `What?.txt` was right on the system it comes from, and
//!   its owner wants the file.
//!
//! The second kind has a member that looks harmless. FAT32 gives a file with a
//! long name a short one beside it: `letter to anna.txt` can also be opened as
//! `LETTER~1.TXT`. A file of an archive with that name would not be a new file,
//! but would be written over the other one, and no list would show why. So
//! what can be such a short name has a `_` for its `~`.
//!
//! A name from a Mac has its accents behind the letters, each a character of its
//! own. What is typed here has letters with accents, and to the volume that is
//! another name, although nobody sees a difference. So they are put together in
//! what is unpacked. Two names that only look the same stay two: see [`Names`]
//! for those in one archive, and `volume/unpack.rs` for those on the volume.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use duffos_explorer::names::{check, numbered};
use duffos_lang::t;
use duffos_text::signs;

use crate::{ArchiveError, MAX_ENTRIES, MAX_NAME_BYTES};

/// The most folders a thing in an archive may lie in, one inside the other.
pub const MAX_FOLDERS: usize = 64;
/// The longest name of one file or folder, in the units the volume counts.
const MAX_PART_UNITS: usize = 255;
/// What stands for a character that a name cannot have.
const INSTEAD: char = '_';

/// The name with `/` between the folders, whichever of the two signs the
/// archive has for that.
pub(crate) fn with_slashes(name: &str) -> String {
    name.replace('\\', "/")
}

/// Whether a name means nothing but the folder that the archive is unpacked
/// into: `./`, which tar begins with when it was told to pack `.`.
pub(crate) fn is_the_folder_itself(name: &str) -> bool {
    !name.starts_with('/') && name.split('/').all(|part| matches!(part, "" | "."))
}

/// Whether FAT32 may have made this name for a file with a longer one: up to
/// eight characters that end with `~` and a number, and up to three behind the
/// dot.
fn can_be_a_short_name(part: &str) -> bool {
    let (base, ending) = part.rsplit_once('.').unwrap_or((part, ""));
    let numbered = base.rsplit_once('~').is_some_and(|(_, number)| {
        !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit())
    });
    numbered && base.chars().count() <= 8 && ending.chars().count() <= 3 && !base.contains(['.', ' '])
}

/// One file or folder name as the volume can have it.
fn possible(part: &str) -> Result<String, &'static str> {
    let forbidden = |ch: char| matches!(ch, ':' | '*' | '?' | '"' | '<' | '>' | '|') || ch.is_control();
    let mut name: String = part.chars().map(|ch| if forbidden(ch) { INSTEAD } else { ch }).collect();
    // The volume takes no blank at either end, and no dot at the end: other
    // systems drop them, and the file could not be opened again there.
    if name.starts_with(' ') {
        name.remove(0);
        name.insert(0, INSTEAD);
    }
    if name.ends_with([' ', '.']) {
        name.pop();
        name.push(INSTEAD);
    }
    // Last, because what stands for a blank can make a short name of it.
    if can_be_a_short_name(&name) {
        name = name.chars().map(|ch| if ch == '~' { INSTEAD } else { ch }).collect();
    }
    if name.encode_utf16().count() > MAX_PART_UNITS {
        return Err(t!("it is too long"));
    }
    check(&name)?;
    Ok(name)
}

/// The name under which a thing from an archive can be written into a folder:
/// parts with `/` between them, each of which the volume takes, and none that
/// leads out of the folder. An error says why there is none.
///
/// This looks at one name only. [`Names`] looks after all of an archive, and
/// so sees to it that no two are the same.
pub fn safe_name(name: &str) -> Result<String, ArchiveError> {
    let refused = |why| ArchiveError::Name { name: String::from(name), why };
    if name.len() > MAX_NAME_BYTES {
        return Err(refused(t!("it is too long")));
    }
    let name_here = with_slashes(name);
    if name_here.starts_with('/') {
        return Err(refused(t!("it begins at the top of a volume")));
    }
    if let [letter, b':', ..] = name_here.as_bytes()
        && letter.is_ascii_alphabetic()
    {
        return Err(refused(t!("it names a drive")));
    }
    let mut safe = String::new();
    let mut parts = 0;
    for part in name_here.split('/') {
        match part {
            "" | "." => continue,
            ".." => return Err(refused(t!("it leads out of the folder"))),
            _ => {}
        }
        parts += 1;
        if parts > MAX_FOLDERS + 1 {
            return Err(refused(t!("it lies in too many folders")));
        }
        if !safe.is_empty() {
            safe.push('/');
        }
        safe.push_str(&possible(part).map_err(refused)?);
    }
    if safe.is_empty() {
        return Err(refused(t!("it is empty")));
    }
    Ok(safe)
}

/// A name with every accent on its letter.
pub(crate) fn put_together(name: &str) -> String {
    signs(name).collect()
}

/// A name in the form in which the volume compares names: it does not tell
/// large letters from small ones.
pub(crate) fn folded(name: &str) -> String {
    name.chars().flat_map(char::to_lowercase).collect()
}

/// A folder that is made while an archive is unpacked.
#[derive(Default)]
struct Folder {
    /// The names that are given to something in it, folded.
    given: BTreeSet<String>,
    /// The folders the archive has in it, by their folded name in the archive:
    /// what each is called on the volume, and its place in [`Names::folders`].
    folders: BTreeMap<String, (String, usize)>,
    /// The last number that was put behind a name that was taken.
    numbers: BTreeMap<String, u32>,
}

impl Folder {
    /// Gives a name to something new: `wanted`, or if that is taken, one with
    /// a number: "notes 2.txt".
    fn give(&mut self, wanted: &str) -> String {
        let key = folded(wanted);
        if self.given.insert(key.clone()) {
            return String::from(wanted);
        }
        // Counting goes on where it stopped the last time. If it began anew, an
        // archive with one name a hundred thousand times would keep this busy
        // for hours.
        let number = self.numbers.entry(key).or_insert(1);
        loop {
            *number += 1;
            let name = numbered(wanted, *number);
            if self.given.insert(folded(&name)) {
                return name;
            }
        }
    }
}

/// Finds a name on the volume for every thing of an archive, so that nothing
/// that is unpacked is written over something else from the same archive.
///
/// `README` and `readme` are two files on the system of whoever packed them and
/// one here, and an archive can have the same name twice, or one name for a
/// file and for a folder. What comes later gets a number. Folders of the same
/// name are one folder. Names that are only the same once their accents are put
/// together are two, those of folders as well.
///
/// Whether something with the name is in the folder on the volume already is
/// another question, and one for the user.
pub struct Names {
    /// All folders; the first is the one that is unpacked into.
    folders: Vec<Folder>,
}

impl Default for Names {
    fn default() -> Self {
        Self::new()
    }
}

impl Names {
    pub fn new() -> Self {
        Self { folders: Vec::from([Folder::default()]) }
    }

    /// The name for the next thing of the archive, seen from the folder that is
    /// unpacked into. The folders in front of it have to be made if they are
    /// not there. Ask in the order of the archive, and once for each thing.
    pub fn add(&mut self, name: &str, is_dir: bool) -> Result<String, ArchiveError> {
        let safe = safe_name(name)?;
        let mut path = String::new();
        let mut at = 0;
        let mut parts = safe.split('/').peekable();
        while let Some(part) = parts.next() {
            if !path.is_empty() {
                path.push('/');
            }
            if parts.peek().is_none() && !is_dir {
                path.push_str(&self.folders[at].give(&put_together(part)));
                break;
            }
            let key = folded(part);
            if let Some((name, place)) = self.folders[at].folders.get(&key) {
                path.push_str(name);
                at = *place;
                continue;
            }
            let place = self.folders.len();
            if place > MAX_ENTRIES {
                return Err(ArchiveError::TooMany);
            }
            let name = self.folders[at].give(&put_together(part));
            path.push_str(&name);
            self.folders[at].folders.insert(key, (name, place));
            self.folders.push(Folder::default());
            at = place;
        }
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use duffos_fs::path::{LeadsTo, leads_to};

    use super::*;

    fn safe(name: &str) -> String {
        safe_name(name).unwrap_or_else(|error| panic!("{name:?}: {error}"))
    }

    fn why(name: &str) -> &'static str {
        match safe_name(name) {
            Err(ArchiveError::Name { why, .. }) => why,
            other => panic!("{name:?}: {other:?}"),
        }
    }

    #[test]
    fn the_longest_name_can_come_twice() {
        let mut names = Names::new();
        let longest = "\u{e9}".repeat(255);
        assert_eq!(names.add(&longest, false).unwrap(), longest);
        assert_eq!(names.add(&longest, false).unwrap(), "\u{e9}".repeat(253) + " 2");
        assert_eq!(names.add(&"\u{c9}".repeat(255), true).unwrap(), "\u{c9}".repeat(253) + " 3");
    }

    #[test]
    fn an_ordinary_name_stays_as_it_is() {
        for name in [
            "notes.txt",
            "Photos/2026/Sea and sky.jpg",
            ".gitignore",
            "a..b/c...d",
            "perch\u{e9} no.txt",
            "letter.txt~",
            "~$letter.doc",
            "a~b.txt",
            "a longer name~1.txt",
            "\u{65e5}\u{672c}.txt",
        ] {
            assert_eq!(safe(name), name);
        }
        assert_eq!(safe("./a//b/./c"), "a/b/c");
        assert_eq!(safe("folder/"), "folder");
        assert_eq!(safe("folder\\in\\Windows.txt"), "folder/in/Windows.txt");
    }

    #[test]
    fn a_name_that_leads_elsewhere_is_refused() {
        for name in ["..", "../x", "a/../../x", "a/..", "..\\x", "a\\..\\..\\x", "a/..\\x", "./../x"] {
            assert_eq!(why(name), "it leads out of the folder", "{name}");
        }
        for name in ["/", "/etc/passwd", "//server/share", "\\x", "\\\\server\\share"] {
            assert_eq!(why(name), "it begins at the top of a volume", "{name}");
        }
        for name in ["C:", "c:x", "C:\\Windows\\x", "z:/x"] {
            assert_eq!(why(name), "it names a drive", "{name}");
        }
        for name in ["", ".", "./", "./.", ".\\"] {
            assert_eq!(why(name), "it is empty", "{name:?}");
        }
        assert_eq!(
            safe_name("../x\u{1b}[2J").unwrap_err().to_string(),
            "a name in it cannot be used (\"../x?[2J\": it leads out of the folder)"
        );
    }

    #[test]
    fn what_the_volume_cannot_have_is_changed() {
        for (name, changed) in [
            ("What?.txt", "What_.txt"),
            ("12:30 <a|b> \"*\".txt", "12_30 _a_b_ ___.txt"),
            ("notes.txt:hidden", "notes.txt_hidden"),
            ("x.txt\0.app", "x.txt_.app"),
            (" x", "_x"),
            ("x ", "x_"),
            ("x.", "x_"),
            ("...", ".._"),
            (".. /x", ".._/x"),
            ("a/ /b", "a/_/b"),
            ("a\u{7f}\u{85}b", "a__b"),
        ] {
            assert_eq!(safe(name), changed, "{name:?}");
        }
    }

    #[test]
    fn what_can_be_a_short_name_is_changed() {
        for (name, changed) in [
            ("LETTER~1.TXT", "LETTER_1.TXT"),
            ("letter~1.txt", "letter_1.txt"),
            ("SYSTEM~1/Apps/x.app", "SYSTEM_1/Apps/x.app"),
            ("A~1", "A_1"),
            ("~1", "_1"),
            ("AB12~34.C", "AB12_34.C"),
            // The blank in front becomes a sign that short names have.
            (" 2~1", "_2_1"),
            ("a?~1.txt", "a__1.txt"),
        ] {
            assert_eq!(safe(name), changed, "{name}");
        }
        // The volume would have to be asked about none of them any more.
        for name in ["LETTER~1.TXT", "~1", "A~999999"] {
            assert_eq!(leads_to(&safe(name), "letter to anna.txt"), LeadsTo::No);
        }
    }

    #[test]
    fn names_have_an_end() {
        let longest = "\u{e9}".repeat(255);
        assert_eq!(safe(&longest), longest);
        assert_eq!(why(&"a".repeat(256)), "it is too long");
        // Two units for each on the volume.
        assert_eq!(why(&"\u{1f600}".repeat(128)), "it is too long");
        assert_eq!(why(&"a/".repeat(3000)), "it is too long");
        let deepest = format!("{}x", "a/".repeat(MAX_FOLDERS));
        assert_eq!(safe(&deepest), deepest);
        assert_eq!(why(&format!("a/{deepest}")), "it lies in too many folders");
    }

    #[test]
    fn what_a_name_becomes_is_a_name() {
        // Every character of the first planes at both ends and in the middle.
        for ch in (0..0x3000).filter_map(char::from_u32) {
            let Ok(name) = safe_name(&format!("{ch}a{ch}b{ch}")) else {
                assert!(matches!(ch, '/' | '\\'), "{ch:?}");
                continue;
            };
            for part in name.split('/') {
                assert_eq!(check(part), Ok(()), "{ch:?}");
                assert!(!part.starts_with(' ') && !part.ends_with([' ', '.']), "{ch:?}");
            }
            assert_eq!(safe(&name), name, "{ch:?}");
        }
    }

    #[test]
    fn no_two_things_get_the_same_name() {
        let mut names = Names::new();
        let mut give = |name: &str, is_dir| names.add(name, is_dir).unwrap();
        assert_eq!(give("notes.txt", false), "notes.txt");
        assert_eq!(give("Notes.TXT", false), "Notes 2.TXT");
        assert_eq!(give("notes 3.txt", false), "notes 3.txt");
        assert_eq!(give("notes.txt", false), "notes 4.txt");
        assert_eq!(give("What?", false), "What_");
        assert_eq!(give("What*", false), "What_ 2");
        assert_eq!(give("\u{c9}t\u{e9}", false), "\u{c9}t\u{e9}");
        assert_eq!(give("\u{e9}T\u{c9}", false), "\u{e9}T\u{c9} 2");
        // The same name in another folder is another name.
        assert_eq!(give("docs/notes.txt", false), "docs/notes.txt");
        // A folder is one folder, however it is written, whether it was named
        // by itself or only by what is in it.
        assert_eq!(give("Docs/", true), "docs");
        assert_eq!(give("DOCS/Notes.txt", false), "docs/Notes 2.txt");
        assert_eq!(give("docs/in/a", false), "docs/in/a");
        assert_eq!(give("docs/IN", true), "docs/in");
    }

    #[test]
    fn accents_are_put_together_and_what_looks_the_same_stays_two_things() {
        // The first way is that of a Mac.
        let (apart, together) = ("Perche\u{301}", "Perch\u{e9}");
        let mut names = Names::new();
        let mut give = |name: String, is_dir| names.add(&name, is_dir).unwrap();
        assert_eq!(give(format!("{apart}.txt"), false), format!("{together}.txt"));
        assert_eq!(give(format!("{together}.txt"), false), format!("{together} 2.txt"));
        assert_eq!(give(format!("{apart}/a"), false), format!("{together}/a"));
        assert_eq!(give(format!("{together}/a"), false), format!("{together} 2/a"));
        assert_eq!(give(format!("{apart}/"), true), together);
        assert_eq!(give(format!("{together}/b"), false), format!("{together} 2/b"));
        // An accent that goes onto nothing here stays where it is.
        assert_eq!(give("x\u{301}".into(), false), "x\u{301}");
    }

    #[test]
    fn a_file_and_a_folder_with_one_name_are_two_things() {
        let mut names = Names::new();
        let mut give = |name: &str, is_dir| names.add(name, is_dir).unwrap();
        assert_eq!(give("x", false), "x");
        assert_eq!(give("X/a", false), "X 2/a");
        assert_eq!(give("x/b", false), "X 2/b");
        assert_eq!(give("x", true), "X 2");
        assert_eq!(give("x 2/c", false), "x 2 2/c");
        assert_eq!(give("y/", true), "y");
        assert_eq!(give("y", false), "y 2");
    }

    /// An archive can have one name as often as it likes. That has to take a
    /// moment, not a day.
    #[test]
    fn a_name_that_is_there_very_often_does_not_take_long() {
        let mut names = Names::new();
        for number in 2..50_000 {
            names.add(&format!("a {number}"), false).unwrap();
        }
        assert_eq!(names.add("a", false).unwrap(), "a");
        for number in 50_000..100_000 {
            assert_eq!(names.add("A", false).unwrap(), format!("A {number}"));
        }
    }

    #[test]
    fn folders_that_are_only_named_count_as_well() {
        let mut names = Names::new();
        let mut made = 0;
        let error = loop {
            let folders: Vec<String> = (0..MAX_FOLDERS).map(|depth| format!("{made}-{depth}")).collect();
            match names.add(&format!("{}/x", folders.join("/")), false) {
                Ok(_) => made += 1,
                Err(error) => break error,
            }
        };
        assert_eq!((error, made), (ArchiveError::TooMany, MAX_ENTRIES / MAX_FOLDERS));
    }
}
