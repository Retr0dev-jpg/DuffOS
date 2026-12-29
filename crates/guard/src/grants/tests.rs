use super::*;
use crate::asks::{Asks, Rights};
use crate::testing::{self, put};

fn asker<'a>(may: Option<&str>, view: &'a View, grants: &'a [Grant]) -> Asker<'a> {
    let rights = match may {
        None => Rights::of_system(None),
        Some(words) => Rights { system: false, may: Asks::read(words), unasked: Asks::NONE },
    };
    Asker { rights, elevated: false, view, grants }
}

fn grant(path: &str, tree: bool, write: bool) -> Grant {
    Grant { path: path.into(), tree, write }
}

#[test]
fn a_grant_covers_its_file_or_its_folder() {
    let file = grant("/tmp/a", false, false);
    let folder = grant("/tmp/a", true, true);
    for (path, by_file, by_folder) in [
        ("/tmp/a", true, true),
        ("/TMP/A", true, true),
        ("/tmp/a/b/c", false, true),
        ("/tmp/ab", false, false),
        ("/tmp", false, false),
        ("/", false, false),
    ] {
        assert_eq!(file.covers(path, Need::Read), by_file, "{path}");
        assert_eq!(folder.covers(path, Need::Read), by_folder, "{path}");
        for need in [Need::Write, Need::Change] {
            assert!(!file.covers(path, need), "{path}");
            assert_eq!(folder.covers(path, need), by_folder, "{path}");
        }
    }
}

#[test]
fn a_file_is_written_beside_itself_first() {
    let file = grant("/Home/page.html", false, true);
    for (path, is_covered) in [
        ("/Home/page.html.part", true),
        ("/Home/PAGE.HTML.PART", true),
        ("/Home/page.html.part.txt", true),
        ("/Home/page.html.3.part", true),
        ("/Home/page.html.x.part", false),
        ("/Home/page.html..part", false),
        ("/Home/page.html.txt", false),
        ("/Home/other.html.part", false),
        ("/Home/page.html/.part", false),
        ("/Home/page.html.part/a", false),
        ("/Home/page.html.parts", false),
        ("/Home/page.part", false),
    ] {
        for need in [Need::Read, Need::Write, Need::Change] {
            assert_eq!(file.covers(path, need), is_covered, "{path}");
            assert!(!grant("/Home/page.html", false, false).covers(path, need), "{path}");
            // A folder does not lie beside itself. What is in it belongs to it whatever it is called.
            let is_inside = path.starts_with("/Home/page.html/");
            assert_eq!(grant("/Home/page.html", true, true).covers(path, need), is_inside, "{path}");
        }
    }
}

#[test]
fn a_grant_is_for_one_file_or_folder() {
    for is_tree in [false, true] {
        let given = grant("/Home/New", is_tree, true);
        for (path, is_it) in
            [("/Home/New", true), ("/home/new", true), ("/Home/New.part", false), ("/Home/New/a", false), ("/Home", false)]
        {
            assert_eq!(given.is_for(path), is_it, "{path}");
        }
    }
}

#[test]
fn nobody_gives_more_than_he_has() {
    let anna = View::of_user(1, "anna");
    let system = asker(None, &anna, &[]);
    let reads = asker(Some("files-read"), &anna, &[]);
    let nothing = asker(Some("none"), &anna, &[]);
    let (note, other, open) = ("/Users/anna/notes.txt", "/Users/bruno/notes.txt", "/docs/index.txt");
    assert_eq!(Grant::by(&system, note, false), Some(grant(note, false, true)));
    assert_eq!(Grant::by(&system, open, false), Some(grant(open, false, false)));
    assert_eq!(Grant::by(&system, other, false), None);
    assert_eq!(Grant::by(&system, "/System/random seed", false), None);
    assert_eq!(Grant::by(&reads, note, false), Some(grant(note, false, false)));
    assert_eq!(Grant::by(&nothing, note, false), None);
    // What was given can be given on, as it is.
    let given = [grant("/Users/anna/Documents", true, false)];
    let has_folder = asker(Some("none"), &anna, &given);
    assert_eq!(Grant::by(&has_folder, "/Users/anna/Documents/a", true), Some(grant("/Users/anna/Documents/a", true, false)));
    assert_eq!(Grant::by(&has_folder, note, false), None);
    // Who has a folder without what is in it cannot give that.
    let new = [grant("/Users/anna/new", false, true)];
    let makes_it = asker(Some("none"), &anna, &new);
    assert_eq!(Grant::by(&makes_it, "/Users/anna/new", false), Some(new[0].clone()));
    assert_eq!(Grant::by(&makes_it, "/Users/anna/new", true), None);
}

#[test]
fn a_grant_opens_something_or_not() {
    let anna = View::of_user(1, "anna");
    for (path, by_reading, by_writing) in [
        ("/Users/anna/notes.txt", true, true),
        ("/Volumes/STICK/a.txt", true, true),
        ("/elsewhere.txt", true, true),
        ("/docs/index.txt", false, true),
        ("/tmp/a.txt", false, false),
        ("/System/Apps/notepad.app", false, false),
        ("/System/random seed", false, false),
        ("/Users/bruno/notes.txt", false, false),
    ] {
        assert_eq!(grant(path, false, false).opens_something(&anna), by_reading, "{path}");
        assert_eq!(grant(path, false, true).opens_something(&anna), by_writing, "{path}");
    }
}

#[test]
fn a_grant_can_hold_another_one() {
    let folder = grant("/Users/anna/Documents", true, false);
    assert!(folder.holds(&folder));
    assert!(folder.holds(&grant("/Users/anna/documents/a", true, false)));
    assert!(!folder.holds(&grant("/Users/anna/Documents/a", false, true)));
    assert!(!folder.holds(&grant("/Users/anna", false, false)));
    let file = grant("/Users/anna/Documents", false, true);
    assert!(file.holds(&grant("/Users/anna/Documents", false, false)));
    assert!(!file.holds(&folder));
}

#[test]
fn nobody_gives_everything_at_once() {
    let without = View::without_accounts();
    let system = asker(None, &without, &[]);
    for path in ["/", "/Volumes", "/VOLUMES"] {
        assert_eq!(Grant::by(&system, path, true), None, "{path}");
        assert_eq!(Grant::by(&system, path, false), Some(grant(path, false, true)), "{path}");
    }
    for path in ["/Home", "/Volumes/STICK", "/tmp"] {
        assert_eq!(Grant::by(&system, path, true), Some(grant(path, true, true)), "{path}");
    }
}

#[test]
fn a_program_has_its_own_folder_and_file() {
    let anna = View::of_user(1, "anna");
    let data = grant("/Users/anna/AppData/knock", true, true);
    let file = grant("/samples/knock.app", false, false);
    let texts = grant("/samples/languages/it.txt", false, false);
    let own = of_program(&anna, Some("knock"), "/samples/knock.app", None, "it");
    assert_eq!(own, [data.clone(), file.clone(), texts.clone()]);
    let installed = grant("/Apps/clock", true, false);
    let own = of_program(&anna, Some("clock"), "/Apps/clock/clock.app", Some("/Apps/clock"), "it");
    assert_eq!(own[3], installed);
    // Without a name of its own it has no folder, and an empty or odd one gives
    // none: it would be that of all programs, or another folder.
    // Nor does one that names a folder of the system there.
    for id in [None, Some(""), Some(".."), Some("a/b"), Some("a b"), Some("KNOCK~1"), Some("print"), Some("Archive")] {
        assert_eq!(of_program(&anna, id, "/samples/knock.app", None, "it"), [file.clone(), texts.clone()], "{id:?}");
    }
    // Nobody is signed in: there is no home to have a folder in.
    assert_eq!(of_program(&View::of_nobody(), Some("knock"), "/samples/knock.app", None, "it"), [file, texts]);
    // With these and nothing else, that is what it can do.
    let grants = of_program(&anna, Some("knock"), "/Users/anna/knock.app", None, "it");
    let program = asker(Some("none"), &anna, &grants);
    let may = |path, need| rules::file(&program, path, need) == Verdict::Yes;
    for (path, read, write) in [
        ("/Users/anna/AppData/knock/a/b", true, true),
        ("/Users/anna/AppData/knocks/a", false, false),
        ("/Users/anna/AppData", false, false),
        ("/Users/anna/knock.app", true, false),
        ("/Users/anna/other.app", false, false),
        ("/Users/anna/languages/it.txt", true, false),
        ("/Users/anna/languages/en.txt", false, false),
        ("/Users/anna/languages", false, false),
    ] {
        assert_eq!((may(path, Need::Read), may(path, Need::Write)), (read, write), "{path}");
    }
}

/// Whoever takes a program off looks for the same folder.
#[test]
fn the_folder_with_the_data_is_where_the_installer_looks_for_it() {
    for view in [View::without_accounts(), View::of_user(2, "bruno")] {
        let home = view.home().unwrap();
        assert_eq!(data_folder(&view, "clock"), Some(duffos_pack::install::left::folder_in(home, "clock")));
    }
}

#[test]
fn the_folder_with_the_data_is_made_when_it_is_wanted() {
    let anna = View::of_user(1, "anna");
    let made = |id: &str, path: &str| folders_for_data(&anna, id, path);
    let both = ["/Users/anna/AppData", "/Users/anna/AppData/knock"];
    assert_eq!(made("knock", "/Users/anna/AppData/knock/a.txt"), both);
    assert_eq!(made("knock", "/users/ANNA/appdata/KNOCK/a/b"), both);
    assert_eq!(made("knock", "/Users/anna/AppData/knock"), both[..1]);
    let none = [""; 0];
    for path in ["/Users/anna/AppData", "/Users/anna/AppData/knocks/a", "/Users/anna/a", "/tmp/a", "/"] {
        assert_eq!(made("knock", path), none, "{path}");
    }
    assert_eq!(made("print", "/Users/anna/AppData/print/a"), none);
    assert_eq!(made("", "/Users/anna/AppData/a"), none);
    assert_eq!(folders_for_data(&View::of_nobody(), "knock", "/Home/AppData/knock/a"), none);
    let common = folders_for_data(&View::without_accounts(), "knock", "/Home/AppData/knock/a");
    assert_eq!(common, ["/Home/AppData", "/Home/AppData/knock"]);
}

#[test]
fn a_word_behind_a_program_is_a_file_or_not() {
    let mut volume = testing::volume();
    for path in ["/Users/anna/notes.txt", "/Users/anna/Documents of others/a.txt", "/docs/index.txt"] {
        put(&mut volume, path);
    }
    let anna = View::of_user(1, "anna");
    let mut named = |folder: &str, argument: &str| super::named(&anna, folder, argument, |path| testing::look(&mut volume, path));
    let is = |path: &str, is| Ok(Some(Named { path: path.into(), is }));
    assert_eq!(named("/Home", "notes.txt"), is("/Users/anna/notes.txt", Is::File));
    assert_eq!(named("/Home", "NOTES.TXT"), is("/Users/anna/NOTES.TXT", Is::File));
    assert_eq!(named("/docs", "../Home/DOCUME~1"), is("/Users/anna/Documents of others", Is::Folder));
    assert_eq!(named("/", "."), is("/", Is::Folder));
    assert_eq!(named("/Home", "new.txt"), is("/Users/anna/new.txt", Is::New));
    // Words that are no files.
    for argument in ["", "https://example.com/a", "not there/new.txt", "/docs/index.txt/x"] {
        assert_eq!(named("/", argument), Ok(None), "{argument}");
    }
    // One that looks like an option is a file that can be made; the program is
    // allowed to make it, and nothing else.
    assert_eq!(named("/Home", "--help"), is("/Users/anna/--help", Is::New));
}
