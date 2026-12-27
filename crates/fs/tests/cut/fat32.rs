//! What FAT32 promises about a power cut, tried with [`super::cut`].
//!
//! With a disk that keeps the order in which it is told things, the promise is
//! the one in the documentation of the driver: after the check everything is as
//! it was, but for the one thing that was being changed. With a disk that
//! brings its cache to the medium in any order there is no such promise until
//! the next sync: a folder may lead to clusters that were never written. What
//! holds even then is that the volume says so, that what was synced or settled
//! is there as long as nothing is changed after it, and that the driver ends
//! with an error at the worst.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use duffos_fs::fat32::Fat32;
use duffos_fs::FileSystem;

use super::cut::disk::{Contents, CutDisk, Order};
use super::cut::model::{Node, Tree, difference, try_driver_tree};
use super::cut::story::{Step, random_story};
use super::cut::{Moment, Rng, Session, Start, restart};
use super::{Strictness, check, exercise, format_small, running_clock};

/// Sectors of the volumes, which are clusters as well. Few, for there are
/// many of these volumes.
const SECTORS: usize = 700;

/// Starts a volume that no more than a power cut has happened to: none of its
/// second copies is needed.
fn start(disk: CutDisk) -> Result<Box<dyn FileSystem>, String> {
    match start_damaged(disk)? {
        (volume, 0) => Ok(volume),
        _ => Err("the volume is said to be damaged".into()),
    }
}

/// Opens a volume and checks it if that is due, as the system does when it
/// starts. The volume is settled then, which the system does half a minute
/// later. Also returns how often a second copy was put in the place of a
/// damaged first one.
pub fn start_damaged(disk: CutDisk) -> Result<(Box<dyn FileSystem>, usize), String> {
    let (mut volume, rescue) = Fat32::open(disk, running_clock).map_err(|error| format!("open: {error}"))?;
    let mut rescues = Vec::from_iter(rescue);
    if volume.was_dirty() {
        let report = volume.check().map_err(|error| format!("check: {error}"))?;
        rescues.extend(report.rescue);
        if let Some(damage) = report.damage {
            return Err(format!("the check found damage: {damage}"));
        }
        volume.settle().map_err(|error| format!("settle: {error}"))?;
    }
    if let Some(error) = rescues.iter().find_map(|rescue| rescue.not_put_back) {
        return Err(format!("a copy was not put back: {error}"));
    }
    let count = rescues.iter().map(|rescue| usize::from(rescue.boot_sector) + usize::from(rescue.fat)).sum();
    Ok((Box::new(volume), count))
}

/// Whether the trees are the same but for these paths.
fn same_but_for(expected: &Tree, found: &Tree, paths: &[&str]) -> bool {
    let without = |tree: &Tree| {
        let mut tree = tree.clone();
        paths.iter().for_each(|path| drop(tree.remove(&path.to_lowercase())));
        tree
    };
    without(expected) == without(found)
}

fn file<'a>(tree: &'a Tree, path: &str) -> Option<&'a [u8]> {
    match tree.get(&path.to_lowercase()) {
        Some((_, Node::File(contents))) => Some(contents),
        _ => None,
    }
}

/// Whether the volume may hold `found` when `step` was cut short in the
/// middle, `before` and `after` being what it held before and was to hold
/// after it.
fn may_be_in_the_middle(step: &Step, before: &Tree, after: &Tree, found: &Tree) -> bool {
    match step {
        // Nothing yet, nothing any more, or a part of the new contents.
        Step::Write(path, _) | Step::Append(path, _) => {
            let (old, new) = (file(before, path), file(after, path).unwrap_or_default());
            same_but_for(before, found, &[path])
                && file(found, path).is_some_and(|contents| {
                    contents.is_empty() || new.starts_with(contents) && contents.len() >= old.map_or(0, <[u8]>::len)
                })
        }
        // Of each sector the old bytes or the new ones.
        Step::Overwrite(path, ..) => {
            let (Some(old), Some(new), Some(found_there)) = (file(before, path), file(after, path), file(found, path)) else {
                return false;
            };
            same_but_for(before, found, &[path])
                && old.len() == found_there.len()
                && (0..old.len()).step_by(512).all(|at| {
                    let sector = at..(at + 512).min(old.len());
                    found_there[sector.clone()] == old[sector.clone()] || found_there[sector.clone()] == new[sector]
                })
        }
        // The same as far as the file went, and what is behind that is there with the new
        // length or not at all.
        Step::WriteAt(path, ..) => {
            let (Some(old), Some(new), Some(found_there)) = (file(before, path), file(after, path), file(found, path)) else {
                return false;
            };
            let both = old.len().min(new.len());
            same_but_for(before, found, &[path])
                && (found_there.len() == old.len() || found_there.len() == new.len() && found_there[both..] == new[both..])
                && (0..both).step_by(512).all(|at| {
                    let sector = at..(at + 512).min(both);
                    found_there[sector.clone()] == old[sector.clone()] || found_there[sector.clone()] == new[sector]
                })
        }
        // What was moved has both names until the check, which takes one away.
        // That leaves what was before or what was to be, but for a file without
        // contents: nothing shows that its two names are one, and it keeps
        // both.
        Step::Rename(from, to) | Step::Replace(from, to) => {
            let new = file(before, from);
            same_but_for(before, found, &[from, to])
                && new == Some(&[])
                && file(found, from) == new
                && file(found, to) == new
        }
        // These happen or they do not.
        Step::CreateDir(_) | Step::Remove(_) | Step::SetLen(..) | Step::Sync | Step::Settle => false,
    }
}

/// The promise for a disk that keeps the order.
fn as_promised(moment: &Moment<'_>, left: &Contents, again: usize) -> Result<(), String> {
    as_promised_after(start, moment, left, again)
}

/// The same with another way to start.
fn as_promised_after(start: Start, moment: &Moment<'_>, left: &Contents, again: usize) -> Result<(), String> {
    restart(start, left, Order::Kept, again, &mut |volume, medium| {
        let found = try_driver_tree(volume).map_err(|error| error.to_string())?;
        let before = moment.before();
        let good = found == *before
            || !moment.is_between()
                && moment
                    .step()
                    .zip(moment.after())
                    .is_some_and(|(step, after)| found == *after || may_be_in_the_middle(step, before, after, &found));
        if !good {
            return Err(difference(before, &found));
        }
        check(&medium.image(), Strictness::Clean);
        Ok(())
    })
}

/// What holds for any disk. Counts the volumes that turned out to be damaged.
fn said_to_be_damaged(moment: &Moment<'_>, left: &Contents, damaged: &mut usize) -> Result<(), String> {
    let is = |expected: &Tree, volume: &mut dyn FileSystem| match try_driver_tree(volume) {
        Ok(found) if found == *expected => Ok(()),
        Ok(found) => Err(difference(expected, &found)),
        Err(error) => Err(error.to_string()),
    };
    let marked = left.sector(0)[0x41] & 1 != 0;
    if !marked {
        // Nobody would look at it, so it has to be right: as it was settled
        // last, or as it is being settled now.
        let settled = &moment.since(|step| matches!(step, Step::Settle))[0];
        let expected = if matches!(moment.step(), Some(Step::Settle)) { moment.before() } else { settled };
        let mut volume = Fat32::mount(CutDisk::new(left.clone()), running_clock)
            .map_err(|error| format!("not marked, and it cannot be mounted: {error}"))?;
        is(expected, &mut volume).map_err(|error| format!("not marked, and {error}"))?;
        check(&left.image(), Strictness::Clean);
        return Ok(());
    }
    let is_right_after = |last| moment.is_between() && moment.since(last).len() == 1;
    if is_right_after(|step| matches!(step, Step::Settle)) {
        return Err("it is marked, though it was settled".into());
    }
    if is_right_after(|step| matches!(step, Step::Sync | Step::Settle)) {
        let mut volume = start(CutDisk::new(left.clone()))?;
        return is(moment.before(), &mut *volume);
    }
    if let Ok((mut volume, _)) = Fat32::open(CutDisk::new(left.clone()), running_clock) {
        *damaged += usize::from(exercise(&mut volume));
    } else {
        *damaged += 1;
    }
    Ok(())
}

/// The volume the stories begin with: files, one of them in many pieces, and a
/// folder whose only cluster is nearly full.
pub fn volume_with_a_history() -> Vec<u8> {
    let mut dice = Rng::new(1);
    let mut history = vec![
        Step::Write("/hello.txt".into(), dice.bytes(900)),
        Step::Write("/doomed.bin".into(), dice.bytes(9000)),
        Step::CreateDir("/dir".into()),
        Step::CreateDir("/dir/sub".into()),
        Step::Write("/dir/sub/deep.txt".into(), dice.bytes(1200)),
        Step::CreateDir("/crowd".into()),
    ];
    history.extend((0..13).map(|index| Step::Write(format!("/crowd/{index}"), b"c".to_vec())));
    for _ in 0..6 {
        history.push(Step::Append("/pieces.bin".into(), dice.bytes(600)));
        history.push(Step::Append("/gap.bin".into(), dice.bytes(600)));
    }
    history.push(Step::Remove("/gap.bin".into()));
    let mut volume = Fat32::mount(CutDisk::new(Contents::new(format_small(SECTORS))), running_clock).unwrap();
    history.iter().for_each(|step| step.take(&mut volume).unwrap());
    volume.unmount().unwrap();
    volume.into_device().contents().image()
}

/// A story in which everything the driver does happens at least once.
fn story() -> Vec<Step> {
    let mut dice = Rng::new(2);
    let long = "a name that is long enough to make the folder grow.txt";
    vec![
        Step::Write("/new.txt".into(), dice.bytes(300)),
        Step::Write("/big.bin".into(), dice.bytes(20_000)),
        Step::Sync,
        Step::Append("/big.bin".into(), dice.bytes(9000)),
        Step::Append("/hello.txt".into(), dice.bytes(700)),
        Step::CreateDir("/new folder".into()),
        Step::Write(format!("/new folder/{long}"), dice.bytes(2000)),
        Step::Settle,
        Step::Write("/big.bin".into(), dice.bytes(6000)),
        Step::Rename("/dir/sub".into(), "/new folder/Sub of dir".into()),
        Step::Write(format!("/crowd/{long}"), dice.bytes(100)),
        Step::Sync,
        Step::Remove("/doomed.bin".into()),
        Step::Rename(format!("/new folder/{long}"), format!("/dir/another {long}")),
        Step::Replace("/new.txt".into(), "/hello.txt".into()),
        Step::Replace(format!("/dir/another {long}"), "/pieces.bin".into()),
        Step::Settle,
        Step::Replace(format!("/crowd/{long}"), "/dir/free".into()),
        Step::Rename("/new folder/Sub of dir".into(), "/new folder/SUB OF DIR".into()),
        Step::Remove("/new folder/Sub of dir/deep.txt".into()),
        Step::Remove("/new folder/Sub of dir".into()),
        Step::Write("/hello.txt".into(), Vec::new()),
        Step::Sync,
    ]
}

/// One about files that are changed in the middle and get other lengths.
fn story_of_lengths() -> Vec<Step> {
    let mut dice = Rng::new(5);
    vec![
        // Within the file, and across several of its pieces.
        Step::WriteAt("/doomed.bin".into(), 100, dice.bytes(50)),
        Step::WriteAt("/pieces.bin".into(), 500, dice.bytes(2000)),
        // Across the end, right behind it, and behind a gap.
        Step::WriteAt("/hello.txt".into(), 700, dice.bytes(900)),
        Step::WriteAt("/hello.txt".into(), 1600, dice.bytes(300)),
        Step::Sync,
        Step::WriteAt("/hello.txt".into(), 5000, dice.bytes(700)),
        // Within a cluster, at the end of one, and to nothing.
        Step::SetLen("/doomed.bin".into(), 4000),
        Step::SetLen("/doomed.bin".into(), 3800),
        Step::SetLen("/doomed.bin".into(), 2048),
        Step::Settle,
        // What was cut off does not come back.
        Step::SetLen("/doomed.bin".into(), 5000),
        Step::SetLen("/pieces.bin".into(), 0),
        Step::SetLen("/pieces.bin".into(), 2500),
        Step::SetLen("/hello.txt".into(), 1000),
        Step::Sync,
        Step::Append("/hello.txt".into(), dice.bytes(1500)),
        Step::SetLen("/crowd/3".into(), 1200),
        Step::WriteAt("/crowd/4".into(), 0, dice.bytes(600)),
    ]
}

fn session(steps: Vec<Step>) -> Session {
    Session::record(volume_with_a_history(), start, steps)
}

/// Stories nobody thought of.
fn more_sessions(from: u64, count: u64) -> impl Iterator<Item = Session> {
    (from..from + count).map(|number| {
        let image = volume_with_a_history();
        let mut volume = Fat32::mount(CutDisk::new(Contents::new(image.clone())), running_clock).unwrap();
        let tree = try_driver_tree(&mut volume).unwrap();
        Session::record(image, start, random_story(&mut Rng::new(number), &tree, 12))
    })
}

#[test]
fn a_power_cut_at_any_moment_takes_only_what_was_being_changed() {
    let mut steps = story();
    let mut dice = Rng::new(3);
    // Changed in place, which the volume is not marked for.
    steps.push(Step::Settle);
    steps.push(Step::Overwrite("/big.bin".into(), 700, dice.bytes(3000)));
    // The start after the cut is cut short as well, and the one after that.
    session(steps).each_cut(Order::Kept, &mut |moment, left| as_promised(moment, &left, 3)).unwrap();
    for (number, session) in more_sessions(100, 40).enumerate() {
        session
            .each_cut(Order::Kept, &mut |moment, left| as_promised(moment, &left, 1))
            .unwrap_or_else(|error| panic!("story {number}: {error}"));
    }
}

#[test]
fn a_power_cut_while_a_file_gets_another_length() {
    session(story_of_lengths()).each_cut(Order::Kept, &mut |moment, left| as_promised(moment, &left, 2)).unwrap();
    let mut damaged = 0;
    session(story_of_lengths())
        .each_cut(Order::Any, &mut |moment, left| said_to_be_damaged(moment, &left, &mut damaged))
        .unwrap();
}

/// Starts a volume of which a second copy may be needed.
pub fn start_with_second_copies(disk: CutDisk) -> Result<Box<dyn FileSystem>, String> {
    start_damaged(disk).map(|(volume, _)| volume)
}

#[test]
fn a_sector_that_was_being_written_when_the_power_went_may_be_lost() {
    // Most disks write a sector as a whole or not at all, and some destroy it.
    // Where there are two of it, that does no harm.
    let image = volume_with_a_history();
    let number = |at: usize| u32::from_le_bytes(image[at..at + 4].try_into().unwrap()) as u64;
    let fats = 32..32 + 2 * number(36);
    let (mut boot, mut tables, mut needed, mut refused) = (0, 0, 0, 0);
    for session in std::iter::once(session(story())).chain(more_sessions(300, 25)) {
        session
            .each_cut(Order::Kept, &mut |moment, mut left| {
                let Some((lba, _)) = moment.being_written().filter(|&(lba, _)| lba == 0 || fats.contains(&lba)) else {
                    return Ok(());
                };
                *if lba == 0 { &mut boot } else { &mut tables } += 1;
                left.write(lba, &Rng::new(moment.cut.told as u64).bytes(512));
                match start_damaged(CutDisk::new(left.clone())) {
                    Ok((_, rescued)) => needed += rescued,
                    // The entry of a file that is made shorter is changed first. The other
                    // FAT has a chain that is longer than the file then, as one that nobody
                    // has kept has it, and is not believed without being asked for it.
                    Err(_) if matches!(moment.step(), Some(Step::SetLen(..))) => {
                        refused += 1;
                        return Ok(());
                    }
                    Err(error) => return Err(error),
                }
                as_promised_after(start_with_second_copies, moment, &left, 0)
            })
            .unwrap();
    }
    assert!(boot > 50 && tables > 400 && needed > 200, "{boot}, {tables}, {needed}");
    assert!(refused < 40, "{refused}");
}

#[test]
fn a_disk_that_reorders_its_writes_leaves_a_volume_that_says_so() {
    let mut damaged = 0;
    session(story()).each_cut(Order::Any, &mut |moment, left| said_to_be_damaged(moment, &left, &mut damaged)).unwrap();
    for (number, session) in more_sessions(200, 10).enumerate() {
        session
            .each_cut(Order::Any, &mut |moment, left| said_to_be_damaged(moment, &left, &mut damaged))
            .unwrap_or_else(|error| panic!("story {number}: {error}"));
    }
    // This is what the order is for: without it, FAT32 is damaged now and then.
    assert!(damaged > 100, "only {damaged} damaged volumes: the disk did not reorder enough");
}

/// Whether something is found to be wrong with a session that was made wrong.
fn is_wrong(
    session: &Session,
    order: Order,
    look: &mut dyn FnMut(&Moment<'_>, Contents) -> Result<(), String>,
) -> bool {
    // What such a session leaves can be damaged in ways that the helpers of
    // these tests do not expect: a panic of theirs counts as well.
    catch_unwind(AssertUnwindSafe(|| session.each_cut(order, look))).map_or(true, |found| found.is_err())
}

/// What holds for whoever reads a volume without checking it first, as the firmware does
/// that starts the boot manager: while a file takes the name of another one, there is the
/// old one under that name or the new one, and it is whole.
fn whole_without_a_check(moment: &Moment<'_>, left: &Contents) -> Result<(), String> {
    let (Some(Step::Replace(_, path)), Some(after)) = (moment.step(), moment.after()) else {
        return Ok(());
    };
    if file(moment.before(), path).is_none() {
        // The name is a new one, and nobody can have relied on it.
        return Ok(());
    }
    let mut volume = Fat32::mount(CutDisk::new(left.clone()), running_clock).map_err(|error| error.to_string())?;
    let mut contents = vec![0; volume.metadata(path).map_err(|error| format!("{path}: {error}"))?.size as usize];
    let read = volume.read_at(path, 0, &mut contents).map_err(|error| format!("{path}: {error}"))?;
    contents.truncate(read);
    let is_one = [moment.before(), after].into_iter().any(|tree| file(tree, path) == Some(&contents[..]));
    is_one.then_some(()).ok_or_else(|| format!("{path} holds something else"))
}

/// What holds on any disk for what gets another name: all of it is there under one of the
/// two, if it was there before. That is so in the steps of [`story`]. With the last write
/// of such a step it is not over: what the disk has made of it is seen after that.
fn moved_and_not_lost(moment: &Moment<'_>, left: &Contents) -> Result<(), String> {
    let going_on = moment.step().map(|step| (step, moment.before()));
    let session = moment.session;
    let just_over = moment.done.checked_sub(1).filter(|_| moment.is_between());
    for (step, before) in going_on.into_iter().chain(just_over.map(|step| (&session.steps[step], &session.trees[step]))) {
        let (Step::Rename(from, to) | Step::Replace(from, to)) = step else {
            continue;
        };
        let mut volume = Fat32::mount(CutDisk::new(left.clone()), running_clock).map_err(|error| error.to_string())?;
        if ![from, to].iter().any(|name| is_all_there(&mut volume, name, before, from)) {
            return Err(format!("{from} is not there, and not at {to} either"));
        }
    }
    Ok(())
}

/// Whether what was at `from`, a file or a folder with everything in it, is at `name`.
fn is_all_there(volume: &mut dyn FileSystem, name: &str, before: &Tree, from: &str) -> bool {
    let from = from.to_lowercase();
    let all = before.iter().filter_map(|(path, (_, node))| Some((path.strip_prefix(&from)?, node)));
    all.filter(|(rest, _)| rest.is_empty() || rest.starts_with('/')).all(|(rest, node)| {
        let path = format!("{name}{rest}");
        match (volume.metadata(&path), node) {
            (Ok(found), Node::Folder) => found.is_dir,
            (Ok(found), Node::File(contents)) => {
                let mut there = vec![0; contents.len()];
                found.size == contents.len() as u64
                    && volume.read_at(&path, 0, &mut there) == Ok(contents.len())
                    && there == *contents
            }
            (Err(_), _) => false,
        }
    })
}

#[test]
fn what_gets_another_name_is_never_lost() {
    session(story()).each_cut(Order::Any, &mut |moment, left| moved_and_not_lost(moment, &left)).unwrap();
}

#[test]
fn a_file_that_takes_the_name_of_another_is_whole_for_who_checks_nothing() {
    session(story()).each_cut(Order::Any, &mut |moment, left| whole_without_a_check(moment, &left)).unwrap();
}

#[test]
fn a_flush_that_is_forgotten_is_missed() {
    let session = session(story());
    let flushes = session.flushes();
    // One for each mark, one for each sync, two for each settling, one for each time that
    // something gets another name.
    assert_eq!(flushes.len(), 3 + 3 + 2 * 2 + 6);
    for flush in flushes {
        let missed = is_wrong(&session.without_flush(flush), Order::Any, &mut |moment, left| {
            said_to_be_damaged(moment, &left, &mut 0)?;
            whole_without_a_check(moment, &left)?;
            moved_and_not_lost(moment, &left)
        });
        // The other spelling of a name stands in the sector the first one is taken out of,
        // and a disk writes that as a whole. The driver does not go by such luck.
        let step = session.step_of(flush);
        let is_needed = !matches!(step, Step::Rename(from, to) if from.eq_ignore_ascii_case(to));
        assert_eq!(missed, is_needed, "without the flush {flush}, during \"{step}\"");
    }
}

/// By the first word of the steps: how many writes were delayed, and with how many of them
/// something was wrong.
fn delayed_and_missed(session: &Session) -> BTreeMap<String, (usize, usize)> {
    let mut kinds: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for event in 0..session.event_count() {
        let Some(delayed) = session.with_delayed(event) else {
            continue;
        };
        let step = session.step_of(event).to_string();
        let (tried, missed) = kinds.entry(step.split(' ').next().unwrap().into()).or_default();
        *tried += 1;
        *missed += usize::from(is_wrong(&delayed, Order::Kept, &mut |moment, left| as_promised(moment, &left, 0)));
    }
    kinds
}

#[test]
fn a_write_that_comes_too_late_is_missed() {
    // Not every write has to come before the others: the second copy of the FAT is read by
    // nobody, and where two names are left, the check takes one away: of a file that has
    // taken the place of another that is the old one, or what is left of it. The one write of
    // a renaming that can be moved is what a folder says of where it is, and the check puts
    // that right.
    let kinds = delayed_and_missed(&session(story()));
    assert_eq!(kinds.keys().collect::<Vec<_>>(), ["append", "make", "remove", "rename", "replace", "write"]);
    let is_put_right = |kind: &str| ["rename", "replace"].contains(&kind);
    assert!(kinds.iter().all(|(kind, (_, missed))| (*missed == 0) == is_put_right(kind)), "{kinds:?}");
    let (tried, missed) = kinds.values().fold((0, 0), |sum, kind| (sum.0 + kind.0, sum.1 + kind.1));
    assert!(missed * 2 > tried, "{kinds:?}");
    // Where a file gets longer its entry comes last, and where it gets shorter first.
    let kinds = delayed_and_missed(&session(story_of_lengths()));
    assert!(["change", "cut"].into_iter().all(|kind| kinds[kind].1 * 3 > kinds[kind].0), "{kinds:?}");
}
