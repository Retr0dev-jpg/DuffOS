//! Backups that are not what they were, and what of them is still good.

use duffos_fs::block::BlockError;
use duffos_fs::crc::Crc32;
use duffos_fs::FsError;

use super::memory::State;
use super::*;
use crate::lines::{Lines, Reading};
use crate::{Kind, Thing, Trouble};

/// A volume with two backups, and what was backed up.
fn with_two() -> (State, [(Name, Memory); 2]) {
    let mut volume = Memory::default();
    let mut rng = Rng::new(50);
    let mut first = files();
    first.put("/Home/long", &rng.bytes(70 * PIECE), NOW - 10 * DAY);
    let mut second = Memory::new(first.state.clone());
    second.put("/Home/note.txt", b"other", NOW + 100);
    second.put("/Home/new", &rng.bytes(1700), NOW + 100);
    let one = back_up(&mut first, &mut volume, NOW).unwrap().name;
    let two = back_up(&mut second, &mut volume, NOW + DAY).unwrap().name;
    (volume.state, [(one, first), (two, second)])
}

/// The files of the pieces that look like this.
fn pieces_with(volume: &Memory, is_wanted: impl Fn(&[u8]) -> bool) -> Vec<String> {
    let is_one = |path: &String| path.contains("/objects/") && volume.get(path).is_some_and(&is_wanted);
    volume.paths().into_iter().filter(is_one).collect()
}

/// The files that need a piece, in one of the backups.
fn needs(volume: &mut Memory, name: Name, piece: &str) -> Vec<String> {
    let sum = crate::lines::read_sum(&piece[..64]).unwrap();
    let things = open(volume).read(name).unwrap().things;
    sorted(things.into_iter().filter(|thing| thing.pieces.contains(&sum)).map(|thing| thing.path).collect())
}

/// What can happen to a file, by a number.
fn harm(data: &[u8], way: usize, rng: &mut Rng) -> Vec<u8> {
    let mut data = data.to_vec();
    let at = rng.below(data.len());
    match way {
        0 => data[at] ^= 1 << rng.below(8),
        1 => data.truncate(at),
        2 => data.extend_from_slice(b"more"),
        3 => data.clear(),
        _ => data[at..].fill(0),
    }
    data
}

#[test]
fn a_damaged_piece_costs_the_files_that_need_it_and_no_others() {
    let (state, backups) = with_two();
    let mut rng = Rng::new(51);
    let pieces = pieces_with(&Memory::new(state.clone()), |_| true);
    assert!(pieces.len() > 80);
    for (number, path) in pieces.iter().enumerate() {
        let way = number % 6;
        let mut volume = Memory::new(state.clone());
        if way < 5 {
            let harmed = harm(state.get(path).unwrap(), way, &mut rng);
            if harmed == state.get(path).unwrap() {
                continue;
            }
            volume.state.set_data(path, &harmed);
        } else {
            volume.state.delete(path);
        }
        let piece = path.rsplit('/').next().unwrap();
        let checked = open(&mut volume).check(&mut |_| true).unwrap();
        for ((name, source), checked) in backups.iter().zip(&checked.snapshots) {
            // Told by the lists of the volume without damage.
            let hurt = needs(&mut Memory::new(state.clone()), *name, piece);
            assert_eq!(sorted(checked.damaged.clone()), hurt, "{path} {way}");
            let files: Vec<String> = hurt.into_iter().filter(|path| path.starts_with('/')).collect();
            assert_eq!(gives_back_without(&mut volume, *name, source), files, "{path} {way}");
            assert!(checked.whole);
        }
        assert!(!checked.is_good());
        // The next backup makes it good again, if the files still have these contents.
        open(&mut volume).set_aside(&checked).unwrap();
        let (_, newest) = &backups[1];
        let done = back_up(&mut Memory::new(newest.state.clone()), &mut volume, NOW + 3 * DAY).unwrap();
        assert_gives_back(&mut volume, done.name, newest);
        assert_gives_back(&mut volume, backups[1].0, newest);
        let hurt = needs(&mut Memory::new(state.clone()), backups[1].0, piece);
        if hurt.is_empty() {
            // Only the first one had it: the note that was changed. What is left of the
            // piece stays, for whoever wants to look at it.
            assert_eq!(gives_back_without(&mut volume, backups[0].0, &backups[0].1), ["/Home/note.txt"]);
            assert_eq!(open(&mut volume).load_pieces().unwrap().strays.len(), (way < 5) as usize);
            // Until nobody wants it any more.
            open(&mut volume).remove(&[backups[0].0]).unwrap();
            assert_is_tidy(&mut volume, &[backups[1].0, done.name]);
        } else {
            assert_gives_back(&mut volume, backups[0].0, &backups[0].1);
            assert_is_tidy(&mut volume, &[backups[0].0, backups[1].0, done.name]);
        }
    }
}

#[test]
fn a_piece_of_another_length_is_noticed_without_a_check() {
    let (state, backups) = with_two();
    let mut volume = Memory::new(state);
    let path = pieces_with(&volume, |data| data.len() == PIECE).remove(0);
    volume.state.set_data(&path, &[1; PIECE / 2]);
    let (_, newest) = &backups[1];
    let done = back_up(&mut Memory::new(newest.state.clone()), &mut volume, NOW + 3 * DAY).unwrap();
    assert_eq!(done.written, PIECE as u64);
    for (name, source) in &backups {
        assert_gives_back(&mut volume, *name, source);
    }
    assert_is_tidy(&mut volume, &[backups[0].0, backups[1].0, done.name]);
}

#[test]
fn a_piece_that_cannot_be_read_is_damaged_too() {
    let (state, backups) = with_two();
    let mut volume = Memory::new(state);
    let broken = FsError::Disk(BlockError::DeviceError);
    let path = pieces_with(&volume, |data| data == b"short").remove(0);
    volume.unreadable = vec![(path.clone(), broken)];
    let (restored, _) = restore_into(&mut volume, backups[0].0, EVERYTHING, &mut Memory::default(), Answer::Stop);
    assert_eq!(restored.damaged, [("/Home/note.txt".to_string(), Trouble::Unread(broken))]);
    let checked = open(&mut volume).check(&mut |_| true).unwrap();
    assert_eq!((checked.bad_pieces(), &checked.snapshots[0].damaged[..]), (1, &["/Home/note.txt".to_string()][..]));

    // Its whole folder: what can be found in it by name is good.
    let folder = duffos_fs::path::parent(&path).to_string();
    volume.unreadable = vec![(folder, broken)];
    for (name, source) in &backups {
        assert_gives_back(&mut volume, *name, source);
    }
    assert!(open(&mut volume).check(&mut |_| true).unwrap().is_good());
    // But nothing is changed on such a volume.
    let error = back_up(&mut files(), &mut volume, NOW + 3 * DAY).unwrap_err();
    assert!(matches!(error, BackupError::Store(_, error) if error == broken));
    assert_eq!(open(&mut volume).snapshots().unwrap().len(), 2);
}

/// What a list says, read in pieces of some length.
fn reading(list: &[u8], step: usize) -> Reading {
    let mut reading = Reading::new();
    list.chunks(step).for_each(|piece| reading.add(piece));
    reading.finish();
    reading
}

/// Whether everything that was read is something that was written, except that pieces can
/// be missing at the end of a long file.
fn is_part_of(read: &[Thing], written: &[Thing]) -> bool {
    let mut written = written.iter();
    read.iter().all(|thing| {
        written.any(|whole| {
            let is_same = Thing { pieces: whole.pieces.clone(), ..thing.clone() } == *whole;
            is_same && whole.pieces.starts_with(&thing.pieces)
        })
    })
}

#[test]
fn what_is_good_of_a_damaged_list_is_known() {
    let (state, backups) = with_two();
    let list = state.get(&format!("{HERE}/snapshots/{}.txt", backups[0].0)).unwrap().to_vec();
    let whole = reading(&list, 7);
    assert!(whole.whole && whole.lost == 0);
    // Head, end, and a second line for the longest file.
    let lines = list.split_inclusive(|&byte| byte == b'\n').collect::<Vec<_>>();
    assert_eq!(lines.len(), whole.things.len() + 4);

    // Every byte, with a bit turned round.
    let mut lost_more = 0;
    for at in 0..list.len() {
        let mut harmed = list.clone();
        harmed[at] ^= 1 << (at % 8);
        let read = reading(&harmed, 1000);
        assert!(!read.whole, "{at}");
        assert!(is_part_of(&read.things, &whole.things), "{at}");
        // One line is lost, or two if it was the end of the line. A line that goes
        // on with the pieces of another counts as one.
        let hurt = whole.things.iter().filter(|thing| !read.things.contains(thing)).count();
        assert!(hurt <= 2, "{at}: {hurt}");
        lost_more += read.things.iter().any(|thing| thing.path == "/Home/long" && !thing.is_named(PIECE)) as usize;
    }
    assert!(lost_more > 300);

    // The end is missing.
    for length in 0..list.len() {
        let read = reading(&list[..length], 512);
        assert!(!read.whole && is_part_of(&read.things, &whole.things), "{length}");
    }

    // A line is missing, twice there, or in another place.
    for at in 0..lines.len() {
        let mut fewer = lines.clone();
        let line = fewer.remove(at);
        let read = reading(&fewer.concat(), 512);
        assert!(!read.whole && is_part_of(&read.things, &whole.things));
        assert_eq!(read.lost, (at > 0 && at + 1 < lines.len()) as u64, "{at}");
        for other in 0..=fewer.len() {
            let mut moved = fewer.clone();
            moved.insert(other, line);
            let read = reading(&moved.concat(), 512);
            assert!(read.whole == (at == other) && is_part_of(&read.things, &whole.things));
            let mut twice = lines.clone();
            twice.insert(other, line);
            let read = reading(&twice.concat(), 512);
            assert!(!read.whole && is_part_of(&read.things, &whole.things));
        }
    }
    let twice = [&list[..], &list].concat();
    assert!(!reading(&twice, 512).whole);
}

#[test]
fn a_backup_with_a_damaged_list_gives_back_what_it_can() {
    let (state, backups) = with_two();
    let path = format!("{HERE}/snapshots/{}.txt", backups[0].0);
    let mut rng = Rng::new(52);
    for round in 0..200 {
        let harmed = harm(state.get(&path).unwrap(), round % 5, &mut rng);
        if harmed == state.get(&path).unwrap() {
            continue;
        }
        let mut volume = Memory::new(state.clone());
        volume.state.set_data(&path, &harmed);
        gives_back_without(&mut volume, backups[0].0, &backups[0].1);
        assert_gives_back(&mut volume, backups[1].0, &backups[1].1);
        let checked = open(&mut volume).check(&mut |_| true).unwrap();
        assert!(!checked.snapshots[0].whole && !checked.is_good());

        // As long as it is there, no piece is taken away: it may need any of them.
        let before = pieces(&mut volume).all().count();
        let removed = open(&mut volume).remove(&[backups[1].0]).unwrap();
        assert_eq!((removed.pieces, removed.held_back_by), (0, vec![backups[0].0]));
        assert_eq!(pieces(&mut volume).all().count(), before);
        // The next backup is not held up, though.
        let source = &backups[1].1;
        let done = back_up(&mut Memory::new(source.state.clone()), &mut volume, NOW + 3 * DAY).unwrap();
        assert_eq!(done.written, 0);
        // And when the damaged one goes, the others go with it.
        let removed = open(&mut volume).remove(&[backups[0].0]).unwrap();
        assert_eq!((removed.pieces, removed.held_back_by), (1, vec![]));
        assert_gives_back(&mut volume, done.name, source);
        assert_is_tidy(&mut volume, &[done.name]);
    }
}

#[test]
fn a_list_that_cannot_be_read_everywhere_costs_what_stands_there() {
    let mut volume = Memory::default();
    let mut source = files();
    for number in 0..3000 {
        source.put(&format!("/Home/Many/a file with a number, {number}"), format!("{number}").as_bytes(), NOW - 20 * DAY);
    }
    let first = back_up(&mut source, &mut volume, NOW).unwrap().name;
    let second = back_up(&mut source, &mut volume, NOW + 60).unwrap().name;
    let state = volume.state;
    let path = format!("{HERE}/snapshots/{second}.txt");
    let length = state.get(&path).unwrap().len() as u64;
    assert!(length > 400_000);
    let all = open(&mut Memory::new(state.clone())).read(second).unwrap().things.len() as u64;
    let broken = FsError::Disk(BlockError::DeviceError);
    let torn = FsError::Corrupt("cluster chain runs into free space");
    // One bad sector at the beginning, in the middle and at the end, and everything from
    // some place on.
    let holes = [
        (0..512, broken),
        (150_000..150_512, broken),
        (length - 100..length, broken),
        (300_000..length, torn),
        (0..length, torn),
    ];
    for (hole, error) in holes {
        let mut volume = Memory::new(state.clone());
        volume.holes = vec![(path.clone(), hole.clone(), error)];
        let snapshot = open(&mut volume).read(second).unwrap();
        assert!(!snapshot.whole);
        // Of what stands around the hole nothing is lost.
        let lost = all - snapshot.things.len() as u64;
        let around = (hole.end - hole.start + 2 * 4096) / 130 + 1;
        assert!(lost <= around, "{hole:?}: {lost}");
        // Without its head nobody knows that a piece has 1000 bytes here and not 16 MiB,
        // which costs the six files that are longer.
        let missing = gives_back_without(&mut volume, second, &source).len() as u64;
        assert!(missing <= lost + if hole.start == 0 { 6 } else { 0 }, "{hole:?}: {missing} {lost}");
        // The other backup is not harmed, and nothing is held up.
        assert_gives_back(&mut volume, first, &source);
        let checked = open(&mut volume).check(&mut |_| true).unwrap();
        assert_eq!(checked.snapshots.iter().map(|snapshot| snapshot.whole).collect::<Vec<_>>(), [true, false]);
        assert_eq!(open(&mut volume).thin(moment(NOW + DAY)).unwrap(), crate::Removed::default());
        let done = back_up(&mut Memory::new(source.state.clone()), &mut volume, NOW + DAY).unwrap();
        assert_eq!(done.written, 0);
        assert_gives_back(&mut volume, done.name, &source);
        // No piece goes as long as nobody knows what the damaged one needs.
        let removed = open(&mut volume).remove(&[first]).unwrap();
        assert_eq!((removed.names, removed.pieces, removed.held_back_by), (vec![first], 0, vec![second]));
        open(&mut volume).remove(&[second]).unwrap();
        volume.holes.clear();
        assert_is_tidy(&mut volume, &[done.name]);
    }
    // Bad sectors all over it cost what stands in them, however many there are.
    let mut volume = Memory::new(state.clone());
    volume.holes = (0..40).map(|number| (path.clone(), number * 10_000 + 5000..number * 10_000 + 5512, broken)).collect();
    let snapshot = open(&mut volume).read(second).unwrap();
    assert!(all - snapshot.things.len() as u64 <= 40 * ((2 * 4096) / 130 + 1));
    assert_eq!(snapshot.things.last(), open(&mut Memory::new(state.clone())).read(second).unwrap().things.last());
    // A disk that is not there any more is another thing.
    let mut volume = Memory::new(state);
    volume.holes = vec![(path.clone(), 150_000..150_512, FsError::Disk(BlockError::Removed))];
    assert!(matches!(open(&mut volume).read(second), Err(BackupError::Store(_, FsError::Disk(BlockError::Removed)))));
}

#[test]
fn a_list_that_was_cut_off_and_cannot_be_read_does_not_stop_the_next_backup() {
    let (state, backups) = with_two();
    let mut volume = Memory::new(state);
    let (_, newest) = &backups[1];
    let list = volume.get(&format!("{HERE}/snapshots/{}.txt", backups[1].0)).unwrap().to_vec();
    let cut_off = format!("{HERE}/snapshots/{}.txt.new", Name { made: moment(NOW + 2 * DAY), number: 1 });
    volume.put(&cut_off, &list[..list.len() - 10], NOW);
    volume.put(&format!("{HERE}/unfinished"), b"", NOW);
    volume.unreadable = vec![(cut_off, FsError::Corrupt("cluster chain runs into free space"))];
    let done = back_up(&mut Memory::new(newest.state.clone()), &mut volume, NOW + 3 * DAY).unwrap();
    assert_is_tidy(&mut volume, &[backups[0].0, backups[1].0, done.name]);
}

#[test]
fn a_piece_that_is_good_after_all_is_not_set_aside() {
    let (state, backups) = with_two();
    let mut volume = Memory::new(state);
    let path = pieces_with(&volume, |data| data == b"short").remove(0);
    // A disk that is slow once, while it is checked.
    volume.unreadable = vec![(path.clone(), FsError::Disk(BlockError::Timeout))];
    let checked = open(&mut volume).check(&mut |_| true).unwrap();
    assert_eq!(checked.bad_pieces(), 1);
    volume.unreadable.clear();
    open(&mut volume).set_aside(&checked).unwrap();
    assert_gives_back(&mut volume, backups[0].0, &backups[0].1);
    // One that was damaged and has been written again since.
    let whole = volume.get(&path).unwrap().to_vec();
    volume.state.set_data(&path, b"sh");
    let checked = open(&mut volume).check(&mut |_| true).unwrap();
    assert_eq!(checked.bad_pieces(), 1);
    back_up(&mut Memory::new(backups[0].1.state.clone()), &mut volume, NOW + 3 * DAY).unwrap();
    open(&mut volume).set_aside(&checked).unwrap();
    assert_eq!(volume.get(&path), Some(&whole[..]));
    // One that is damaged goes, and a disk that is gone is no reason to touch anything.
    volume.state.set_data(&path, b"shorT");
    let checked = open(&mut volume).check(&mut |_| true).unwrap();
    let changes = volume.changes();
    volume.unreadable = vec![(path.clone(), FsError::Disk(BlockError::Removed))];
    assert!(open(&mut volume).set_aside(&checked).is_err());
    assert_eq!(volume.changes(), changes);
    volume.unreadable.clear();
    open(&mut volume).set_aside(&checked).unwrap();
    assert_eq!((volume.get(&path), volume.get(&format!("{path}.bad"))), (None, Some(&b"shorT"[..])));
}

#[test]
fn whatever_stands_behind_the_end_of_a_list_does_not_belong_to_it() {
    let (state, backups) = with_two();
    let list = state.get(&format!("{HERE}/snapshots/{}.txt", backups[0].0)).unwrap();
    assert!(reading(list, 4096).whole);
    for behind in [1, 100, crate::lines::MAX_LINE_BYTES, crate::lines::MAX_LINE_BYTES + 1, 200_000] {
        for end in [&b""[..], b"\n"] {
            let longer = [list, &vec![b'x'; behind][..], end].concat();
            assert!(!reading(&longer, 4096).whole, "{behind} {end:?}");
        }
    }
}

#[test]
fn a_backup_of_a_later_duffos_is_left_alone() {
    let (state, backups) = with_two();
    let mut volume = Memory::new(state);
    let path = format!("{HERE}/snapshots/{}.txt", backups[0].0);
    let list = String::from_utf8(volume.get(&path).unwrap().to_vec()).unwrap();
    volume.state.set_data(&path, list.replacen("DuffOS backup 1", "DuffOS backup 2", 1).as_bytes());
    let snapshot = open(&mut volume).read(backups[0].0).unwrap();
    assert!(snapshot.is_later && !snapshot.whole && snapshot.things.is_empty());
    let checked = open(&mut volume).check(&mut |_| true).unwrap();
    assert!(checked.snapshots[0].is_later && !checked.snapshots[1].is_later);
    // Also when it is so old that one of ours would go: both are of one week, and there is
    // a later one.
    back_up(&mut files(), &mut volume, NOW + 40 * DAY).unwrap();
    let thinned = open(&mut volume).thin(moment(NOW + 40 * DAY)).unwrap();
    assert_eq!(thinned.names, []);
    let removed = open(&mut volume).remove(&[backups[1].0]).unwrap();
    assert_eq!((removed.pieces, removed.held_back_by), (0, vec![backups[0].0]));
}

/// A list of these lines, each with a checksum that is right.
fn list_of(lines: &[String]) -> Vec<u8> {
    let mut list = b"DuffOS backup 1\n".to_vec();
    for (number, line) in (1..).zip(lines) {
        let numbered = format!(" {number} {line}");
        let mut crc = Crc32::new();
        crc.add(numbered.as_bytes());
        list.extend_from_slice(format!("{:08x}{numbered}\n", crc.value()).as_bytes());
    }
    list
}

#[test]
fn a_list_that_somebody_made_up_leads_nowhere() {
    let sum = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    let made = "made 2026-12-23T04:26:40 pieces 1000";
    let ways = [
        "../outside".into(),
        "/Home/../../outside".into(),
        "/Home//twice".into(),
        "/Home/./here".into(),
        "/".into(),
        "".into(),
        "Home/relative".into(),
        "/Home/\\{2f}..\\{2f}..\\{2f}x".into(),
        "/Home/\\{110000}".into(),
        "/Home/\\{}".into(),
        "/Home/\\".into(),
        "/Home/\\{41".into(),
        "/".to_string() + &"x/".repeat(40_000),
    ];
    for path in &ways {
        for line in [format!("file 5 - - {sum} {path}"), format!("folder - - {path}"), format!("unread {path}")] {
            let read = reading(&list_of(&[made.into(), line]), 4096);
            assert_eq!(read.things, [], "{path:.40}");
        }
    }
    let odd = [
        format!("file 18446744073709551616 - - {sum} /a"),
        format!("file -5 - - {sum} /a"),
        "file 5 - - 2cf2 /a".into(),
        format!("file 5 - - {sum}, /a"),
        format!("file 5 - - {} /a", sum.to_uppercase()),
        format!("file 5 2026-13-01T00:00:00 - {sum} /a"),
        format!("file 5 2026-02-30T00:00:00 - {sum} /a"),
        format!("file 5 2026-02-20 - {sum} /a"),
        format!("file 5 - 1 {sum} /a"),
        format!("file 5 - 1:70000 {sum} /a"),
        "file 5 - -".into(),
        "file".into(),
        "folder - -".into(),
        "unread".into(),
        "wish 5 - - /a".into(),
        "".into(),
    ];
    for line in &odd {
        let read = reading(&list_of(&[made.into(), line.clone()]), 4096);
        assert_eq!((read.things, read.lost), (vec![], 1), "{line}");
    }
    // Numbers of pieces that do not fit, and lines `more` that belong to nothing.
    for lines in [
        vec![format!("file 5000 - - {sum} /a")],
        vec![format!("file 18446744073709551615 - - {sum} /a")],
        vec![format!("file 5 - - {sum},{sum} /a")],
        vec!["file 5 - - - /a".into()],
        vec!["file 5 - - - /a".into(), format!("more 1 {sum}")],
        vec!["file 5 - - - /a".into(), "folder - - /b".into(), format!("more 0 {sum}")],
        vec![format!("more 0 {sum}"), "file 5 - - - /a".into()],
        vec!["file 5 - - - /a".into(), "more 0 ".into(), format!("more 0 {sum}")],
    ] {
        let list = list_of(&[&[made.to_string()], &lines[..]].concat());
        let mut volume = Memory::default();
        back_up(&mut files(), &mut volume, NOW).unwrap();
        let name = open(&mut volume).snapshots().unwrap()[0];
        volume.put(&format!("{HERE}/snapshots/{name}.txt"), &list, NOW);
        let mut there = Memory::default();
        let (restored, result) = restore_into(&mut volume, name, EVERYTHING, &mut there, Answer::Replace);
        assert_eq!((result, restored.damaged), (Ok(()), vec![("/a".to_string(), Trouble::Unnamed)]), "{lines:?}");
        assert_eq!(there.get("/a"), None);
        assert_eq!(open(&mut volume).check(&mut |_| true).unwrap().snapshots[0].damaged, ["/a"]);
    }
    // One piece that is good, but not as long as the list says it is.
    let mut volume = Memory::default();
    volume.put(&format!("{HERE}/objects/2c/{sum}"), b"hello", NOW);
    let name = Name { made: moment(NOW), number: 1 };
    for bytes in [4, 6, 1000] {
        let list = list_of(&[made.into(), format!("file {bytes} - - {sum} /a"), format!("extra {bytes} {sum} b")]);
        volume.put(&format!("{HERE}/snapshots/{name}.txt"), &list, NOW);
        let mut there = Memory::default();
        let (restored, _) = restore_into(&mut volume, name, EVERYTHING, &mut there, Answer::Stop);
        assert_eq!((restored.damaged, there.paths()), (vec![("/a".to_string(), Trouble::Unnamed)], vec![]));
        let mut store = open(&mut volume);
        let snapshot = store.read(name).unwrap();
        let contents = store.contents(snapshot.get("b").unwrap());
        assert!(matches!(contents, Err(Trouble::Unnamed | Trouble::Damaged)), "{contents:?}");
    }
}

#[test]
fn pieces_do_not_go_to_the_wrong_file() {
    let file = |path: &str, pieces: u8| Thing {
        kind: Kind::File,
        path: path.into(),
        bytes: pieces as u64 * PIECE as u64,
        modified: None,
        access: None,
        pieces: (0..pieces).map(|piece| [piece; 32]).collect(),
    };
    // The first has as many pieces as there are in a line, so what goes on with the
    // second would fit behind it.
    let things = [file("/a", 64), file("/b", 65), file("/c", 1)];
    let mut lines = Lines::new(moment(NOW), PIECE);
    things.iter().for_each(|thing| lines.thing(thing));
    lines.end();
    let mut lines: Vec<&[u8]> = lines.text.split_inclusive(|&byte| byte == b'\n').collect();
    assert_eq!(reading(&lines.concat(), 100).things, things);
    lines.remove(3);
    let read = reading(&lines.concat(), 100);
    assert_eq!((read.things, read.lost), (vec![file("/a", 64), file("/c", 1)], 1));
}

#[test]
fn a_list_cannot_take_all_the_memory() {
    let lines: Vec<String> = (0..1000).map(|number| format!("folder - - /{number}")).collect();
    let list = list_of(&lines);
    let mut read = Reading::new();
    read.memory = 100 * 300;
    read.add(&list);
    read.finish();
    assert_eq!((read.things.len() as u64 + read.lost, read.whole), (1000, false));
    assert!((100..115).contains(&read.things.len()), "{}", read.things.len());
}

#[test]
fn a_head_that_makes_no_sense_is_not_believed() {
    let line = "folder - - /a".to_string();
    let time = "2026-12-23T04:26:40";
    let heads = [format!("{time} pieces 0"), format!("{time} pieces 99999999999"), format!("{time} pieces x"), "now".into(), "".into()];
    for head in heads.map(|head| format!("made {head}")) {
        let read = reading(&list_of(&[head.clone(), line.clone()]), 100);
        assert_eq!((read.made, read.piece_bytes, read.things.len()), (None, crate::PIECE_BYTES, 1), "{head}");
    }
    let read = reading(&list_of(&["made 2026-12-23T04:26:40 pieces 77".into(), line]), 100);
    assert_eq!((read.made, read.piece_bytes), (Some(moment(NOW)), 77));
}

#[test]
fn no_line_is_too_much() {
    let sum = "a".repeat(64);
    let line = |path: &str| format!("file 5 - - {sum} {path}");
    // As long as one can be, and one more.
    let long = |bytes: usize| "/".to_string() + &"x".repeat(bytes - 1);
    let taken = "12345678 2 ".len() + line("").len();
    let most = crate::lines::MAX_LINE_BYTES - taken;
    for (bytes, is_read) in [(most, true), (most + 1, false), (most * 3, false)] {
        for step in [1 << 20, 4096, 77] {
            let lines = ["made 2026-12-23T04:26:40 pieces 77".into(), line(&long(bytes)), "folder - - /b".into()];
            let read = reading(&list_of(&lines), step);
            assert_eq!((read.things.len(), read.lost), (1 + is_read as usize, !is_read as u64), "{bytes} {step}");
        }
    }
}

#[test]
fn whatever_is_in_a_list_or_in_the_folder_nothing_breaks() {
    let (state, backups) = with_two();
    let list = state.get(&format!("{HERE}/snapshots/{}.txt", backups[0].0)).unwrap().to_vec();
    let words: Vec<String> = String::from_utf8(list.clone()).unwrap().split_whitespace().skip(3).map(String::from).collect();
    let mut rng = Rng::new(53);
    for round in 0..600 {
        let mut volume = Memory::new(state.clone());
        let harmed = if round % 2 == 0 {
            // Words of a list in any order, with checksums that are right.
            let lines: Vec<String> = (0..20)
                .map(|number| {
                    let kinds = ["file", "folder", "extra", "torn", "unread", "more", "end", "made"];
                    let first = "made 2026-12-23T04:26:40 pieces 1000";
                    let mut line = String::from(if number == 0 { first } else { kinds[rng.below(8)] });
                    for _ in 0..rng.below(7) {
                        let word = if rng.below(4) == 0 { "-" } else { &words[rng.below(words.len())] };
                        line += &format!(" {word}");
                    }
                    line
                })
                .collect();
            list_of(&lines)
        } else {
            let mut harmed = list.clone();
            for _ in 0..=rng.below(20) {
                harmed = harm(&harmed, rng.below(3), &mut rng);
                harmed.push(b'\n');
            }
            harmed
        };
        volume.state.set_data(&format!("{HERE}/snapshots/{}.txt", backups[0].0), &harmed);
        let mut there = Memory::default();
        let (_, result) = restore_into(&mut volume, backups[0].0, EVERYTHING, &mut there, Answer::KeepBoth);
        assert_eq!(result, Ok(()));
        open(&mut volume).check(&mut |_| true).unwrap();
        open(&mut volume).thin(moment(NOW + 400 * DAY)).unwrap();
    }
}

#[test]
fn what_is_not_ours_stays() {
    let (state, backups) = with_two();
    let mut volume = Memory::new(state);
    let sum = "0123456789abcdef".repeat(4);
    let strangers = [
        format!("{HERE}/read me.txt"),
        format!("{HERE}/objects/notes.txt"),
        format!("{HERE}/objects/zz/{sum}"),
        format!("{HERE}/objects/01/{sum}.txt"),
        // In the wrong folder nobody would look for it.
        format!("{HERE}/objects/02/{sum}"),
        format!("{HERE}/objects/01/{}", sum.to_uppercase()),
        format!("{HERE}/snapshots/last week.txt"),
        format!("{HERE}/snapshots/2026-02-30 00.00.00.txt"),
        format!("{HERE}/snapshots/2026-12-01 1.2.3.txt"),
        format!("{HERE}/snapshots/2026-12-01 00.00.00 (1).txt"),
        "/DuffOS Backup/laptop/objects/01/".to_string() + &sum,
    ];
    for path in &strangers {
        volume.put(path, b"mine", NOW);
    }
    // Two that could be, and that nobody names.
    let part = format!("{HERE}/objects/01/{sum}.part");
    volume.put(&part, b"half", NOW);
    volume.put(&format!("{HERE}/objects/01/{sum}.gz"), b"nobody's", NOW);
    let mut store = open(&mut volume);
    assert_eq!(store.snapshots().unwrap(), [backups[0].0, backups[1].0]);
    let removed = store.remove(&[backups[0].0]).unwrap();
    assert_eq!((removed.pieces, removed.bytes), (2, 13));
    let done = back_up(&mut files(), &mut volume, NOW + 5 * DAY).unwrap();
    open(&mut volume).remove(&[backups[1].0]).unwrap();
    for path in &strangers {
        assert_eq!(volume.get(path), Some(&b"mine"[..]), "{path}");
        volume.state.delete(path);
    }
    assert_eq!(volume.get(&part), None);
    volume.state.delete(&format!("{HERE}/objects/zz"));
    assert_is_tidy(&mut volume, &[done.name]);
}

#[test]
fn a_file_that_was_changed_in_the_backup_is_not_put_back() {
    // Whole and packed anew, but with other contents.
    let (state, backups) = with_two();
    let mut volume = Memory::new(state);
    let path = volume.paths().into_iter().find(|path| path.ends_with(".gz")).unwrap();
    let other = volume.paths().into_iter().filter(|path| path.ends_with(".gz")).nth(1).unwrap();
    let data = volume.get(&other).unwrap().to_vec();
    volume.state.set_data(&path, &data);
    let hurt = needs(&mut Memory::new(volume.state.clone()), backups[0].0, path.rsplit('/').next().unwrap());
    assert_eq!(gives_back_without(&mut volume, backups[0].0, &backups[0].1), hurt);
}

#[test]
fn an_unread_file_is_not_restored_as_an_empty_one() {
    let mut volume = Memory::default();
    let mut source = files();
    source.unreadable = vec![("/Home/note.txt".into(), FsError::NotFound), ("/Home/empty".into(), FsError::Disk(BlockError::Timeout))];
    // One that is empty is never read, so nobody notices.
    let name = back_up(&mut source, &mut volume, NOW).unwrap().name;
    let snapshot = open(&mut volume).read(name).unwrap();
    assert_eq!(snapshot.get("/Home/empty").map(|thing| thing.kind), Some(Kind::File));
    source.unreadable = vec![("/Home/note.txt".into(), FsError::Disk(BlockError::Timeout))];
    let name = back_up(&mut source, &mut volume, NOW + DAY).unwrap().name;
    let mut there = Memory::default();
    let (restored, _) = restore_into(&mut volume, name, EVERYTHING, &mut there, Answer::Stop);
    assert_eq!((restored.files, there.get("/Home/note.txt")), (9, None));
}
