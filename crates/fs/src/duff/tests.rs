//! What DuffFS promises about a power cut, tried with the sessions of
//! `tests/cut` and with random histories ([`history`]) that go on afterwards.
//!
//! The disk brings what it was told since the last flush to the medium in any
//! order, and the power cut leaves any part of it. The promise is that the
//! volume is as it was after one of the steps, none of which is older than the
//! last sync, and that nobody has to look for damage.
//!
//! These tests are inside the crate because the rules of the journal can be
//! switched off here ([`Rule`]): each of them has to be missed.

#[path = "../../tests/cut/mod.rs"]
mod cut;
#[path = "../../tests/common/duff_check.rs"]
mod duff_check;
mod history;
mod lost;
#[path = "../../tests/common/full.rs"]
mod full;
#[path = "../../tests/common/raw.rs"]
mod raw;
pub mod repair;
mod second;
#[path = "../../tests/common/sparse.rs"]
mod sparse;

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use cut::disk::{Contents, CutDisk, Order, each_cut};
use cut::model::{Node, Tree, difference, driver_tree, read_all, try_driver_tree};
use cut::story::{Step, random_story};
pub use cut::Rng;
use cut::{Moment, Session, restart};
use duff_check::{check, check_alone};
use sparse::SparseDisk;

use super::layout::{BLOCK_BYTES, BLOCK_SECTORS, MAP_BITS, Superblock, empty_block};
use super::store::Change;
use super::{BLOCKS_ASIDE, Duff, Format, Rule, format};
use crate::block::{BlockDevice, BlockError, MemoryDisk, SECTOR_SIZE};
use crate::{FileSystem, FsError, Timestamp, WriteMode};

thread_local! {
    /// The rule of the journal that is switched off, if one is.
    pub static BROKEN: Cell<Option<Rule>> = const { Cell::new(None) };
    /// The time of the clock, in seconds since 2026 began.
    static TIME: Cell<u32> = const { Cell::new(0) };
}

/// Does something while a rule does not hold.
fn while_broken<T>(rule: Rule, action: impl FnOnce() -> T) -> T {
    BROKEN.set(Some(rule));
    // A test that fails must not spoil the next one of this thread.
    let result = catch_unwind(AssertUnwindSafe(action));
    BROKEN.set(None);
    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// A clock that is set by the tests.
pub fn clock() -> Timestamp {
    let time = TIME.get();
    Timestamp {
        year: 2026,
        month: 1 + (time / 86_400 / 28 % 12) as u8,
        day: 1 + (time / 86_400 % 28) as u8,
        hour: (time / 3600 % 24) as u8,
        minute: (time / 60 % 60) as u8,
        second: (time % 60) as u8,
    }
}

/// A new volume of so many blocks.
pub fn new_volume(blocks: u64) -> Vec<u8> {
    let mut disk = MemoryDisk::new(blocks * BLOCK_SECTORS);
    format(&mut disk, &Format { label: "", id: [9; 16], made: clock(), owner: 0 }, &mut |_, _| {}).unwrap();
    disk.into_vec()
}

/// Mounts a volume, as the system does when it starts. There is nothing else
/// that has to be done after a power cut.
fn start(disk: CutDisk) -> Result<Box<dyn FileSystem>, String> {
    let volume = Duff::mount(disk, clock).map_err(|error| format!("mount: {error}"))?;
    let health = volume.health();
    if let Some(why) = health.read_only {
        return Err(format!("it can only be read: {why}"));
    }
    if volume.superblock_restored() || health.unsynced {
        return Err("the start has left something to do".into());
    }
    Ok(Box::new(volume))
}

/// Takes steps on a volume that a story is to begin with.
fn after_steps(image: Vec<u8>, steps: &[Step]) -> Vec<u8> {
    let mut volume = Duff::mount(MemoryDisk::from_vec(image), clock).unwrap();
    steps.iter().for_each(|step| step.take(&mut volume).unwrap_or_else(|error| panic!("{step}: {error}")));
    volume.unmount().unwrap();
    volume.into_device().into_vec()
}

/// The volume the stories begin with: files, one of them in many pieces, and a
/// folder whose only block is nearly full.
fn volume_with_a_history() -> Vec<u8> {
    let mut dice = Rng::new(1);
    let mut history = vec![
        Step::Write("/hello.txt".into(), dice.bytes(900)),
        Step::Write("/doomed.bin".into(), dice.bytes(9000)),
        Step::CreateDir("/dir".into()),
        Step::CreateDir("/dir/sub".into()),
        Step::Write("/dir/sub/deep.txt".into(), dice.bytes(1200)),
        Step::CreateDir("/crowd".into()),
    ];
    history.extend((0..9).map(|index| Step::Write(format!("/crowd/{index}"), Vec::new())));
    for _ in 0..16 {
        history.push(Step::Append("/pieces.bin".into(), dice.bytes(4100)));
        history.push(Step::Append("/gap.bin".into(), dice.bytes(4100)));
    }
    history.push(Step::Remove("/gap.bin".into()));
    // As many blocks as it takes for so many nodes.
    after_steps(new_volume(2048), &history)
}

/// A story in which everything the driver does happens at least once.
fn story() -> Vec<Step> {
    let mut dice = Rng::new(2);
    vec![
        Step::Write("/new.txt".into(), dice.bytes(300)),
        Step::Write("/big.bin".into(), dice.bytes(70_000)),
        Step::Sync,
        Step::Append("/big.bin".into(), dice.bytes(9000)),
        Step::Append("/hello.txt".into(), dice.bytes(700)),
        Step::CreateDir("/dir/more".into()),
        // In the log, but not synced: it has to go to its place first.
        Step::Overwrite("/hello.txt".into(), 100, dice.bytes(1000)),
        Step::CreateDir("/new folder".into()),
        Step::Write("/new folder/first".into(), dice.bytes(2000)),
        Step::Settle,
        Step::Write("/big.bin".into(), dice.bytes(6000)),
        // The first of these gets the last place there is, the second one makes
        // the folder longer.
        Step::Write("/crowd/one more".into(), dice.bytes(100)),
        Step::Write("/crowd/and another".into(), dice.bytes(100)),
        Step::Rename("/dir/sub".into(), "/new folder/Sub of dir".into()),
        Step::Sync,
        Step::Remove("/doomed.bin".into()),
        Step::Rename("/new folder/first".into(), "/dir/second".into()),
        Step::Replace("/new.txt".into(), "/hello.txt".into()),
        Step::Append("/pieces.bin".into(), dice.bytes(5000)),
        Step::Replace("/dir/second".into(), "/pieces.bin".into()),
        Step::Settle,
        // Into blocks that were free before: records of the old epoch have the
        // sums of what was in them.
        Step::Write("/again.txt".into(), dice.bytes(9000)),
        Step::Rename("/new folder/Sub of dir".into(), "/new folder/SUB OF DIR".into()),
        Step::Replace("/crowd/one more".into(), "/dir/free".into()),
        Step::Remove("/new folder/Sub of dir/deep.txt".into()),
        Step::Remove("/new folder/Sub of dir".into()),
        Step::Write("/hello.txt".into(), Vec::new()),
        Step::Sync,
        // Nothing in the log is about this one.
        Step::Overwrite("/big.bin".into(), 700, dice.bytes(3000)),
        Step::CreateDir("/last".into()),
    ]
}

/// One about files that are changed in the middle and get other lengths.
fn story_of_lengths() -> Vec<Step> {
    let mut dice = Rng::new(5);
    vec![
        // Within a block, across several pieces, and more than goes to the disk at once.
        Step::WriteAt("/doomed.bin".into(), 100, dice.bytes(50)),
        Step::WriteAt("/pieces.bin".into(), 5000, dice.bytes(20_000)),
        Step::WriteAt("/pieces.bin".into(), 1001, dice.bytes(64_000)),
        Step::Sync,
        // Across the end, right behind it, and behind a gap.
        Step::WriteAt("/hello.txt".into(), 700, dice.bytes(900)),
        Step::WriteAt("/hello.txt".into(), 1600, dice.bytes(300)),
        Step::WriteAt("/hello.txt".into(), 9000, dice.bytes(700)),
        Step::Sync,
        // The log has the sum of what is cut off here, and other bytes come in its place.
        Step::Append("/dir/sub/deep.txt".into(), dice.bytes(700)),
        Step::SetLen("/dir/sub/deep.txt".into(), 1300),
        Step::Append("/dir/sub/deep.txt".into(), dice.bytes(500)),
        Step::SetLen("/dir/sub/deep.txt".into(), 1500),
        Step::SetLen("/dir/sub/deep.txt".into(), 6000),
        Step::Sync,
        // At the end of a block, to nothing, and what was cut off does not come back.
        Step::SetLen("/doomed.bin".into(), 8192),
        Step::SetLen("/pieces.bin".into(), 0),
        Step::SetLen("/pieces.bin".into(), 5000),
        Step::Settle,
        Step::SetLen("/crowd/3".into(), 1200),
        Step::WriteAt("/crowd/4".into(), 0, dice.bytes(600)),
        Step::Overwrite("/crowd/4".into(), 10, dice.bytes(100)),
    ]
}

fn session(steps: Vec<Step>) -> Session {
    Session::record(volume_with_a_history(), start, steps)
}

/// Stories nobody thought of.
fn more_sessions(from: u64, count: u64) -> impl Iterator<Item = Session> {
    let image = volume_with_a_history();
    let tree = driver_tree(&mut Duff::mount(MemoryDisk::from_vec(image.clone()), clock).unwrap());
    (from..from + count)
        .map(move |number| Session::record(image.clone(), start, random_story(&mut Rng::new(number), &tree, 14)))
}

/// The old and the new contents of the files that were changed in place since
/// the last sync, or are being changed. This is what no journal is kept of.
type Overwritten = Vec<(Vec<u8>, Vec<u8>)>;

/// Whether each sector of `found` is that of `expected`, or that of a file
/// which was changed in place, before or after.
fn is_mixture(expected: &[u8], found: &[u8], overwritten: &Overwritten) -> bool {
    differences(expected, found, overwritten).is_some_and(|sectors| sectors.is_empty())
}

/// The sectors of a file that this does not explain. None if not even the
/// length is right.
fn differences(expected: &[u8], found: &[u8], overwritten: &Overwritten) -> Option<Vec<usize>> {
    let sectors = expected.chunks(SECTOR_SIZE).zip(found.chunks(SECTOR_SIZE)).enumerate();
    let is_explained = |index: usize, found: &[u8]| {
        let is_in = |contents: &Vec<u8>| {
            // Less than a sector if something was added to the file later.
            let there = contents.get(index * SECTOR_SIZE..).unwrap_or_default();
            let there = &there[..there.len().min(found.len())];
            !there.is_empty() && found.starts_with(there)
        };
        overwritten.iter().any(|(old, new)| is_in(old) || is_in(new))
    };
    let unexplained = sectors.filter(|(index, (expected, found))| expected != found && !is_explained(*index, found));
    (expected.len() == found.len()).then(|| unexplained.map(|(index, _)| index).collect())
}

fn is_tree(expected: &Tree, found: &Tree, overwritten: &Overwritten) -> bool {
    expected.len() == found.len()
        && expected.iter().zip(found).all(|(expected, found)| match (expected, found) {
            ((key, (name, Node::File(old))), (found_key, (found_name, Node::File(new)))) => {
                (key, name) == (found_key, found_name) && is_mixture(old, new, overwritten)
            }
            _ => expected == found,
        })
}

fn contents_in(tree: &Tree, path: &str) -> Vec<u8> {
    match &tree[&path.to_lowercase()].1 {
        Node::File(contents) => contents.clone(),
        Node::Folder => Vec::new(),
    }
}

fn is_safe(step: &Step) -> bool {
    matches!(step, Step::Sync | Step::Settle)
}

/// Looks whether everything on a medium is in order, and the log empty. What a
/// second reader says of all this is in [`second`].
fn in_order(medium: &Contents) -> Result<(), String> {
    let read = |number: u32| {
        let mut block = empty_block().unwrap();
        for (index, sector) in block.as_chunks_mut().0.iter_mut().enumerate() {
            *sector = medium.sector(number as u64 * BLOCK_SECTORS + index as u64);
        }
        *block
    };
    check_alone(&read).map(drop)
}

/// The promise.
fn as_promised(session: &Session, moment: &Moment<'_>, left: &Contents, order: Order, again: usize) -> Result<(), String> {
    let since = moment.since(is_safe);
    let first = moment.done + 1 - since.len();
    // What it held at each moment since, and what it was to hold next.
    let mut expected: Vec<&Tree> = since.iter().chain(moment.after()).collect();
    let overwritten: Overwritten = session.steps[first..]
        .iter()
        .zip(expected.windows(2))
        .filter_map(|(step, trees)| match step {
            Step::Overwrite(path, ..) => Some((contents_in(trees[0], path), contents_in(trees[1], path))),
            _ => None,
        })
        .collect();
    if moment.is_between() {
        expected.truncate(since.len());
    }
    restart(start, left, order, again, &mut |volume, medium| {
        let found = try_driver_tree(volume).map_err(|error| error.to_string())?;
        if !expected.iter().any(|expected| is_tree(expected, &found, &overwritten)) {
            return Err(difference(moment.before(), &found));
        }
        in_order(medium)
    })
}

/// How much is done after each cut beside looking at what is there.
#[derive(Clone, Copy)]
struct Zeal {
    /// After every so many cuts the start is cut short as well.
    again: usize,
    /// After every so many cuts the volume is changed further.
    go_on: usize,
}

const NOW_AND_THEN: Zeal = Zeal { again: 41, go_on: 29 };

/// Lets the power go at every moment.
fn hold_to_the_promise(session: &Session, order: Order, zeal: Zeal) -> Result<(), String> {
    let mut count = 0;
    session.each_cut(order, &mut |moment, left| {
        count += 1;
        let is_turn = |every: usize| usize::from(count % every == 0);
        as_promised(session, moment, &left, order, is_turn(zeal.again) + is_turn(zeal.again * 23))?;
        if is_turn(zeal.go_on) == 1 { go_on(&left) } else { Ok(()) }
    })
}

/// Changes a volume after a power cut, and lets the power go once more right
/// after a sync. Nothing from before may come back then: the log still has
/// records that did not count.
fn go_on(left: &Contents) -> Result<(), String> {
    let mount = |image| Duff::mount(MemoryDisk::from_vec(image), clock).map_err(|error| error.to_string());
    let mut volume = mount(left.image())?;
    let mut expected = try_driver_tree(&mut volume).map_err(|error| error.to_string())?;
    // One change that takes as many blocks of the log as most do.
    let step = Step::Write("/go on".into(), b"after the power cut".to_vec());
    step.take(&mut volume).and_then(|()| volume.sync()).map_err(|error| error.to_string())?;
    expected = step.after(&expected);
    let mut volume = mount(volume.into_device().into_vec())?;
    let found = try_driver_tree(&mut volume).map_err(|error| error.to_string())?;
    if found != expected || read_all(&mut volume, "/go on") != b"after the power cut" {
        return Err(format!("later, {}", difference(&expected, &found)));
    }
    Ok(())
}

#[test]
fn a_power_cut_at_any_moment_leaves_a_volume_that_was_there() {
    hold_to_the_promise(&session(story()), Order::Any, NOW_AND_THEN).unwrap();
    for (number, session) in more_sessions(100, 3).enumerate() {
        hold_to_the_promise(&session, Order::Any, NOW_AND_THEN).unwrap_or_else(|error| panic!("story {number}: {error}"));
    }
}

#[test]
fn a_power_cut_while_a_file_gets_another_length_or_other_contents() {
    let session = session(story_of_lengths());
    hold_to_the_promise(&session, Order::Any, NOW_AND_THEN).unwrap();
    // Without the rule that has the log emptied before bytes go that it has a sum of, what
    // was synced is lost.
    let zeal = Zeal { again: 1000, go_on: 1000 };
    let broken = while_broken(Rule::InPlace, || self::session(story_of_lengths()[8..].to_vec()));
    assert!(is_wrong(|| hold_to_the_promise(&broken, Order::Any, zeal)));
}

#[test]
#[ignore = "takes many minutes"]
fn a_power_cut_at_any_moment_of_many_more_stories() {
    // Starts that are cut short in turn take most of the time, so there are
    // not more of them than elsewhere.
    let zeal = Zeal { go_on: 2, ..NOW_AND_THEN };
    hold_to_the_promise(&session(story()), Order::Any, zeal).unwrap();
    for (number, session) in more_sessions(1000, 100).enumerate() {
        hold_to_the_promise(&session, Order::Any, zeal).unwrap_or_else(|error| panic!("story {number}: {error}"));
    }
}

#[test]
fn a_folder_that_grows_does_so_as_a_whole() {
    // As many files as one block of a folder has room for.
    let mut steps = vec![Step::CreateDir("/crowd".into())];
    steps.extend((0..510).map(|index| Step::Write(format!("/crowd/{index}"), Vec::new())));
    let image = after_steps(new_volume(2400), &steps);
    let steps = vec![
        Step::Write("/crowd/one more".into(), b"more".to_vec()),
        Step::Sync,
        Step::Remove("/crowd/17".into()),
        Step::Rename("/crowd/one more".into(), "/one more".into()),
        Step::Rename("/one more".into(), "/crowd/again".into()),
    ];
    let session = Session::record(image, start, steps);
    hold_to_the_promise(&session, Order::Any, Zeal { again: 100, go_on: 100 }).unwrap();
}

#[test]
fn it_does_not_matter_in_which_order_the_driver_writes() {
    let session = session(story());
    let mut tried = 0;
    for event in 0..session.event_count() {
        let Some(delayed) = session.with_delayed(event) else {
            continue;
        };
        tried += 1;
        hold_to_the_promise(&delayed, Order::Kept, NOW_AND_THEN)
            .unwrap_or_else(|error| panic!("during \"{}\": {error}", session.step_of(event)));
    }
    assert!(tried > 15, "only {tried} writes could be delayed");
}

/// Whether a step writes contents to sectors that have some already: behind the end of a
/// file, or in place. What is written inside of a file goes to other blocks.
fn shares_a_sector(step: &Step, moment: &Moment<'_>) -> bool {
    match step {
        Step::Append(..) | Step::Overwrite(..) | Step::SetLen(..) => true,
        // With the last event of the step it is over.
        Step::WriteAt(path, at, _) => contents_in(moment.before(), path).len() <= *at || moment.is_between(),
        _ => false,
    }
}

#[test]
fn a_sector_that_was_being_written_when_the_power_went_may_be_lost() {
    // Most disks write a sector as a whole or not at all, and some destroy it.
    // The journal has everything twice but the contents of files: the bytes in
    // front of what is added to a file are in the same sector.
    let image = volume_with_a_history();
    let layout = Superblock::parse(image[..BLOCK_BYTES].try_into().unwrap(), 0, u64::MAX).unwrap().layout;
    let mut count = 0;
    for session in std::iter::once(session(story())).chain(more_sessions(300, 40)) {
        session
            .each_cut(Order::Kept, &mut |moment, mut left| {
                let Some((lba, sectors)) = moment.being_written() else {
                    return Ok(());
                };
                let step = session.step_of(moment.cut.told - 1);
                if shares_a_sector(step, moment) && lba >= layout.data as u64 * BLOCK_SECTORS {
                    return Ok(());
                }
                count += 1;
                let mut dice = Rng::new(moment.cut.told as u64);
                left.write(lba + dice.below(sectors) as u64, &dice.bytes(SECTOR_SIZE));
                as_promised(&session, moment, &left, Order::Kept, 0)?;
                go_on(&left)
            })
            .unwrap();
    }
    assert!(count > 400, "only {count} sectors were destroyed");
}

/// A disk with a sector that cannot be read until it is written again: what
/// many disks make of one that was being written when the power went.
#[derive(Clone)]
struct Scarred {
    disk: CutDisk,
    scar: Rc<Cell<Option<u64>>>,
}

impl Scarred {
    fn has_scar_in(&self, lba: u64, bytes: usize) -> bool {
        self.scar.get().is_some_and(|scar| (lba..lba + (bytes / SECTOR_SIZE) as u64).contains(&scar))
    }
}

impl BlockDevice for Scarred {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        if self.has_scar_in(lba, buffer.len()) { Err(BlockError::DeviceError) } else { self.disk.read(lba, buffer) }
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        if self.has_scar_in(lba, data.len()) {
            self.scar.set(None);
        }
        self.disk.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.disk.flush()
    }
}

#[test]
fn a_sector_that_cannot_be_read_after_a_power_cut() {
    let image = volume_with_a_history();
    let layout = Superblock::parse(image[..BLOCK_BYTES].try_into().unwrap(), 0, u64::MAX).unwrap().layout;
    let (mut healed, mut only_read) = (0, 0);
    for session in std::iter::once(session(story())).chain(more_sessions(400, 40)) {
        session
            .each_cut(Order::Kept, &mut |moment, left| {
                let Some((lba, sectors)) = moment.being_written() else {
                    return Ok(());
                };
                let step = session.step_of(moment.cut.told - 1);
                let block = (lba / BLOCK_SECTORS) as u32;
                let is_contents = block >= layout.data && left.sector(lba)[4] != b'D';
                if shares_a_sector(step, moment) && is_contents {
                    return Ok(());
                }
                let scar = lba + Rng::new(moment.cut.told as u64).below(sectors) as u64;
                let disk = Scarred { disk: CutDisk::new(left), scar: Rc::new(Cell::new(Some(scar))) };
                let mut volume = Duff::mount(disk.clone(), clock).map_err(|error| error.to_string())?;
                let found = try_driver_tree(&mut volume).map_err(|error| error.to_string())?;
                if !moment.since(is_safe).iter().chain(moment.after()).any(|tree| *tree == found) {
                    return Err(difference(moment.before(), &found));
                }
                if volume.health().read_only.is_none() {
                    healed += 1;
                    return in_order(&disk.disk.contents());
                }
                // What the journal has is all there, but whether that is the
                // whole of it nobody knows. Nothing was written.
                only_read += 1;
                if disk.disk.event_count() > 0 || disk.scar.get().is_none() || block >= layout.block_map && !is_contents {
                    return Err(format!("block {block} cannot be read: {:?}", volume.health()));
                }
                // A repair takes what cannot be read for something that has never
                // arrived. Nothing else is lost, and it is not come across again.
                volume.check(true, &mut |_| {}).map_err(|error| format!("repair: {error}"))?;
                Step::Write("/later".into(), vec![1; 5000]).take(&mut volume).map_err(|error| error.to_string())?;
                volume.unmount().map_err(|error| error.to_string())?;
                let mut volume = Duff::mount(disk.clone(), clock).map_err(|error| error.to_string())?;
                volume.remove("/later").map_err(|error| format!("after the repair: {error}"))?;
                let repaired = driver_tree(&mut volume);
                if repaired != found {
                    return Err(format!("after the repair: {}", difference(&found, &repaired)));
                }
                volume.unmount().map_err(|error| error.to_string())?;
                in_order(&disk.disk.contents())
            })
            .unwrap();
    }
    assert!(healed > 100 && only_read > 300, "{healed} healed, {only_read} only to be read");
}

/// Whether something is found to be wrong. What a driver leaves that was made
/// wrong can be damaged in ways that the helpers of these tests do not expect:
/// a panic of theirs counts as well.
fn is_wrong(look: impl FnOnce() -> Result<(), String>) -> bool {
    catch_unwind(AssertUnwindSafe(look)).map_or(true, |found| found.is_err())
}

#[test]
fn a_flush_that_is_forgotten_is_missed() {
    let session = session(story());
    let flushes = session.flushes();
    // One before the first change, one for each sync, three for each settling,
    // and those before a file is changed in place that the log knows of.
    assert_eq!(flushes.len(), 1 + 3 + 2 * 3 + 3);
    for flush in flushes {
        let without = session.without_flush(flush);
        let missed = is_wrong(|| hold_to_the_promise(&without, Order::Any, Zeal { again: 1000, go_on: 4 }));
        assert!(missed, "nothing is wrong without the flush {flush}, during \"{}\"", session.step_of(flush));
    }
}

#[test]
fn contents_in_very_many_pieces_are_there_before_the_record_is() {
    // Every second block is free, and nothing else.
    let mut volume = Duff::mount(MemoryDisk::from_vec(new_volume(2048)), clock).unwrap();
    while ["/a", "/b"].iter().all(|path| volume.write(path, &[1; BLOCK_BYTES], WriteMode::Append).is_ok()) {}
    volume.remove("/a").unwrap();
    volume.unmount().unwrap();
    let image = volume.into_device().into_vec();
    let mut dice = Rng::new(4);
    let steps = vec![
        Step::Write("/scattered".into(), dice.bytes(9 * BLOCK_BYTES)),
        Step::CreateDir("/folder".into()),
        Step::Sync,
    ];
    let session = Session::record(image, start, steps);
    let zeal = Zeal { again: 200, go_on: 200 };
    hold_to_the_promise(&session, Order::Any, zeal).unwrap();
    // One for the new epoch, one for the contents, one for the sync.
    assert_eq!(session.flushes().len(), 3);
    for flush in session.flushes().into_iter().skip(1) {
        let without = session.without_flush(flush);
        assert!(is_wrong(|| hold_to_the_promise(&without, Order::Any, zeal)), "nothing is wrong without {flush}");
    }
}

#[test]
fn volumes_live_through_one_power_cut_after_the_other() {
    let mut all = history::Course::default();
    for (number, (free, trouble)) in [(2000, 0), (150, 0), (2000, 15), (150, 15), (400, 60)].into_iter().enumerate() {
        for seed in 0..2 {
            all.add(history::live(number as u64 * 100 + seed, free, trouble, 16));
        }
    }
    assert!(all.replayed > 300 && all.errors > 60 && all.full > 30, "{all:?}");
}

#[test]
#[ignore = "takes many minutes"]
fn volumes_live_through_many_more_power_cuts() {
    for (number, (free, trouble)) in [(2000, 0), (150, 0), (2000, 15), (150, 15), (400, 60)].into_iter().enumerate() {
        let mut all = history::Course::default();
        for seed in 0..100 {
            all.add(history::live(10_000 + number as u64 * 1000 + seed, free, trouble, 30));
        }
        println!("{free} blocks free, {trouble} of 1000 requests fail: {all:?}");
    }
}

#[test]
fn every_rule_of_the_journal_is_needed() {
    // These show in the story as soon as the power goes, or when the volume is
    // changed after that.
    let zeal = Zeal { again: 41, go_on: 1 };
    for rule in [Rule::SumsOfContents, Rule::SumsOfImages, Rule::InPlace, Rule::NewEpoch] {
        let missed = while_broken(rule, || is_wrong(|| hold_to_the_promise(&session(story()), Order::Any, zeal)));
        assert!(missed, "nothing is wrong without {rule:?}");
    }
    // This one takes a volume that is nearly full, where a block is wanted
    // again soon.
    let missed = |seed: &u64| {
        is_wrong(|| {
            history::live(500 + seed, 100, 0, 12);
            Ok(())
        })
    };
    let count = while_broken(Rule::Waiting, || (0..10).filter(missed).count());
    assert!(count > 0, "nothing is wrong without {:?}", Rule::Waiting);
}

#[test]
fn a_formatting_that_is_cut_off_leaves_the_old_volume_or_the_new_one_or_none() {
    let before = Contents::new(volume_with_a_history());
    let old = try_driver_tree(&mut *start(CutDisk::new(before.clone())).unwrap()).unwrap();
    let mut disk = CutDisk::new(before.clone());
    let shared = disk.clone();
    format(&mut disk, &Format { label: "new", id: [8; 16], made: clock(), owner: 0 }, &mut |_, _| {}).unwrap();
    let mut found = [0; 3];
    each_cut(&before, &shared.events(), Order::Any, &mut |_, left| {
        let Ok(mut volume) = Duff::mount(CutDisk::new(left), clock) else {
            found[0] += 1;
            return Ok(());
        };
        let tree = try_driver_tree(&mut volume).map_err(|error| error.to_string())?;
        found[if tree == old { 1 } else { 2 }] += 1;
        if tree != old && !tree.is_empty() {
            return Err(difference(&old, &tree));
        }
        in_order(&volume.into_device().contents())
    })
    .unwrap();
    assert!(found.iter().all(|count| *count > 3), "{found:?}");
}

// --- The attic -----------------------------------------------------------------

/// A disk that takes so many more writes, and none after that.
struct Limited {
    disk: SparseDisk,
    writes: usize,
}

impl BlockDevice for Limited {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.disk.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.writes = self.writes.checked_sub(1).ok_or(BlockError::DeviceError)?;
        self.disk.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.disk.flush()
    }
}

/// Mounts a volume and returns how many blocks are free. It is in order
/// afterwards, if there is time to look at that.
fn free_after_a_start(disk: SparseDisk, look: bool) -> u32 {
    let mut volume = Duff::mount(disk, clock).unwrap();
    assert!(!volume.needs_check() && volume.metadata("/other").is_ok());
    let free = volume.space.free_blocks();
    volume.unmount().unwrap();
    let disk = volume.into_device();
    let read = |number: u32| {
        let mut block = empty_block().unwrap();
        disk.get(number as u64 * BLOCK_BYTES as u64, &mut block[..]);
        *block
    };
    assert!(!look || check(&read).unwrap().free_blocks == free + BLOCKS_ASIDE);
    free
}

#[test]
fn a_file_that_is_scattered_all_over_the_disk_goes_by_way_of_the_attic() {
    // More blocks of the map than one change can alter, on 300 GiB.
    let mut disk = SparseDisk::new(300 << 30, 512);
    format(&mut disk, &Format { label: "", id: [9; 16], made: clock(), owner: 0 }, &mut |_, _| {}).unwrap();
    let mut volume = Duff::mount(disk, clock).unwrap();
    volume.write("/other", b"stays", WriteMode::Replace).unwrap();
    let without = volume.space.free_blocks();
    volume.write("/scattered", b"", WriteMode::Replace).unwrap();
    let maps = volume.store.layout.block_map_blocks;
    assert!(maps as usize > volume.most_images());
    // Two blocks for each block of the map, not all of them one after the
    // other.
    let goals: Vec<u32> = (0..2 * maps).map(|index| index % maps * MAP_BITS + index / maps * 100).collect();
    let is_data = |goal: &u32| volume.store.layout.is_data(*goal, 1);
    let goals: Vec<u32> = goals.into_iter().filter(is_data).collect();
    for goals in goals.chunks(1500) {
        let mut change = Change::default();
        let (mut node, _) = volume.resolve("/scattered").unwrap();
        let mut contents = volume.contents(&change, &node).unwrap();
        let from = contents.runs.len();
        for goal in goals {
            for (start, blocks) in volume.allocate(&mut change, Some(*goal), 1).unwrap() {
                contents.push(start, blocks).unwrap();
            }
        }
        node.size = contents.blocks() as u64 * BLOCK_BYTES as u64;
        volume.store_contents(&mut change, &mut node, &mut contents, from).unwrap();
        volume.commit(change, None).unwrap();
    }
    assert!(volume.runs("/scattered").unwrap().len() > 4000);
    volume.unmount().unwrap();
    let disk = volume.into_device();
    let with = free_after_a_start(disk.clone(), true);
    assert!(with < without - 4000);

    // The disk stops at every place in turn, and what comes next is a start.
    // Where more of the file is left there is a block that says where, too.
    for (way, kept, extents) in
        [("remove", 0, 0), ("write anew", 0, 0), ("cut", 0, 0), ("cut", 3, 0), ("cut", 100, 1)]
    {
        let without = without - kept - extents;
        let action = |volume: &mut Duff<Limited>| match way {
            "remove" => volume.remove("/scattered"),
            "write anew" => volume.write("/scattered", b"", WriteMode::Replace),
            _ => volume.set_len("/scattered", kept as u64 * BLOCK_BYTES as u64),
        };
        let mut volume = Duff::mount(Limited { disk: disk.clone(), writes: usize::MAX }, clock).unwrap();
        action(&mut volume).unwrap();
        assert!(!volume.attic_waits);
        // Everything is free again, some of it after the next flush.
        assert_eq!(volume.space.free_blocks(), without);
        volume.unmount().unwrap();
        let writes = usize::MAX - volume.into_device().writes;
        assert!(writes > 200, "only {writes} writes");
        let (mut before, mut after) = (0, 0);
        for (number, writes) in (0..writes).step_by(writes / 12).enumerate() {
            let mut volume = Duff::mount(Limited { disk: disk.clone(), writes }, clock).unwrap();
            let done = action(&mut volume).is_ok();
            let free = free_after_a_start(volume.into_device().disk, number % 5 == 4);
            assert!(free == without || free == with && !done, "{writes} writes: {free}");
            *if free == with { &mut before } else { &mut after } += 1;
        }
        assert!(before > 0 && after > 5, "{before} before, {after} after");
    }

    // Cut like this, the two parts take one block more to say where they are than the whole
    // did. Where nobody can write anything any more that comes from what is kept aside, or
    // nobody could make room in this way.
    let mut volume = Duff::mount(disk, clock).unwrap();
    while volume.space.free_blocks() > 0 {
        let mut change = Change::default();
        volume.allocate(&mut change, None, volume.space.free_blocks().min(100 * MAP_BITS)).unwrap();
        volume.commit(change, None).unwrap();
    }
    assert_eq!(volume.write("/more", b"x", WriteMode::Replace), Err(FsError::NoSpace));
    volume.set_len("/scattered", 2051 * BLOCK_BYTES as u64).unwrap();
    assert!(volume.space.free_blocks() > 2000);
    volume.write("/more", b"x", WriteMode::Replace).unwrap();
}

#[test]
#[ignore = "takes more than half a GiB of memory"]
fn the_largest_volume_can_be_used_to_its_end() {
    let blocks = u32::MAX;
    let mut disk = SparseDisk::new(blocks as u64 * BLOCK_BYTES as u64, 512);
    format(&mut disk, &Format { label: "", id: [9; 16], made: clock(), owner: 0 }, &mut |_, _| {}).unwrap();
    let mut volume = Duff::mount(disk, clock).unwrap();
    volume.write("/first", b"", WriteMode::Replace).unwrap();
    let free = volume.space.free_blocks();
    // Something is taken near the end, and what comes next goes behind it.
    let mut change = Change::default();
    volume.allocate(&mut change, Some(blocks - 20), 9).unwrap();
    volume.commit(change, None).unwrap();
    let data = Rng::new(5).bytes(10 * BLOCK_BYTES);
    volume.write("/last", &data, WriteMode::Replace).unwrap();
    assert_eq!(volume.runs("/last"), Ok(vec![((blocks as u64 - 11) * BLOCK_SECTORS, 80)]));
    volume.write("/beginning", &data, WriteMode::Replace).unwrap();
    assert!(volume.runs("/beginning").unwrap()[0].0 < 1 << 32);
    assert_eq!(volume.space.free_blocks(), free - 29);
    let mut volume = Duff::mount(volume.into_device(), clock).unwrap();
    assert_eq!((volume.replayed(), volume.space.free_blocks()), (0, free - 29));
    assert!(read_all(&mut volume, "/last") == data && read_all(&mut volume, "/beginning") == data);
    volume.remove("/last").unwrap();
    assert_eq!(volume.space.free_blocks(), free - 19);

    // A file that says it has every block there is, some of them twice. It
    // cannot get longer: that would be more than can be numbered.
    let mut change = Change::default();
    let (mut node, _) = volume.resolve("/first").unwrap();
    let mut contents = Default::default();
    let data = volume.store.layout.data_blocks();
    volume.store_contents(&mut change, &mut node, &mut contents, 0).unwrap();
    contents.push(data.start, data.len() as u32).unwrap();
    contents.push(data.start, blocks - data.len() as u32).unwrap();
    node.size = blocks as u64 * BLOCK_BYTES as u64;
    volume.store_contents(&mut change, &mut node, &mut contents, 0).unwrap();
    volume.commit(change, None).unwrap();
    assert_eq!(volume.write("/first", b"x", WriteMode::Append), Err(crate::FsError::NoSpace));
}
