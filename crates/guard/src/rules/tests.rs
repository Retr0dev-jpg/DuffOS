use std::collections::BTreeSet;
use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use duffos_fs::{FileSystem, FsError};

use super::*;
use crate::testing::{self, Chance, TestVolume, put};

mod volumes;

/// What the volume of a computer with two users has on it. Each file says in
/// itself where it is.
const WITH_USERS: [&str; 31] = [
    "/System/random seed",
    "/System/network secret",
    "/System/kernel log.txt",
    "/System/Registry/system.txt",
    "/System/Registry/secret.txt",
    "/System/Registry/apps/clock.txt",
    "/System/Apps/notepad.app",
    "/System/Apps/message.app",
    "/System/Apps/print.app",
    "/System/Users/users.txt",
    "/System/Users/1/Registry/user.txt",
    "/System/Users/1/Recycle/old.txt",
    "/System/Users/2/Registry/user.txt",
    "/System/Users/2/Recycle/his.txt",
    "/Users/anna/.profile",
    "/Users/anna/Desktop/Notepad.link",
    "/Users/anna/notes.txt",
    "/Users/anna/a long name.txt",
    "/Users/anna/Documents/letter.txt",
    "/Users/anna/Documents of others/letter.txt",
    "/Users/anna/Pictures/cat.png",
    "/Users/anna/AppData/knock/state.txt",
    "/Users/bruno/his own secret.txt",
    "/Apps/clock/clock.app",
    "/docs/index.txt",
    "/samples/knock.app",
    "/readme.txt",
    "/tmp/x.txt",
    "/tmp/x.link",
    "/tmp/a longer name.txt",
    "/Other folder/file.txt",
];

fn volume(files: &[&str]) -> TestVolume {
    let mut volume = testing::volume();
    for file in files {
        put(&mut volume, file);
    }
    volume
}

/// The programs of the tables: one of the system, the same with an
/// administrator behind it, four with the permissions named, and one the user
/// has not been asked about.
const ASKERS: [&str; 7] = ["system", "administrator", "files", "files-read", "documents", "none", "new"];

fn asker<'a>(who: &str, view: &'a View, grants: &'a [Grant]) -> Asker<'a> {
    let rights = match who {
        "system" | "administrator" => Rights::of_system(None),
        "new" => Rights::of_other(Asks::BEFORE_PERMISSIONS, None),
        words => Rights { system: false, may: Asks::read(words), unasked: Asks::NONE },
    };
    Asker { rights, elevated: who == "administrator", view, grants }
}

/// A verdict in one letter, as the tables have it. The reason counts: it is what
/// the user gets to read.
fn letter(verdict: Verdict) -> char {
    match verdict {
        Verdict::Yes => 'Y',
        Verdict::AskFirst(asks) => {
            assert_eq!(asks, Asks::BEFORE_PERMISSIONS, "all words are asked for at once");
            '?'
        }
        Verdict::No(NO_PROGRAM) => 'P',
        Verdict::No(ONLY_THE_SYSTEM) => 'S',
        Verdict::No(ONLY_THE_SYSTEM_READS) => 'R',
        Verdict::No(NEEDS_ADMINISTRATOR) => 'A',
        Verdict::No(ANOTHER_USER) => 'U',
        Verdict::No(STAYS) => 'H',
        Verdict::No(SAYS_WHAT_STARTS) => 'F',
        Verdict::No(ONLY_THE_SYSTEM_DOES) => 'D',
        Verdict::No(why) if why == Word::Files.refusal() => 'W',
        Verdict::No(why) if why == Word::FilesRead.refusal() => 'L',
        Verdict::No(why) => panic!("{why}"),
    }
}

/// What all askers get for one path: three letters for each, to read, to write,
/// to make or delete.
fn row(volume: &mut TestVolume, view: &View, folder: &str, typed: &str) -> String {
    let mut row = Vec::new();
    for who in ASKERS {
        let asker = asker(who, view, &[]);
        let mut verdict = |need| {
            let (_, verdict) = place(&asker, folder, typed, need, |path| testing::look(volume, path)).unwrap();
            letter(verdict)
        };
        let [see, read] = [Need::See, Need::Read].map(&mut verdict);
        // To see that something is there is to read, except for what nobody
        // may read.
        assert_eq!(see, if read == 'P' { 'Y' } else { read }, "{typed}");
        row.push([read, verdict(Need::Write), verdict(Need::Change)].iter().collect::<String>());
    }
    row.join(" ")
}

/// Holds a table against the rules. Each line has the row and then the path.
fn check(volume: &mut TestVolume, view: &View, table: &str) {
    let mut wrong = String::new();
    for line in table.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (expected, typed) = line.split_once(" /").unwrap();
        let typed = format!("/{typed}");
        let found = row(volume, view, "/", &typed);
        if found != expected.trim() {
            wrong += &format!("{typed}\n  expected {expected}\n  found    {found}\n");
        }
    }
    assert!(wrong.is_empty(), "\n{wrong}");
}

#[test]
fn what_a_program_may_do_for_a_user() {
    // system administrator files files-read documents none new
    let table = "
        YYY YYY YYY YWW LWW LWW ???  /Home
        YYY YYY YYY YWW LWW LWW ???  /Home/notes.txt
        YYY YYY YYY YWW LWW LWW ???  /Home/not there/yet.txt
        YYY YYY YYY YWW YYY LWW ???  /Home/Documents
        YYY YYY YYY YWW YYY LWW ???  /Home/Documents/letter.txt
        YYY YYY YYY YWW LWW LWW ???  /Home/Documents of others/letter.txt
        YYY YYY YYY YWW LWW LWW ???  /Home/Pictures/cat.png
        YYY YYY YYY YWW LWW LWW ???  /Users/anna/notes.txt
        YYY YYY YYY YWW YYY LWW ???  /Users/anna/Documents/letter.txt
        AAA YYY UUU UUU UUU UUU UUU  /Users
        AAA YYY UUU UUU UUU UUU UUU  /Users/bruno
        AAA YYY UUU UUU UUU UUU UUU  /Users/bruno/his own secret.txt
        AAA YYY UUU UUU UUU UUU UUU  /Users/bruno/Documents/letter.txt
        AAA YYY UUU UUU UUU UUU UUU  /Users/annabel/notes.txt
        PPA PPY PPS PPS PPS PPS PPS  /System/random seed
        PPA PPY PPS PPS PPS PPS PPS  /System/network secret
        AAA YYY RSS RSS RSS RSS RSS  /System/Registry
        AAA YYY RSS RSS RSS RSS RSS  /System/Registry/system.txt
        AAA PPY RSS RSS RSS RSS RSS  /System/Registry/secret.txt
        AAA PPY RSS RSS RSS RSS RSS  /System/REGIST~1/Secret.TXT
        AAA PPY RSS RSS RSS RSS RSS  /System/Registry/secret.new
        AAA PPY RSS RSS RSS RSS RSS  /System/Registry/SECRET~1.NEW
        AAA YYY RSS RSS RSS RSS RSS  /System/Registry/secrets.txt
        AAA YYY RSS RSS RSS RSS RSS  /System/Registry/apps/secret.txt
        AAA YYY RSS RSS RSS RSS RSS  /System/Users
        AAA YYY RSS RSS RSS RSS RSS  /System/Users/users.txt
        AAA YYY RSS RSS RSS RSS RSS  /System/Users/1
        AAA YYY RSS RSS RSS RSS RSS  /System/Users/1/Registry/user.txt
        AAA YYY RSS RSS RSS RSS RSS  /System/Users/2/Registry/user.txt
        YYY YYY YSS YSS LSS LSS ?SS  /System/Recycle
        YYY YYY YSS YSS LSS LSS ?SS  /System/Recycle/old.txt
        YYY YYY YSS YSS LSS LSS ?SS  /System/Users/1/Recycle/old.txt
        AAA YYY UUU UUU UUU UUU UUU  /System/Users/2/Recycle
        AAA YYY UUU UUU UUU UUU UUU  /System/Users/2/Recycle/his.txt
        YAA YYY YSS YSS YSS YSS YSS  /System
        YAA YYY YSS YSS YSS YSS YSS  /System/Apps/notepad.app
        YAA YYY YSS YSS YSS YSS YSS  /System/kernel log.txt
        YAA YYY YSS YSS YSS YSS YSS  /System/random seed/x
        YAA YYY YSS YSS YSS YSS YSS  /System/Apps/random seed
        YAA YYY YSS YSS YSS YSS YSS  /System/Registry of old
        YAA YYY YSS YSS YSS YSS YSS  /Apps
        YAA YYY YSS YSS YSS YSS YSS  /Apps/clock/clock.app
        YAA YYY YAA YAA YAA YAA YAA  /
        YAA YYY YAA YAA YAA YAA YAA  /docs
        YAA YYY YAA YAA YAA YAA YAA  /docs/index.txt
        YAA YYY YAA YAA YAA YAA YAA  /samples/knock.app
        YAA YYY YAA YAA YAA YAA YAA  /readme.txt
        YYY YYY YYY YYY YYY YYY YYY  /tmp
        YYY YYY YYY YYY YYY YYY YYY  /tmp/x.txt
        YYY YYY YYY YWW LWW LWW ???  /Volumes
        YYY YYY YYY YWW LWW LWW ???  /Volumes/STICK/a.txt
        YYY YYY YYY YWW LWW LWW ???  /Volumes/STICK/System/random seed
        YYY YYY YYY YWW LWW LWW ???  /Volumes/STICK/Users/bruno/x
        YYY YYY YYY YWW LWW LWW ???  /Volumes/STICK/DuffOS Backup
        YYY YYY YYY YWW LWW LWW ???  /Volumes/STICK/DuffOS Backup/desk
        YYY YYY YYY YWW LWW LWW ???  /Volumes/STICK/DuffOS Backup/desk/Users
        YYY YYY YYY YWW LWW LWW ???  /Volumes/STICK/DuffOS Backup/desk/Users/anna
        YYY YYY YYY YWW LWW LWW ???  /Volumes/STICK/duffos backup/desk/users/ANNA/objects/3f
        AAA YYY UUU UUU UUU UUU UUU  /Volumes/STICK/DuffOS Backup/desk/Users/bruno
        AAA YYY UUU UUU UUU UUU UUU  /Volumes/STICK/duffos backup/desk/users/Bruno/snapshots/x.txt
        AAA YYY UUU UUU UUU UUU UUU  /Volumes/STICK/DuffOS Backup/desk/Users/anna2
        AAA YYY UUU UUU UUU UUU UUU  /Volumes/STICK/DuffOS Backup/desk/objects
        AAA YYY UUU UUU UUU UUU UUU  /Volumes/STICK/DuffOS Backup/desk/snapshots/x.txt
        AAA YYY UUU UUU UUU UUU UUU  /DuffOS Backup/desk/snapshots/x.txt
        YYY YYY YYY YWW LWW LWW ???  /Volumes/STICK/Old/DuffOS Backup/desk/objects
        YYY YYY YYY YWW LWW LWW ???  /Volumes/DuffOS Backup/desk/objects
        YAA YYY YAA YAA LAA LAA ?AA  /Other folder/file.txt
        YAA YYY YAA YAA LAA LAA ?AA  /new.txt
        YAA YYY YAA YAA LAA LAA ?AA  /Systems/x
        AAA YYY UUU UUU UUU UUU UUU  /Recovered
        AAA YYY UUU UUU UUU UUU UUU  /Recovered/folder 17/letter.txt
        AAA YYY UUU UUU UUU UUU UUU  /Recovered 2
        AAA YYY UUU UUU UUU UUU UUU  /RECOVERED 13/report.txt
        YAA YYY YAA YAA LAA LAA ?AA  /Recovered letters/a.txt
        YAA YYY YAA YAA LAA LAA ?AA  /Recovered 2 b/a.txt
        YAA YYY YAA YAA LAA LAA ?AA  /2/a.txt
    ";
    check(&mut volume(&WITH_USERS), &View::of_user(1, "anna"), table);
}

/// Without accounts nobody is asked, and what is behind a permission has no
/// owner who could be asked.
#[test]
fn what_a_program_may_do_without_accounts() {
    let files = [
        "/Home/notes.txt",
        "/Home/Documents/letter.txt",
        "/System/random seed",
        "/System/Registry/system.txt",
        "/System/Recycle/old.txt",
        "/System/Apps/notepad.app",
        "/Apps/clock/clock.app",
        "/docs/index.txt",
        "/tmp/x.txt",
        "/Users/x.txt",
    ];
    // system administrator files files-read documents none new
    let table = "
        YYY YYY YYY YWW LWW LWW ???  /Home/notes.txt
        YYY YYY YYY YWW YYY LWW ???  /Home/Documents/letter.txt
        PPY PPY PPS PPS PPS PPS PPS  /System/random seed
        YYY YYY RSS RSS RSS RSS RSS  /System/Registry/system.txt
        PPY PPY RSS RSS RSS RSS RSS  /System/Registry/secret.txt
        YYY YYY RSS RSS RSS RSS RSS  /System/Users/users.txt
        YYY YYY YSS YSS LSS LSS ?SS  /System/Recycle/old.txt
        YYY YYY YSS YSS YSS YSS YSS  /System/Apps/notepad.app
        YYY YYY YSS YSS YSS YSS YSS  /Apps/clock/clock.app
        YYY YYY YYY YWW YWW YWW Y??  /
        YYY YYY YYY YWW YWW YWW Y??  /docs/index.txt
        YYY YYY YYY YYY YYY YYY YYY  /tmp/x.txt
        YYY YYY YYY YWW LWW LWW ???  /Users
        YYY YYY YYY YWW LWW LWW ???  /Users/x.txt
        YYY YYY YYY YWW LWW LWW ???  /Volumes/STICK/a.txt
        YYY YYY YYY YWW LWW LWW ???  /Volumes/STICK/DuffOS Backup/desk/objects/3f
        YYY YYY YYY YWW LWW LWW ???  /Volumes/STICK/DuffOS Backup/desk/Users/anna/objects/3f
        YYY YYY YYY YWW LWW LWW ???  /new.txt
        YYY YYY YYY YWW LWW LWW ???  /Recovered/folder 17/letter.txt
        YYY YYY YYY YWW LWW LWW ???  /Recovered 2/report.txt
    ";
    check(&mut volume(&files), &View::without_accounts(), table);
}

/// Before anybody has signed in, everything is somebody else's.
#[test]
fn what_a_program_may_do_for_nobody() {
    // system administrator files files-read documents none new
    let table = "
        AAA YYY UUU UUU UUU UUU UUU  /Home
        AAA YYY UUU UUU UUU UUU UUU  /Home/Documents/letter.txt
        AAA YYY UUU UUU UUU UUU UUU  /System/Recycle/x
        AAA YYY UUU UUU UUU UUU UUU  /Users/anna/notes.txt
        AAA YYY UUU UUU UUU UUU UUU  /System/Users/1/Recycle/old.txt
        AAA YYY UUU UUU UUU UUU UUU  /Volumes/STICK/DuffOS Backup/desk/Users/anna
        AAA YYY RSS RSS RSS RSS RSS  /System/Users/users.txt
        YAA YYY YSS YSS YSS YSS YSS  /System/Apps/notepad.app
        YYY YYY YYY YYY YYY YYY YYY  /tmp/x.txt
    ";
    check(&mut volume(&WITH_USERS), &View::of_nobody(), table);
}

/// Another way to name a file, and the file. Behind each is what the volume
/// opens.
const SPELLINGS: [(&str, &str, &str); 34] = [
    ("/", "/system/RANDOM SEED", "/System/random seed"),
    ("/", "//System///random seed", "/System/random seed"),
    ("/", "/System/random seed/", "/System/random seed"),
    ("/", "/System/./random seed", "/System/random seed"),
    ("/", "/System/Apps/../random seed", "/System/random seed"),
    ("/", "/docs/../../System/random seed", "/System/random seed"),
    ("/", "/SYSTEM~1/random seed", "/System/random seed"),
    ("/", "/System/RANDOM~1", "/System/random seed"),
    ("/", "/system~1/random~1", "/System/random seed"),
    ("/System", "random seed", "/System/random seed"),
    ("/System", "RANDOM~1", "/System/random seed"),
    ("/System/Apps", "../random seed", "/System/random seed"),
    ("/SYSTEM~1/Apps", "../RANDOM~1", "/System/random seed"),
    ("/", "/System/NETWOR~1", "/System/network secret"),
    // The Kelvin sign is a k in small letters.
    ("/", "/System/networ\u{212a} secret", "/System/network secret"),
    ("/", "/SYSTEM~1/Registry/system.txt", "/System/Registry/system.txt"),
    ("/", "/System/REGIST~1/system.txt", "/System/Registry/system.txt"),
    ("/", "/System/registry/SYSTEM.TXT", "/System/Registry/system.txt"),
    ("/", "/system~1/users~1/users.txt", "/System/Users/users.txt"),
    ("/", "/SYSTEM~1/Users/2/RECYCLE~1/his.txt", "/System/Users/2/Recycle/his.txt"),
    ("/", "/SYSTEM~1/Recycle/old.txt", "/System/Users/1/Recycle/old.txt"),
    ("/", "/SYSTEM~1/Apps/notepad.app", "/System/Apps/notepad.app"),
    ("/", "/System/APPS~1/notepad.app", "/System/Apps/notepad.app"),
    ("/", "/apps~1/CLOCK/clock.app", "/Apps/clock/clock.app"),
    ("/", "/USERS~1/bruno/HISOWN~1.TXT", "/Users/bruno/his own secret.txt"),
    ("/", "/USERS/BRUNO/his own secret.txt", "/Users/bruno/his own secret.txt"),
    ("/", "/Home/../Users/bruno/HISOWN~1.TXT", "/Users/bruno/his own secret.txt"),
    ("/Home", "../../Users/bruno/his own secret.txt", "/Users/bruno/his own secret.txt"),
    ("/", "/USERS~1/ANNA/notes.txt", "/Users/anna/notes.txt"),
    ("/", "/Home/ALONGN~1.TXT", "/Users/anna/a long name.txt"),
    ("/Home", "DOCUME~1/letter.txt", "/Users/anna/Documents/letter.txt"),
    ("/Home/Documents", "../DOCUME~2/letter.txt", "/Users/anna/Documents of others/letter.txt"),
    ("/tmp", "ALONGE~1.TXT", "/tmp/a longer name.txt"),
    ("/", "/OTHERF~1/file.txt", "/Other folder/file.txt"),
];

/// Reads the file at a disk path, if the volume finds one.
fn open(volume: &mut TestVolume, path: &str) -> Option<String> {
    testing::read(volume, path).ok().map(|bytes| String::from_utf8(bytes).unwrap())
}

#[test]
fn no_other_name_of_a_file_gets_another_answer() {
    let mut volume = volume(&WITH_USERS);
    let anna = View::of_user(1, "anna");
    for (folder, typed, file) in SPELLINGS {
        // The volume does find the file under that name, or this shows nothing.
        // Two folders have no second name, and there is nothing behind it.
        let disk = anna.to_disk(&path::normalize(folder, typed));
        let found = open(&mut volume, &disk);
        let expected = row(&mut volume, &anna, "/", file);
        assert_eq!(found.as_deref().unwrap_or(file), file, "{typed}");
        if found.is_some() {
            assert_eq!(row(&mut volume, &anna, folder, typed), expected, "{typed}");
        }
        let resolved = resolve(&anna, &disk, |path| testing::look(&mut volume, path)).unwrap();
        // What is behind the second step is the file itself, in its own zone.
        if found.is_some() {
            assert_eq!(zone(&anna, &resolved), zone(&anna, file), "{typed} is {resolved}");
        }
    }
    // The names that matter most are there indeed.
    for second in [
        "/SYSTEM~1/random seed",
        "/System/RANDOM~1",
        "/System/NETWOR~1",
        "/Users/bruno/HISOWN~1.TXT",
        "/Users/anna/DOCUME~2/letter.txt",
    ] {
        assert!(open(&mut volume, second).is_some(), "{second}");
    }
}

/// Names that look like one of these files and are none of them. The volume
/// opens nothing under them, and makes nothing with those that it would write
/// down differently.
#[test]
fn a_name_that_only_looks_the_same_is_another_one() {
    let mut volume = volume(&WITH_USERS);
    let anna = View::of_user(1, "anna");
    for typed in [
        "/System/random seed.",
        "/System/random seed ",
        "/System/ random seed",
        "/System./random seed",
        "/System /random seed",
        "/ System/random seed",
        "/System/random  seed",
        "/System/random\u{a0}seed",
        "/System/Reg\u{131}stry/system.txt",
        "/System/random seed::$DATA",
        "/System\\random seed",
    ] {
        assert_eq!(open(&mut volume, typed), None, "{typed:?}");
        let real = resolve(&anna, typed, |path| testing::look(&mut volume, path)).unwrap();
        assert_ne!(zone(&anna, &real), Zone::Sealed, "{typed:?}");
        assert_eq!(real, typed);
    }
}

/// Other systems can be told to make short names without a `~`. For the files
/// that nobody may read, the volume is therefore always asked.
#[test]
fn a_short_name_need_not_look_like_one() {
    let mut volume = volume(&WITH_USERS);
    volume.unmount().unwrap();
    let mut disk = volume.into_device();
    let sum = |name: &[u8]| name.iter().fold(0u8, |sum, byte| sum.rotate_right(1).wrapping_add(*byte));
    let (old, new) = (b"RANDOM~1   ", b"SEEDFILE   ");
    let mut places = Vec::new();
    for sector in disk.changed.values_mut() {
        for at in (32..sector.len()).step_by(32).filter(|&at| sector[at..].starts_with(old)).collect::<Vec<_>>() {
            sector[at..at + 11].copy_from_slice(new);
            // The long name before it belongs to it by the sum of the short one.
            let before = at - 32;
            assert_eq!((sector[before + 11], sector[before + 13]), (0x0f, sum(old)));
            sector[before + 13] = sum(new);
            places.push(at);
        }
    }
    assert_eq!(places.len(), 1);
    let mut volume = testing::mount(disk);
    assert_eq!(open(&mut volume, "/System/SEEDFILE").as_deref(), Some("/System/random seed"));

    let anna = View::of_user(1, "anna");
    let expected = row(&mut volume, &anna, "/", "/System/random seed");
    assert!(expected.starts_with("PPA PPY PPS"));
    for typed in ["/System/SEEDFILE", "/SYSTEM~1/seedfile", "/System/Apps/../SeedFile"] {
        assert_eq!(row(&mut volume, &anna, "/", typed), expected, "{typed}");
    }
}

#[test]
fn the_volume_is_only_asked_where_it_has_to_be() {
    let mut volume = volume(&WITH_USERS);
    let anna = View::of_user(1, "anna");
    let mut asked = |disk: &str| {
        let mut paths = Vec::new();
        let look = |path: &str| {
            paths.push(path.to_string());
            testing::look(&mut volume, path)
        };
        resolve(&anna, disk, look).unwrap();
        paths
    };
    for path in [
        "/",
        "/Users/anna/Documents/letter.txt",
        "/System",
        "/System/random seed",
        "/System/Apps/notepad.app",
        "/Volumes/STICK/a",
    ] {
        assert_eq!(asked(path), [""; 0], "{path}");
    }
    assert_eq!(asked("/System/kernel log.txt"), ["/System/kernel log.txt"]);
    assert_eq!(asked("/SYSTEM~1/Apps/x"), ["/SYSTEM~1"]);
    assert_eq!(asked("/SYSTEM~1/RANDOM~1"), ["/SYSTEM~1", "/System/RANDOM~1"]);
    assert_eq!(asked("/Users/anna/DOCUME~2/letter.txt"), ["/Users/anna/DOCUME~2"]);
    // What is behind something that is not there is not looked for.
    assert_eq!(asked("/nothing~1/a~1/b~1"), ["/nothing~1"]);
    // Nor what is in a folder that is closed.
    assert_eq!(asked("/Users/bruno/HISOWN~1.TXT/x~1"), [""; 0]);
    assert_eq!(asked("/System/Registry/a~1/b~1"), [""; 0]);
}

#[test]
fn a_volume_that_does_not_answer_is_no_yes() {
    let anna = View::of_user(1, "anna");
    let fails = |_: &str| Err(FsError::Corrupt("a test"));
    for who in ASKERS {
        let asker = asker(who, &anna, &[]);
        for typed in ["/SYSTEM~1/x", "/System/x", "/Home/a~1"] {
            assert_eq!(place(&asker, "/", typed, Need::Read, fails), Err(FsError::Corrupt("a test")), "{typed}");
        }
        // Where it is not needed, nobody waits for it.
        let (path, verdict) = place(&asker, "/", "/tmp/x", Need::Read, fails).unwrap();
        assert_eq!((path.as_str(), verdict), ("/tmp/x", Verdict::Yes));
    }
    let administrator = asker("administrator", &anna, &[]);
    assert_eq!(rename(&administrator, "/System", "/old", fails), Err(FsError::Corrupt("a test")));
}

/// Paths somebody could type, put together by chance out of pieces of the names
/// that are there.
fn random_path(chance: &mut Chance, files: &[&str]) -> String {
    const MORE: [&str; 12] = [
        "..", ".", "", "SYSTEM~1", "RANDOM~1", "NETWOR~1", "REGIST~1", "USERS~1", "HISOWN~1.TXT", "DOCUME~2", "Home", "Recycle",
    ];
    let file = path::normalize("/", chance.one_of(files));
    let mut names: Vec<String> = path::components(&file).map(String::from).collect();
    for _ in 0..chance.below(4) {
        let at = chance.below(names.len() + 1);
        match chance.below(4) {
            0 => names.insert(at, String::from(*chance.one_of(&MORE))),
            1 if at < names.len() => names[at] = String::from(*chance.one_of(&MORE)),
            2 if at < names.len() => names[at] = names[at].to_uppercase(),
            _ => {
                // A detour that comes back.
                names.insert(at, String::from(".."));
                names.insert(at, String::from(*chance.one_of(&["docs", "SYSTEM~1", "x"])));
            }
        }
    }
    String::from("/") + &names.join("/")
}

/// Whatever is typed: if the volume opens a file under the path that was
/// judged, then the answer is the one for that file. Each says itself which one
/// it is.
#[test]
fn whatever_is_opened_was_judged_by_its_own_name() {
    let mut volume = volume(&WITH_USERS);
    let mut chance = Chance::new(53);
    let view = View::of_user(1, "anna");
    let (mut opened, mut refused) = (BTreeSet::new(), 0);
    for _ in 0..4000 {
        let typed = random_path(&mut chance, &WITH_USERS);
        let need = *chance.one_of(&[Need::Read, Need::Write, Need::Change]);
        let who = *chance.one_of(&ASKERS);
        let asker = asker(who, &view, &[]);
        let (real, verdict) = place(&asker, "/", &typed, need, |path| testing::look(&mut volume, path)).unwrap();
        // The kernel opens the path that was judged. The one that was typed
        // leads to the same file, so nothing is won by a detour either.
        let typed_disk = view.to_disk(&path::normalize("/", &typed));
        for path in [&real, &typed_disk] {
            let Some(file) = open(&mut volume, path) else { continue };
            assert_eq!(verdict, super::file(&asker, &file, need), "{who} {need:?} {typed} is {file}");
            refused += usize::from(verdict != Verdict::Yes);
            opened.insert(file);
        }
    }
    assert_eq!(opened.len(), WITH_USERS.len(), "every file was reached");
    assert!(refused > 1000, "{refused}");
}

// --- The rules there were before -------------------------------------------------

/// What kernel/src/user/syscall/files.rs decided before there were users and
/// permissions, word for word but for the errors: whether a program of the
/// system, or any other, may do this with a normalized path.
mod before {
    use super::*;

    fn is_under(volume: &mut TestVolume, path: &str, names: &[&str]) -> bool {
        let Some(typed) = path::components(path).next() else { return false };
        let is_one = |typed: &str| names.iter().any(|name| path::leads_to(typed, name) == LeadsTo::Yes);
        is_one(typed)
            || testing::look(volume, &path::join(path::ROOT, typed)).unwrap().is_some_and(|found| is_one(&found.name))
    }

    fn may_change(volume: &mut TestVolume, system: bool, path: &str) -> bool {
        system || !is_under(volume, path, &["System", "Apps"])
    }

    fn not_the_seed(volume: &mut TestVolume, path: &str) -> bool {
        let is_its_name = |name: &str| path::leads_to(name, "random seed") == LeadsTo::Yes;
        path::components(path).count() != 2
            || !is_under(volume, path, &["System"])
            || !(is_its_name(path::file_name(path).unwrap())
                || testing::look(volume, path).unwrap().is_some_and(|found| is_its_name(&found.name)))
    }

    pub fn may(volume: &mut TestVolume, system: bool, path: &str, need: Need) -> bool {
        match need {
            Need::See => true,
            Need::Read => not_the_seed(volume, path),
            Need::Write => may_change(volume, system, path) && not_the_seed(volume, path),
            Need::Change => may_change(volume, system, path),
        }
    }

    pub fn may_move(volume: &mut TestVolume, system: bool, from: &str, to: &str) -> bool {
        let holds_the_seed = path::components(from).count() == 1
            && is_under(volume, from, &["System"])
            && testing::look(volume, RANDOM_SEED).unwrap().is_some();
        [from, to].into_iter().all(|path| may(volume, system, path, Need::Write)) && !holds_the_seed
    }
}

/// On a computer without accounts everything is as it was: for the programs of
/// the system, and for one the user has allowed what programs could do before.
/// With three differences that are meant: such a program does not read the registry
/// any more, nor who the users are. Nobody reads what can be the file with the secrets of the
/// registry, by its name or by one that FAT32 may have made up for it. And the folders that the
/// start looks for stay where they are.
#[test]
fn without_accounts_the_rules_are_what_they_were() {
    const FILES: [&str; 14] = [
        "/System/random seed",
        "/System/kernel log.txt",
        "/System/Registry/system.txt",
        "/System/Recycle/old.txt",
        "/System/Apps/notepad.app",
        "/Home/notes.txt",
        "/Home/a long name.txt",
        "/Home/Documents/letter.txt",
        "/Apps/clock/clock.app",
        "/docs/index.txt",
        "/readme.txt",
        "/tmp/x.txt",
        "/Users/his own secret.txt",
        "/Other folder/file.txt",
    ];
    const STAYING: [&str; 6] = ["/System", "/System/Registry", "/System/Apps", "/Home", "/Apps", "/tmp"];
    let view = View::without_accounts();
    let mut chance = Chance::new(19);
    for has_seed in [true, false] {
        let mut volume = volume(if has_seed { &FILES } else { &FILES[1..] });
        let (mut yes, mut no, mut moves, mut closed, mut stayed) = (0, 0, 0, 0, 0);
        for _ in 0..3000 {
            let system = chance.below(2) == 0;
            let asker = asker(if system { "system" } else { "files" }, &view, &[]);
            let typed = [(); 2].map(|()| {
                // Not only files, but the folders they are in too.
                let path = random_path(&mut chance, &FILES);
                if chance.below(3) == 0 { String::from(path::parent(&path::normalize("/", &path))) } else { path }
            });
            let disk = typed.each_ref().map(|typed| path::normalize("/", typed));
            let real = disk.each_ref().map(|path| resolve(&view, path, |path| testing::look(&mut volume, path)).unwrap());
            let [from, to] = &real;
            for need in [Need::See, Need::Read, Need::Write, Need::Change] {
                let is_closed = match zone(&view, from) {
                    Zone::Secret => !system && matches!(need, Need::See | Need::Read),
                    Zone::Keys => !system && need == Need::See || matches!(need, Need::Read | Need::Write),
                    _ => false,
                };
                let may = file(&asker, from, need) == Verdict::Yes;
                assert_eq!(may, !is_closed && before::may(&mut volume, system, &disk[0], need), "{system} {need:?} {typed:?}");
                yes += usize::from(may);
                no += usize::from(!may);
                closed += usize::from(is_closed);
            }
            let may = rename(&asker, from, to, |path| testing::look(&mut volume, path)).unwrap() == Verdict::Yes;
            let stays = STAYING.iter().any(|folder| from.eq_ignore_ascii_case(folder));
            let is_closed = stays || real.iter().any(|path| zone(&view, path) == Zone::Keys);
            assert_eq!(may, !is_closed && before::may_move(&mut volume, system, &disk[0], &disk[1]), "{system} {typed:?}");
            moves += usize::from(may);
            stayed += usize::from(stays);
        }
        assert!(yes > 5000 && no > 1000 && moves > 900 && closed > 50 && stayed > 100, "{yes} {no} {moves} {closed} {stayed}");
    }
}

// --- Moving, starting, keys ------------------------------------------------------

/// Who may do what with a file is for those to say who may make and delete it, but for what
/// belongs to the system, and for the folder that is there for everybody.
#[test]
fn nobody_closes_what_is_there_for_all() {
    let anna = View::of_user(1, "anna");
    for who in ASKERS {
        let asker = asker(who, &anna, &[]);
        let keys = path::join(REGISTRY, KEYS[0]);
        for path in ["/System", "/system/apps/Notepad.app", "/Apps/clock", RANDOM_SEED, REGISTRY, &keys, "/System/Users/2/Registry"] {
            assert_eq!(rights(&asker, path), Verdict::No(RIGHTS_OF_THE_SYSTEM), "{who} {path}");
        }
        for path in ["/tmp/x.txt", "/tmp/a/b", "/Users/anna", "/Users/anna/notes.txt", "/Users/bruno/x", "/docs", "/x", "/Recovered/x", "/Recovered 2/x"] {
            assert_eq!(rights(&asker, path), file(&asker, path, Need::Change), "{who} {path}");
        }
    }
    let of_tmp = |who, view: &View| match rights(&asker(who, view, &[]), "/TMP") {
        Verdict::No(ONLY_THE_SYSTEM_DOES) => 'S',
        verdict => letter(verdict),
    };
    assert_eq!(ASKERS.map(|who| of_tmp(who, &anna)), ['A', 'Y', 'S', 'S', 'S', 'S', 'S']);
    assert_eq!(ASKERS.map(|who| of_tmp(who, &View::without_accounts())), ['Y', 'Y', 'S', 'S', 'S', 'S', 'S']);
}

#[test]
fn both_ends_of_a_move_count() {
    let mut volume = volume(&WITH_USERS);
    let anna = View::of_user(1, "anna");
    let mut may = |who: &str, from: &str, to: &str| {
        letter(rename(&asker(who, &anna, &[]), from, to, |path| testing::look(&mut volume, path)).unwrap())
    };
    let (home, documents, temporary, system) = ("/Users/anna/a", "/Users/anna/Documents/a", "/tmp/a", "/System/Apps/a");
    for (from, to, letters) in [
        // system administrator files files-read documents none new
        (home, documents, "YYYWWW?"),
        (documents, temporary, "YYYWYW?"),
        (temporary, documents, "YYYWYW?"),
        (temporary, system, "AYSSSSS"),
        (system, temporary, "AYSSSSS"),
        (home, "/Users/bruno/a", "AYUWWWU"),
        ("/Users/bruno/a", home, "AYUUUUU"),
        ("/System/random seed", temporary, "PPPPPPP"),
        (temporary, "/System/network secret", "PPPPPPP"),
        ("/System/Registry/secret.txt", temporary, "APSSSSS"),
        (temporary, "/System/Registry/secret.txt", "APSSSSS"),
        ("/System/Registry", "/old", "AHSSSSS"),
        ("/System", "/old", "AHSSSSS"),
        (home, "/Volumes/STICK/a", "YYYWWW?"),
        // The folders above the backups of the users stay what they are called.
        ("/Volumes/STICK/DuffOS Backup", "/Volumes/STICK/a", "AYDDDDD"),
        ("/Volumes/STICK/duffos backup/desk", "/Volumes/STICK/a", "AYDDDDD"),
        ("/Volumes/STICK/a", "/Volumes/STICK/DuffOS Backup/desk/Users", "AYDWWWD"),
        ("/Volumes/STICK/DuffOS Backup/desk/Users/bruno", "/Volumes/STICK/a", "AYUUUUU"),
        ("/Volumes/STICK/DuffOS Backup/desk/Users/anna", "/Volumes/STICK/a", "YYYWWW?"),
    ] {
        let found: String = ASKERS.iter().map(|who| may(who, from, to)).collect();
        assert_eq!(found, letters, "{from} to {to}");
    }
}

#[test]
fn a_file_the_user_has_pointed_at_needs_no_permission() {
    let anna = View::of_user(1, "anna");
    let grant = |path: &str, tree, write| Grant { path: path.into(), tree, write };
    let grants = [
        grant("/Users/anna/notes.txt", false, true),
        grant("/Users/anna/Documents of others", true, false),
        grant("/Other folder/file.txt", false, true),
        // Whoever has made these, they open nothing.
        grant("/System", true, true),
        grant("/Users/bruno", true, true),
        grant("/docs/index.txt", false, true),
    ];
    let asker = asker("none", &anna, &grants);
    let verdicts = |path| [Need::Read, Need::Write, Need::Change].map(|need| letter(file(&asker, path, need)));
    for (path, letters) in [
        ("/Users/anna/notes.txt", "YYY"),
        ("/USERS/ANNA/NOTES.TXT", "YYY"),
        ("/Users/anna/notes.txt/x", "LWW"),
        ("/Users/anna/notes.txt2", "LWW"),
        ("/Users/anna", "LWW"),
        ("/Users/anna/Documents of others", "YWW"),
        ("/Users/anna/Documents of others/deep/letter.txt", "YWW"),
        ("/Users/anna/Documents", "LWW"),
        ("/Other folder/file.txt", "YYY"),
        ("/Other folder", "LAA"),
        ("/docs/index.txt", "YYY"),
        ("/System/random seed", "PPS"),
        ("/System/Registry/system.txt", "RSS"),
        ("/System/Apps/notepad.app", "YSS"),
        // The user's own bin is in there, and no secret of the system.
        ("/System/Users/1/Recycle/old.txt", "YSS"),
        ("/Users/bruno/his own secret.txt", "UUU"),
    ] {
        assert_eq!(verdicts(path).iter().collect::<String>(), letters, "{path}");
    }
}

#[test]
fn a_program_of_the_system_with_a_foreign_starter_is_a_foreign_one() {
    let anna = View::of_user(1, "anna");
    let starter = asker("documents", &anna, &[]);
    // Even one that an administrator has said yes to.
    let capped = Asker { rights: Rights::of_system(None).under(starter.rights), elevated: true, view: &anna, grants: &[] };
    for path in ["/Users/anna/notes.txt", "/Users/anna/Documents/x", "/System/Apps/x", "/System/Registry/x", "/Users/bruno/x"] {
        for need in [Need::See, Need::Read, Need::Write, Need::Change] {
            assert_eq!(file(&capped, path, need), file(&starter, path, need), "{path}");
        }
    }
    assert_eq!(administrator(&capped), Verdict::No(ONLY_THE_SYSTEM_DOES));
}

#[test]
fn an_administrator_is_asked_only_where_there_are_accounts() {
    let (anna, without) = (View::of_user(1, "anna"), View::without_accounts());
    assert_eq!(administrator(&asker("system", &anna, &[])), Verdict::No(NEEDS_ADMINISTRATOR));
    assert_eq!(administrator(&asker("administrator", &anna, &[])), Verdict::Yes);
    assert_eq!(administrator(&asker("system", &without, &[])), Verdict::Yes);
    for view in [&anna, &without] {
        let foreign = Asker { elevated: true, ..asker("files", view, &[]) };
        assert_eq!(administrator(&foreign), Verdict::No(ONLY_THE_SYSTEM_DOES));
    }
}

#[test]
fn each_word_is_a_permission_of_its_own() {
    let view = View::without_accounts();
    for word in crate::asks::WORDS {
        for other in crate::asks::WORDS {
            let asks = Asks::of(&[other]);
            let rights = Rights { system: false, may: asks, unasked: Asks::NONE };
            let given = Asker { rights, elevated: false, view: &view, grants: &[] };
            let expected = if asks.has(word) { Verdict::Yes } else { Verdict::No(word.refusal()) };
            assert_eq!(super::word(&given, word), expected, "{word:?} with {other:?}");
            // The user can still be asked, for everything at once.
            let asks = Asks::of(&[other, Word::Camera]);
            let new = Asker { rights: Rights { system: false, may: Asks::NONE, unasked: asks }, ..given };
            let expected = if asks.has(word) { Verdict::AskFirst(asks) } else { Verdict::No(word.refusal()) };
            assert_eq!(super::word(&new, word), expected, "{word:?} with {other:?}");
        }
        assert_eq!(super::word(&asker("system", &view, &[]), word), Verdict::Yes);
    }
}

#[test]
fn starting_another_program_takes_a_permission() {
    let anna = View::of_user(1, "anna");
    let own = [
        Grant { path: "/samples/knock.app".into(), tree: false, write: false },
        Grant { path: "/Apps/clock".into(), tree: true, write: false },
        Grant { path: "/Users/anna/given.txt".into(), tree: false, write: true },
    ];
    let may = |who: &str, program: &str, handed| start(&asker(who, &anna, &own), program, handed);
    let none = Handed::Nothing;
    let refused = Verdict::No(Word::Programs.refusal());
    // Itself, and what lies in its own folder.
    for program in ["/samples/knock.app", "/Apps/clock/clock.app", "/Apps/clock/tools/x.app"] {
        assert_eq!(may("none", program, none), Verdict::Yes, "{program}");
    }
    for program in ["/samples/other.app", "/System/Apps/notepad.app", "/Users/anna/x.app", "/Apps/clocks/x.app"] {
        assert_eq!(may("none", program, none), refused, "{program}");
        assert_eq!(may("programs", program, none), Verdict::Yes, "{program}");
        assert_eq!(may("system", program, none), Verdict::Yes, "{program}");
        assert_eq!(may("new", program, none), Verdict::AskFirst(Asks::BEFORE_PERMISSIONS), "{program}");
    }
    // The two that do something for others, and what the program could do itself.
    for other in ["/System/Apps/prompt.app", "/System/Apps", "/System/Apps/message.app/x", "/Apps/message.app"] {
        assert!(!is_helper(other), "{other}");
    }
    for helper in ["/System/Apps/message.app", "/system/apps/PRINT.APP"] {
        assert!(is_helper(helper));
        assert_eq!(may("none", helper, none), Verdict::Yes);
        for file in ["/Users/anna/given.txt", "/tmp/x"] {
            assert_eq!(may("none", helper, Handed::File(file)), Verdict::Yes, "{file}");
        }
        // The file is removed when it was printed: to read it is not enough.
        for file in ["/Users/anna/notes.txt", "/docs/index.txt", "/samples/knock.app"] {
            assert_eq!(may("none", helper, Handed::File(file)), Verdict::No(NOT_ITS_FILE), "{file}");
            assert_eq!(may("files-read", helper, Handed::File(file)), Verdict::No(NOT_ITS_FILE), "{file}");
        }
        assert_eq!(may("programs", helper, Handed::File("/System/random seed")), Verdict::No(NOT_ITS_FILE));
        assert_eq!(may("documents", helper, Handed::File("/Users/anna/Documents/x")), Verdict::Yes);
        assert_eq!(may("system", helper, Handed::File("/Users/anna/notes.txt")), Verdict::Yes);
        assert_eq!(may("none", helper, Handed::Address), Verdict::No(Word::Network.refusal()));
        assert_eq!(may("network", helper, Handed::Address), Verdict::Yes);
        // What the user can still be asked about, he is asked about.
        for handed in [Handed::Address, Handed::File("/Users/anna/notes.txt")] {
            assert_eq!(may("new", helper, handed), Verdict::AskFirst(Asks::BEFORE_PERMISSIONS), "{handed:?}");
        }
        assert_eq!(may("new", helper, Handed::File("/Users/bruno/x")), Verdict::No(NOT_ITS_FILE));
    }
    // A program somewhere nobody may look is started by nobody.
    for program in ["/System/random seed", "/System/Registry/x.app", "/Users/bruno/x.app"] {
        for who in ["system", "programs", "none"] {
            assert_ne!(may(who, program, none), Verdict::Yes, "{who} {program}");
        }
    }
    assert_eq!(may("administrator", "/Users/bruno/x.app", none), Verdict::Yes);
}

#[test]
fn what_is_handed_to_the_program_that_prints_is_looked_at() {
    let print = "/system/apps/PRINT.APP";
    assert_eq!(handed(print, ["/tmp/print/x.part", "1", "--title", "/etc"]), Handed::File("/tmp/print/x.part"));
    assert_eq!(handed(print, ["--ask", "192.168.1.9"]), Handed::Address);
    // It takes no file by another name, and has a look at the printers that are plugged in for anybody.
    for words in [&["--plugged"][..], &["x.part", "1"], &[]] {
        assert_eq!(handed(print, words.iter().copied()), Handed::Nothing, "{words:?}");
    }
    // The message box opens no file: whatever it is told is what it shows.
    for program in ["/System/Apps/message.app", "/System/Apps/prompt.app", "/samples/knock.app"] {
        assert_eq!(handed(program, ["/Home/notes.txt"]), Handed::Nothing);
        assert_eq!(handed(program, ["--ask", "x"]), Handed::Nothing);
    }
}

#[test]
fn a_socket_and_the_clipboard() {
    let anna = View::of_user(1, "anna");
    let may = |who: &str| socket(&asker(who, &anna, &[]));
    for who in ["system", "network", "network-listen"] {
        assert_eq!(may(who), Verdict::Yes, "{who}");
    }
    assert_eq!(may("files"), Verdict::No(Word::Network.refusal()));
    assert_eq!(may("new"), Verdict::AskFirst(Asks::BEFORE_PERMISSIONS));
    let may = |who: &str, has_keyboard| clipboard(&asker(who, &anna, &[]), has_keyboard);
    for who in ASKERS {
        assert_eq!(may(who, true), Verdict::Yes, "{who}");
        let behind = if ["system", "administrator"].contains(&who) { Verdict::Yes } else { Verdict::No(NOT_IN_FRONT) };
        assert_eq!(may(who, false), behind, "{who}");
    }
}

#[test]
fn a_printer_that_was_plugged_in_is_kept_without_a_question() {
    let print = "/System/Apps/print.app";
    for key in ["system/printers", "system/printers/1/name", "System/Printers/default"] {
        assert!(is_its_task(print, key) && is_its_task("/system/apps/PRINT.APP", key), "{key}");
        for other in ["/System/Apps/settings.app", "/System/Apps", "/System/Apps/print.app/x", "/Apps/print.app", ""] {
            assert!(!is_its_task(other, key), "{other} {key}");
        }
    }
    for key in ["system", "system/printer/1/name", "system/power/lid", "user/printers/1/name", ""] {
        assert!(!is_its_task(print, key), "{key}");
    }
}

#[test]
fn the_guide_of_the_first_start_ends_without_a_question() {
    let welcome = "/System/Apps/welcome.app";
    assert!(is_its_task(welcome, "system/first start") && is_its_task("/system/apps/WELCOME.APP", "System/First Start"));
    for other in ["/System/Apps/print.app", "/System/Apps/settings.app", "/Apps/welcome.app", "/System/Apps/welcome.app/x", ""] {
        assert!(!is_its_task(other, "system/first start"), "{other}");
    }
    for key in ["system", "system/first", "system/first starts", "system/printers", "user/first start", ""] {
        assert!(!is_its_task(welcome, key), "{key}");
    }
}

#[test]
fn a_program_has_the_keys_of_its_own() {
    let anna = View::of_user(1, "anna");
    // system administrator files none: to read, to write.
    for (typed, letters) in [
        ("apps/knock/count", "YYYYYYYY"),
        ("APPS/Knock/count", "YYYYYYYY"),
        ("apps/knock", "YYYYYYYY"),
        ("apps/knocks/count", "YYYYNNNN"),
        ("apps/clock/count", "YYYYNNNN"),
        ("apps", "YYYYNNNN"),
        ("system/name", "YNYYYNYN"),
        ("System/name", "YNYYYNYN"),
        ("system/permissions/files/0123/may", "YNYYYNYN"),
        ("system/permissions/files/0123/reaches", "YNYYNNNN"),
        ("System/Permissions/makers/0123/chat/Reaches", "YNYYNNNN"),
        ("system/firewall", "YNYYNNNN"),
        ("system/firewall/mode", "YNYYNNNN"),
        ("System/Firewall/networks/52-55-0a-00-02-02 10.0.2.0-24", "YNYYNNNN"),
        ("system/firewalls", "YNYYYNYN"),
        ("user/firewall/system/curl.app", "YYYYNNNN"),
        ("types/txt", "YYYYYNYN"),
        ("user/security/lock after", "YYYYNNNN"),
        ("secret/test/key", "YYYYNNNN"),
        ("secret/bluetooth", "NNNNNNNN"),
        ("Secret/BLUETOOTH/001A7DDA7113/34885D000001", "NNNNNNNN"),
        ("secret/bluetooths", "YYYYNNNN"),
        ("knock", "YYYYNNNN"),
        ("", "YYYYNNNN"),
    ] {
        let mut found = String::new();
        for who in ["system", "administrator", "files", "none"] {
            for need in [Need::Read, Need::Write] {
                let verdict = key(&asker(who, &anna, &[]), Some("knock"), typed, need);
                found.push(if verdict == Verdict::Yes { 'Y' } else { 'N' });
            }
        }
        assert_eq!(found, letters, "{typed}");
    }
    // Without accounts a program of the system asks nobody. One whose name is
    // that of another program has no keys.
    let without = View::without_accounts();
    assert_eq!(key(&asker("system", &without, &[]), None, "system/name", Need::Write), Verdict::Yes);
    assert_eq!(key(&asker("system", &anna, &[]), None, "system/name", Need::Write), Verdict::No(NEEDS_ADMINISTRATOR));
    for need in [Need::Read, Need::Write] {
        assert_eq!(key(&asker("files", &anna, &[]), None, "apps/knock/count", need), Verdict::No(NOT_ITS_KEY));
    }
}

// --- What the system does by itself ----------------------------------------------

/// The prompt runs what is in one file whenever it begins, and the desktop what is behind an icon at one click,
/// both with their own rights. So nobody who has only been let at the files writes there, whatever he was
/// given, and under no other name.
#[test]
fn what_says_what_is_started_is_only_for_the_system_to_write() {
    let files = ["/Home/.profile", "/Home/Desktop/Notepad.link", "/Home/notes.txt", "/tmp/x.txt"];
    let of_anna = files.map(|file| file.replace("/Home", "/Users/anna"));
    for (view, home) in [(View::without_accounts(), "/Home"), (View::of_user(1, "anna"), "/Users/anna")] {
        let mut volume = volume(&files);
        of_anna.iter().for_each(|file| put(&mut volume, file));
        let everything = [Grant { path: home.into(), tree: true, write: true }];
        let itself = [Grant { path: format!("{home}/.profile"), tree: false, write: true }];
        for path in [
            "/Home/.profile",
            "/home/.PROFILE",
            "/Home/PROFIL~1",
            "/Home/Desktop/../.profile",
            "/Home/Desktop/Notepad.link",
            "/Home/Desktop/notepad.LINK",
            "/Home/Desktop/NOTEPA~1.LIN",
            "/Home/Desktop/New.link",
            "/Home/Documents/x.link",
            "/tmp/x.link",
            "/Volumes/STICK/x.link",
        ] {
            for who in ["files", "documents", "none", "new"] {
                for grants in [&[][..], &everything, &itself] {
                    let asker = asker(who, &view, grants);
                    let mut look = |path: &str| testing::look(&mut volume, path);
                    for need in [Need::Write, Need::Change] {
                        let (real, verdict) = place(&asker, "/", path, need, &mut look).unwrap();
                        assert_eq!(verdict, Verdict::No(SAYS_WHAT_STARTS), "{who} {need:?} {path}");
                        assert_eq!(remove(&asker, &real, &mut look).unwrap(), verdict, "{who} {path}");
                        for (from, to) in [(real.as_str(), "/tmp/x.txt"), ("/tmp/x.txt", real.as_str())] {
                            assert_eq!(rename(&asker, from, to, &mut look).unwrap(), verdict, "{who} {from} to {to}");
                        }
                    }
                }
            }
            // The user does with them what he likes.
            let system = asker("system", &view, &[]);
            let mut look = |path: &str| testing::look(&mut volume, path);
            let (real, verdict) = place(&system, "/", path, Need::Write, &mut look).unwrap();
            let others = [remove(&system, &real, &mut look), rename(&system, "/tmp/x.txt", &real, &mut look)];
            assert_eq!((verdict, others), (Verdict::Yes, [Ok(Verdict::Yes); 2]), "{path}");
        }
        // To read them is what it was, and other files that are called like them say nothing.
        let files = asker("files", &view, &[]);
        assert_eq!(file(&files, &format!("{home}/.profile"), Need::Read), Verdict::Yes);
        for path in ["profile", ".profile.txt", "Documents/.profile", "link", ".link/x", "x.links", "x.link.txt", "uplink"] {
            assert_eq!(file(&files, &format!("{home}/{path}"), Need::Write), Verdict::Yes, "{path}");
        }
    }
}

#[test]
fn they_are_called_what_those_call_them_who_read_them() {
    assert_eq!(path::join(HOME, PROFILE), duffos_shell::PROFILE);
    assert_eq!(SHORTCUT, duffos_registry::types::SHORTCUT);
}

/// The next start looks for these where they are. Without one of them it would believe that the list of the
/// users is lost, and let nobody in, or have no programs and no settings.
#[test]
fn the_folders_that_the_start_looks_for_stay_where_they_are() {
    let mut volume = volume(&WITH_USERS);
    for more in ["/Home/", "/System/Fonts/", "/System/Languages/", "/System/Libraries/", "/System/Logs/", "/System/Versions/"] {
        put(&mut volume, more);
    }
    let mut look = |path: &str| testing::look(&mut volume, path);
    let always = [
        "/Home",
        "/HOME",
        "/tmp",
        "/Apps",
        "/System",
        "/system/users",
        "/System/Registry",
        "/System/Apps",
        "/System/Fonts",
        "/System/Languages",
        "/System/Libraries",
        "/System/Logs",
        "/System/Versions",
    ];
    // Without accounts these are folders that somebody has made, or left.
    let of_users = ["/Users", "/Users/anna", "/users/BRUNO", "/System/Users/1", "/System/Users/2/Registry"];
    let never = [
        "/docs",
        "/samples",
        "/System/Recycle",
        "/System/Users/1/Recycle",
        "/System/Users/users.txt",
        "/Users/anna/Documents",
        "/Users/anna/AppData",
        "/Other folder",
        "/Volumes/STICK/Home",
        "/System/Fonts of old",
    ];
    for view in [View::without_accounts(), View::of_user(1, "anna")] {
        // Not even for a program of the system with an administrator behind it.
        let administrator = asker("administrator", &view, &[]);
        let stays = |path: &str| always.contains(&path) || view.has_accounts() && of_users.contains(&path);
        for path in always.into_iter().chain(of_users).chain(never) {
            let expected = Ok(if stays(path) { Verdict::No(STAYS) } else { Verdict::Yes });
            assert_eq!(remove(&administrator, path, &mut look), expected, "{path}");
            assert_eq!(rename(&administrator, path, "/x", &mut look), expected, "{path}");
            // It can be made and be given to somebody, and what is in it is what it was.
            assert_eq!(file(&administrator, path, Need::Change), Verdict::Yes, "{path}");
            assert_eq!(remove(&administrator, &path::join(path, "x/y"), &mut look), Ok(Verdict::Yes), "{path}");
            for who in ASKERS {
                let own = [Grant { path: path.into(), tree: true, write: true }];
                let asker = asker(who, &view, &own);
                for verdict in [remove(&asker, path, &mut look), rename(&asker, path, "/tmp/x", &mut look)] {
                    assert!(!stays(path) || matches!(verdict, Ok(Verdict::No(_))), "{who} {path}: {verdict:?}");
                }
            }
        }
    }
    // A program that would have to ask first does not ask for what is refused in the end.
    let without = View::without_accounts();
    assert_eq!(rename(&asker("new", &without, &[]), "/Home", "/tmp/x", &mut look), Ok(Verdict::No(STAYS)));
}

/// A file with the name of such a folder is in its way, and what is not there is not found.
#[test]
fn only_a_folder_has_to_stay() {
    let mut volume = volume(&["/Home", "/Users/letter.txt"]);
    let mut look = |path: &str| testing::look(&mut volume, path);
    for (view, path) in [
        (View::without_accounts(), "/Home"),
        (View::without_accounts(), "/Apps"),
        (View::of_user(1, "anna"), "/Users/letter.txt"),
        (View::of_user(1, "anna"), "/Users/eve"),
    ] {
        assert_eq!(remove(&asker("administrator", &view, &[]), path, &mut look), Ok(Verdict::Yes), "{path}");
    }
}
