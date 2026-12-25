//! Tests of the versions on the volume: on one in memory, with the power going
//! at every step.

use super::*;
use crate::install::tests::Fake;

/// A folder with the file that says whose it is, and with one more that nobody
/// else has.
fn fill(system: &mut Fake, folder: &str, version: Option<&str>, contents: &str) {
    let mut path = String::new();
    for part in folder.split('/').skip(1) {
        path = format!("{path}/{part}");
        if system.find(&path).unwrap().is_none() {
            system.create_dir(&path).unwrap();
        }
    }
    if let Some(version) = version {
        system.write(&format!("{folder}/{VERSION_FILE}"), version_text(version).as_bytes(), false).unwrap();
    }
    system.create_dir(&format!("{folder}/it")).unwrap();
    system.write(&format!("{folder}/it/what.txt"), contents.as_bytes(), false).unwrap();
}

/// A volume on which 0.6.0 runs and 0.7.0 is kept.
fn updated() -> Fake {
    let mut system = Fake::new();
    fill(&mut system, "/System/Apps", Some("0.6.0"), "0.6.0");
    fill(&mut system, "/System/Versions/0.7.0/Apps", Some("0.7.0"), "0.7.0");
    system.write("/System/Versions/0.7.0/kernel.efi", b"MZ", false).unwrap();
    (system.steps, system.changes) = (0, 0);
    system.made.clear();
    system
}

/// The programs that are in use, by what is in them.
fn in_use(system: &Fake) -> Option<&str> {
    system.file("/System/Apps/it/what.txt").map(|bytes| str::from_utf8(bytes).unwrap())
}

fn done(before: Option<&str>) -> Change {
    Change::Done { before: before.map(String::from) }
}

#[test]
fn the_programs_of_a_version_are_kept_or_in_their_place() {
    let mut system = updated();
    assert!(has_programs(&mut system, "0.6.0") && has_programs(&mut system, "0.7.0"));
    assert!(!has_programs(&mut system, "0.8.0"));
    // The folder of a version alone is not enough, and one that does not say whose it is
    // may be anybody's.
    fill(&mut system, "/System/Versions/0.8.0/Fonts", Some("0.8.0"), "0.8.0");
    fill(&mut system, "/System/Versions/0.9.0/Apps", None, "0.9.0");
    assert!(!has_programs(&mut system, "0.8.0") && !has_programs(&mut system, "0.9.0"));
}

#[test]
fn what_is_to_be_done_with_a_folder() {
    let to = |version: &str| Step::PutAway { to: version.into() };
    for (here, own_is_kept, step) in [
        (Some(Some("0.7.0")), false, Step::Nothing),
        // It was installed anew over the one before, and is kept as well.
        (Some(Some("0.7.0")), true, Step::Nothing),
        (Some(Some("0.6.0")), true, to("0.6.0")),
        // Going back is the same.
        (Some(Some("0.8.0")), true, to("0.8.0")),
        (Some(Some("0.6.0")), false, Step::Missing),
        // An image that was written to a stick.
        (Some(None), false, Step::Nothing),
        (Some(None), true, Step::Nothing),
        // The power went between the two moves.
        (None, true, Step::TakeOut),
        (None, false, Step::Missing),
    ] {
        assert_eq!(next_step("0.7.0", here, own_is_kept), step, "{here:?}, {own_is_kept}");
    }
    assert_eq!(next_step("0.7.0-RC1", Some(Some("0.7.0-rc1")), true), Step::Nothing);
}

#[test]
fn a_file_says_which_version_a_folder_is_of() {
    assert_eq!(version_in(version_text("0.7.0").as_bytes()), Some("0.7.0"));
    assert_eq!(version_in(b"0.7.0\r\n"), Some("0.7.0"));
    for text in [&b""[..], b"\n", b"..", b"0.7.0\n0.6.0\n", b"../../Home", b"\xFF\xFE0\0", b"1234567890123456789012345"] {
        assert_eq!(version_in(text), None, "{text:?}");
    }
}

#[test]
fn the_programs_follow_the_kernel_there_and_back() {
    let mut system = updated();
    assert_eq!(change_over(&mut system, PROGRAMS, "0.6.0"), Ok(Change::None));
    assert_eq!(system.changes, 0);
    assert_eq!(change_over(&mut system, PROGRAMS, "0.7.0"), Ok(done(Some("0.6.0"))));
    assert_eq!(in_use(&system), Some("0.7.0"));
    assert_eq!(system.file("/System/Versions/0.6.0/Apps/it/what.txt"), Some(&b"0.6.0"[..]));
    // The place is free on the medium before the next one gets it, and what was
    // done is there before anything else happens.
    let moves: Vec<&str> = system.made.iter().map(String::as_str).filter(|change| !change.starts_with("make")).collect();
    assert_eq!(moves, ["rename /System/Apps", "sync", "rename /System/Versions/0.7.0/Apps", "sync"]);
    assert_eq!(change_over(&mut system, PROGRAMS, "0.7.0"), Ok(Change::None));
    // The other folders have not been touched, and there are none to be moved.
    assert_eq!(change_over(&mut system, "Fonts", "0.7.0"), Ok(Change::Missing { here: None }));

    // The other files of the version have stayed where they were.
    assert_eq!(system.file("/System/Versions/0.7.0/kernel.efi"), Some(&b"MZ"[..]));
    assert_eq!(change_over(&mut system, PROGRAMS, "0.6.0"), Ok(done(Some("0.7.0"))));
    assert_eq!(in_use(&system), Some("0.6.0"));
    assert_eq!(list(&mut system).unwrap(), ["0.6.0", "0.7.0"]);
}

#[test]
fn nothing_is_moved_where_nobody_can_say_whose_it_is() {
    let mut system = Fake::new();
    fill(&mut system, "/System/Apps", None, "somebody's");
    let before = system.changes;
    assert_eq!(change_over(&mut system, PROGRAMS, "0.7.0"), Ok(Change::Unknown));
    fill(&mut system, "/System/Versions/0.7.0/Apps", Some("0.7.0"), "0.7.0");
    let after = system.changes;
    assert_eq!(change_over(&mut system, PROGRAMS, "0.7.0"), Ok(Change::Unknown));
    assert_eq!(whose(&mut system, PROGRAMS), None);
    assert_eq!(whose(&mut updated(), PROGRAMS).as_deref(), Some("0.6.0"));
    assert_eq!((before > 0, system.changes), (true, after));

    // The own ones are not there, or do not say that they are.
    let mut system = updated();
    assert_eq!(change_over(&mut system, PROGRAMS, "0.8.0"), Ok(Change::Missing { here: Some("0.6.0".into()) }));
    fill(&mut system, "/System/Versions/0.8.0/Apps", Some("0.9.0"), "0.9.0");
    assert_eq!(change_over(&mut system, PROGRAMS, "0.8.0"), Ok(Change::Missing { here: Some("0.6.0".into()) }));
    assert_eq!(system.changes, 5);
}

/// Wherever the power goes, the next start has whole programs of its own, be it
/// one of the new version or of the one before.
#[test]
fn the_power_goes_while_they_change_places() {
    let mut cuts = 0;
    for next in ["0.6.0", "0.7.0"] {
        for stale in [false, true] {
            let mut start = updated();
            if stale {
                // That version was installed anew over another one that is kept.
                fill(&mut start, "/System/Versions/0.6.0/Apps", Some("0.6.0"), "stale");
                start.steps = 0;
            }
            for cut in 0.. {
                let mut system = start.clone();
                system.cut = Some(cut);
                let was_done = change_over(&mut system, PROGRAMS, "0.7.0");
                system.cut = None;
                let kept_whole = system.file("/System/Versions/0.6.0/Apps/version.txt").is_some();
                if kept_whole {
                    assert!(system.file("/System/Versions/0.6.0/Apps/it/what.txt").is_some(), "{cut}");
                }
                change_over(&mut system, PROGRAMS, next).unwrap();
                assert_eq!(in_use(&system), Some(next), "{next}, cut at {cut}");
                assert_eq!(change_over(&mut system, PROGRAMS, next), Ok(Change::None));
                // And the other way again: nothing has been lost.
                for version in ["0.6.0", "0.7.0"] {
                    change_over(&mut system, PROGRAMS, version).unwrap();
                    assert_eq!(in_use(&system), Some(version), "{next}, cut at {cut}");
                }
                cuts += 1;
                if was_done.is_ok() {
                    break;
                }
            }
        }
    }
    assert!(cuts > 40, "{cuts}");
}

/// A step fails without the power going: the volume is full, or a file is damaged.
/// There are programs afterwards, if not those of this version.
#[test]
fn a_step_fails() {
    for change in 0.. {
        let mut system = updated();
        system.fail_change = Some(change);
        let changed = change_over(&mut system, PROGRAMS, "0.7.0");
        assert!(in_use(&system).is_some(), "change {change}: {:?}", system.made);
        if changed.is_ok() {
            assert_eq!(change, system.changes);
            assert!(change > 4);
            break;
        }
        assert_eq!(system.file("/System/Apps/version.txt").is_some(), system.file("/System/Apps/it/what.txt").is_some());
        change_over(&mut system, PROGRAMS, "0.7.0").unwrap();
        assert_eq!(in_use(&system), Some("0.7.0"));
    }
}

/// Of a version that was being removed when the power went nobody takes the programs.
#[test]
fn a_version_that_is_half_removed_is_none() {
    for cut in 0.. {
        let mut system = updated();
        fill(&mut system, "/System/Versions/0.7.0/Languages", Some("0.7.0"), "0.7.0");
        system.steps = 0;
        system.cut = Some(cut);
        let was_done = remove(&mut system, "0.7.0");
        system.cut = None;
        for folder in [PROGRAMS, "Languages"] {
            let kept = |name: &str| system.file(&format!("/System/Versions/0.7.0/{folder}/{name}")).is_some();
            assert!(kept("it/what.txt") || !kept(VERSION_FILE), "{folder}, cut at {cut}");
        }
        // The next start removes the rest.
        remove(&mut system, "0.7.0").unwrap();
        assert_eq!(list(&mut system).unwrap(), [""; 0]);
        if was_done.is_ok() {
            assert!(cut > 10, "{cut}");
            break;
        }
    }
}

#[test]
fn what_is_not_needed_any_more_goes() {
    let mut system = updated();
    assert_eq!(remove_unfinished(&mut system), Ok(0));
    fill(&mut system, "/System/Versions/0.8.0.new/Apps", None, "half");
    fill(&mut system, "/System/Versions/somebody's notes", None, "mine");
    assert_eq!(list(&mut system).unwrap(), ["0.7.0"]);
    assert_eq!(remove_unfinished(&mut system), Ok(1));
    assert_eq!(system.find("/System/Versions/0.8.0.new"), Ok(None));
    remove(&mut system, "0.7.0").unwrap();
    assert_eq!(list(&mut system).unwrap(), [""; 0]);
    // What is no version is nobody's business here.
    assert!(system.file("/System/Versions/somebody's notes/it/what.txt").is_some());

    // An image has no folder for them.
    let mut image = Fake::new();
    assert_eq!((list(&mut image), remove_unfinished(&mut image)), (Ok(Vec::new()), Ok(0)));
}
