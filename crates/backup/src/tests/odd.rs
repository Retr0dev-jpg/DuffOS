//! Sources that change while they are read, and volumes that are full, fail or go away.

use duffos_fs::block::BlockError;
use duffos_fs::{FileSystem, FsError, WriteMode};

use super::memory::{Fails, State};
use super::*;
use crate::Kind;

const BROKEN: FsError = FsError::Disk(BlockError::DeviceError);
const LOCKED: FsError = FsError::NotAllowed("it is locked");
const REMOVED: FsError = FsError::Disk(BlockError::Removed);

/// A backup during which something happens each time the file at `path` is read. It is
/// told how often that was before.
fn while_reading(path: &'static str, mut act: impl FnMut(usize, &mut State) + 'static) -> (Memory, Memory, Done) {
    let (mut source, mut target) = (files(), Memory::default());
    let mut times = 0;
    source.meddler = Some(Box::new(move |read, state| {
        if read == path {
            act(times, state);
            times += 1;
        }
    }));
    let done = back_up(&mut source, &mut target, NOW).unwrap();
    source.meddler = None;
    (source, target, done)
}

const SEVERAL: &str = "/Home/Pictures/several.raw";

#[test]
fn a_file_that_changes_once_is_read_again() {
    let new = Rng::new(20).bytes(3 * PIECE - 1);
    let contents = new.clone();
    // Of the same length, with a new time, when the first piece has been read.
    let (source, mut target, done) = while_reading(SEVERAL, move |times, state| {
        if times == 0 {
            state.put(SEVERAL, Some(&contents), NOW + 1);
        }
    });
    assert_eq!((done.torn, done.unread), (vec![], vec![]));
    assert_eq!(source.get(SEVERAL), Some(&new[..]));
    assert_gives_back(&mut target, done.name, &source);
    // Nor is there anything left of the first time.
    assert_is_tidy(&mut target, &[done.name]);
}

#[test]
fn a_file_that_gets_shorter_while_it_is_read_is_read_again() {
    for left in [0, 1, PIECE, PIECE + 1, 2 * PIECE] {
        let (source, mut target, done) = while_reading(SEVERAL, move |times, state| {
            if times == 1 {
                let short = state.get(SEVERAL).unwrap()[..left].to_vec();
                state.put(SEVERAL, Some(&short), NOW + 1);
            }
        });
        assert_eq!(done.torn, Vec::<String>::new());
        assert_gives_back(&mut target, done.name, &source);
        assert_is_tidy(&mut target, &[done.name]);
    }
}

#[test]
fn a_log_that_never_stops_growing_does_not_hold_a_backup_up() {
    let (source, mut target, done) = while_reading(SEVERAL, |times, state| {
        let mut longer = state.get(SEVERAL).unwrap().to_vec();
        longer.extend_from_slice(&[b'x'; 5 * PIECE]);
        state.put(SEVERAL, Some(&longer), NOW + times as i64);
    });
    assert_eq!(done.torn, [SEVERAL]);
    let mut store = open(&mut target);
    let snapshot = store.read(done.name).unwrap();
    let thing = snapshot.get(SEVERAL).unwrap();
    assert_eq!(thing.kind, Kind::Torn);
    // What is there of it is its beginning.
    let paths: Vec<String> = vec![SEVERAL.into()];
    let mut there = Memory::default();
    let (restored, _) = restore_into(&mut target, done.name, Wanted { paths: &paths, place: Place::Back }, &mut there, Answer::Stop);
    assert_eq!((restored.files, restored.torn), (1, paths));
    let (got, whole) = (there.get(SEVERAL).unwrap(), source.get(SEVERAL).unwrap());
    assert!(got.len() as u64 == thing.bytes && whole.starts_with(got));
    // The next backup does not trust it.
    let mut source = source;
    let next = back_up(&mut source, &mut target, NOW + DAY).unwrap();
    assert_eq!((next.unchanged, next.torn), (9, vec![]));
    assert_gives_back(&mut target, next.name, &source);
}

#[test]
fn a_file_that_changes_all_the_time_and_keeps_its_length_is_torn() {
    let (_, mut target, done) = while_reading(SEVERAL, |times, state| {
        let new = Rng::new(times as u64).bytes(3 * PIECE - 1);
        state.put(SEVERAL, Some(&new), NOW + times as i64);
    });
    assert_eq!((done.torn, done.files), (vec![SEVERAL.to_string()], 10));
    // The pieces of the attempts that count for nothing are gone.
    assert_is_tidy(&mut target, &[done.name]);
}

#[test]
fn a_file_that_goes_away_is_not_in_the_backup() {
    let (source, mut target, done) = while_reading(SEVERAL, |times, state| {
        if times == 1 {
            state.delete(SEVERAL);
        }
    });
    assert_eq!((done.files, done.torn, done.unread), (9, vec![], vec![]));
    assert_gives_back(&mut target, done.name, &source);
    assert_is_tidy(&mut target, &[done.name]);
}

#[test]
fn what_went_away_or_became_something_else_after_the_plan_is_not_missed() {
    let (mut source, mut target) = (files(), Memory::default());
    let plan = plan(&mut source, &What { paths: &home(), without: &[] }).unwrap();
    source.state.delete("/Home/note.txt");
    source.state.delete(SEVERAL);
    source.put(&format!("{SEVERAL}/inside"), b"1", NOW);
    source.state.delete("/Home/Texts");
    source.put("/Home/Texts", b"a file now", NOW);
    let done = open(&mut target).back_up(&mut source, &plan, &[], moment(NOW), &mut |_| true).unwrap();
    assert_eq!((done.files, done.unread), (5, vec![]));
    let mut there = Memory::default();
    let (restored, result) = restore_into(&mut target, done.name, EVERYTHING, &mut there, Answer::Stop);
    assert_eq!((result, restored.files, restored.failed), (Ok(()), 5, vec![]));
}

#[test]
fn what_cannot_be_read_is_named_and_the_rest_is_there() {
    let (mut source, mut target) = (files(), Memory::default());
    source.unreadable = vec![(SEVERAL.into(), LOCKED), ("/Home/note.txt".into(), BROKEN)];
    let done = back_up(&mut source, &mut target, NOW).unwrap();
    assert_eq!(done.unread, [(SEVERAL.to_string(), LOCKED), ("/Home/note.txt".to_string(), BROKEN)]);
    assert_eq!(done.files, 8);
    let snapshot = open(&mut target).read(done.name).unwrap();
    assert_eq!(snapshot.get(SEVERAL).map(|thing| thing.kind), Some(Kind::Unread));
    source.state.delete(SEVERAL);
    source.state.delete("/Home/note.txt");
    assert_gives_back(&mut target, done.name, &source);
}

#[test]
fn a_backup_of_which_nothing_could_be_read_is_none() {
    let (mut source, mut target) = (Memory::default(), Memory::default());
    source.put("/Home/1", b"1", NOW - DAY);
    source.put("/Home/2", b"2", NOW - DAY);
    source.unreadable = vec![("/Home/1".into(), BROKEN), ("/Home/2".into(), BROKEN)];
    let error = back_up(&mut source, &mut target, NOW).unwrap_err();
    assert_eq!(error, BackupError::Source("/Home/1".into(), BROKEN));
    assert_eq!(open(&mut target).snapshots().unwrap(), []);
    // Folders without a file are another thing.
    let mut source = Memory::default();
    source.put_folder("/Home/Only a folder", NOW - DAY);
    let done = back_up(&mut source, &mut target, NOW).unwrap();
    assert_gives_back(&mut target, done.name, &source);
}

#[test]
fn a_folder_that_cannot_be_listed_is_named() {
    let (mut source, mut target) = (files(), Memory::default());
    source.unreadable = vec![("/Home/Texts".into(), BROKEN)];
    let done = back_up(&mut source, &mut target, NOW).unwrap();
    assert_eq!((done.files, done.unread), (7, vec![("/Home/Texts".to_string(), BROKEN)]));
    source.unreadable = vec![("/Home/Texts".into(), REMOVED)];
    let error = back_up(&mut source, &mut target, NOW + DAY).unwrap_err();
    assert_eq!(error, BackupError::Source("/Home/Texts".into(), REMOVED));
}

/// A volume with one backup, and a source with something new for the next.
fn with_one() -> (Memory, Name, Memory) {
    let mut target = Memory::default();
    let name = back_up(&mut files(), &mut target, NOW).unwrap().name;
    let mut source = files();
    let mut rng = Rng::new(30);
    for number in 0..12 {
        source.put(&format!("/Home/New/{number}"), &rng.bytes(300 * number), NOW + 50);
    }
    source.put("/Home/note.txt", b"other", NOW + 50);
    (Memory::new(target.state), name, source)
}

#[test]
fn a_source_that_fails_at_any_read_costs_no_more_than_that_file() {
    let (volume, older, source) = with_one();
    for error in [BROKEN, REMOVED] {
        for number in 0.. {
            let mut target = Memory::new(volume.state.clone());
            let mut failing = Memory::new(source.state.clone());
            failing.fails = Fails::Read(number, error);
            let result = back_up(&mut failing, &mut target, NOW + DAY);
            if failing.reads() <= number {
                assert!(number > 20 && result.is_ok());
                break;
            }
            assert_gives_back(&mut target, older, &files());
            if error == REMOVED {
                assert!(matches!(result, Err(BackupError::Source(_, REMOVED))));
                assert_eq!(open(&mut target).snapshots().unwrap(), [older]);
                let next = back_up(&mut Memory::new(source.state.clone()), &mut target, NOW + 2 * DAY).unwrap();
                assert_gives_back(&mut target, next.name, &source);
                assert_is_tidy(&mut target, &[older, next.name]);
            } else {
                let done = result.unwrap();
                assert_eq!(done.unread.len(), 1);
                let mut rest = Memory::new(source.state.clone());
                rest.state.delete(&done.unread[0].0);
                assert_gives_back(&mut target, done.name, &rest);
                assert_is_tidy(&mut target, &[older, done.name]);
            }
        }
    }
}

#[test]
fn a_target_that_fails_at_any_request_does_not_harm_what_was_there() {
    let (volume, older, source) = with_one();
    let ways: [fn(usize) -> Fails; 5] = [
        |number| Fails::Once(number, BROKEN),
        |number| Fails::Once(number, FsError::NoSpace),
        |number| Fails::FromThen(number, FsError::Disk(BlockError::Timeout)),
        |number| Fails::FromThen(number, REMOVED),
        |number| Fails::FromThen(number, FsError::NoSpace),
    ];
    for fails in ways {
        for number in 0.. {
            let mut target = Memory::new(volume.state.clone());
            target.fails = fails(number);
            let result = back_up(&mut Memory::new(source.state.clone()), &mut target, NOW + DAY);
            if target.changes() <= number {
                assert!(number > 60 && result.is_ok());
                break;
            }
            target.fails = Fails::Never;
            assert_gives_back(&mut target, older, &files());
            let mut names = open(&mut target).snapshots().unwrap();
            match &result {
                Ok(done) => assert_gives_back(&mut target, done.name, &source),
                Err(BackupError::Store(..) | BackupError::NoRoom) => {}
                Err(error) => panic!("{error:?}"),
            }
            assert!(names.len() <= 2);
            if let Some(&new) = names.get(1) {
                // Everything was written before it failed.
                assert_gives_back(&mut target, new, &source);
            }
            let next = back_up(&mut Memory::new(source.state.clone()), &mut target, NOW + 2 * DAY).unwrap();
            assert_gives_back(&mut target, next.name, &source);
            names = open(&mut target).snapshots().unwrap();
            assert_is_tidy(&mut target, &names);
        }
    }
}

#[test]
fn a_full_target_is_left_as_it_was() {
    let (volume, older, source) = with_one();
    let used = volume.tree("").iter().filter_map(|(_, data, ..)| data.as_ref()).map(|data| data.len() as u64).sum::<u64>();
    let mut goes = 0;
    for room in (0..30_000).step_by(170) {
        let mut target = Memory::new(volume.state.clone());
        target.room = used + room;
        match back_up(&mut Memory::new(source.state.clone()), &mut target, NOW + DAY) {
            Ok(done) => {
                goes += 1;
                assert_gives_back(&mut target, done.name, &source);
                assert_is_tidy(&mut target, &[older, done.name]);
            }
            Err(error) => {
                assert_eq!((error, goes), (BackupError::NoRoom, 0));
                assert_is_tidy(&mut target, &[older]);
                assert_eq!(target.info().unwrap().free_bytes, room);
            }
        }
        assert_gives_back(&mut target, older, &files());
    }
    assert!(goes > 10);
}

#[test]
fn what_an_earlier_backup_has_left_makes_room_if_there_is_none() {
    // A backup of something else was cut off, before or after its list was begun.
    let (volume, older, source) = with_one();
    let mut other = files();
    other.put("/Home/other", &Rng::new(40).bytes(20_000), NOW + 50);
    let mut target = Memory::new(volume.state.clone());
    target.keeps_history = true;
    back_up(&mut other, &mut target, NOW + DAY).unwrap();
    let cut = target.history.iter().position(|state| state.paths().iter().any(|path| path.ends_with(".new"))).unwrap();
    for cut in [cut, cut / 2] {
        let mut target = Memory::new(target.history[cut].clone());
        target.room = u64::MAX;
        let free = target.info().unwrap().free_bytes;
        // Half of what the next one takes.
        target.room = u64::MAX - free + 10_000;
        let done = back_up(&mut Memory::new(source.state.clone()), &mut target, NOW + 2 * DAY).unwrap();
        assert!(done.written > 10_000);
        assert_gives_back(&mut target, older, &files());
        assert_gives_back(&mut target, done.name, &source);
        assert_is_tidy(&mut target, &[older, done.name]);
    }
}

#[test]
fn a_full_fat32_volume_is_left_as_it_was() {
    let mut volume = disk::mount(disk::empty());
    let older = back_up(&mut files(), &mut volume, NOW).unwrap().name;
    let (_, _, source) = with_one();
    // Someone has filled it, but for some clusters.
    const MOST: u64 = 90;
    let mut rest = volume.info().unwrap().free_bytes / 512 - MOST;
    while rest > 0 {
        let clusters = rest.min(2048);
        volume.write("/film", &vec![0; clusters as usize * 512], WriteMode::Append).unwrap();
        rest -= clusters;
    }
    volume.unmount().unwrap();
    let device = volume.into_device();
    let mut goes = 0;
    for clusters in 0..MOST {
        let mut volume = disk::mount(device.clone());
        if clusters + 1 < MOST {
            volume.write("/more", &vec![0; (MOST - clusters) as usize * 512], WriteMode::Replace).unwrap();
        }
        let free = volume.info().unwrap().free_bytes;
        match back_up(&mut Memory::new(source.state.clone()), &mut volume, NOW + DAY) {
            Ok(done) => {
                goes += 1;
                assert_gives_back(&mut volume, done.name, &source);
                assert_is_tidy(&mut volume, &[older, done.name]);
            }
            Err(error) => {
                assert_eq!((error, goes), (BackupError::NoRoom, 0));
                assert_is_tidy(&mut volume, &[older]);
                // Folders that were made for new pieces stay, and so do places in them.
                assert!(volume.info().unwrap().free_bytes + 40 * 512 >= free);
            }
        }
        assert_gives_back(&mut volume, older, &files());
        assert_eq!(volume.check().unwrap().damage, None);
    }
    assert!((1..MOST).contains(&goes), "{goes}");
}

#[test]
fn whoever_stops_a_backup_does_not_lose_what_was_done() {
    let (volume, older, source) = with_one();
    let mut whole = Memory::new(volume.state.clone());
    let all = back_up(&mut Memory::new(source.state.clone()), &mut whole, NOW + DAY).unwrap();
    for number in 0.. {
        let mut target = Memory::new(volume.state.clone());
        let mut called = 0;
        let result = back_up_saying(&mut Memory::new(source.state.clone()), &mut target, NOW + DAY, &mut |_| {
            called += 1;
            called <= number
        });
        if result.is_ok() {
            assert!(number > 30);
            break;
        }
        assert_eq!(result, Err(BackupError::Stopped));
        assert_eq!(open(&mut target).snapshots().unwrap(), [older]);
        let left = pieces(&mut target).all().map(|(_, bytes)| bytes).sum::<u64>();
        let before = pieces(&mut Memory::new(volume.state.clone())).all().map(|(_, bytes)| bytes).sum::<u64>();
        let mut source = Memory::new(source.state.clone());
        let next = back_up(&mut source, &mut target, NOW + 2 * DAY).unwrap();
        // Nothing is written twice, and what was finished is not even read twice.
        assert_eq!(left - before + next.written, all.written);
        assert!(source.read.len() as u64 + next.unchanged >= next.files - 1);
        assert_gives_back(&mut target, next.name, &source);
        assert_is_tidy(&mut target, &[older, next.name]);
    }
}

#[test]
fn a_restoring_that_fails_says_so_and_leaves_no_half_file() {
    let mut volume = Memory::default();
    let name = back_up(&mut files(), &mut volume, NOW).unwrap().name;
    let mut there = Memory::default();
    there.put("/Home/note.txt", b"mine!", NOW);
    for error in [BROKEN, REMOVED, FsError::NoSpace] {
        for number in 0.. {
            let mut target = Memory::new(there.state.clone());
            target.fails = Fails::Once(number, error);
            let (restored, result) = restore_into(&mut volume, name, EVERYTHING, &mut target, Answer::Replace);
            if target.changes() <= number {
                assert!(number > 40);
                break;
            }
            let whole = files();
            for path in target.paths() {
                let is = target.get(&path);
                assert!(is == whole.get(&path) || is == Some(b"mine!"), "{number} {path}");
            }
            match (error, &result) {
                // The only things that may fail without a word are a time and an owner.
                (_, Ok(())) => {
                    let all = restored.files == 10 && (restored.without_times || restored.without_access);
                    assert!(all || !restored.failed.is_empty(), "{number}");
                }
                (FsError::NoSpace, Err(told)) => assert!(matches!(told, BackupError::NoRoom | BackupError::Target(..))),
                (_, Err(told)) => assert!(matches!(told, BackupError::Target(..))),
            }
        }
    }
}

#[test]
fn a_target_without_room_keeps_the_file_that_was_there() {
    let mut volume = Memory::default();
    let name = back_up(&mut files(), &mut volume, NOW).unwrap().name;
    let mut there = Memory::default();
    there.put(SEVERAL, b"old", NOW);
    there.room = 2500;
    let paths: Vec<String> = vec![SEVERAL.into()];
    let (restored, result) = restore_into(&mut volume, name, Wanted { paths: &paths, place: Place::Back }, &mut there, Answer::Replace);
    assert_eq!((result, restored.files), (Err(BackupError::NoRoom), 0));
    assert_eq!(there.paths(), ["/Home", "/Home/Pictures", SEVERAL]);
    assert_eq!(there.get(SEVERAL), Some(&b"old"[..]));
}

#[test]
fn a_disk_with_backups_that_goes_away_ends_the_work() {
    let mut volume = Memory::default();
    let name = back_up(&mut files(), &mut volume, NOW).unwrap().name;
    let mut there = Memory::default();
    let mut store = open(&mut volume);
    let snapshot = store.read(name).unwrap();
    let mut volume = Memory::new(volume.state.clone());
    // Everything can be read but contents.
    for path in volume.paths().into_iter().filter(|path| volume.get(path).is_some()).collect::<Vec<_>>() {
        volume.unreadable.push((path, REMOVED));
    }
    let mut restored = Restored::default();
    let result =
        open(&mut volume).restore(&snapshot, &EVERYTHING, &mut there, &mut |_| Answer::Stop, &mut |_| true, &mut restored);
    assert!(matches!(result, Err(BackupError::Store(_, REMOVED))), "{result:?}");
    let result = open(&mut volume).check(&mut |_| true);
    assert!(matches!(result, Err(BackupError::Store(_, REMOVED))), "{result:?}");
    // Only the file without contents was written, and nothing was taken for damaged.
    assert_eq!((restored.files, restored.damaged, volume.changes()), (1, vec![], 0));
}
