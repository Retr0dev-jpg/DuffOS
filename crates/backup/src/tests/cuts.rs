//! The power goes, at every moment there is.

use std::collections::BTreeMap;

use duffos_fs::block::BlockError;
use duffos_fs::{Access, FileSystem, FsError, WriteMode};

use super::disk::{Contents, Lost, Recorder, each_cut};
use super::memory::{Fails, State};
use super::*;

/// What a power cut can leave of the contents of a file that was not on the medium for
/// certain.
type Left = fn(&[u8]) -> Vec<u8>;
const LEFT: [Left; 4] = [
    |data| data.to_vec(),
    |_| Vec::new(),
    |data| data[..data.len() / 2].to_vec(),
    |data| vec![0; data.len()],
];

/// So many files that a list is begun before all of them are copied.
fn many_files() -> Memory {
    let mut files = files();
    let mut rng = Rng::new(2);
    for number in 0..30 {
        let long = rng.below(3 * PIECE);
        files.put(&format!("/Home/Many/{number}"), &rng.bytes(long), NOW - 20 * DAY);
    }
    files
}

/// The same a little later: some are changed, new, or gone.
fn later(files: &Memory) -> Memory {
    let mut later = Memory::new(files.state.clone());
    let mut rng = Rng::new(3);
    for number in (0..30).step_by(2) {
        later.put(&format!("/Home/Many/{number}"), &rng.bytes(1500), NOW + 100);
        later.put(&format!("/Home/More/{number}"), &rng.text(1700), NOW + 100);
    }
    later.state.delete("/Home/Many/3");
    later
}

/// A backup, and what was backed up.
type Older<'a> = (Name, &'a Memory);

/// Looks at a volume on which a backup of `source` was cut off. The backups that were
/// there before have to be whole, and the next backup, of `next`, has to end well.
/// Says whether it had to copy less.
#[track_caller]
fn assert_goes_on(volume: &mut dyn FileSystem, older: &[Older<'_>], source: &Memory, next: &Memory) -> u64 {
    let checked = open(volume).check(&mut |_| true).unwrap();
    assert!(checked.is_good());
    for &(name, source) in older {
        assert_gives_back(volume, name, source);
    }
    let mut next = Memory::new(next.state.clone());
    let done = back_up(&mut next, volume, NOW + 2 * DAY).unwrap();
    let names = open(volume).snapshots().unwrap();
    for &name in &names {
        let source = match older.iter().find(|(older, _)| *older == name) {
            Some((_, source)) => source,
            None if name == done.name => &next,
            // The one that was cut off was as good as finished.
            None => source,
        };
        assert_gives_back(volume, name, source);
    }
    assert!((older.len() + 1..=older.len() + 2).contains(&names.len()), "{names:?}");
    assert_is_tidy(volume, &names);
    done.written
}

/// Everything that a power cut can leave while something is done to a volume in memory.
fn each_state(before: &State, act: impl FnOnce(&mut Memory), mut see: impl FnMut(Memory)) {
    let mut volume = Memory::new(before.clone());
    volume.keeps_history = true;
    act(&mut volume);
    for state in &volume.history {
        let ways = if state.has_fresh_contents() { &LEFT[..] } else { &LEFT[..1] };
        for left in ways {
            see(Memory::new(state.with_fresh_contents(&mut |data| left(data))));
        }
    }
}

#[test]
fn a_first_backup_that_is_cut_off_is_gone_on_with() {
    let source = many_files();
    let mut least = u64::MAX;
    let mut most = 0;
    each_state(
        &State::default(),
        |volume| {
            back_up(&mut Memory::new(source.state.clone()), volume, NOW).unwrap();
        },
        |mut volume| {
            let written = assert_goes_on(&mut volume, &[], &source, &source);
            (least, most) = (least.min(written), most.max(written));
        },
    );
    // What was done was not done again.
    assert_eq!(least, 0);
    assert!(most > 40_000);
}

#[test]
fn older_backups_are_whole_wherever_the_next_one_is_cut_off() {
    let (first, second) = (many_files(), later(&many_files()));
    let mut volume = Memory::default();
    let name = back_up(&mut Memory::new(first.state.clone()), &mut volume, NOW).unwrap().name;
    // Between the cut and the next backup something changes, too.
    let mut third = later(&second);
    third.put("/Home/note.txt", b"new again", NOW + DAY + 100);
    let mut cuts = 0;
    each_state(
        &volume.state,
        |volume| {
            back_up(&mut Memory::new(second.state.clone()), volume, NOW + DAY).unwrap();
        },
        |mut volume| {
            cuts += 1;
            assert_goes_on(&mut volume, &[(name, &first)], &second, &third);
        },
    );
    assert!(cuts > 100, "{cuts}");
}

#[test]
fn a_backup_can_be_cut_off_again_and_again() {
    let sources = [many_files(), later(&many_files())];
    for seed in 0..150 {
        let mut rng = Rng::new(seed);
        let mut volume = Memory::default();
        let mut made: Vec<(Name, usize)> = Vec::new();
        for round in 0..6 {
            let which = rng.below(2);
            let at = NOW + round * DAY;
            volume.keeps_history = true;
            let done = back_up(&mut Memory::new(sources[which].state.clone()), &mut volume, at).unwrap();
            let cut = rng.below(volume.history.len());
            let left = LEFT[rng.below(LEFT.len())];
            volume = Memory::new(volume.history[cut].with_fresh_contents(&mut |data| left(data)));
            // Whatever was there stays there, and what is new is one of the two.
            let names = open(&mut volume).snapshots().unwrap();
            assert!(made.iter().all(|(name, _)| names.contains(name)));
            for name in names {
                if !made.iter().any(|(there, _)| *there == name) {
                    let is = open(&mut volume).read(name).unwrap().get("/Home/More").is_some() as usize;
                    assert!(name != done.name || is == which);
                    made.push((name, is));
                }
            }
            for &(name, which) in &made {
                assert_gives_back(&mut volume, name, &sources[which]);
            }
        }
    }
}

#[test]
fn a_power_cut_after_a_program_that_was_ended_finds_whole_backups() {
    // Nobody loses what a program has written when it is ended, but nobody has seen to it
    // that it is on the medium either. The next backup must not count on that.
    let first = files();
    let mut second = files();
    second.put("/Home/new", &Rng::new(8).bytes(4 * PIECE), NOW + 100);
    let mut volume = Memory::default();
    let name = back_up(&mut Memory::new(first.state.clone()), &mut volume, NOW).unwrap().name;
    volume.keeps_history = true;
    back_up(&mut Memory::new(second.state.clone()), &mut volume, NOW + DAY).unwrap();
    for ended in &volume.history {
        each_state(
            ended,
            |volume| {
                back_up(&mut Memory::new(second.state.clone()), volume, NOW + 2 * DAY).unwrap();
            },
            |mut volume| {
                assert!(open(&mut volume).check(&mut |_| true).unwrap().is_good());
                for made in open(&mut volume).snapshots().unwrap() {
                    assert_gives_back(&mut volume, made, if made == name { &first } else { &second });
                }
            },
        );
    }
}

/// The files of somebody on some day.
fn on_day(day: usize) -> Memory {
    let mut files = files();
    let mut rng = Rng::new(day as u64);
    for number in 0..8 {
        // Some are the same for some days, and some of the contents are there twice.
        let contents = Rng::new((day / (1 + number)) as u64 + number as u64 % 3).bytes(number * 700);
        files.put(&format!("/Home/Days/{number}"), &contents, NOW - DAY + (day / (1 + number)) as i64);
    }
    let long = rng.below(20 * PIECE);
    files.put("/Home/Days/long", &rng.bytes(long), NOW + day as i64);
    files
}

/// Many days of a volume on which everything goes wrong that can: backups end with an error,
/// without room, because somebody stops them, because the program is ended, and because the
/// power goes. After each of these days every finished backup gives everything back.
fn live(seed: u64) {
    let mut rng = Rng::new(seed);
    let mut volume = Memory::default();
    let mut sources: BTreeMap<Name, usize> = BTreeMap::new();
    for day in 0..14 {
        let source = on_day(day);
        let at = NOW + day as i64 * DAY;
        volume.keeps_history = true;
        let changes = volume.changes();
        let after = |rng: &mut Rng| changes + rng.below(70);
        let mut patience = usize::MAX;
        match rng.below(6) {
            0 => volume.fails = Fails::Once(after(&mut rng), FsError::Disk(BlockError::DeviceError)),
            1 => volume.fails = Fails::FromThen(after(&mut rng), FsError::Disk(BlockError::Removed)),
            2 => volume.fails = Fails::Once(after(&mut rng), FsError::NoSpace),
            3 => patience = rng.below(60),
            _ => {}
        }
        if rng.below(3) == 0 {
            let used = u64::MAX - volume.info().unwrap().free_bytes;
            volume.room = used + rng.below(20 * PIECE) as u64;
        }
        let mut called = 0;
        let result = back_up_saying(&mut Memory::new(source.state.clone()), &mut volume, at, &mut |_| {
            called += 1;
            called < patience
        });
        let made = result.as_ref().map(|done| done.name).ok();
        if rng.below(4) == 0 {
            // Sometimes that is stopped halfway, too.
            let names = open(&mut volume).snapshots().unwrap_or_default();
            if !names.is_empty() {
                let _ = open(&mut volume).remove(&[names[rng.below(names.len())]]);
            }
        }
        // The program goes on, is ended somewhere, or the power goes there.
        let mut state = volume.state.clone();
        if !volume.history.is_empty() && rng.below(3) > 0 {
            state = volume.history[rng.below(volume.history.len())].clone();
        }
        if rng.below(2) == 0 {
            let left = LEFT[rng.below(LEFT.len())];
            state = state.with_fresh_contents(&mut |data| left(data));
        }
        volume = Memory::new(state);
        for name in open(&mut volume).snapshots().unwrap() {
            // One that is found now was made of the files of today, or was as good as
            // finished on the day in its name.
            let days = (0..=day).find(|&day| moment(NOW + day as i64 * DAY) == name.made).unwrap();
            assert!(made != Some(name) || days == day);
            let day = *sources.entry(name).or_insert(days);
            assert_gives_back(&mut volume, name, &on_day(day));
        }
        assert!(open(&mut volume).check(&mut |_| true).unwrap().is_good(), "{seed} {day}");
    }
    let done = back_up(&mut on_day(20), &mut volume, NOW + 20 * DAY).unwrap();
    assert_gives_back(&mut volume, done.name, &on_day(20));
    let names = open(&mut volume).snapshots().unwrap();
    assert_is_tidy(&mut volume, &names);
}

#[test]
fn whatever_goes_wrong_for_days_finished_backups_are_whole() {
    (0..100).for_each(live);
}

#[test]
#[ignore = "takes some minutes"]
fn whatever_goes_wrong_for_years_finished_backups_are_whole() {
    (100..5_000).for_each(live);
}

#[test]
fn making_room_can_be_cut_off() {
    let first = files();
    let mut second = files();
    let mut other = files();
    let mut rng = Rng::new(6);
    second.put("/Home/new", &rng.bytes(9 * PIECE), NOW + 100);
    second.put("/Home/newer", &rng.bytes(11 * PIECE), NOW + 100);
    other.put("/Home/new", &rng.bytes(30 * PIECE), NOW + 100);
    let mut volume = Memory::default();
    let name = back_up(&mut Memory::new(first.state.clone()), &mut volume, NOW).unwrap().name;
    let mut called = 0;
    let stopped = back_up_saying(&mut other, &mut volume, NOW + DAY, &mut |progress| {
        called += (progress.path == "/Home/new") as usize;
        called <= 25
    });
    assert_eq!(stopped, Err(BackupError::Stopped));
    let used = u64::MAX - volume.info().unwrap().free_bytes;
    // Room is wanted for a piece, and for the list.
    for room in [5, 22] {
        let mut most = 0;
        each_state(
            &volume.state,
            |volume| {
                volume.room = used + room * PIECE as u64;
                back_up(&mut Memory::new(second.state.clone()), volume, NOW + DAY + 60).unwrap();
            },
            |mut volume| most = most.max(assert_goes_on(&mut volume, &[(name, &first)], &second, &second)),
        );
        assert_eq!(most, 20 * PIECE as u64);
    }
}

#[test]
fn a_long_file_leaves_few_pieces_without_a_name() {
    let mut source = Memory::default();
    let mut rng = Rng::new(7);
    source.put("/Home/film", &rng.bytes(100 * PIECE), NOW - DAY);
    source.put("/Home/note", b"short", NOW - DAY);
    let mut volume = Memory::default();
    volume.keeps_history = true;
    back_up(&mut source, &mut volume, NOW).unwrap();
    // Whatever has no name yet has to be read by the next backup before it begins.
    let parts = |state: &State| state.paths().iter().filter(|path| path.ends_with(".part")).count();
    let most = volume.history.iter().map(parts).max().unwrap();
    assert!((10..=17).contains(&most), "{most}");
    // And what has come of the long file is entered as soon as it is there.
    let lists = |state: &State| state.paths().iter().filter(|path| path.contains("/snapshots/")).count();
    let begun = volume.history.iter().find(|state| lists(state) == 1).unwrap();
    let mut volume = Memory::new(begun.clone());
    source.read.clear();
    assert_eq!(back_up(&mut source, &mut volume, NOW + DAY).unwrap().unchanged, 1);
    assert_eq!(source.read.keys().collect::<Vec<_>>(), ["/Home/note"]);
}

#[test]
fn backups_that_are_taken_away_do_not_harm_the_others_when_that_is_cut_off() {
    let sources = [many_files(), later(&many_files()), many_files()];
    let mut volume = Memory::default();
    let names: Vec<Name> = (0..)
        .zip(&sources)
        .map(|(day, source)| back_up(&mut Memory::new(source.state.clone()), &mut volume, NOW + day * DAY).unwrap().name)
        .collect();
    each_state(
        &volume.state,
        |volume| {
            open(volume).remove(&[names[1], names[0]]).unwrap();
        },
        |mut volume| {
            let left = open(&mut volume).snapshots().unwrap();
            assert!(left.contains(&names[2]));
            for (name, source) in names.iter().zip(&sources).filter(|(name, _)| left.contains(name)) {
                assert_gives_back(&mut volume, *name, source);
            }
            // Doing it again takes away the rest.
            let mut store = open(&mut volume);
            store.remove(&names[..2]).unwrap();
            let next = back_up(&mut Memory::new(sources[1].state.clone()), &mut volume, NOW + 9 * DAY).unwrap();
            assert_is_tidy(&mut volume, &[names[2], next.name]);
        },
    );
}

#[test]
fn restoring_that_is_cut_off_can_be_done_again() {
    let source = files();
    let mut volume = Memory::default();
    let name = back_up(&mut files(), &mut volume, NOW).unwrap().name;
    let mut there = Memory::default();
    there.put("/Home/note.txt", b"mine!", NOW);
    there.put("/Home/Texts/zeros and more.bin", b"mine too", NOW);
    there.set_access("/Home/note.txt", Access { owner: 5, mode: 15 }).unwrap();
    each_state(
        &there.state,
        |there| {
            restore_into(&mut Memory::new(volume.state.clone()), name, EVERYTHING, there, Answer::Replace).1.unwrap();
        },
        |mut there| {
            let mut volume = Memory::new(volume.state.clone());
            let (restored, result) = restore_into(&mut volume, name, EVERYTHING, &mut there, Answer::Replace);
            assert_eq!((result, restored.failed), (Ok(()), vec![]));
            for (path, data, time, access) in source.tree("") {
                let there = there.tree("").into_iter().find(|there| there.0 == path).unwrap_or_else(|| panic!("{path}"));
                // The time of a folder that was made before the cut is lost.
                assert!(there.1 == data && (data.is_none() || (there.2, there.3) == (time, access)), "{path}");
            }
            // No half file stays, wherever that was.
            assert_eq!(there.paths().len(), source.paths().len(), "{:?}", there.paths());
        },
    );
}

/// The ways a power cut on a disk is tried.
const WAYS: [Lost; 5] = [Lost::Nothing, Lost::Everything, Lost::Last, Lost::Some(1), Lost::Some(2)];

/// A FAT32 volume with one backup, and what the disk is told while a second is made.
fn on_fat32(first: &Memory, second: &Memory) -> (Contents, Name, Recorder) {
    let mut volume = disk::mount(disk::empty());
    // Something else is there, too.
    volume.write("/letter.txt", b"not ours", WriteMode::Replace).unwrap();
    let name = back_up(&mut Memory::new(first.state.clone()), &mut volume, NOW).unwrap().name;
    volume.unmount().unwrap();
    let before = volume.into_device();
    let mut volume = disk::mount(Recorder { contents: before.clone(), events: Vec::new() });
    back_up(&mut Memory::new(second.state.clone()), &mut volume, NOW + DAY).unwrap();
    volume.unmount().unwrap();
    (before, name, volume.into_device())
}

/// Says how often the power was cut, how often the volume was damaged by that, and how
/// often this has cost the older backup a file.
fn assert_goes_on_after_each_cut(first: &Memory, second: &Memory, next: &Memory) -> [usize; 3] {
    let (before, name, told) = on_fat32(first, second);
    let (mut cuts, mut damaged, mut hurt) = (0, 0, 0);
    each_cut(&before, &told.events, &WAYS, |_, lost, medium| {
        cuts += 1;
        if lost == Lost::Nothing {
            // Without the check a file that was being renamed still has two names, and to
            // remove one of them would take the contents from both.
            assert_goes_on(&mut disk::mount_blindly(medium.clone()), &[(name, first)], second, next);
        }
        let (mut volume, is_sound) = disk::mount_any(medium);
        if !is_sound {
            // FAT32 only promises to be in order on a disk that keeps the order of what
            // it is told. On any other, a folder that was being made longer can be
            // damaged, and until a repair nothing in it can be read.
            assert!(matches!(lost, Lost::Some(_)));
            damaged += 1;
            hurt += !gives_back_without(&mut volume, name, first).is_empty() as usize;
            return;
        }
        assert_goes_on(&mut volume, &[(name, first)], second, next);
        assert_eq!(read(&mut volume, "/letter.txt"), b"not ours");
        assert_eq!(volume.check().unwrap().damage, None);
    });
    [cuts, damaged, hurt]
}

#[test]
fn a_backup_on_fat32_can_be_cut_off_at_every_write() {
    let first = files();
    let mut second = files();
    second.put("/Home/note.txt", b"other", NOW + 100);
    second.put("/Home/new.txt", &Rng::new(9).text(3000), NOW + 100);
    let [cuts, damaged, hurt] = assert_goes_on_after_each_cut(&first, &second, &first);
    // A folder with something in it that no entry leads to counts as damage: its clusters are
    // not freed, so that a repair can give them back.
    assert!(cuts > 300 && damaged < cuts / 7 && hurt == 0, "{cuts} {damaged} {hurt}");
}

#[test]
fn removing_on_fat32_can_be_cut_off_at_every_write() {
    let mut second = files();
    second.put("/Home/note.txt", b"other", NOW + 100);
    second.put("/Home/new", &Rng::new(9).bytes(3000), NOW + 100);
    let (_, first, told) = on_fat32(&files(), &second);
    let before = told.contents;
    let mut volume = disk::mount(Recorder { contents: before.clone(), events: Vec::new() });
    let second = open(&mut volume).snapshots().unwrap()[1];
    let removed = open(&mut volume).remove(&[second]).unwrap();
    assert_eq!((removed.pieces, removed.names), (4, vec![second]));
    volume.unmount().unwrap();
    each_cut(&before, &volume.into_device().events, &WAYS, |_, lost, medium| {
        let (mut volume, is_sound) = disk::mount_any(medium);
        assert!(is_sound || matches!(lost, Lost::Some(_)));
        assert_gives_back(&mut volume, first, &files());
        // Whatever is listed is whole.
        assert!(open(&mut volume).check(&mut |_| true).unwrap().is_good());
        if is_sound {
            open(&mut volume).remove(&[second]).unwrap();
            let next = back_up(&mut files(), &mut volume, NOW + 2 * DAY).unwrap();
            assert_is_tidy(&mut volume, &[first, next.name]);
        }
    });
}

/// The same with a hundred files and a list that is begun early.
#[test]
#[ignore = "takes two minutes"]
fn a_long_backup_on_fat32_can_be_cut_off_at_every_write() {
    let first = many_files();
    let [cuts, damaged, hurt] = assert_goes_on_after_each_cut(&first, &later(&first), &first);
    println!("{cuts} cuts, {damaged} volumes with damage, {hurt} of them without a file of the older backup");
}
