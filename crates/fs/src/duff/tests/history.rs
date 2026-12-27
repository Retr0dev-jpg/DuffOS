//! Random histories: a volume is changed, the power goes, the volume is
//! mounted again and changed further, and so on. What an earlier power cut has
//! left in the log is there while the next one happens.
//!
//! The disk can also fail now and then. A request that failed may have been
//! carried out, or a part of it. A flush that failed may have lost what it was
//! to bring to the medium, for good and without another word.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::{Overwritten, TIME, clock, cut::Rng, differences, new_volume};
use super::cut::place::put_at;
use super::duff_check::check_image;
use crate::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};
use crate::duff::Duff;
use crate::{Access, FileSystem, FsError, Timestamp, WriteMode, path};

// --- What is on a volume ----------------------------------------------------

/// A file or a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Thing {
    name: String,
    access: Access,
    changed: Option<Timestamp>,
    /// `None` for a folder.
    contents: Option<Vec<u8>>,
}

/// Everything on a volume, by the lower-case path. The root is `/`.
type State = BTreeMap<String, Thing>;

/// A file that nothing is done with. It is there to take room.
const FILLER: &str = "/filler";

fn state_of(volume: &mut Duff<Disk>) -> Result<State, FsError> {
    let mut state = State::new();
    let mut pending = vec![String::from("/")];
    while let Some(path) = pending.pop() {
        let about = volume.metadata(&path)?;
        let mut contents = None;
        if about.is_dir {
            pending.extend(volume.list(&path)?.iter().map(|child| path::join(&path, &child.name)));
        } else if path == FILLER {
            // Always the same, and far larger than everything else.
            contents = Some(Vec::new());
        } else {
            let mut data = vec![0; about.size as usize];
            assert_eq!(volume.read_at(&path, 0, &mut data)?, data.len());
            contents = Some(data);
        }
        let access = volume.access(&path)?;
        let thing = Thing { name: about.name, access, changed: about.modified, contents };
        assert!(state.insert(path.to_lowercase(), thing).is_none(), "{path} is there twice");
    }
    Ok(state)
}

#[derive(Debug, Clone)]
enum Action {
    Write(String, Vec<u8>, WriteMode),
    CreateDir(String),
    CreateContiguous(String, u32),
    Remove(String),
    Rename(String, String),
    Replace(String, String),
    SetAccess(String, Access),
    Overwrite(String, usize, Vec<u8>),
    WriteAt(String, usize, Vec<u8>),
    SetLen(String, usize),
    SetModified(String, Timestamp),
    Sync,
    Settle,
}

impl Action {
    fn take(&self, volume: &mut Duff<Disk>) -> Result<(), FsError> {
        match self {
            Action::Write(path, data, mode) => volume.write(path, data, *mode),
            Action::CreateDir(path) => volume.create_dir(path),
            Action::CreateContiguous(path, bytes) => volume.create_contiguous(path, *bytes),
            Action::Remove(path) => volume.remove(path),
            Action::Rename(from, to) => volume.rename(from, to),
            Action::Replace(from, to) => volume.replace(from, to),
            Action::SetAccess(path, access) => volume.set_access(path, *access),
            Action::Overwrite(path, at, data) => volume.overwrite(path, *at as u64, data),
            Action::WriteAt(path, at, data) => volume.write_at(path, *at as u64, data),
            Action::SetLen(path, size) => volume.set_len(path, *size as u64),
            Action::SetModified(path, time) => volume.set_modified(path, *time),
            Action::Sync => volume.sync(),
            Action::Settle => volume.settle(),
        }
    }

    /// What there is afterwards.
    fn after(&self, before: &State) -> State {
        let mut state = before.clone();
        let make = |state: &mut State, path: &str, contents: Option<Vec<u8>>| {
            let access = state[&path::parent(path).to_lowercase()].access;
            let name = path::file_name(path).unwrap().to_string();
            state.insert(path.to_lowercase(), Thing { name, access, changed: Some(clock()), contents });
        };
        match self {
            Action::Write(path, data, mode) => match state.get_mut(&path.to_lowercase()) {
                Some(thing) => {
                    let contents = thing.contents.as_mut().unwrap();
                    if *mode == WriteMode::Replace {
                        contents.clear();
                    }
                    contents.extend(data);
                    thing.changed = Some(clock());
                }
                None => make(&mut state, path, Some(data.clone())),
            },
            Action::CreateDir(path) => make(&mut state, path, None),
            Action::CreateContiguous(path, bytes) => make(&mut state, path, Some(vec![0; *bytes as usize])),
            Action::Remove(path) => drop(state.remove(&path.to_lowercase())),
            Action::Rename(from, to) | Action::Replace(from, to) => {
                let (from, to_key) = (from.to_lowercase(), to.to_lowercase());
                let old = state.get(&to_key).filter(|_| from != to_key).cloned();
                let inside = format!("{from}/");
                let moved: Vec<String> =
                    state.keys().filter(|key| **key == from || key.starts_with(&inside)).cloned().collect();
                for key in moved {
                    let mut thing = state.remove(&key).unwrap();
                    if key == from {
                        thing.name = path::file_name(to).unwrap().to_string();
                        if let Some(old) = &old {
                            (thing.name, thing.access) = (old.name.clone(), old.access);
                        }
                    }
                    state.insert(format!("{to_key}{}", &key[from.len()..]), thing);
                }
            }
            Action::SetAccess(path, access) => state.get_mut(&path.to_lowercase()).unwrap().access = *access,
            Action::Overwrite(path, at, data) => {
                let contents = state.get_mut(&path.to_lowercase()).unwrap().contents.as_mut().unwrap();
                contents[*at..*at + data.len()].copy_from_slice(data);
            }
            Action::WriteAt(path, at, data) => {
                let thing = state.get_mut(&path.to_lowercase()).unwrap();
                put_at(thing.contents.as_mut().unwrap(), *at, data);
                thing.changed = Some(clock());
            }
            Action::SetLen(path, size) => {
                let thing = state.get_mut(&path.to_lowercase()).unwrap();
                let contents = thing.contents.as_mut().unwrap();
                if contents.len() != *size {
                    contents.resize(*size, 0);
                    thing.changed = Some(clock());
                }
            }
            Action::SetModified(path, time) => state.get_mut(&path.to_lowercase()).unwrap().changed = Some(*time),
            Action::Sync | Action::Settle => {}
        }
        state
    }

    /// Something that can be done with a volume that has `state`.
    fn random(dice: &mut Rng, state: &State) -> Self {
        const NAMES: [&str; 9] = ["a", "B", "c.txt", "Dir", "e", "F.bin", "\u{e4}pfel", "h", "i"];
        let folders: Vec<&String> =
            state.iter().filter(|(_, thing)| thing.contents.is_none()).map(|(path, _)| path).collect();
        loop {
            let mut place = || {
                let path = path::join(dice.pick(&folders), dice.pick(&NAMES));
                (state.get(&path.to_lowercase()), path)
            };
            let ((there, path), (there_too, to)) = (place(), place());
            let (from, target) = (path.to_lowercase(), to.to_lowercase());
            let holds_something = state.keys().any(|key| key.starts_with(&format!("{from}/")));
            let into_itself = target.starts_with(&format!("{from}/"));
            let is_folder = |thing: Option<&Thing>| thing.is_some_and(|thing| thing.contents.is_none());
            let size = match dice.below(20) {
                0..3 => 0,
                3..10 => dice.below(1000),
                10..19 => dice.below(15_000),
                _ => dice.below(200_000),
            };
            let length = there.and_then(|thing| thing.contents.as_ref()).map_or(0, Vec::len);
            return match dice.below(125) {
                0..22 if !is_folder(there) => Action::Write(path, dice.bytes(size), WriteMode::Replace),
                22..36 if !is_folder(there) => Action::Write(path, dice.bytes(size), WriteMode::Append),
                36..41 if there.is_none() && path.matches('/').count() < 4 => Action::CreateDir(path),
                41..43 if there.is_none() => Action::CreateContiguous(path, size as u32),
                43..56 if there.is_some() && !holds_something => Action::Remove(path),
                56..64 if there.is_some() && !into_itself && (there_too.is_none() || from == target) => {
                    Action::Rename(path, to)
                }
                64..72 if there.is_some() && !is_folder(there) && !is_folder(there_too) => Action::Replace(path, to),
                72..75 if there.is_some() => {
                    Action::SetAccess(path, Access { owner: dice.below(3) as u32, mode: dice.below(16) as u16 })
                }
                75..83 => match there.and_then(|thing| thing.contents.as_ref()) {
                    Some(contents) if !contents.is_empty() => {
                        let at = dice.below(contents.len());
                        let length = 1 + dice.below((contents.len() - at).min(5000));
                        Action::Overwrite(path, at, dice.bytes(length))
                    }
                    _ => continue,
                },
                83..95 => Action::Sync,
                95..100 => Action::Settle,
                100..112 if there.is_some() && !is_folder(there) && size > 0 => {
                    Action::WriteAt(path, dice.below(length + 1 + length / 4), dice.bytes(size))
                }
                112..122 if there.is_some() && !is_folder(there) => Action::SetLen(path, dice.below(length + size + 1)),
                122.. if there.is_some() => {
                    let time = Timestamp { year: 1601 + dice.below(2000) as u16, second: dice.below(60) as u8, ..clock() };
                    Action::SetModified(path, time)
                }
                _ => continue,
            };
        }
    }
}

// --- The disk ---------------------------------------------------------------

struct Inner {
    /// What the disk answers with.
    live: Vec<u8>,
    /// What is on the medium for sure.
    medium: Vec<u8>,
    /// What was written since the last flush.
    pending: Vec<(u64, Vec<u8>)>,
    /// Sectors that a failed flush has lost, and that did not get to the
    /// medium since.
    lost: BTreeSet<u64>,
    dice: Rng,
    /// Of a thousand requests, how many fail.
    trouble: usize,
    /// After so many more writes and flushes the power goes.
    until_cut: usize,
    left: Option<Left>,
}

/// What a power cut has left.
#[derive(Clone)]
struct Left {
    medium: Vec<u8>,
    lost: BTreeSet<u64>,
}

#[derive(Clone)]
struct Disk(Rc<RefCell<Inner>>);

impl Disk {
    fn new(image: Vec<u8>, seed: u64, trouble: usize, until_cut: usize) -> Self {
        Self(Rc::new(RefCell::new(Inner {
            live: image.clone(),
            medium: image,
            pending: Vec::new(),
            lost: BTreeSet::new(),
            dice: Rng::new(seed),
            trouble,
            until_cut,
            left: None,
        })))
    }

    fn is_cut(&self) -> bool {
        self.0.borrow().left.is_some()
    }

    /// The power goes, if it has not yet.
    fn power_off(&self) -> Left {
        let mut inner = self.0.borrow_mut();
        inner.cut();
        inner.left.clone().unwrap()
    }

    /// Does something while the disk does not fail.
    fn quietly<T>(&self, action: impl FnOnce() -> T) -> T {
        let trouble = std::mem::take(&mut self.0.borrow_mut().trouble);
        let result = action();
        self.0.borrow_mut().trouble = trouble;
        result
    }
}

impl Inner {
    /// What is on the medium when the power goes now.
    fn cut(&mut self) {
        if self.left.is_some() {
            return;
        }
        let (mut medium, mut lost) = (self.medium.clone(), self.lost.clone());
        let (kind, chance) = (self.dice.below(5), self.dice.below(100));
        let one = self.dice.below(self.pending.len().max(1));
        for (index, (lba, data)) in self.pending.iter().enumerate() {
            for (offset, sector) in data.chunks(SECTOR_SIZE).enumerate() {
                let arrives = match kind {
                    0 => true,
                    1 => index != one,
                    2 => index == one,
                    _ => !self.dice.chance(chance),
                };
                if arrives {
                    lost.remove(&(lba + offset as u64));
                    medium[(*lba as usize + offset) * SECTOR_SIZE..][..SECTOR_SIZE].copy_from_slice(sector);
                }
            }
        }
        self.left = Some(Left { medium, lost });
    }

    /// Whether this request fails, and what of it is carried out all the same:
    /// so many of `parts`.
    fn fate(&mut self, parts: usize) -> (Result<(), BlockError>, usize) {
        if self.dice.below(1000) >= self.trouble {
            return (Ok(()), parts);
        }
        (Err(BlockError::Timeout), [0, self.dice.below(parts + 1), parts][self.dice.below(3)])
    }

    /// One more write or flush.
    fn count(&mut self) {
        if self.until_cut == 0 {
            self.cut();
        }
        self.until_cut = self.until_cut.saturating_sub(1);
    }
}

impl BlockDevice for Disk {
    fn sector_count(&self) -> u64 {
        (self.0.borrow().live.len() / SECTOR_SIZE) as u64
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, buffer.len())?;
        let mut inner = self.0.borrow_mut();
        inner.fate(0).0?;
        buffer.copy_from_slice(&inner.live[lba as usize * SECTOR_SIZE..][..buffer.len()]);
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, data.len())?;
        let mut inner = self.0.borrow_mut();
        inner.count();
        let sectors = data.len() / SECTOR_SIZE;
        let (result, done) = inner.fate(sectors);
        let data = &data[..done * SECTOR_SIZE];
        inner.live[lba as usize * SECTOR_SIZE..][..data.len()].copy_from_slice(data);
        inner.pending.push((lba, data.to_vec()));
        result
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        let mut inner = self.0.borrow_mut();
        inner.count();
        let count = inner.pending.len();
        let (result, _) = inner.fate(count);
        if result.is_err() && inner.dice.chance(50) {
            // They wait, and the next flush may bring them there.
            return result;
        }
        for (lba, data) in std::mem::take(&mut inner.pending) {
            let sectors = lba..lba + (data.len() / SECTOR_SIZE) as u64;
            if result.is_err() && inner.dice.chance(50) {
                inner.lost.extend(sectors);
            } else {
                inner.lost.retain(|lba| !sectors.contains(lba));
                inner.medium[lba as usize * SECTOR_SIZE..][..data.len()].copy_from_slice(&data);
            }
        }
        result
    }
}

// --- Histories --------------------------------------------------------------

/// What the volume may hold after a power cut.
struct Promise {
    /// What it held or was to hold at each moment since the last sync.
    states: Vec<State>,
    overwritten: Overwritten,
}

impl Promise {
    fn holds(&self, volume: &mut Duff<Disk>, found: &State, lost: &BTreeSet<u64>) -> bool {
        self.states.iter().any(|expected| {
            expected.len() == found.len()
                && expected.iter().zip(found).all(|((path, expected), (found_path, found))| {
                    let rest = |thing: &Thing| Thing { contents: None, ..thing.clone() };
                    path == found_path
                        && rest(expected) == rest(found)
                        && match (&expected.contents, &found.contents) {
                            (Some(expected), Some(found)) => {
                                differences(expected, found, &self.overwritten)
                                    .is_some_and(|sectors| sectors.is_empty() || are_lost(volume, path, &sectors, lost))
                            }
                            (expected, found) => expected == found,
                        }
                })
        })
    }
}

/// Whether these sectors of a file are some that the disk has lost.
fn are_lost(volume: &mut Duff<Disk>, path: &str, sectors: &[usize], lost: &BTreeSet<u64>) -> bool {
    let runs = volume.runs(path).unwrap();
    let places: Vec<u64> = runs.into_iter().flat_map(|(start, count)| start..start + count as u64).collect();
    sectors.iter().all(|index| lost.contains(&places[*index]))
}

/// What came of a history.
#[derive(Debug, Default)]
pub struct Course {
    /// How often the power went.
    pub cuts: usize,
    /// How many changes the journal completed.
    pub replayed: usize,
    /// How many operations ended with an error of the disk, and how many
    /// because there was no room.
    pub errors: usize,
    pub full: usize,
}

impl Course {
    pub fn add(&mut self, other: Self) {
        self.cuts += other.cuts;
        self.replayed += other.replayed;
        self.errors += other.errors;
        self.full += other.full;
    }
}

/// Lets a volume with `free` free blocks live through `rounds` power cuts.
/// Whatever is wrong is a panic.
pub fn live(seed: u64, free: usize, trouble: usize, rounds: usize) -> Course {
    let mut course = Course::default();
    let mut dice = Rng::new(seed);
    let mut time = 1;
    TIME.set(time);
    let mut medium = new_volume(2048);
    let mut state = State::new();
    if free < 1500 {
        let disk = Disk::new(medium, 0, 0, usize::MAX);
        let mut volume = Duff::mount(disk.clone(), clock).unwrap();
        let blocks = volume.info().unwrap().free_bytes as usize / 4096;
        volume.create_contiguous(FILLER, ((blocks - free) * 4096) as u32).unwrap();
        volume.unmount().unwrap();
        medium = disk.power_off().medium;
    }
    let mut promise: Option<Promise> = None;
    let mut lost = BTreeSet::new();
    let mut round = 0;
    while round < rounds {
        let until_cut = if dice.chance(20) { dice.below(8) } else { dice.below(250) };
        let disk = Disk::new(medium.clone(), dice.next(), trouble, until_cut);
        let mut volume = match Duff::mount(disk.clone(), clock) {
            Ok(volume) => volume,
            Err(FsError::Disk(_)) if trouble > 0 => {
                Left { medium, .. } = disk.power_off();
                continue;
            }
            Err(error) => panic!("mount: {error}"),
        };
        // The same without any trouble.
        let mut other = Duff::mount(Disk::new(medium.clone(), 0, 0, usize::MAX), clock).unwrap();
        let found = state_of(&mut other).unwrap();
        if let Some(promise) = &promise {
            assert!(promise.holds(&mut other, &found, &lost), "{}", describe(promise, &found));
            other.settle().unwrap();
            check_image(&other.into_device().power_off().medium).unwrap();
        }
        if disk.is_cut() || volume.frozen {
            // The mount itself was cut short. Or something could not be read,
            // and then nothing may have been written.
            assert!(!volume.frozen || disk.0.borrow().until_cut == until_cut);
            Left { medium, .. } = disk.power_off();
            continue;
        }
        course.replayed += volume.replayed() as usize;
        assert!(!volume.needs_check(), "a check is needed: {:?}", volume.health());
        assert_eq!(disk.quietly(|| state_of(&mut volume).unwrap()), found);
        round += 1;
        state = found;
        let mut now = Promise { states: vec![state.clone()], overwritten: Overwritten::new() };

        for _ in 0..dice.below(120) {
            let action = Action::random(&mut dice, &state);
            time += 1;
            TIME.set(time);
            let after = action.after(&state);
            let result = action.take(&mut volume);
            let held = disk.quietly(|| state_of(&mut volume).unwrap());
            assert!(!volume.needs_check(), "{action:?}: {result:?}, {:?}", volume.health());
            // What the disk has now or may have if it goes on from here.
            now.states.push(after.clone());
            if let Action::Overwrite(path, ..) = &action {
                let contents = |state: &State| state[&path.to_lowercase()].contents.clone().unwrap();
                now.overwritten.push((contents(&state), contents(&after)));
            }
            match result {
                Ok(()) => assert!(held == after, "{action:?}"),
                Err(FsError::NoSpace) => {
                    course.full += 1;
                    assert!(held == state, "{action:?}: no space");
                }
                Err(FsError::Disk(_)) if trouble > 0 => {
                    course.errors += 1;
                    // It has happened or not, as far as anybody can see. Only
                    // what is changed in place can be half done.
                    let half = matches!(action, Action::Overwrite(..)) && {
                        let overwritten = vec![now.overwritten.last().unwrap().clone()];
                        let as_before = Promise { states: vec![state.clone()], overwritten };
                        as_before.holds(&mut volume, &held, &BTreeSet::new())
                    };
                    assert!(held == state || half, "{action:?}: {result:?}");
                }
                Err(error) => panic!("{action:?}: {error}"),
            }
            state = held;
            now.states.push(state.clone());
            if disk.is_cut() {
                break;
            }
            if result.is_ok() && matches!(action, Action::Sync | Action::Settle) {
                now = Promise { states: vec![state.clone()], overwritten: Overwritten::new() };
            }
        }
        course.cuts += 1;
        Left { medium, lost } = disk.power_off();
        promise = Some(now);
    }
    drop(state);
    course
}

/// What is wrong with what was found, beside the newest state it may have.
fn describe(promise: &Promise, found: &State) -> String {
    let expected = promise.states.last().unwrap();
    let mut words = vec![format!("none of {} states:", promise.states.len())];
    for (path, thing) in expected {
        match found.get(path) {
            None => words.push(format!("{path} is missing")),
            Some(other) if other == thing => {}
            Some(other) => {
                let size = |thing: &Thing| thing.contents.as_ref().map(Vec::len);
                let about = |thing: &Thing| {
                    format!("{:?} {:?} {:?} {:?}", thing.name, thing.access, thing.changed, size(thing))
                };
                words.push(format!("{path} is {} and not {}", about(other), about(thing)));
            }
        }
    }
    words.extend(found.keys().filter(|path| !expected.contains_key(*path)).map(|path| format!("{path} is there")));
    words.join(" ")
}

/// So many zeros have no sum in the log. That they are there has to be certain before
/// something says so.
#[test]
fn a_file_that_grows_by_more_than_the_log_has_sums_of_is_full_of_zeros() {
    const SIZE: usize = 17 << 20;
    let sound = {
        let medium = new_volume(24 * 256);
        let disk = Disk::new(medium, 0, 0, usize::MAX);
        let mut volume = Duff::mount(disk.clone(), clock).unwrap();
        // Where the zeros will be there is something else.
        volume.write("/noise", &vec![0xEE; SIZE + (3 << 20)], WriteMode::Replace).unwrap();
        volume.write("/file", b"short", WriteMode::Replace).unwrap();
        volume.remove("/noise").unwrap();
        volume.unmount().unwrap();
        disk.power_off().medium
    };
    let mut grown = 0;
    for seed in 0..24 {
        let disk = Disk::new(sound.clone(), seed, 0, usize::MAX);
        let mut volume = Duff::mount(disk.clone(), clock).unwrap();
        match seed % 2 {
            0 => volume.set_len("/file", SIZE as u64).unwrap(),
            _ => volume.write_at("/file", SIZE as u64 - 3, b"end").unwrap(),
        }
        let mut volume = Duff::mount(Disk::new(disk.power_off().medium, 0, 0, usize::MAX), clock).unwrap();
        let mut found = vec![1; SIZE + 1];
        let size = volume.read_at("/file", 0, &mut found).unwrap();
        assert_eq!(&found[..5], b"short");
        if size != 5 {
            assert_eq!(size, SIZE);
            let end = if seed % 2 == 0 { [0; 3] } else { *b"end" };
            assert!(found[5..SIZE - 3].iter().all(|&byte| byte == 0) && found[SIZE - 3..SIZE] == end, "{seed}");
            grown += 1;
        }
    }
    assert!((4..24).contains(&grown), "{grown}");
}
