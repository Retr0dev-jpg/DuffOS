use std::string::ToString;
use std::vec;
use std::vec::Vec;

use super::*;

fn entry(name: &str, is_dir: bool) -> Metadata {
    Metadata { name: name.into(), is_dir, size: 0, modified: None }
}

fn names(entries: &[Metadata]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_str()).collect()
}

/// Shown paths and where they are for the user anna, the first one.
const MOVED: [(&str, &str); 8] = [
    ("/Home", "/Users/anna"),
    ("/Home/notes.txt", "/Users/anna/notes.txt"),
    ("/hOmE/Documents/a b.txt", "/Users/anna/Documents/a b.txt"),
    ("/System/Recycle", "/System/Users/1/Recycle"),
    ("/system/RECYCLE/1.txt", "/System/Users/1/Recycle/1.txt"),
    ("/Homer", "/Homer"),
    ("/System", "/System"),
    ("/Volumes/STICK/Home/a", "/Volumes/STICK/Home/a"),
];

#[test]
fn a_path_leads_to_the_files_of_the_user() {
    let anna = View::of_user(1, "anna");
    for (shown, disk) in MOVED {
        assert_eq!(anna.to_disk(shown), disk);
    }
    assert_eq!(View::of_user(12, "bruno").to_disk("/Home/a"), "/Users/bruno/a");
    assert_eq!(View::of_user(12, "bruno").to_disk("/System/Recycle/a"), "/System/Users/12/Recycle/a");
    assert_eq!((anna.home(), anna.bin()), (Some("/Users/anna"), Some("/System/Users/1/Recycle")));
}

#[test]
fn files_belong_to_whoever_is_signed_in() {
    assert_eq!(View::of_user(12, "bruno").owner(), 12);
    assert_eq!(View::without_accounts().owner(), FIRST_USER);
    assert_eq!(View::of_nobody().owner(), NOBODY);
}

#[test]
fn what_the_files_of_a_user_are_called_is_not_for_everybody() {
    let anna = View::of_user(1, "anna");
    let own = [
        "/Home/letter.txt",
        "/home/Documents/a",
        "/Users/bruno/b",
        "/System/Recycle/7/c",
        "/System/Users/2/Recycle/d",
        "/Recovered/e",
        "/recovered 2/folder 17/f",
    ];
    for view in [&anna, &View::of_nobody()] {
        assert!(own.iter().all(|path| view.is_private(path) && duffos_explorer::is_private(path)));
        for path in ["/", "/Home", "/Users", "/System/Apps/notepad.app", "/Apps/clock/clock.app", "/samples/a", "/Homer/a", "/Recovered 2", "/Recovered b/a"] {
            assert!(!view.is_private(path) && !duffos_explorer::is_private(path), "{path}");
        }
    }
    assert!(!own.iter().any(|path| View::without_accounts().is_private(path)));
    // On the disk these folders are only there with accounts, and /Home without them.
    for path in ["/Users/bruno/b", "/users/Anna", "/System/Users/2/Recycle/d"] {
        assert!(is_of_a_user(path, false) && is_of_a_user(path, true), "{path}");
    }
    for path in ["/", "/Home/letter.txt", "/Users", "/System/Users", "/System/Recycle/7/c", "/System/Apps/notepad.app"] {
        assert!(!is_of_a_user(path, false) && !is_of_a_user(path, true), "{path}");
    }
    // What a repair has found without a folder may be anybody's where there are users.
    for path in ["/Recovered/folder 17/letter.txt", "/recovered 2/letter.txt"] {
        assert!(!is_of_a_user(path, false) && is_of_a_user(path, true), "{path}");
    }
    for path in ["/Recovered", "/Recovered 2", "/Recovered letters/a", "/Recovered 2 b/a", "/2/a", "/a/Recovered/b"] {
        assert!(!is_of_a_user(path, true), "{path}");
    }
}

#[test]
fn and_the_way_back_is_the_same() {
    let anna = View::of_user(1, "anna");
    for path in ["/", "/Home", "/Home/a/b", "/System", "/System/Recycle", "/System/Recycle/x", "/tmp/Home", "/docs"] {
        assert_eq!(anna.to_shown(&anna.to_disk(path)), path);
    }
    assert_eq!(anna.to_shown("/USERS/Anna/x"), "/Home/x");
    // What belongs to others is shown where it is.
    for path in ["/Users", "/Users/bruno/a", "/Users/annabel", "/System/Users/2/Recycle/a", "/System/Users/1", "/"] {
        assert_eq!(anna.to_shown(path), path);
        assert_eq!(anna.to_disk(path), path);
    }
}

#[test]
fn without_a_user_a_path_is_what_it_says() {
    let without = View::without_accounts();
    let nobody = View::of_nobody();
    for path in ["/", "/Home", "/home/a", "/System/Recycle/1", "/Users/anna/a"] {
        for view in [&without, &nobody] {
            assert_eq!(view.to_disk(path), path);
            assert_eq!(view.to_shown(path), path);
        }
    }
    assert_eq!((without.home(), without.bin()), (Some("/Home"), Some("/System/Recycle")));
    assert_eq!((nobody.home(), nobody.bin()), (None, None));
    assert!(nobody.has_accounts() && !without.has_accounts() && View::of_user(1, "anna").has_accounts());
}

#[test]
fn a_list_shows_home_in_the_place_of_the_homes() {
    let root = vec![entry("docs", true), entry("Users", true), entry("System", true), entry("a.txt", false)];
    let system = vec![entry("Apps", true), entry("Users", true), entry("random seed", false)];
    let anna = View::of_user(1, "anna");

    let mut list = root.clone();
    anna.show_in("/", &mut list);
    assert_eq!(names(&list), ["docs", "Home", "System", "a.txt"]);
    let mut list = system.clone();
    anna.show_in("/SYSTEM", &mut list);
    assert_eq!(names(&list), ["Apps", "Recycle", "random seed"]);

    // Nowhere else, and not where nobody is signed in.
    let mut list = root.clone();
    anna.show_in("/docs", &mut list);
    assert_eq!(list, root);
    for view in [View::without_accounts(), View::of_nobody()] {
        for (folder, before) in [("/", &root), ("/System", &system)] {
            let mut list = before.clone();
            view.show_in(folder, &mut list);
            assert_eq!(&list, before);
        }
    }
    // A Home that was left on the disk is not the one that is shown, and there
    // are no two of the same name. A file is no folder with homes.
    let mut list = vec![entry("home", true), entry("Users", true), entry("x", false)];
    anna.show_in("/", &mut list);
    assert_eq!(names(&list), ["Home", "x"]);
    let mut list = vec![entry("Users", false)];
    anna.show_in("/", &mut list);
    assert_eq!(names(&list), ["Users"]);
}

#[test]
fn a_path_is_below_a_folder_or_not() {
    for (path, folder, rest) in [
        ("/a/b/c", "/a", Some("/b/c")),
        ("/A/B", "/a/b", Some("")),
        ("/ab", "/a", None),
        ("/a", "/a/b", None),
        ("/", "/", Some("")),
        ("/a", "/", Some("/a")),
        ("/", "/a", None),
        // The volume takes a Kelvin sign for a k, and so it is one here.
        ("/networ\u{212a}/x", "/network", Some("/x")),
        // It does not take an i without a dot for one with a dot.
        ("/m\u{131}ne", "/mine", None),
    ] {
        assert_eq!(below(path, folder).map(ToString::to_string).as_deref(), rest, "{path} in {folder}");
    }
}
