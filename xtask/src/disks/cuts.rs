//! The volume of a machine as it would be if the power had gone at some moment of a
//! session that was recorded (`host-cuts`).
//!
//! The disk may carry out what it is told in any order. Only a flush is certain: all
//! that was written before it is on the medium then. So of what was written since the
//! last one there can be all, or nothing, or all but one write, or any choice of its
//! sectors ([`Left`]).
//!
//! DuffFS promises that such a volume is as it was after one of the changes that were
//! made to it, and not after one from before the last flush. No list of the changes
//! is needed to see whether that is so. A record of the journal is written after the
//! one before it, so a disk that had carried out everything in order, up to some
//! moment since the last flush, has the volume as it was after one of them. What a
//! cut has left has to be the same as one of these ([`Window::is_a_moment`]).
//!
//! A scenario that nobody records leaves one such volume, that of its end
//! ([`is_in_order`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::hash::{DefaultHasher, Hasher};
use std::path::Path;

use duffos_duff_reader::{self as reader, Date, Kind};
use duffos_fs::block::{BlockDevice, MemoryDisk, SECTOR_SIZE};
use duffos_fs::duff::Duff;
use duffos_fs::fat32::Fat32;
use duffos_fs::{FileSystem, FsError, Timestamp, VolumeKind};

use super::encrypted::{self, Key};
use super::files;
use super::overlay::Overlay;
use super::recording::{Event, Recording};
use super::second::Bytes;
use super::{ImageFile, load_partition, partition_named};
use crate::Result;

/// The file that is written to where it is, and not by way of the journal: the room
/// for the report of a panic. Any sector of it may be an old one or a new one.
const WRITTEN_IN_PLACE: &str = "/System/Logs/failure.raw";
/// The folder that a repair makes. There is never one after a power cut alone.
const RECOVERED: &str = "/Recovered";

/// Something on a volume.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    is_folder: bool,
    bytes: u64,
    /// A sum over what is in it.
    contents: u64,
    /// When that was changed last.
    changed: Option<Date>,
    /// Whose it is, and who may do what with it.
    access: (u32, u16),
}

/// Everything on a volume, by the paths.
type Tree = BTreeMap<String, Item>;

/// Somebody who reads a whole volume, and says what is wrong with it.
type Reader = fn(&mut dyn BlockDevice) -> Result<Tree>;

/// Everybody who can read a DuffFS volume. Each of them sees every volume that a cut
/// has left, and finds the same on it as the others.
const READERS: &[(&str, Reader)] =
    &[("the driver", read_with_the_driver), ("the reader made from the document", read_by_the_document)];

/// The driver of the kernel: it completes the journal, finds nothing wrong, and reads
/// all there is.
fn read_with_the_driver(disk: &mut dyn BlockDevice) -> Result<Tree> {
    let mut volume = Duff::mount(disk, || Timestamp::EPOCH).map_err(|e| e.to_string())?;
    if let Some(why) = volume.health().read_only {
        return Err(why.into());
    }
    if volume.superblock_restored() {
        return Err("one of its superblocks is damaged".into());
    }
    let report = volume.check(false, &mut |_| {}).map_err(|e| format!("the check: {e}"))?;
    if let Some(damage) = report.damage {
        return Err(format!("the check: {damage}").into());
    }
    let mut tree = Tree::new();
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        let path = if folder.is_empty() { "/" } else { &folder };
        for found in volume.list(path).map_err(|e| format!("{path}: {e}"))? {
            let path = format!("{folder}/{}", found.name);
            let contents = if found.is_dir {
                folders.push(path.clone());
                0
            } else if path == WRITTEN_IN_PLACE {
                0
            } else {
                sum_of(&mut volume, &path).map_err(|e| format!("{path}: {e}"))?
            };
            let access = volume.access(&path).map_err(|e| format!("{path}: {e}"))?;
            let changed = found.modified.map(|time| {
                let Timestamp { year, month, day, hour, minute, second } = time;
                Date { year: year.into(), month, day, hour, minute, second }
            });
            let access = (access.owner, access.mode);
            tree.insert(path, Item { is_folder: found.is_dir, bytes: found.size, contents, changed, access });
        }
    }
    if tree.len() != (report.files + report.folders) as usize {
        return Err(format!("{} files and folders are in its folders and {} in all", tree.len(), report.files + report.folders).into());
    }
    Ok(tree)
}

/// Somebody who knows `docs/DUFFFS.md` and has never seen the driver. The journal is
/// as the cut has left it, and there is nothing on the volume that is not written as
/// the document asks for.
fn read_by_the_document(disk: &mut dyn BlockDevice) -> Result<Tree> {
    let mut source = Bytes(disk);
    let volume = reader::read(&mut source)?;
    if !(volume.faults.is_empty() && volume.remarks.is_empty()) {
        return Err(format!("{}{}", volume.faults, volume.remarks).into());
    }
    let mut tree = Tree::new();
    for item in volume.tree() {
        let is_folder = item.node.kind == Kind::Folder;
        let mut sum = DefaultHasher::new();
        if !is_folder && item.path != WRITTEN_IN_PLACE {
            sum.write(&volume.contents(&mut source, item.node)?);
        }
        let contents = if is_folder || item.path == WRITTEN_IN_PLACE { 0 } else { sum.finish() };
        let bytes = if is_folder { 0 } else { item.node.size };
        let (changed, access) = (Some(Date::of(item.node.changed)), (item.node.owner, item.node.mode));
        tree.insert(item.path, Item { is_folder, bytes, contents, changed, access });
    }
    Ok(tree)
}

/// Shows a volume to each of the [`READERS`], who have to find the same.
fn read_by_everybody(disk: &mut dyn BlockDevice) -> Result<Tree> {
    let mut first: Option<Tree> = None;
    for (who, read) in READERS {
        // What one of them writes is not for the next one.
        let tree = read(&mut Overlay::new(&mut *disk)).map_err(|e| format!("{who}: {e}"))?;
        match &first {
            Some(first) if *first != tree => {
                let differ = difference(first, &tree);
                return Err(format!("{who} and {} do not find the same: {differ}", READERS[0].0).into());
            }
            Some(_) => {}
            None => first = Some(tree),
        }
    }
    first.ok_or_else(|| "nobody has read it".into())
}

/// A sum over what is in a file.
fn sum_of(volume: &mut impl FileSystem, path: &str) -> std::result::Result<u64, FsError> {
    let mut sum = DefaultHasher::new();
    let mut buffer = vec![0; 256 * 1024];
    let mut at = 0;
    loop {
        let count = volume.read_at(path, at, &mut buffer)?;
        if count == 0 {
            return Ok(sum.finish());
        }
        sum.write(&buffer[..count]);
        at += count as u64;
    }
}

/// What has reached the medium of the writes since the last flush. What nothing of
/// them leaves, and what all of them leave, are the moments of a [`Window`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Left {
    /// All of them.
    Everything,
    /// All but the one with this number among them.
    AllBut(usize),
    /// Some of their sectors, by dice that begin with this number.
    Sectors(u64),
}

/// A row of numbers that nobody could guess and that is the same in every run.
struct Dice(u64);

impl Dice {
    /// A number below `limit`.
    fn below(&mut self, limit: usize) -> usize {
        // The generator "splitmix64".
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ mixed >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ mixed >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((mixed ^ mixed >> 31) % limit.max(1) as u64) as usize
    }
}

/// What came of it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// How often the disk was told to write to the volume, and to empty its cache.
    pub writes: usize,
    pub flushes: usize,
    /// At how many moments the power went, and how many volumes that has left.
    pub cuts: usize,
    pub volumes: usize,
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} writes and {} flushes; the power went at {} moments and left {} volumes, each as it was after one of its changes",
            self.writes, self.flushes, self.cuts, self.volumes
        )
    }
}

/// The time between two flushes.
struct Window<'a> {
    /// What was on the medium at its start.
    base: &'a mut MemoryDisk,
    recording: &'a Recording,
    /// What was written since, as places on the volume.
    writes: Vec<(u64, std::ops::Range<usize>)>,
    /// What the volume holds if the disk has done so many of them, in order. Found
    /// out when somebody wants to know.
    moments: Vec<Option<Tree>>,
    /// The smallest piece that a disk writes whole, in sectors.
    piece: usize,
    /// How many volumes were read.
    volumes: usize,
    /// The key of the volume, if what lies on the disk is encrypted.
    key: Option<&'a Key>,
}

impl Window<'_> {
    /// Puts what is left on a disk of its own, and has everybody read it.
    fn read(&mut self, told: usize, left: Left) -> Result<Tree> {
        self.volumes += 1;
        let mut disk = Overlay::new(&mut *self.base);
        let mut dice = Dice(if let Left::Sectors(seed) = left { seed } else { 0 });
        for (number, (lba, data)) in self.writes[..told].iter().enumerate() {
            let data = self.recording.data(data);
            let is_whole = match left {
                Left::Everything => true,
                Left::AllBut(lost) => number != lost,
                Left::Sectors(_) => {
                    for (piece, data) in (0..).zip(data.chunks(self.piece * SECTOR_SIZE)) {
                        if dice.below(2) == 0 {
                            disk.write(lba + piece * self.piece as u64, data).map_err(|e| e.to_string())?;
                        }
                    }
                    false
                }
            };
            if is_whole {
                disk.write(*lba, data).map_err(|e| e.to_string())?;
            }
        }
        let tree = match self.key {
            Some(key) => read_by_everybody(&mut key.volume_of_data(disk)?)?,
            None => read_by_everybody(&mut disk)?,
        };
        if tree.contains_key(RECOVERED) {
            return Err(format!("something is in {RECOVERED}").into());
        }
        Ok(tree)
    }

    /// What the volume holds after so many of the writes, one after the other.
    fn moment(&mut self, told: usize) -> Result<&Tree> {
        if self.moments[told].is_none() {
            let tree = self.read(told, Left::Everything)?;
            self.moments[told] = Some(tree);
        }
        Ok(self.moments[told].as_ref().expect("it was just put there"))
    }

    /// Whether this is what the volume held at some moment since the last flush, and
    /// before the write with the number `told`.
    fn is_a_moment(&mut self, tree: &Tree, told: usize) -> Result<bool> {
        // The last ones are the likely ones, and so is the first one.
        for at in std::iter::once(0).chain((0..=told).rev()) {
            if self.moment(at)? == tree {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// What is not the same on two volumes, for a few of the paths.
fn difference(one: &Tree, other: &Tree) -> String {
    let paths: BTreeSet<&String> = one.keys().chain(other.keys()).filter(|path| one.get(*path) != other.get(*path)).collect();
    let say = |item: Option<&Item>| {
        let Some(Item { is_folder, bytes, contents, changed, access: (owner, mode) }) = item else {
            return "nothing".into();
        };
        let what = if *is_folder { "a folder".into() } else { format!("{bytes} bytes ({contents:016x})") };
        let changed = changed.map_or("no time".into(), |changed| changed.to_string());
        format!("{what} of {owner}, mode {mode}, {changed}")
    };
    let named: Vec<String> =
        paths.iter().take(5).map(|path| format!("{path} is {} and {}", say(one.get(*path)), say(other.get(*path)))).collect();
    format!("{}; {} in all", named.join(", "), paths.len())
}

/// Lets the power go at `cuts` moments of a recording, at every one without a number,
/// and looks at what is left of the volume in the partition `partition` of a disk.
/// `before` is the file of that disk as it was when the recording began.
pub fn look(before: &Path, partition: &str, recording: &Recording, sector_bytes: u32, cuts: Option<usize>) -> Result<Outcome> {
    if files::look_at(load_partition(before, partition)?, |files| Ok(files.kind()))? != VolumeKind::Duff {
        return Err("power cuts are looked at on a DuffFS volume; those of FAT32 are in the tests of crates/fs".into());
    }
    let place = partition_named(before, partition)?;
    let mut volume = ImageFile::open(before)?.contents(&place)?;
    // Of an encrypted one only the data count: no change of a file reaches the key area.
    let key = encrypted::key_of(&mut MemoryDisk::from_vec(volume.clone()))?;
    let first = match &key {
        Some(key) => {
            volume = volume[key.range()].to_vec();
            place.first_lba + key.first()
        }
        None => place.first_lba,
    };
    look_at(volume, first, recording, sector_bytes, cuts, key.as_ref())
}

/// Has everybody read the volume in the partition `partition` of a disk whose machine
/// has ended, however it did: nothing may be wrong with it. What the journal of a DuffFS
/// volume still has is completed in memory, and what a power cut leaves on a FAT32 volume
/// is no damage. An encrypted one is read as the system reads it.
pub fn is_in_order(disk: &Path, partition: &str, kind: VolumeKind) -> Result<()> {
    let mut volume = MemoryDisk::from_vec(load_partition(disk, partition)?);
    match kind {
        VolumeKind::Duff => read_by_everybody(&mut volume).map(drop),
        VolumeKind::Fat32 => {
            let (mut volume, rescue) = Fat32::open(volume, || Timestamp::EPOCH).map_err(|e| e.to_string())?;
            if rescue.is_some() {
                return Err("there is only a copy left of a part of it".into());
            }
            let report = volume.check().map_err(|e| format!("the check: {e}"))?;
            match report.damage.or(report.rescue.map(|_| "there is only a copy left of a part of it")) {
                Some(damage) => Err(format!("the check: {damage}").into()),
                None => Ok(()),
            }
        }
    }
}

/// Whether the file `path` has `text` in it on a disk whose power goes now, and of what
/// it was told since the last flush nothing has reached the medium. `before` is the
/// file of the disk as it was when the recording began.
pub fn is_safe(before: &Path, partition: &str, recording: &Recording, path: &str, text: &str) -> Result<bool> {
    let place = partition_named(before, partition)?;
    let mut volume = MemoryDisk::from_vec(ImageFile::open(before)?.contents(&place)?);
    let end = place.first_lba + place.sectors();
    let last_flush = recording.events.iter().rposition(|event| *event == Event::Flush).unwrap_or(0);
    for event in &recording.events[..last_flush] {
        if let Event::Write { lba, data } = event
            && (place.first_lba..end).contains(lba)
        {
            volume.write(lba - place.first_lba, recording.data(data)).map_err(|e| e.to_string())?;
        }
    }
    let contents = files::look_at(encrypted::decrypted(volume.into_vec())?, |files| files.read(path))?;
    Ok(String::from_utf8_lossy(&contents).contains(text))
}

/// The same for the bytes of a volume, which begins at the sector `first` of its disk. If they
/// are encrypted, `key` is theirs.
fn look_at(
    volume: Vec<u8>,
    first: u64,
    recording: &Recording,
    sector_bytes: u32,
    cuts: Option<usize>,
    key: Option<&Key>,
) -> Result<Outcome> {
    let mut base = MemoryDisk::from_vec(volume);
    let end = first + base.sector_count();
    let is_here = |event: &&Event| match event {
        Event::Write { lba, .. } => (first..end).contains(lba),
        Event::Flush => true,
    };
    let events: Vec<&Event> = recording.events.iter().filter(is_here).collect();
    let mut outcome = Outcome::default();
    // The moments are behind each of the writes: a flush alone changes nothing.
    let writes = events.iter().filter(|event| matches!(event, Event::Write { .. })).count();
    let cuts = cuts.unwrap_or(writes).min(writes);
    let is_cut = |write: usize| (write + 1) * cuts / writes.max(1) != write * cuts / writes.max(1);

    for window in events.split_inclusive(|event| **event == Event::Flush) {
        let writes: Vec<_> = window
            .iter()
            .filter_map(|event| match event {
                Event::Write { lba, data } => Some((lba - first, data.clone())),
                Event::Flush => None,
            })
            .collect();
        let count = writes.len();
        let mut window = Window {
            base: &mut base,
            recording,
            moments: vec![None; count + 1],
            writes,
            piece: sector_bytes as usize / SECTOR_SIZE,
            volumes: 0,
            key,
        };
        for told in 1..=count {
            let number = outcome.writes;
            outcome.writes += 1;
            if !is_cut(number) {
                continue;
            }
            outcome.cuts += 1;
            let (place, data) = window.writes[told - 1].clone();
            let what = |arrived: &str, error: &str| {
                let sectors = data.len() / SECTOR_SIZE;
                let sector = first + place;
                format!("the power went after write {number} ({sectors} sectors from sector {sector} of the disk), and of the {told} since the last flush had arrived {arrived}: {error}")
            };
            window.moment(0).map_err(|e| what("none", &e.to_string()))?;
            window.moment(told).map_err(|e| what("all", &e.to_string()))?;
            let mut dice = Dice(number as u64);
            // Of a single write that is missing the one before the last is tried, which
            // is where a flush was forgotten if one was, and any of them.
            let mut ways = Vec::new();
            if told > 1 {
                ways.extend([told - 2, dice.below(told)].map(|lost| (format!("all but write {}", number + 1 - told + lost), Left::AllBut(lost))));
            }
            ways.extend([1, 2].map(|more| (format!("some sectors (throw {more})"), Left::Sectors(number as u64 * 2 + more))));
            for (arrived, left) in ways {
                let tree = window.read(told, left).map_err(|e| what(&arrived, &e.to_string()))?;
                if !window.is_a_moment(&tree, told).map_err(|e| what(&arrived, &e.to_string()))? {
                    let differ = difference(window.moment(told)?, &tree);
                    return Err(what(&arrived, &format!("the volume is as it never was: {differ}")).into());
                }
            }
        }
        outcome.volumes += window.volumes;
        let writes = std::mem::take(&mut window.writes);
        for (lba, data) in writes {
            base.write(lba, recording.data(&data)).map_err(|e| e.to_string())?;
        }
    }
    outcome.flushes = events.len() - outcome.writes;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use duffos_fs::WriteMode;

    use super::super::recording::tests::Recorded;
    use super::*;

    /// Some minutes of somebody who works with files, on a new volume: what was on it
    /// at first, and what its disk was told.
    fn session() -> (Vec<u8>, Recording) {
        let sectors = 12 * 1024 * 1024 / SECTOR_SIZE as u64;
        let volume = files::new_volume(VolumeKind::Duff, sectors, 512, "TRIED").unwrap();
        let disk = Recorded::new(volume.clone());
        let mut duff = Duff::mount(disk.clone(), || Timestamp::EPOCH).unwrap();
        duff.create_dir("/Home").unwrap();
        for turn in 0..4u8 {
            duff.write("/Home/log.txt", &[turn; 3000], WriteMode::Append).unwrap();
            duff.write("/Home/new.txt", &[turn; 9000], WriteMode::Replace).unwrap();
            if turn % 2 == 0 {
                duff.sync().unwrap();
            }
            duff.replace("/Home/new.txt", "/Home/plan.txt").unwrap();
            duff.settle().unwrap();
        }
        duff.remove("/Home/log.txt").unwrap();
        duff.unmount().unwrap();
        (volume, disk.take())
    }

    /// Places on the disk are counted from its start, and the volume begins here.
    fn on_a_disk(recording: &mut Recording) -> u64 {
        for event in &mut recording.events {
            if let Event::Write { lba, .. } = event {
                *lba += 2048;
            }
        }
        2048
    }

    #[test]
    fn a_power_cut_leaves_the_volume_as_it_was_after_some_change() {
        let (volume, mut recording) = session();
        let first = on_a_disk(&mut recording);
        let all = look_at(volume.clone(), first, &recording, 512, None, None).unwrap();
        assert!(all.cuts == all.writes && all.writes > 40 && all.flushes > 10, "{all:?}");
        assert!(all.volumes > 3 * all.cuts, "{all:?}");
        let some = look_at(volume.clone(), first, &recording, 4096, Some(7), None).unwrap();
        assert_eq!((some.cuts, some.writes, some.flushes), (7, all.writes, all.flushes));
        // What is written to another partition is no matter.
        recording.events.retain(|event| *event == Event::Flush);
        let none = look_at(volume, first, &recording, 512, None, None).unwrap();
        assert_eq!((none.cuts, none.volumes, none.flushes), (0, 0, all.flushes));
    }

    /// The same session on a volume that is encrypted: what the disk was told is what the volume
    /// was told, and a sector that is missing spoils nothing beside it.
    #[test]
    fn a_power_cut_leaves_an_encrypted_volume_as_it_was_after_some_change() {
        let (volume, recording) = session();
        // A MiB in front of the volume, and the copy of the key area behind it.
        let sectors = (volume.len() / SECTOR_SIZE) as u64 + 2048 + 8;
        let mut partition = encrypted::around(volume, sectors);
        let secrets = encrypted::Secrets { password: "seven crows".into(), recovery_key: None, password_mib: None };
        encrypted::encrypt(&mut partition, "TRIED", &secrets, None).unwrap();
        let key = encrypted::key_of(&mut MemoryDisk::from_vec(partition.clone())).unwrap().unwrap();
        // Everything goes through the cipher on its way to the disk.
        let disk = Recorded::new(partition[key.range()].to_vec());
        let mut through = key.volume_of_data(disk.clone()).unwrap();
        for event in &recording.events {
            match event {
                Event::Write { lba, data } => through.write(*lba, recording.data(data)).unwrap(),
                Event::Flush => through.flush().unwrap(),
            }
        }
        let recording = disk.take();
        let all = look_at(partition[key.range()].to_vec(), 0, &recording, 512, Some(40), Some(&key)).unwrap();
        assert!(all.cuts == 40 && all.volumes > 3 * all.cuts, "{all:?}");
        // Without the key there is no volume.
        assert!(look_at(partition[key.range()].to_vec(), 0, &recording, 512, Some(1), None).is_err());
    }

    #[test]
    fn a_flush_that_was_forgotten_is_missed() {
        let (volume, recording) = session();
        let flushes: Vec<usize> =
            (0..recording.events.len()).filter(|at| recording.events[*at] == Event::Flush).collect();
        let mut missed = 0;
        for &at in &flushes {
            missed += usize::from(look_at(volume.clone(), 0, &recording.without(at), 512, None, None).is_err());
        }
        // Not every one of them is needed when nothing is lost but by a power cut.
        assert!(missed * 3 > flushes.len(), "{missed} of {}", flushes.len());
    }
}
