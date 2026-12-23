//! What there is when requests have failed, the disk goes on, and then the
//! power goes.
//!
//! What was written before a flush that fails can be lost for good though the
//! next one succeeds: a disk that has given up on a sector does not try it
//! again. The random histories have such disks too. Here it is a sync that
//! fails, with some of the records that nobody has synced yet, and every moment
//! after that is looked at.
//!
//! The other way round a disk can have what it said it could not write. That
//! must not count once a sync has succeeded.

use super::*;
use crate::block::check_range;
use cut::disk::Event;

/// A disk of which some flushes fail.
#[derive(Clone)]
struct Forgetful {
    /// What it answers with.
    disk: CutDisk,
    /// What it was told, without what is lost.
    events: Rc<RefCell<Vec<Event>>>,
    fails: Rc<RefCell<Fails>>,
}

struct Fails {
    /// The first block that can have contents of a file.
    data: u32,
    /// How many flushes there were.
    flushes: usize,
    /// The ones that fail.
    at: Vec<usize>,
    /// Which of the writes before them are lost, one bit for each.
    loses: usize,
    /// How many events there were when the last one had failed.
    last: usize,
}

impl BlockDevice for Forgetful {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.disk.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, data.len())?;
        self.events.borrow_mut().push(Event::Write { lba, data: data.into() });
        self.disk.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        let (mut events, mut fails) = (self.events.borrow_mut(), self.fails.borrow_mut());
        fails.flushes += 1;
        if !fails.at.contains(&(fails.flushes - 1)) {
            events.push(Event::Flush);
            return Ok(());
        }
        let first = events.iter().rposition(|event| matches!(event, Event::Flush)).map_or(0, |last| last + 1);
        let mut number = 0;
        let written = events.split_off(first);
        events.extend(written.into_iter().filter(|event| {
            let Event::Write { lba, data } = event else { unreachable!() };
            // Contents of files that are lost are lost, that is no news.
            let has_mark = [b"DFLD", b"DEXT"].iter().any(|mark| data[4..].starts_with(*mark));
            let is_ours = *lba < fails.data as u64 * BLOCK_SECTORS || has_mark;
            number += usize::from(is_ours);
            !is_ours || fails.loses >> (number - 1) & 1 == 0
        }));
        fails.last = events.len();
        Err(BlockError::DeviceError)
    }
}

/// Takes the steps on a disk whose flushes `at` fail and lets the power go at
/// every moment after the last of these. Returns how many moments there were:
/// none if the disk did not get to that flush.
fn try_out(image: &[u8], steps: &[Step], at: &[usize], loses: usize) -> Result<usize, String> {
    let before = Contents::new(image.to_vec());
    let layout = Superblock::parse(image[..BLOCK_BYTES].try_into().unwrap(), 0, u64::MAX).unwrap().layout;
    let fails = Fails { data: layout.data, flushes: 0, at: at.to_vec(), loses, last: 0 };
    let disk = Forgetful {
        disk: CutDisk::new(before.clone()),
        events: Rc::default(),
        fails: Rc::new(RefCell::new(fails)),
    };
    let mut volume = Duff::mount(disk.clone(), clock).unwrap();
    let told = || disk.events.borrow().len();
    // The volume after each step, and from which event on it can be that. Then
    // the syncs: the event they were over with, and what is there since.
    let mut states = vec![(0, driver_tree(&mut volume))];
    let mut synced = vec![(0, 0)];
    for step in steps {
        let after = step.after(&states[states.len() - 1].1);
        states.push((told(), after.clone()));
        let mut result = step.take(&mut volume);
        for _ in 0..4 {
            if result.is_ok() {
                break;
            }
            assert_eq!(result, Err(crate::FsError::Disk(BlockError::DeviceError)), "{step}");
            let last = disk.fails.borrow().last;
            states.iter_mut().for_each(|(from, _)| *from = last.min(*from));
            result = step.take(&mut volume);
        }
        result.map_err(|error| format!("{step}: {error}"))?;
        if driver_tree(&mut volume) != after {
            return Err(format!("{step}: something else is there"));
        }
        if is_safe(step) {
            synced.push((told(), states.len() - 1));
        }
    }
    let last = disk.fails.borrow().last;
    if disk.fails.borrow().flushes <= *at.iter().max().unwrap() {
        return Ok(0);
    }
    let mut count = 0;
    let events = disk.events.borrow().clone();
    each_cut(&before, &events, Order::Any, &mut |cut, left| {
        if cut.told < last {
            return Ok(());
        }
        count += 1;
        let (_, oldest) = synced.iter().rfind(|(over, _)| *over <= cut.told).unwrap();
        restart(start, &left, Order::Any, usize::from(count % 101 == 0), &mut |volume, medium| {
            let found = try_driver_tree(volume).map_err(|error| error.to_string())?;
            if !states[*oldest..].iter().any(|(from, tree)| *from <= cut.told && *tree == found) {
                return Err(format!("{cut}: {}", difference(&states[*oldest].1, &found)));
            }
            in_order(medium)
        })
        .map_err(|error| format!("{cut}: {error}"))
    })?;
    Ok(count)
}

/// What is done before the sync that fails, and after it.
fn stories() -> [Vec<Step>; 2] {
    let mut dice = Rng::new(6);
    let mut append = |bytes: usize| Step::Append("/hello.txt".into(), dice.bytes(bytes));
    [
        // The first and the last record that is not synced alter a node and the
        // map, the one between them only the node. So the one that mends the
        // log is as long as the first, and what the second leads to is neither
        // what was there before nor what is there after.
        vec![
            append(50),
            Step::Sync,
            append(4000),
            append(10),
            append(5000),
            Step::Sync,
            Step::CreateDir("/after".into()),
            Step::Sync,
        ],
        // Here blocks are set free of which the log has an image.
        vec![
            Step::CreateDir("/x".into()),
            Step::Sync,
            Step::Write("/x/file".into(), vec![7; 5000]),
            Step::Remove("/dir/sub/deep.txt".into()),
            Step::Remove("/dir/sub".into()),
            Step::Rename("/x/file".into(), "/file".into()),
            Step::Sync,
            Step::Remove("/x".into()),
        ],
    ]
}

/// The flush of the second sync: there is one before the first record.
const FAILS: usize = 2;

#[test]
fn records_that_a_failed_flush_has_lost_are_not_missed() {
    let image = volume_with_a_history();
    let mut count = 0;
    for (number, steps) in stories().iter().enumerate() {
        // One bit for each record that is not synced.
        for loses in 0..[8, 16][number] {
            let result = try_out(&image, steps, &[FAILS], loses);
            count += result.unwrap_or_else(|error| panic!("story {number}, {loses:#b} lost: {error}"));
        }
        // It happens once more while the log is being mended, or while the
        // blocks go to their places.
        for (again, loses) in (1..8).flat_map(|again| [1, 5].map(|loses| (again, loses))) {
            let result = try_out(&image, steps, &[FAILS, FAILS + again], loses);
            count += result.unwrap_or_else(|error| panic!("story {number}, {loses:#b} lost, {again}: {error}"));
        }
    }
    assert!(count > 10_000, "only {count} moments");
}

#[test]
fn the_rules_for_lost_records_are_needed() {
    let image = volume_with_a_history();
    for rule in [Rule::Mending, Rule::Clearing] {
        let is_missed = |steps: &Vec<Step>, loses| is_wrong(|| try_out(&image, steps, &[FAILS], loses).map(drop));
        let missed = while_broken(rule, || stories().iter().any(|steps| (0..16).any(|loses| is_missed(steps, loses))));
        assert!(missed, "nothing is wrong without {rule:?}");
    }
}

/// A disk that fails with some requests. It may do all the same what it was
/// told, so that only the answer is wrong.
struct Faulty {
    disk: MemoryDisk,
    faults: Rc<RefCell<Faults>>,
}

#[derive(Default)]
struct Faults {
    /// How many writes and flushes there were since the faults were set.
    requests: usize,
    /// The numbers of those that fail, and whether they are carried out.
    fail: Vec<(usize, bool)>,
}

impl Faulty {
    /// Whether the next request is carried out, and what the answer is.
    fn next(&mut self) -> (bool, Result<(), BlockError>) {
        let mut faults = self.faults.borrow_mut();
        faults.requests += 1;
        match faults.fail.iter().find(|(number, _)| number + 1 == faults.requests) {
            Some((_, is_done)) => (*is_done, Err(BlockError::Timeout)),
            None => (true, Ok(())),
        }
    }
}

impl BlockDevice for Faulty {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.disk.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let (is_done, answer) = self.next();
        if is_done {
            self.disk.write(lba, data)?;
        }
        answer
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.next().1
    }
}

#[test]
fn what_has_failed_does_not_happen_after_the_next_sync() {
    let image = volume_with_a_history();
    let steps = [
        Step::Write("/new".into(), vec![1; 700]),
        Step::Write("/hello.txt".into(), vec![2; 700]),
        Step::Append("/hello.txt".into(), vec![3; 700]),
        Step::CreateDir("/new".into()),
        Step::Remove("/hello.txt".into()),
        Step::Rename("/hello.txt".into(), "/dir/new".into()),
        Step::Replace("/hello.txt".into(), "/doomed.bin".into()),
    ];
    let mut failed = 0;
    for step in &steps {
        // Three requests at most, of those of the step and those of the syncs.
        const MOST: usize = 12;
        let ways = |number: usize| [(number, false), (number, true)];
        let all: Vec<(usize, bool)> = (0..MOST).flat_map(ways).collect();
        let pairs = all.iter().flat_map(|one| all.iter().map(move |other| vec![*one, *other]));
        let after = |one: (usize, bool), more: usize| vec![one, (one.0 + 1, false), (one.0 + 1 + more, false)];
        let three = all.iter().flat_map(|one| (1..4).map(move |more| after(*one, more)));
        for faults in pairs.chain(three) {
            let shared = Rc::new(RefCell::new(Faults::default()));
            let disk = Faulty { disk: MemoryDisk::from_vec(image.clone()), faults: shared.clone() };
            let mut volume = Duff::mount(disk, clock).unwrap();
            volume.write("/first", b"in the log", WriteMode::Replace).unwrap();
            let before = driver_tree(&mut volume);
            *shared.borrow_mut() = Faults { requests: 0, fail: faults.clone() };
            let result = step.take(&mut volume);
            failed += usize::from(result.is_err());
            let expected = if result.is_ok() { step.after(&before) } else { before };
            while volume.sync().is_err() {}
            assert!(driver_tree(&mut volume) == expected, "{step}, {faults:?}");
            // The power goes. Everything has arrived.
            let mut volume = Duff::mount(volume.into_device().disk, clock).unwrap();
            let found = driver_tree(&mut volume);
            assert!(found == expected, "{step}, {faults:?}, {result:?}: {}", difference(&expected, &found));
            in_order(&Contents::new(volume.into_device().into_vec())).unwrap();
        }
    }
    assert!(failed > 500, "only {failed} steps failed");
}
