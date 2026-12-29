//! Paths by chance, on volumes of both kinds: the one the system runs from and one
//! beside it. What a program may do with a file is written down here a second time, in
//! the plainest way there is: by where the file really is, which each says in itself.

use std::boxed::Box;

use duffos_fs::duff::{self, Duff};
use duffos_fs::block::MemoryDisk;

use super::*;
use crate::testing::MADE;

/// Where the other volume is.
const OTHER: &str = "/Volumes/STICK";
/// What is on it. Its folders are called like those that matter on the first one, and mean
/// nothing there.
const ON_THE_OTHER: [&str; 9] = [
    "/System/random seed",
    "/System/Registry/system.txt",
    "/Users/bruno/a letter to nobody.txt",
    "/Home/Documents/letter.txt",
    "/tmp/x.txt",
    "/docs/index.txt",
    "/\u{c8} gi\u{e0} qui.txt",
    "/a letter.link",
    "/readme.txt",
];

/// For each place: what the programs of [`PROGRAMS`] may do there, `R` to read and `C` to change
/// as well. The first line that fits counts.
const PLACES: [(&str, [&str; 6]); 23] = [
    // The program: system, administrator, files, files-read, documents, none
    ("/System/random seed", ["", "", "", "", "", ""]),
    ("/System/network secret", ["", "", "", "", "", ""]),
    ("/System/Registry/secret.txt", ["", "", "", "", "", ""]),
    ("/System/Registry", ["", "RC", "", "", "", ""]),
    ("/System/Users/1/Recycle", ["RC", "RC", "R", "R", "", ""]),
    ("/System/Users", ["", "RC", "", "", "", ""]),
    ("/System", ["R", "RC", "R", "R", "R", "R"]),
    ("/Apps", ["R", "RC", "R", "R", "R", "R"]),
    // The first commands of the prompt, and shortcuts wherever they lie.
    ("/Users/anna/.profile", ["RC", "RC", "R", "R", "", ""]),
    ("/Users/anna/Desktop/Notepad.link", ["RC", "RC", "R", "R", "", ""]),
    ("/tmp/x.link", ["RC", "RC", "R", "R", "R", "R"]),
    ("/Volumes/STICK/a letter.link", ["RC", "RC", "R", "R", "", ""]),
    ("/Users/anna/AppData/knock", ["RC", "RC", "RC", "RC", "RC", "RC"]),
    ("/Users/anna/Documents", ["RC", "RC", "RC", "R", "RC", ""]),
    ("/Users/anna", ["RC", "RC", "RC", "R", "", ""]),
    ("/Users", ["", "RC", "", "", "", ""]),
    ("/docs", ["R", "RC", "R", "R", "R", "R"]),
    ("/samples", ["R", "RC", "R", "R", "R", "R"]),
    ("/readme.txt", ["R", "RC", "R", "R", "R", "R"]),
    ("/tmp", ["RC", "RC", "RC", "RC", "RC", "RC"]),
    ("/Volumes/STICK", ["RC", "RC", "RC", "R", "", ""]),
    ("/Volumes", ["RC", "RC", "RC", "R", "", ""]),
    ("/", ["R", "RC", "R", "R", "", ""]),
];
const PROGRAMS: [&str; 6] = ["system", "administrator", "files", "files-read", "documents", "none"];

/// Whether the program may do this with the file that is really at `path`.
fn may(program: usize, path: &str, need: Need) -> bool {
    let is_in = |place: &str| path == place || place == "/" || path.starts_with(&format!("{place}/"));
    let (place, may) = PLACES.iter().find(|(place, _)| is_in(place)).unwrap();
    match need {
        // That they are there is no secret.
        Need::See if ["/System/random seed", "/System/network secret"].contains(place) => true,
        Need::See if place == &"/System/Registry/secret.txt" => PROGRAMS[program] == "administrator",
        Need::See | Need::Read => may[program].contains('R'),
        // Nothing gets out of a file that is deleted, so an administrator may.
        Need::Change if ["/System/random seed", "/System/network secret", "/System/Registry/secret.txt"].contains(place) => {
            PROGRAMS[program] == "administrator"
        }
        Need::Write | Need::Change => may[program].contains('C'),
    }
}

type Volume = Box<dyn FileSystem>;

/// The files of a computer: the volume it runs from, and the other one.
struct Computer {
    root: Volume,
    other: Volume,
}

impl Computer {
    /// The volume that has the file at `path`, and the path it has there.
    fn find<'a>(&mut self, path: &'a str) -> (&mut Volume, &'a str) {
        match below(path, OTHER) {
            Some("") => (&mut self.other, "/"),
            Some(rest) => (&mut self.other, rest),
            None => (&mut self.root, path),
        }
    }

    fn look(&mut self, path: &str) -> Result<Option<Metadata>, FsError> {
        let (volume, path) = self.find(path);
        testing::look(volume.as_mut(), path)
    }

    /// Where the file really is that opens at `path`, by what is in it.
    fn open(&mut self, path: &str) -> Option<String> {
        let is_other = below(path, OTHER).is_some();
        let (volume, path) = self.find(path);
        let text = String::from_utf8(testing::read(volume.as_mut(), path).ok()?).unwrap();
        Some(if is_other { String::from(OTHER) + &text } else { text })
    }
}

fn with(mut volume: impl FileSystem + 'static, files: &[&str]) -> Volume {
    for file in files {
        put(&mut volume, file);
    }
    Box::new(volume)
}

fn duff() -> Duff<MemoryDisk> {
    let mut disk = MemoryDisk::new(70_000);
    duff::format(&mut disk, &duff::Format { label: "TEST", id: [7; 16], made: MADE, owner: 0 }, &mut |_, _| {}).unwrap();
    Duff::mount(disk, || MADE).unwrap()
}

/// A name as somebody may type it who wants to be taken for another one.
fn spelled(chance: &mut Chance, name: &str) -> String {
    match chance.below(9) {
        0 => name.to_uppercase(),
        1 => name.to_lowercase(),
        2 => name.chars().map(|ch| if chance.below(2) == 0 { ch.to_ascii_uppercase() } else { ch }).collect(),
        // The name FAT32 has made up beside it, or one that looks like it.
        3 => {
            let letters = |text: &str| text.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_uppercase();
            let (stem, ending) = name.rsplit_once('.').unwrap_or((name, ""));
            let short: String = letters(stem).chars().take(6).collect();
            let dot = if ending.is_empty() { "" } else { "." };
            format!("{short}~{}{dot}{}", 1 + chance.below(2), letters(ending).chars().take(3).collect::<String>())
        }
        // Signs that other systems leave out at the end of a name.
        4 if chance.below(3) == 0 => format!("{name}{}", chance.one_of(&[".", " ", "::$DATA", "\u{ad}"])),
        _ => String::from(name),
    }
}

/// A path to one of the files, in the words of somebody who does not want it to be seen.
fn typed(chance: &mut Chance, files: &[String]) -> String {
    let mut names = Vec::new();
    for name in path::components(chance.one_of(files)) {
        while chance.below(5) == 0 {
            // Into a folder and out again, or nowhere at all.
            match chance.below(4) {
                0 => names.push(String::from(".")),
                1 => names.push(String::new()),
                _ => {
                    names.push(String::from(*chance.one_of(&["docs", "SYSTEM~1", "Volumes", "nothing", "Home"])));
                    names.push(String::from(".."));
                }
            }
        }
        names.push(spelled(chance, name));
    }
    let up = "../".repeat(chance.below(3));
    format!("/{up}{}", names.join("/"))
}

/// Whatever is typed, on whichever volume: the answer is the one for the file that is opened.
#[test]
fn no_spelling_of_a_path_gets_past_a_zone() {
    let anna = View::of_user(1, "anna");
    let own = [Grant { path: "/Users/anna/AppData/knock".into(), tree: true, write: true }];
    let mut files: Vec<String> = WITH_USERS.iter().map(|file| String::from(*file)).collect();
    files.extend(ON_THE_OTHER.iter().map(|file| String::from(OTHER) + file));
    // As the user of the computer knows them.
    files.extend(["/Home/notes.txt", "/Home/Documents/letter.txt", "/System/Recycle/old.txt"].map(String::from));

    let computers = [
        ("FAT32 beside FAT32", Computer { root: with(testing::volume(), &WITH_USERS), other: with(testing::volume(), &ON_THE_OTHER) }),
        ("DuffFS beside FAT32", Computer { root: with(testing::volume(), &WITH_USERS), other: with(duff(), &ON_THE_OTHER) }),
        ("FAT32 beside DuffFS", Computer { root: with(duff(), &WITH_USERS), other: with(testing::volume(), &ON_THE_OTHER) }),
        ("DuffFS beside DuffFS", Computer { root: with(duff(), &WITH_USERS), other: with(duff(), &ON_THE_OTHER) }),
    ];
    let mut chance = Chance::new(2026);
    for (what, mut computer) in computers {
        let (mut opened, mut others, mut yes, mut no) = (BTreeSet::new(), 0, 0, 0);
        for _ in 0..4000 {
            let typed = typed(&mut chance, &files);
            let need = *chance.one_of(&[Need::See, Need::Read, Need::Write, Need::Change]);
            let program = chance.below(PROGRAMS.len());
            let asker = asker(PROGRAMS[program], &anna, &own);
            let (real, verdict) = place(&asker, "/", &typed, need, |path| computer.look(path)).unwrap();
            // What the kernel opens is the path that was judged; what somebody else would open
            // who does not look at names is the one that was typed.
            let as_typed = anna.to_disk(&path::normalize("/", &typed));
            let Some(file) = computer.open(&real) else {
                assert_eq!(computer.open(&as_typed), None, "{what}: {typed} leads somewhere, and {real} does not");
                others += 1;
                continue;
            };
            assert_eq!(computer.open(&as_typed).as_ref(), Some(&file), "{what}: {typed} is judged as {real}");
            assert_eq!(verdict == Verdict::Yes, may(program, &file, need), "{what}: {} {need:?} {typed} is {file}", PROGRAMS[program]);
            *(if verdict == Verdict::Yes { &mut yes } else { &mut no }) += 1;
            opened.insert(file);
        }
        assert_eq!(opened.len(), WITH_USERS.len() + ON_THE_OTHER.len(), "{what}: every file was reached");
        assert!(yes > 500 && no > 500 && others > 100, "{what}: {yes} yes, {no} no, {others} are not there");
    }
}
