//! What a backup does when nothing goes wrong.

use duffos_fs::{Access, FileSystem, FsError, Timestamp, WriteMode};

use super::*;
use crate::{Kind, Step};

#[test]
fn everything_comes_back_as_it_was() {
    let (mut source, mut target) = (files(), Memory::default());
    let done = back_up(&mut source, &mut target, NOW).unwrap();
    assert_eq!(done.name.to_string(), "2026-12-23 04.26.40");
    assert_eq!((done.files, done.unchanged, done.torn, done.unread), (10, 0, vec![], vec![]));
    let all: usize = source.tree("/Home").iter().filter_map(|(_, data, ..)| data.as_ref()).map(|data| data.len()).sum();
    assert_eq!(done.bytes, all as u64);
    assert_eq!(open(&mut target).snapshots().unwrap(), [done.name]);
    assert_is_tidy(&mut target, &[done.name]);
    assert_gives_back(&mut target, done.name, &source);
    let checked = open(&mut target).check(&mut |_| true).unwrap();
    assert!(checked.is_good());
    assert_eq!((checked.snapshots[0].good, checked.bad_pieces()), (11, 0));
}

#[test]
fn the_source_is_only_read() {
    let (mut source, mut target) = (files(), Memory::default());
    back_up(&mut source, &mut target, NOW).unwrap();
    assert_eq!(source.changes(), 0);
}

#[test]
fn the_same_contents_are_there_once_and_packed_if_that_is_worth_it() {
    let (mut source, mut target) = (files(), Memory::default());
    let done = back_up(&mut source, &mut target, NOW).unwrap();
    let there = pieces(&mut target);
    // The settings, the note, `x`, 1 + 2 + 3 pieces of pictures, 3 of text, a piece of
    // zeros and the last one of the file with 2345 of them.
    assert_eq!(there.all().len(), 14);
    let room: u64 = there.all().map(|(_, bytes)| bytes).sum();
    assert_eq!(done.written, room);
    let packed = target.paths().iter().filter(|path| path.ends_with(".gz")).count();
    assert_eq!(packed, 5);
    // Two pictures of 3000 bytes, and what else cannot be packed.
    assert!(room < 1000 + 1001 + 2999 + 1500 + 200, "{room}");
}

#[test]
fn a_list_is_text_that_anybody_can_read() {
    let mut source = Memory::default();
    source.put("/Home/a b.txt", b"hello", NOW - DAY);
    source.put("/Home/nothing", b"", NOW - DAY);
    let mut target = Memory::default();
    let done = back_up(&mut source, &mut target, NOW).unwrap();
    let list = String::from_utf8(target.get(&format!("{HERE}/snapshots/{}.txt", done.name)).unwrap().to_vec()).unwrap();
    let lines: Vec<&str> = list.lines().collect();
    assert_eq!(lines[0], "DuffOS backup 1");
    // Without the checksums.
    let said: Vec<&str> = lines[1..].iter().map(|line| &line[9..]).collect();
    let hello = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    assert_eq!(said[0], "1 made 2026-12-23T04:26:40 pieces 1000");
    assert!(said[1].starts_with("2 extra 12 ") && said[1].ends_with(" settings.txt"), "{}", said[1]);
    assert_eq!(said[2], "3 folder 2026-12-22T04:26:40 3:5 /Home");
    assert_eq!(said[3], format!("4 file 5 2026-12-22T04:26:40 2:13 {hello} /Home/a b.txt"));
    assert_eq!(said[4], "5 file 0 2026-12-22T04:26:40 2:13 - /Home/nothing");
    assert!(said[5].starts_with("6 end 4 "));
    assert_eq!(lines.len(), 7);
    assert_eq!(target.get(&format!("{HERE}/objects/2c/{hello}")), Some(&b"hello"[..]));
}

#[test]
fn the_next_backup_reads_and_writes_only_what_is_new() {
    let (mut source, mut target) = (files(), Memory::default());
    let first = back_up(&mut source, &mut target, NOW).unwrap();
    let before = files();
    source.read.clear();
    source.put("/Home/note.txt", b"other", NOW + 100);
    source.put("/Home/new", b"new", NOW + 200);
    source.state.delete("/Home/Deep");
    let second = back_up(&mut source, &mut target, NOW + DAY).unwrap();
    assert_eq!((second.files, second.unchanged), (10, 8));
    assert_eq!(second.written, 8);
    let read: Vec<&String> = source.read.keys().collect();
    assert_eq!(read, ["/Home/new", "/Home/note.txt"]);
    assert_is_tidy(&mut target, &[first.name, second.name]);
    assert_gives_back(&mut target, first.name, &before);
    assert_gives_back(&mut target, second.name, &source);
}

#[test]
fn a_file_is_read_again_if_it_could_have_changed_since() {
    let mut target = Memory::default();
    // The time of the file, seen from the first backup, and whether it is read again.
    for (at, is_read) in [(-100, false), (-3, false), (-2, true), (0, true), (5, true)] {
        let mut source = Memory::default();
        source.put("/Home/file", b"one", NOW + at);
        back_up(&mut source, &mut target, NOW).unwrap();
        // Contents of the same length, and the time stays.
        source.state.set_data("/Home/file", b"two");
        let second = back_up(&mut source, &mut target, NOW + 60).unwrap();
        assert_eq!(second.unchanged, !is_read as u64, "{at}");
        if is_read {
            assert_gives_back(&mut target, second.name, &source);
        }
        target = Memory::default();
    }
}

#[test]
fn a_file_with_another_length_or_time_or_without_one_is_read() {
    let mut target = Memory::default();
    let mut source = files();
    back_up(&mut source, &mut target, NOW).unwrap();
    source.state.set_time("/Home/note.txt", Some(moment(NOW - 40 * DAY)));
    source.state.set_time("/Home/Deep/er/x", None);
    source.state.set_data("/Home/empty", b"not any more");
    source.read.clear();
    let done = back_up(&mut source, &mut target, NOW + DAY).unwrap();
    assert_eq!(done.unchanged, 7);
    let read: Vec<&String> = source.read.keys().collect();
    assert_eq!(read, ["/Home/Deep/er/x", "/Home/empty", "/Home/note.txt"]);
    // One without a time is read each time.
    source.read.clear();
    back_up(&mut source, &mut target, NOW + 2 * DAY).unwrap();
    assert_eq!(source.read.keys().collect::<Vec<_>>(), ["/Home/Deep/er/x"]);
}

#[test]
fn new_rights_are_noted_without_reading_the_file() {
    let (mut source, mut target) = (files(), Memory::default());
    back_up(&mut source, &mut target, NOW).unwrap();
    source.set_access("/Home/note.txt", Access { owner: 77, mode: 1 }).unwrap();
    source.read.clear();
    let done = back_up(&mut source, &mut target, NOW + DAY).unwrap();
    assert!(source.read.is_empty());
    assert_gives_back(&mut target, done.name, &source);
}

#[test]
fn two_backups_of_one_second_have_two_names() {
    let (mut source, mut target) = (files(), Memory::default());
    let names: Vec<Name> = (0..3).map(|_| back_up(&mut source, &mut target, NOW).unwrap().name).collect();
    let said: Vec<String> = names.iter().map(Name::to_string).collect();
    assert_eq!(said, ["2026-12-23 04.26.40", "2026-12-23 04.26.40 (2)", "2026-12-23 04.26.40 (3)"]);
    assert_eq!(open(&mut target).snapshots().unwrap(), names);
    names.iter().for_each(|&name| assert_gives_back(&mut target, name, &source));
}

#[test]
fn a_clock_that_shows_no_time_does_not_stop_a_backup() {
    let (mut source, mut target) = (files(), Memory::default());
    let plan = plan(&mut source, &What { paths: &home(), without: &[] }).unwrap();
    let never = Timestamp { year: 0, month: 0, day: 0, hour: 0, minute: 0, second: 0 };
    let done = open(&mut target).back_up(&mut source, &plan, SETTINGS, never, &mut |_| true).unwrap();
    assert_eq!(done.name.to_string(), "1980-01-01 00.00.00");
    assert_gives_back(&mut target, done.name, &source);
    let next = back_up(&mut source, &mut target, NOW).unwrap();
    assert_eq!(next.unchanged, 0);
}

#[test]
fn a_plan_knows_what_to_leave_out() {
    let mut source = files();
    source.put("/Home/AppData/browser/cache/1", b"1", NOW - DAY);
    source.put("/Home/AppData/browser/pages", b"2", NOW - DAY);
    source.put("/Home/AppData/player/CACHE/2", b"3", NOW - DAY);
    source.put("/Home/cache/3", b"4", NOW - DAY);
    source.put("/Home/Texts/DuffOS restores a file here.tmp", b"half", NOW - DAY);
    source.put("/Other/file", b"5", NOW - DAY);
    // Some twice, and some that lie in others.
    let paths: Vec<String> = ["/home/texts/", "/Home/AppData", "/Home/AppData/player", "Home/cache", "/HOME/CACHE", "/Other/file"]
        .map(String::from)
        .into();
    let without: Vec<String> = ["/Home/AppData/*/cache", "/home/texts/zeros and more.bin"].map(String::from).into();
    let plan = plan(&mut source, &What { paths: &paths, without: &without }).unwrap();
    let found: Vec<&str> = plan.found.iter().map(|found| found.path.as_str()).collect();
    assert_eq!(
        found,
        [
            "/Home/AppData",
            "/Home/AppData/browser",
            "/Home/AppData/browser/pages",
            "/Home/AppData/player",
            "/Home/cache",
            "/Home/cache/3",
            "/Other/file",
            "/home/texts",
            "/home/texts/ZEROS~1.BIN",
            "/home/texts/Übergröße äöü.txt",
        ]
    );
    assert_eq!((plan.files, plan.folders, plan.bytes), (5, 5, 1 + 1 + 1 + 4000 + 2500));
}

#[test]
fn a_whole_volume_can_be_backed_up() {
    let (mut source, mut target) = (files(), Memory::default());
    let all: Vec<String> = vec!["/".into()];
    let plan = plan(&mut source, &What { paths: &all, without: &[] }).unwrap();
    assert_eq!((plan.files, plan.folders), (10, 6));
    let done = open(&mut target).back_up(&mut source, &plan, SETTINGS, moment(NOW), &mut |_| true).unwrap();
    assert_gives_back(&mut target, done.name, &source);
    let mut there = Memory::default();
    let wanted = Wanted { paths: &all, place: Place::Folder("/Old") };
    let (restored, result) = restore_into(&mut target, done.name, wanted, &mut there, Answer::Stop);
    assert_eq!((result, restored.files, restored.folders), (Ok(()), 10, 7));
    assert!(there.tree("/Old") == source.tree(""));
}

#[test]
fn what_is_not_there_is_said_before_anything_is_written() {
    let (mut source, mut target) = (files(), Memory::default());
    let paths: Vec<String> = vec!["/Home".into(), "/Hme/Pictures".into()];
    let error = plan(&mut source, &What { paths: &paths, without: &[] }).unwrap_err();
    assert_eq!(error, BackupError::NotThere("/Hme/Pictures".into()));
    assert_eq!(error.to_string(), "/Hme/Pictures is not there. Nothing was backed up.");
    assert_eq!(open(&mut target).snapshots().unwrap(), []);
    assert_eq!(target.changes(), 0);
}

#[test]
fn how_far_it_is_goes_up_to_the_end() {
    let (mut source, mut target) = (files(), Memory::default());
    let mut seen: Vec<(u64, u64)> = Vec::new();
    let done = back_up_saying(&mut source, &mut target, NOW, &mut |progress| {
        assert_eq!(progress.step, Step::Copy);
        seen.push((progress.done, progress.total));
        true
    });
    assert!(seen.is_sorted());
    let bytes = done.unwrap().bytes;
    assert_eq!((seen[0], *seen.last().unwrap()), ((0, bytes), (bytes, bytes)));

    seen.clear();
    let mut store = open(&mut target);
    store
        .check(&mut |progress| {
            assert_eq!(progress.step, Step::Check);
            seen.push((progress.done, progress.total));
            true
        })
        .unwrap();
    assert!(seen.is_sorted() && seen.last().is_some_and(|(done, total)| done == total && *total > 0));

    seen.clear();
    let name = store.snapshots().unwrap()[0];
    let snapshot = store.read(name).unwrap();
    let mut say = |progress: Progress<'_>| {
        assert_eq!(progress.step, Step::Restore);
        seen.push((progress.done, progress.total));
        true
    };
    let mut there = Memory::default();
    store.restore(&snapshot, &EVERYTHING, &mut there, &mut |_| Answer::Stop, &mut say, &mut Restored::default()).unwrap();
    assert!(seen.is_sorted(), "{seen:?}");
    assert_eq!(seen.last(), Some(&(bytes, bytes)));
}

/// A backup of [`files`], and its name.
fn made() -> (Memory, Name) {
    let mut target = Memory::default();
    let name = back_up(&mut files(), &mut target, NOW).unwrap().name;
    (target, name)
}

#[test]
fn a_backup_can_be_looked_through() {
    let (mut volume, name) = made();
    let snapshot = open(&mut volume).read(name).unwrap();
    let inside = |folder: &str| snapshot.list(folder).map(|thing| thing.path.clone()).collect::<Vec<_>>();
    assert_eq!(inside("/Home/Deep"), ["/Home/Deep/er"]);
    assert_eq!(inside("/"), ["/Home"]);
    assert_eq!(inside("/Home/Nothing in it"), Vec::<String>::new());
    assert_eq!(inside("/Home").len(), 6);
    let thing = snapshot.get("/Home/note.txt").unwrap();
    assert_eq!((thing.kind, thing.bytes, thing.modified), (Kind::File, 5, Some(moment(NOW - 30 * DAY + 1))));
    assert_eq!(snapshot.size(), (10, 16_850));
}

#[test]
fn one_file_goes_where_it_is_wanted() {
    let (mut volume, name) = made();
    let paths: Vec<String> = vec!["/Home/Texts/Übergröße äöü.txt".into(), "/Home/Deep/".into()];
    let mut there = Memory::default();
    let wanted = Wanted { paths: &paths, place: Place::Folder("/Here/are they/") };
    let (restored, result) = restore_into(&mut volume, name, wanted, &mut there, Answer::Stop);
    assert_eq!((result, restored.files, restored.folders), (Ok(()), 2, 4));
    assert_eq!(
        there.paths(),
        [
            "/Here",
            "/Here/are they",
            "/Here/are they/Deep",
            "/Here/are they/Deep/er",
            "/Here/are they/Deep/er/x",
            "/Here/are they/Übergröße äöü.txt",
        ]
    );
    assert_eq!(there.get("/Here/are they/Übergröße äöü.txt"), files().get("/Home/Texts/Übergröße äöü.txt"));

    // Without its folder, which is not there any more.
    let mut there = Memory::default();
    let (restored, _) = restore_into(&mut volume, name, Wanted { paths: &paths[..1], place: Place::Back }, &mut there, Answer::Stop);
    assert_eq!((restored.files, restored.folders, restored.bytes), (1, 2, 2500));
    assert_eq!(there.paths(), ["/Home", "/Home/Texts", "/Home/Texts/Übergröße äöü.txt"]);
}

#[test]
fn what_is_there_already_is_left_alone() {
    let (mut volume, name) = made();
    let mut there = files();
    there.set_modified("/Home/note.txt", moment(NOW)).unwrap();
    let (restored, result) = restore_into(&mut volume, name, EVERYTHING, &mut there, Answer::Stop);
    assert_eq!((result, restored.files, restored.folders, restored.same), (Ok(()), 0, 0, 10));
    // Only its time was another.
    assert!(there.tree("/Home") == files().tree("/Home"));
}

#[test]
fn whoever_is_asked_decides_what_becomes_of_a_file_that_is_in_the_way() {
    let changed = || {
        let mut there = files();
        there.put("/Home/NOTE.TXT", b"mine!", NOW);
        there.put("/Home/Pictures/several.raw", b"another length", NOW);
        // Open to everybody, which the one in the backup is not.
        there.set_access("/Home/note.txt", Access { owner: 5, mode: 15 }).unwrap();
        there
    };
    let (mut volume, name) = made();

    let mut there = changed();
    let mut asked = Vec::new();
    let mut store = open(&mut volume);
    let snapshot = store.read(name).unwrap();
    let mut ask = |taken: &crate::Taken<'_>| {
        asked.push((taken.path.to_string(), taken.there.size, taken.kept.bytes));
        Answer::Replace
    };
    let mut restored = Restored::default();
    store.restore(&snapshot, &EVERYTHING, &mut there, &mut ask, &mut |_| true, &mut restored).unwrap();
    asked.sort();
    assert_eq!(asked, [("/Home/Pictures/several.raw".into(), 14, 2999), ("/Home/note.txt".into(), 5, 5)]);
    assert_eq!((restored.files, restored.same), (2, 8));
    // The name is spelled as it was, too.
    assert!(there.tree("/Home") == files().tree("/Home"), "{:?}", there.paths());

    let mut there = changed();
    let (restored, _) = restore_into(&mut volume, name, EVERYTHING, &mut there, Answer::Skip);
    assert_eq!((restored.files, restored.same, restored.skipped), (0, 8, 2));
    assert!(there.tree("/Home") == changed().tree("/Home"));

    let mut there = changed();
    let (restored, _) = restore_into(&mut volume, name, EVERYTHING, &mut there, Answer::KeepBoth);
    assert_eq!((restored.files, restored.same, restored.skipped), (2, 8, 0));
    assert_eq!(there.get("/Home/note.txt"), Some(&b"mine!"[..]));
    assert_eq!(there.get("/Home/note - restored.txt"), Some(&b"short"[..]));
    assert_eq!(there.get("/Home/Pictures/several - restored.raw"), files().get("/Home/Pictures/several.raw"));

    let mut there = changed();
    let (restored, result) = restore_into(&mut volume, name, EVERYTHING, &mut there, Answer::Stop);
    assert_eq!((result, restored.files), (Err(BackupError::Stopped), 0));
    assert!(there.tree("/Home") == changed().tree("/Home"));
}

#[test]
fn a_file_does_not_take_the_place_of_a_folder_nor_the_other_way_round() {
    let (mut volume, name) = made();
    let mut there = Memory::default();
    there.put("/Home/note.txt/inside", b"1", NOW);
    there.put("/Home/Pictures", b"2", NOW);
    let (restored, result) = restore_into(&mut volume, name, EVERYTHING, &mut there, Answer::Replace);
    assert_eq!(result, Ok(()));
    let mut failed = restored.failed;
    failed.sort_by(|one, other| one.0.cmp(&other.0));
    let expected = [
        ("/Home/Pictures", FsError::NotAFolder),
        ("/Home/Pictures/a bit more.raw", FsError::NotAFolder),
        ("/Home/Pictures/one piece.raw", FsError::NotAFolder),
        ("/Home/Pictures/several (copy).raw", FsError::NotAFolder),
        ("/Home/Pictures/several.raw", FsError::NotAFolder),
        ("/Home/note.txt", FsError::IsAFolder),
    ];
    assert_eq!(failed, expected.map(|(path, error)| (path.to_string(), error)));
    assert_eq!(restored.files, 5);
    assert_eq!(there.get("/Home/Pictures"), Some(&b"2"[..]));
    assert_eq!(there.get("/Home/note.txt/inside"), Some(&b"1"[..]));
}

#[test]
fn a_file_that_was_there_keeps_its_contents_until_the_new_ones_are_whole() {
    let (mut volume, name) = made();
    let mut there = Memory::default();
    there.put("/Home/Pictures/several.raw", b"old", NOW);
    there.keeps_history = true;
    let paths: Vec<String> = vec!["/Home/Pictures/several.raw".into()];
    let wanted = Wanted { paths: &paths, place: Place::Back };
    let (restored, _) = restore_into(&mut volume, name, wanted, &mut there, Answer::Replace);
    assert_eq!(restored.files, 1);
    let whole = files().get("/Home/Pictures/several.raw").unwrap().to_vec();
    for state in &there.history {
        let now = state.get("/Home/Pictures/several.raw").unwrap();
        assert!(now == b"old" || now == whole);
    }
    assert_eq!(there.paths(), ["/Home", "/Home/Pictures", "/Home/Pictures/several.raw"]);
}

#[test]
fn fat32_takes_what_it_can_keep_and_says_what_it_cannot() {
    let (mut volume, name) = made();
    let mut there = disk::mount(disk::empty());
    let (restored, result) = restore_into(&mut volume, name, EVERYTHING, &mut there, Answer::Stop);
    assert_eq!((result, restored.failed, restored.files), (Ok(()), vec![], 10));
    assert!(!restored.without_times && restored.without_access);
    for path in files().paths() {
        match files().get(&path) {
            Some(data) => assert_eq!(read(&mut there, &path), data),
            None => assert!(there.metadata(&path).unwrap().is_dir),
        }
        // It has every second one of the seconds.
        let before = files().metadata(&path).unwrap().modified.unwrap();
        let kept = Timestamp { second: before.second & !1, ..before };
        assert_eq!(there.metadata(&path).unwrap().modified, Some(kept), "{path}");
    }
    assert_eq!(there.check().unwrap().damage, None);
}

#[test]
fn short_names_of_fat32_do_not_come_between() {
    let mut source = Memory::default();
    // FAT32 would give the first one the name of the second beside its own, if it was
    // there first.
    source.put("/Home/A long name.txt", b"long", NOW - DAY);
    source.put("/Home/ALONGN~1.TXT", b"short", NOW - DAY);
    source.put("/Home/another long name.txt", b"other", NOW - DAY);
    let mut volume = Memory::default();
    let name = back_up(&mut source, &mut volume, NOW).unwrap().name;
    let mut there = disk::mount(disk::empty());
    let (restored, _) = restore_into(&mut volume, name, EVERYTHING, &mut there, Answer::Replace);
    assert_eq!((restored.files, restored.failed), (3, vec![]));
    // And one that is not in the backup, but takes the name.
    there.write("/Home/yet another one.txt", b"mine", WriteMode::Replace).unwrap();
    source.put("/Home/YETANO~1.TXT", b"theirs", NOW - DAY);
    let name = back_up(&mut source, &mut volume, NOW + DAY).unwrap().name;
    let (restored, _) = restore_into(&mut volume, name, EVERYTHING, &mut there, Answer::Replace);
    assert_eq!((restored.same, restored.files), (3, 0));
    assert_eq!(restored.failed, [("/Home/YETANO~1.TXT".to_string(), FsError::AlreadyExists)]);
    assert_eq!(read(&mut there, "/Home/yet another one.txt"), b"mine");
}

#[test]
fn a_backup_on_fat32_is_as_good() {
    let mut volume = disk::mount(disk::empty());
    let mut source = files();
    let first = back_up(&mut source, &mut volume, NOW).unwrap();
    source.put("/Home/note.txt", b"other", NOW + 10);
    let second = back_up(&mut source, &mut volume, NOW + DAY).unwrap();
    assert_eq!(second.unchanged, 9);
    assert_is_tidy(&mut volume, &[first.name, second.name]);
    assert_gives_back(&mut volume, first.name, &files());
    assert_gives_back(&mut volume, second.name, &source);
}

#[test]
fn every_name_that_a_volume_can_have_is_kept() {
    let mut source = Memory::default();
    let names = ["a\\{5c}b", "back\\slash", "new\u{85}line", "\u{1F600} and \u{0301}", "ends with )", "-", "1 2  3", "\u{7F}"];
    // The model refuses some of these as FAT32 does, but not when they are there.
    for name in names {
        source.state.put(&format!("/Home/{name}"), Some(name.as_bytes()), NOW - DAY);
    }
    let mut volume = Memory::default();
    let name = back_up(&mut source, &mut volume, NOW).unwrap().name;
    let snapshot = open(&mut volume).read(name).unwrap();
    assert!(snapshot.whole);
    for name in names {
        assert_eq!(snapshot.get(&format!("/Home/{name}")).unwrap().bytes, name.len() as u64, "{name:?}");
    }
}

#[test]
fn a_file_of_many_pieces_is_whole() {
    let mut source = Memory::default();
    let mut rng = Rng::new(5);
    for (index, pieces) in [64, 65, 128, 129, 300].into_iter().enumerate() {
        source.put(&format!("/Home/{index}"), &rng.bytes(pieces * PIECE - index), NOW - DAY);
    }
    let mut volume = Memory::default();
    let name = back_up(&mut source, &mut volume, NOW).unwrap().name;
    assert_gives_back(&mut volume, name, &source);
}

#[test]
fn a_computer_gets_a_folder_of_its_own() {
    let names = [("desk", "desk"), (" The big one ", "The big one"), ("a/b\\c", "a_b_c"), ("..", "Computer"), ("", "Computer")];
    for (computer, folder) in names {
        assert_eq!(crate::folder_name(computer), folder);
    }
}

#[test]
fn pieces_of_their_full_size_are_written_and_read_in_steps() {
    const MIB: usize = 1024 * 1024;
    let mut rng = Rng::new(70);
    let mut source = Memory::default();
    let noise = rng.bytes(20 * MIB + 3);
    source.put("/Home/film", &noise, NOW - DAY);
    source.put("/Home/log", &rng.text(17 * MIB), NOW - DAY);
    // What can be packed at its beginning only, and what can at its end only.
    source.put("/Home/begins well", &[&vec![b' '; 2 * MIB][..], &noise[..9 * MIB]].concat(), NOW - DAY);
    source.put("/Home/ends well", &[&noise[..2 * MIB], &vec![b' '; 9 * MIB][..]].concat(), NOW - DAY);
    let mut volume = Memory::default();
    let plan = plan(&mut source, &What { paths: &home(), without: &[] }).unwrap();
    let mut store = Store::open(&mut volume, HERE);
    let done = store.back_up(&mut source, &plan, SETTINGS, moment(NOW), &mut |_| true).unwrap();
    assert_eq!((done.files, done.bytes), (4, (20 + 17 + 11 + 11) * MIB as u64 + 3));
    assert_gives_back(&mut volume, done.name, &source);
    // Packed are the log and what begins well. With what does not, nobody goes on until
    // its end.
    let is_plain = |path: &&String| path.contains("/objects/") && !path.ends_with(".gz");
    let mut plain: Vec<usize> = volume.paths().iter().filter(is_plain).filter_map(|path| Some(volume.get(path)?.len())).collect();
    plain.sort();
    assert_eq!(plain, [SETTINGS[0].1.len(), 4 * MIB + 3, 11 * MIB, 16 * MIB]);
    let (restored, _) = restore_into(&mut volume, done.name, EVERYTHING, &mut source, Answer::Stop);
    assert_eq!((restored.same, restored.files), (4, 0));
}

#[test]
fn a_folder_gets_its_time_and_its_rights_when_everything_in_it_has_them() {
    let (mut volume, name) = made();
    let mut there = Memory::default();
    there.keeps_history = true;
    restore_into(&mut volume, name, EVERYTHING, &mut there, Answer::Stop).1.unwrap();
    let whole = files().tree("");
    for state in there.history {
        let now = Memory::new(state).tree("");
        let is_done = |(path, _, time, access): &memory::Entry| {
            now.iter().any(|there| there.0 == *path && (there.2, there.3) == (*time, *access))
        };
        for folder in whole.iter().filter(|(_, data, ..)| data.is_none()).filter(|folder| is_done(folder)) {
            let inside = format!("{}/", folder.0);
            assert!(whole.iter().filter(|(path, ..)| path.starts_with(&inside)).all(is_done), "{inside}");
        }
    }
}

#[test]
fn a_backup_with_pieces_of_another_length_is_no_model_for_the_next() {
    let (mut source, mut volume) = (files(), Memory::default());
    let plan = plan(&mut source, &What { paths: &home(), without: &[] }).unwrap();
    let mut store = open(&mut volume);
    store.piece_bytes = 2 * PIECE;
    let first = store.back_up(&mut source, &plan, SETTINGS, moment(NOW), &mut |_| true).unwrap();
    let second = back_up(&mut source, &mut volume, NOW + DAY).unwrap();
    assert_eq!(second.unchanged, 0);
    assert_gives_back(&mut volume, first.name, &source);
    assert_gives_back(&mut volume, second.name, &source);
    assert_is_tidy(&mut volume, &[first.name, second.name]);
}
