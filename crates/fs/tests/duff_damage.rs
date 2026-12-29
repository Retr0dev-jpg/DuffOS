//! Damaged DuffFS volumes, and what [`Duff::check`] makes of them:
//!
//! * every kind of block is damaged in every way, alone and in pairs, and what
//!   comes back is held against what was there;
//! * volumes that say things that cannot be, all with right sums: blocks that
//!   belong to two files, folders in circles, a name that is there twice;
//! * very many volumes with random damage;
//! * a check without a repair changes nothing, byte for byte;
//! * a disk that cannot read something, or does not take what is written.
//!
//! After each repair a checker written from `docs/DUFFFS.md` ([`duff_check`])
//! looks at the raw volume. What a power cut in the middle of a repair leaves is
//! tested in the crate itself (`src/duff/tests/repair.rs`), where a repair is
//! made of more records than it needs to be.

/// Only these of what the tests with power cuts have.
mod cut {
    pub mod model;
    mod rng;
    pub use rng::Rng;
}
#[path = "common/duff_check.rs"]
mod duff_check;
#[path = "common/full.rs"]
mod full;
#[path = "common/raw.rs"]
mod raw;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, SECTOR_SIZE};
use duffos_fs::duff::{Duff, DuffReport, Format, format, leave_report, report_text};
use duffos_fs::{Access, FileSystem, FsError, Timestamp, WriteMode, path};

use cut::Rng;
use cut::model::{Node, Tree, difference, driver_tree, read_all};
use duff_check::check_image;
use full::fill_up;
use raw::{BLOCK, BLOWS, Blow, Part, Raw, damage, extents_of, hit, put_name, put_u32, u32_at};
use raw::{CHANGED, EXTENTS, EXTENTS_HERE, FIRST_EXTENT, KIND, MODE, NAME, NAME_BYTES, PARENT, SIZE};

const REPLACE: WriteMode = WriteMode::Replace;
const CLOCK: Timestamp = Timestamp { year: 2026, month: 12, day: 23, hour: 21, minute: 30, second: 0 };

thread_local! {
    /// The minute of the clock.
    static MINUTE: Cell<u8> = const { Cell::new(0) };
}

fn clock() -> Timestamp {
    Timestamp { minute: MINUTE.get(), ..CLOCK }
}

const FORMAT: Format<'static> = Format { label: "", id: *b"another volume 1", made: CLOCK, owner: 1 };

fn new_volume(blocks: u64) -> Duff<MemoryDisk> {
    let mut disk = MemoryDisk::new(blocks * 8);
    format(&mut disk, &FORMAT, &mut |_, _| {}).unwrap();
    Duff::mount(disk, clock).unwrap()
}

fn mount(raw: &Raw) -> Duff<MemoryDisk> {
    Duff::mount(MemoryDisk::from_vec(raw.bytes.clone()), clock).unwrap()
}

fn unmount(mut volume: Duff<MemoryDisk>) -> Raw {
    volume.unmount().unwrap();
    Raw::new(volume.into_device().into_vec())
}

/// Blocks of the volume of these tests: 16 MiB, so that a folder can have more
/// than one block.
const BLOCKS: u64 = 4096;

/// A volume on which there is something of every kind, and no two files are the
/// same.
fn volume_with_everything() -> Raw {
    let mut rng = Rng::new(1);
    let mut volume = new_volume(BLOCKS);
    for folder in ["/Home", "/Home/Documents", "/Home/Music", "/Home/a", "/Home/a/b", "/Home/a/b/c", "/crowd"] {
        volume.create_dir(folder).unwrap();
    }
    for (path, bytes) in [
        ("/hello.txt", 900),
        ("/empty", 0),
        ("/big.bin", 70_000),
        ("/Home/Documents/plan.txt", 5000),
        ("/Home/Documents/letter.txt", 4096),
        ("/Home/a/b/c/deep.txt", 12_000),
        ("/Home/a/b/beside.txt", 300),
    ] {
        volume.write(path, &rng.bytes(bytes), REPLACE).unwrap();
    }
    // More than one block of a folder has room for.
    for number in 0..600 {
        volume.write(&format!("/crowd/{number}"), &rng.bytes(number % 9), REPLACE).unwrap();
    }
    // Two files in so many pieces that each has two extent blocks.
    for _ in 0..620 {
        volume.write("/Home/pieces", &rng.bytes(BLOCK), WriteMode::Append).unwrap();
        volume.write("/Home/a/gaps", &rng.bytes(BLOCK), WriteMode::Append).unwrap();
    }
    volume.set_access("/Home/Documents/plan.txt", Access { owner: 7, mode: 3 }).unwrap();
    let raw = unmount(volume);
    let checked = check_image(&raw.bytes).unwrap();
    assert!(checked.extent_blocks == 4 && checked.most_extents > 600, "{checked:?}");
    raw
}

/// What is said about a node, but for where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Is {
    kind: u8,
    access: Vec<u8>,
    size: u64,
    times: Vec<u8>,
    contents: Vec<u8>,
}

/// What a file or a folder of a sound volume is. The contents of a folder are
/// left out, for they are made anew.
fn what_is(raw: &Raw, number: u32) -> Is {
    let node = raw.node(number);
    let size = u64::from_le_bytes(node[SIZE..SIZE + 8].try_into().unwrap());
    let mut contents = Vec::new();
    if node[KIND] == 1 {
        for (start, count) in extents_of(raw, number).0 {
            contents.extend_from_slice(&raw.bytes[start as usize * BLOCK..][..count as usize * BLOCK]);
        }
        contents.truncate(size as usize);
    }
    let size = if node[KIND] == 1 { size } else { 0 };
    Is { kind: node[KIND], access: node[MODE..PARENT].to_vec(), size, times: node[32..48].to_vec(), contents }
}

fn name_of(raw: &Raw, number: u32) -> Vec<u8> {
    let node = raw.node(number);
    node[NAME..NAME + node[NAME_BYTES] as usize].to_vec()
}

/// Checks a volume, and looks at what is said meanwhile.
fn checked<D: BlockDevice>(volume: &mut Duff<D>, repair: bool) -> Result<DuffReport, FsError> {
    let mut said = 0;
    let report = volume.check(repair, &mut |now| {
        assert!(now > said && now <= 1000, "{now} after {said}");
        said = now;
    });
    assert!(report.is_err() || said == 1000, "{said} at the end");
    report
}

/// Checks a volume, repairs it, and looks whether it is in order then.
fn repair(damaged: &Raw) -> (DuffReport, Raw) {
    // What the mounting alone does to it.
    let plain = mount(damaged).into_device().into_vec();
    let mut volume = mount(damaged);
    let was_marked = volume.needs_check();
    let found = checked(&mut volume, false).unwrap();
    let health = volume.health();
    assert_eq!(health.read_only.is_some(), found.damage.is_some() || was_marked, "{health:?}, {found:?}");
    assert!(volume.into_device().into_vec() == plain, "a check has changed something");

    let mut volume = mount(damaged);
    let report = checked(&mut volume, true).unwrap();
    assert_eq!(report, found);
    assert!(!volume.needs_check() && !volume.is_in_repair());
    assert_eq!((volume.health().read_only, volume.health().marked), (None, false));
    let tree = driver_tree(&mut volume);
    // The system can go on with it.
    match volume.write("/after the repair", &[5; 5000], REPLACE) {
        Err(error) => assert!(error.is_full(), "{error}"),
        Ok(()) => volume.remove("/after the repair").unwrap(),
    }
    let repaired = unmount(volume);
    let right = check_image(&repaired.bytes).unwrap_or_else(|error| panic!("{error}, after {report:?}"));
    assert_eq!((right.files, right.folders), (report.files as usize, report.folders as usize));

    // There is nothing left to do.
    let mut volume = mount(&repaired);
    assert!(volume.replayed() == 0 && !volume.needs_check() && driver_tree(&mut volume) == tree);
    let again = checked(&mut volume, false).unwrap();
    let nothing = DuffReport { files: report.files, folders: report.folders, ..DuffReport::default() };
    assert_eq!(again, nothing);
    (report, repaired)
}

/// Looks whether everything that was whole on the damaged volume is as it was
/// before. `disturbed` are the nodes that the damage was about.
fn keeps_what_was_whole(
    before: &Raw,
    after: &Raw,
    disturbed: &BTreeSet<u32>,
    report: &DuffReport,
) -> Result<(), String> {
    let (names, moved) = (&report.renamed, &report.recovered);
    let (mut renamed, mut elsewhere) = (0, 0);
    for number in (3..before.field(56)).filter(|number| before.is_in_use(*number) && !disturbed.contains(number)) {
        if !after.is_in_use(number) {
            return Err(format!("node {number} is gone"));
        }
        if what_is(before, number) != what_is(after, number) {
            return Err(format!("node {number} is something else"));
        }
        elsewhere += u32::from(u32_at(before.node(number), PARENT) != u32_at(after.node(number), PARENT));
        renamed += u32::from(name_of(before, number) != name_of(after, number));
    }
    if elsewhere > moved.count || renamed > names.count + moved.count {
        return Err(format!("{elsewhere} are elsewhere, {renamed} have other names: {report:?}"));
    }
    Ok(())
}

// --- Volumes in order -------------------------------------------------------

#[test]
fn a_volume_in_order_is_left_as_it_is() {
    let base = volume_with_everything();
    let right = check_image(&base.bytes).unwrap();
    let mut volume = mount(&base);
    let tree = driver_tree(&mut volume);
    let report = checked(&mut volume, false).unwrap();
    let nothing =
        DuffReport { files: right.files as u32, folders: right.folders as u32, ..DuffReport::default() };
    assert_eq!(report, nothing);
    // The volume can still be used, and is no other.
    assert!(volume.health().read_only.is_none());
    assert!(volume.into_device().into_vec() == base.bytes);

    let mut volume = mount(&base);
    MINUTE.set(17);
    assert_eq!(checked(&mut volume, true).unwrap(), nothing);
    MINUTE.set(0);
    let after = unmount(volume);
    // Only a journal header is new. It says when the volume was checked.
    let changed: Vec<u32> =
        (0..BLOCKS as u32).filter(|number| base.block(*number) != after.block(*number)).collect();
    assert!(matches!(changed[..], [1 | 2]), "{changed:?}");
    let last_check = i64::from_le_bytes(after.block(changed[0])[24..32].try_into().unwrap());
    assert_eq!(last_check, 1_798_061_400 - 30 * 60 + 17 * 60);
    assert!(driver_tree(&mut mount(&after)) == tree);
}

#[test]
fn a_volume_can_be_checked_while_it_is_used() {
    let mut volume = new_volume(2048);
    volume.create_dir("/folder").unwrap();
    volume.write("/folder/old", &[1; 9000], REPLACE).unwrap();
    volume.sync().unwrap();
    // This is only in the log.
    volume.remove("/folder/old").unwrap();
    volume.write("/folder/new", &[2; 3000], REPLACE).unwrap();
    for repair in [false, true, false] {
        let report = checked(&mut volume, repair).unwrap();
        assert_eq!(report, DuffReport { files: 1, folders: 1, ..DuffReport::default() });
        volume.write("/folder/new", &[3; 3000], REPLACE).unwrap();
        assert_eq!(read_all(&mut volume, "/folder/new"), [3; 3000]);
    }
    // And no power cut has to do with it.
    let mut volume = Duff::mount(volume.into_device(), clock).unwrap();
    assert_eq!(read_all(&mut volume, "/folder/new"), [3; 3000]);
    check_image(&unmount(volume).bytes).unwrap();
}

// --- Damaged blocks, alone and in pairs -------------------------------------

/// Every part of the volume that there is something to say about.
fn parts_of(base: &Raw) -> Vec<Part> {
    let numbers = base.numbers();
    let blocks_of = |number: u32| -> Vec<u32> {
        extents_of(base, number).0.iter().flat_map(|(start, count)| *start..start + count).collect()
    };
    let newest = if base.bytes[BLOCK + 8..][..8] > base.bytes[2 * BLOCK + 8..][..8] { 1 } else { 2 };
    let mut parts = vec![
        Part::Block(0),
        Part::Block(BLOCKS as u32 - 1),
        // The header that counts, and the other one.
        Part::Block(newest),
        Part::Block(3 - newest),
        Part::Block(base.field(36)),
        Part::Block(base.field(44)),
        Part::Node(1),
        Part::Node(2),
        Part::Nodes(numbers["/Home/Documents"] / 8 * 8),
        Part::Nodes(numbers["/crowd/300"] / 8 * 8),
        Part::Folder(blocks_of(1)[0]),
        Part::Folder(blocks_of(2)[0]),
        Part::Folder(blocks_of(numbers["/crowd"])[0]),
        Part::Folder(blocks_of(numbers["/crowd"])[1]),
        Part::Folder(blocks_of(numbers["/Home/a"])[0]),
    ];
    for path in ["/hello.txt", "/empty", "/Home", "/Home/Music", "/Home/Documents/plan.txt", "/Home/a/b", "/crowd"] {
        parts.push(Part::Node(numbers[path]));
    }
    for path in ["/Home/pieces", "/Home/a/gaps"] {
        parts.push(Part::Node(numbers[path]));
        parts.extend(extents_of(base, numbers[path]).1.iter().map(|block| Part::Extents(numbers[path], *block)));
    }
    parts
}

/// Damages a volume in these ways and looks what is left.
fn try_blows(base: &Raw, blows: &[(Part, Blow)], rng: &mut Rng) -> Result<DuffReport, String> {
    let mut damaged = base.clone();
    blows.iter().for_each(|(part, blow)| damage(&mut damaged, *part, *blow, rng));
    // Without any superblock there is nothing to say where anything is.
    let superblocks = [Part::Block(0), Part::Block(BLOCKS as u32 - 1)];
    if superblocks.iter().all(|part| blows.iter().any(|blow| blow.0 == *part)) {
        return match Duff::mount(MemoryDisk::from_vec(damaged.bytes), clock) {
            Err(FsError::Corrupt(_) | FsError::Unsupported(_)) => Ok(DuffReport::default()),
            _ => Err("it is mounted without a superblock".into()),
        };
    }
    let (report, after) = repair(&damaged);
    // What a journal without its header still had is whole again when the volume
    // is mounted.
    let damaged = Raw::new(mount(&damaged).into_device().into_vec());
    let is_whole = |number: &u32| base.block(*number) == damaged.block(*number);
    let is_lost = |number: &u32| base.is_in_use(*number) && !damaged.is_in_use(*number);
    let lost: BTreeSet<u32> = (3..base.field(56)).filter(is_lost).collect();
    let shorter = blows.iter().filter_map(|(part, _)| match part {
        Part::Extents(node, block) if !lost.contains(node) && !is_whole(block) => Some(*node),
        _ => None,
    });
    let mut disturbed: BTreeSet<u32> = shorter.collect();
    // A folder that is lost and had something in it is made again, under the
    // same number.
    let parents: BTreeSet<u32> = (3..base.field(56))
        .filter(|number| base.is_in_use(*number) && !lost.contains(number))
        .map(|number| u32_at(base.node(number), PARENT))
        .collect();
    let again = lost.intersection(&parents).count() as u32;
    // That there was something else is known from the map, or else from the
    // folder it was in.
    let has_map = is_whole(&base.field(44));
    let is_known = |number: &&u32| {
        let parent = u32_at(base.node(**number), PARENT);
        !parents.contains(number) && (has_map || damaged.is_in_use(parent))
    };
    let known = lost.iter().filter(is_known).count() as u32;
    let expected = (known, again, disturbed.len() as u32, 0);
    let found = (report.lost.count, report.recovered.count, report.shortened.count, report.renamed.count);
    if found != expected {
        return Err(format!("{expected:?} are expected to be lost, recovered, shorter, renamed: {report:?}"));
    }
    // What has lost its end still has its beginning.
    for number in &disturbed {
        let (old, new) = (what_is(base, *number), what_is(&after, *number));
        let is_beginning = new.contents.len() < old.contents.len() && old.contents.starts_with(&new.contents);
        if !is_beginning || new.access != old.access {
            return Err(format!("node {number} has {} bytes now", new.contents.len()));
        }
    }
    disturbed.extend(&lost);
    keeps_what_was_whole(base, &after, &disturbed, &report)?;
    Ok(report)
}

#[test]
fn every_kind_of_block_can_be_damaged() {
    let base = volume_with_everything();
    let numbers = base.numbers();
    let mut rng = Rng::new(2);
    for part in parts_of(&base) {
        for blow in BLOWS {
            let report = try_blows(&base, &[(part, blow)], &mut rng);
            let report = report.unwrap_or_else(|error| panic!("{part:?}, {blow:?}: {error}"));
            // What the mounting puts right by itself is not damage any more.
            let is_healed = matches!(part, Part::Block(0..=2)) || part == Part::Block(BLOCKS as u32 - 1);
            assert_eq!(report.damage.is_some(), !is_healed, "{part:?}, {blow:?}: {report:?}");
            let place = |path: &str| part == Part::Node(numbers[path]);
            if place("/Home/Documents/plan.txt") {
                assert_eq!(report.lost.first, ["/Home/Documents"]);
            } else if place("/Home/a/b") {
                assert_eq!(report.recovered.first, [format!("/Recovered/folder {}", numbers["/Home/a/b"])]);
            } else if let Part::Extents(node, _) = part {
                let path = if node == numbers["/Home/pieces"] { "/Home/pieces" } else { "/Home/a/gaps" };
                assert_eq!(report.shortened.first, [path]);
            }
        }
    }
}

#[test]
fn two_blocks_can_be_damaged_at_once() {
    let base = volume_with_everything();
    let parts = parts_of(&base);
    let mut rng = Rng::new(3);
    let mut count = 0;
    for (index, first) in parts.iter().enumerate() {
        for second in &parts[index + 1..] {
            // One that is a part of the other is no pair.
            let (Part::Node(node), Part::Nodes(nodes)) = (first.min(second), first.max(second)) else {
                count += try_pair(&base, *first, *second, &mut rng);
                continue;
            };
            if !(*nodes..nodes + 8).contains(node) {
                count += try_pair(&base, *first, *second, &mut rng);
            }
        }
    }
    println!("{count} pairs");
    assert!(count > 300);
}

fn try_pair(base: &Raw, first: Part, second: Part, rng: &mut Rng) -> usize {
    let blows = [(first, *rng.pick(&BLOWS)), (second, *rng.pick(&BLOWS))];
    try_blows(base, &blows, rng).unwrap_or_else(|error| panic!("{blows:?}: {error}"));
    1
}

// --- Things that cannot be, with right sums ---------------------------------

/// A volume that is damaged by hand, and what it holds.
struct Case {
    raw: Raw,
    numbers: BTreeMap<String, u32>,
    /// What it has to hold in the end.
    tree: Tree,
}

impl Case {
    fn new(base: &Raw) -> Self {
        Self { raw: base.clone(), numbers: base.numbers(), tree: driver_tree(&mut mount(base)) }
    }

    fn change(&mut self, path: &str, change: impl FnOnce(&mut [u8])) {
        self.raw.change_node(if path == "/" { 1 } else { self.numbers[path] }, change);
    }

    /// Where the contents of something begin that are in one piece.
    fn start(&self, path: &str) -> u32 {
        u32_at(self.raw.node(self.numbers[path]), FIRST_EXTENT)
    }

    fn extent_block(&self, path: &str, index: usize) -> u32 {
        extents_of(&self.raw, self.numbers[path]).1[index]
    }

    /// The block of a folder that has only one.
    fn folder_block(&self, path: &str) -> u32 {
        extents_of(&self.raw, if path == "/" { 1 } else { self.numbers[path] }).0[0].0
    }

    /// Only this much of a file will be left.
    fn cut(&mut self, path: &str, bytes: usize) {
        let Node::File(contents) = &mut self.tree.get_mut(&path.to_lowercase()).unwrap().1 else { panic!("{path}") };
        assert!(contents.len() > bytes);
        contents.truncate(bytes);
    }

    /// Something will be at another place, with everything in it.
    fn moves(&mut self, from: &str, to: &str) {
        for folder in to.match_indices('/').skip(1).map(|(at, _)| &to[..at]) {
            let name = folder.rsplit('/').next().unwrap().to_string();
            self.tree.entry(folder.to_lowercase()).or_insert((name, Node::Folder));
        }
        let from = from.to_lowercase();
        let is_moved = |key: &String| *key == from || key.starts_with(&format!("{from}/"));
        for key in self.tree.keys().filter(|key| is_moved(key)).cloned().collect::<Vec<_>>() {
            let (name, node) = self.tree.remove(&key).unwrap();
            let name = if key == from { to.rsplit('/').next().unwrap().to_string() } else { name };
            assert!(self.tree.insert(format!("{}{}", to.to_lowercase(), &key[from.len()..]), (name, node)).is_none());
        }
    }

    /// The change that moves something into the attic. With `is_lost` the disk has
    /// lost the block of the folder it was in.
    fn remove(&mut self, path: &str, is_lost: bool) {
        let number = self.numbers[path];
        self.change(path, |node| put_u32(node, PARENT, 2));
        let place = |block: &[u8], number| (16..BLOCK).step_by(8).find(|at| u32_at(block, at + 4) == number).unwrap();
        let (folder, attic) = (self.folder_block(path::parent(path)), extents_of(&self.raw, 2).0[0].0);
        let mut entry = [0; 8];
        self.raw.change_block(folder, |block| {
            let place = place(block, number);
            entry.copy_from_slice(&block[place..place + 8]);
            if !is_lost {
                block[place..place + 8].fill(0);
                put_u32(block, 12, u32_at(block, 12) - 1);
            }
        });
        self.raw.change_block(attic, |block| {
            let place = place(block, 0);
            block[place..place + 8].copy_from_slice(&entry);
            put_u32(block, 12, u32_at(block, 12) + 1);
        });
    }

    /// Lets the volume say that it needs a check, so that a start leaves it as it
    /// is.
    fn mark(&mut self) {
        [1, 2].into_iter().for_each(|header| self.raw.change_block(header, |block| put_u32(block, 16, 1)));
    }

    /// Repairs the volume, which has to hold what is expected then.
    #[track_caller]
    fn repaired(self) -> DuffReport {
        let (report, after) = repair(&self.raw);
        assert!(report.damage.is_some());
        let tree = driver_tree(&mut mount(&after));
        assert!(tree == self.tree, "{}, with {report:?}", difference(&self.tree, &tree));
        report
    }
}

/// How many are shorter, lost, recovered, renamed.
fn counts(report: &DuffReport) -> [u32; 4] {
    [report.shortened.count, report.lost.count, report.recovered.count, report.renamed.count]
}

#[test]
fn a_block_belongs_to_one_file() {
    let base = volume_with_everything();
    let (big, deep) = ("/big.bin", "/Home/a/b/c/deep.txt");
    let later = |node: &mut [u8]| node[CHANGED] += 1;

    // Whoever was changed last has it.
    let shares = |case: &mut Case| {
        let start = case.start(big);
        case.change(deep, |node| put_u32(node, FIRST_EXTENT, start + 5));
    };
    let mut case = Case::new(&base);
    shares(&mut case);
    case.change(big, later);
    case.cut(deep, 0);
    let report = case.repaired();
    assert_eq!((counts(&report), report.damage), ([1, 0, 0, 0], Some("a block that belongs to two files")));
    assert_eq!(report.shortened.first, [deep]);

    let mut case = Case::new(&base);
    shares(&mut case);
    case.change(deep, later);
    let there = case.start(big) as usize * BLOCK + 5 * BLOCK;
    let contents = case.raw.bytes[there..there + 12_000].to_vec();
    case.tree.insert(deep.to_lowercase(), ("deep.txt".into(), Node::File(contents)));
    case.cut(big, 5 * BLOCK);
    assert_eq!(case.repaired().shortened.first, [big]);

    // One that neither the map nor its folder knows of is left from something
    // that was removed. It does not get it, however new it says it is.
    let mut case = Case::new(&base);
    let free = (3..).find(|number| !base.is_in_use(*number)).unwrap();
    let node = base.node(case.numbers[big]).to_vec();
    case.raw.change_node(free, |stale| {
        stale.copy_from_slice(&node);
        put_u32(stale, 4, free);
        put_name(stale, b"stale");
        stale[CHANGED] += 50;
    });
    case.tree.insert("/stale".into(), ("stale".into(), Node::File(Vec::new())));
    assert_eq!(case.repaired().shortened.first, ["/stale"]);

    // Nor does one that was removed and waits in the attic: it is gone in the end,
    // and the block with it.
    let mut case = Case::new(&base);
    let start = case.start(big);
    case.change("/hello.txt", |node| {
        later(node);
        put_u32(node, FIRST_EXTENT, start + 5);
    });
    case.remove("/hello.txt", false);
    case.mark();
    case.tree.remove("/hello.txt");
    let (report, after) = repair_with_attic(&case.raw);
    assert_eq!((counts(&report), report.damage), ([0; 4], Some("a block that belongs to two files")));
    let tree = driver_tree(&mut mount(&after));
    assert!(tree == case.tree, "{}", difference(&case.tree, &tree));

    // The same block twice in one file.
    let mut case = Case::new(&base);
    let start = case.start(big);
    case.change(big, |node| {
        node[EXTENTS] = 2;
        node[EXTENTS_HERE] = 2;
        put_u32(node, FIRST_EXTENT + 4, 10);
        put_u32(node, FIRST_EXTENT + 8, start + 7);
        put_u32(node, FIRST_EXTENT + 12, 8);
    });
    case.cut(big, 10 * BLOCK);
    assert_eq!(counts(&case.repaired()), [1, 0, 0, 0]);
}

#[test]
fn a_block_that_says_whose_it_is_stays_there() {
    let base = volume_with_everything();
    let newest = |node: &mut [u8]| node[CHANGED] += 100;
    // Contents on the block of a folder, and on extent blocks: the one of
    // another file, and one of its own.
    for (path, other) in [("/", "/"), ("/", "/Home/a"), ("/Home/pieces", ""), ("/Home/a/gaps", "")] {
        let mut case = Case::new(&base);
        let block = if other.is_empty() { case.extent_block(path, 1) } else { case.folder_block(other) };
        case.change("/hello.txt", |node| {
            newest(node);
            put_u32(node, FIRST_EXTENT, block);
        });
        case.cut("/hello.txt", 0);
        assert_eq!(counts(&case.repaired()), [1, 0, 0, 0], "{path}, {other}");
    }
    let mut case = Case::new(&base);
    let block = case.extent_block("/Home/pieces", 0);
    case.change("/Home/pieces", |node| put_u32(node, FIRST_EXTENT + 3 * 8, block));
    case.cut("/Home/pieces", 3 * BLOCK);
    assert_eq!(counts(&case.repaired()), [1, 0, 0, 0]);

    // A folder that says the contents of a file are its own lets go of them,
    // and one that has the block of another folder.
    for other in ["/Home/a/b/c", "/hello.txt"] {
        let mut case = Case::new(&base);
        let block = case.start(other);
        case.change("/Home/a/b", |node| {
            newest(node);
            put_u32(node, FIRST_EXTENT, block);
        });
        assert_eq!(counts(&case.repaired()), [0; 4], "{other}");
    }
    // The same block twice in a folder, and one more that is another's.
    let mut case = Case::new(&base);
    let (own, other) = (case.folder_block("/Home/a/b"), case.start("/hello.txt"));
    case.change("/Home/a/b", |node| {
        node[SIZE..SIZE + 8].copy_from_slice(&(3 * BLOCK as u64).to_le_bytes());
        node[EXTENTS] = 3;
        node[EXTENTS_HERE] = 3;
        for (index, start) in [own, other, own].into_iter().enumerate() {
            put_u32(node, FIRST_EXTENT + index * 8, start);
            put_u32(node, FIRST_EXTENT + index * 8 + 4, 1);
        }
    });
    assert_eq!(counts(&case.repaired()), [0; 4]);
}

/// Two extents of a list can be neighbours on the disk. The driver makes one of
/// them, but another writer need not. Then a folder has an extent block that it
/// would not have if a repair made one of them.
#[test]
fn a_folder_keeps_extents_that_are_neighbours() {
    // So many blocks that a folder can have fifteen.
    let mut volume = new_volume(29_000);
    volume.create_dir("/wide").unwrap();
    for (path, bytes) in [("/wide/file", 5000), ("/one", 9000), ("/two", 9000)] {
        volume.write(path, &vec![bytes as u8; bytes], REPLACE).unwrap();
    }
    let mut raw = unmount(volume);
    let number = raw.numbers()["/wide"];
    let own = extents_of(&raw, number).0[0].0;
    let first = 28_000;
    let copy = raw.block(own).to_vec();
    for index in 0..15 {
        raw.change_block(first + index, |block| {
            block.copy_from_slice(&copy);
            if index > 0 {
                block[12..].fill(0);
            }
        });
    }
    raw.change_block(first + 15, |block| {
        block[4..8].copy_from_slice(b"DEXT");
        [(8, number), (20, 1), (24, first + 14), (28, 1)].into_iter().for_each(|(at, value)| put_u32(block, at, value));
    });
    raw.change_node(number, |node| {
        put_u32(node, SIZE, 15 * BLOCK as u32);
        put_u32(node, 48, first + 15);
        (node[EXTENTS], node[EXTENTS_HERE]) = (15, 14);
        for index in 0..14 {
            put_u32(node, FIRST_EXTENT + index * 8, first + index as u32);
            put_u32(node, FIRST_EXTENT + index * 8 + 4, 1);
        }
    });
    raw.change_block(raw.field(36), |map| {
        map[16 + own as usize / 8] &= !(1 << (own % 8));
        map[16 + first as usize / 8..][..2].fill(0xFF);
    });
    check_image(&raw.bytes).unwrap();
    assert_eq!(checked(&mut mount(&raw), false).unwrap().damage, None);

    let mut case = Case::new(&raw);
    case.change("/wide", |node| node[MODE + 1] = 1);
    assert_eq!(counts(&case.repaired()), [0; 4]);
    // The folder has nothing to do with the damage.
    let mut case = Case::new(&raw);
    let start = case.start("/one");
    case.change("/two", |node| {
        put_u32(node, FIRST_EXTENT, start);
        node[CHANGED] -= 1;
    });
    case.cut("/two", 0);
    assert_eq!(counts(&case.repaired()), [1, 0, 0, 0]);
    // It has one block more, which belongs to somebody else.
    let mut case = Case::new(&raw);
    let start = case.start("/one");
    case.change("/wide", |node| put_u32(node, FIRST_EXTENT + 8 * 5, start));
    assert_eq!(counts(&case.repaired()), [0; 4]);
}

#[test]
fn folders_in_circles_come_back() {
    let base = volume_with_everything();
    let into = |parent: u32| move |node: &mut [u8]| put_u32(node, PARENT, parent);
    // a is in c, which is in b, which is in a.
    let mut case = Case::new(&base);
    let inner = case.numbers["/Home/a/b/c"];
    case.change("/Home/a", into(inner));
    let numbers = ["/Home/a", "/Home/a/b", "/Home/a/b/c"].map(|path| case.numbers[path]);
    assert!(numbers.is_sorted());
    case.moves("/Home/a", "/Recovered/a");
    let report = case.repaired();
    assert_eq!((counts(&report), &report.recovered.first[..]), ([0, 0, 1, 0], &["/Recovered/a".to_string()][..]));

    // A folder that is in itself, with something in it.
    let mut case = Case::new(&base);
    let own = case.numbers["/Home/Documents"];
    case.change("/Home/Documents", into(own));
    case.moves("/Home/Documents", "/Recovered/Documents");
    assert_eq!(counts(&case.repaired()), [0, 0, 1, 0]);

    // Something in a file, in what is not on the volume at all, and in the attic
    // though the attic does not know of it. That one was not removed by anybody.
    for parent in [0, 2, base.field(56), u32::MAX, base.numbers()["/hello.txt"]] {
        for (path, place) in [("/Home/a", "/Recovered/a"), ("/big.bin", "/Recovered/big.bin")] {
            let mut case = Case::new(&base);
            case.change(path, into(parent));
            case.moves(path, place);
            assert_eq!(counts(&case.repaired()), [0, 0, 1, 0], "{path} in {parent}");
        }
    }
}

#[test]
fn what_was_removed_does_not_come_back() {
    let base = volume_with_everything();
    // The power went after the change that has moved it into the attic. Once
    // more with a disk that has lost the block of the folder it was in, and with
    // a volume that is not to be changed before a repair.
    for (is_lost, is_marked) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut case = Case::new(&base);
        ["/Home/a", "/hello.txt"].into_iter().for_each(|path| case.remove(path, is_lost));
        // Nothing is in a folder that is removed. If there is something
        // nevertheless, it does not go with it. The start has removed the folder
        // already if it may write.
        if is_marked {
            case.mark();
            case.moves("/Home/a/b", "/Recovered/b");
            case.moves("/Home/a/gaps", "/Recovered/gaps");
            case.tree.remove("/home/a");
        } else {
            let place = format!("/Recovered/folder {}", case.numbers["/Home/a"]);
            case.moves("/Home/a", &place);
        }
        case.tree.remove("/hello.txt");
        let (report, after) = repair_with_attic(&case.raw);
        assert_eq!(counts(&report), [0, 0, 1 + u32::from(is_marked), 0], "{is_lost}, {is_marked}");
        let tree = driver_tree(&mut mount(&after));
        assert!(tree == case.tree, "{}", difference(&case.tree, &tree));
    }
}

/// As [`repair`], for a volume with something in the attic: the repair looks at
/// it as it is, and what is there goes afterwards.
fn repair_with_attic(damaged: &Raw) -> (DuffReport, Raw) {
    let mut volume = mount(damaged);
    let report = checked(&mut volume, true).unwrap();
    let after = unmount(volume);
    let right = check_image(&after.bytes).unwrap();
    assert_eq!((right.files, right.folders), (report.files as usize, report.folders as usize));
    (report, after)
}

#[test]
fn a_folder_that_is_gone_is_made_again() {
    let base = volume_with_everything();
    let mut rng = Rng::new(4);
    // The names of the folders are gone, the names in them are not.
    let mut case = Case::new(&base);
    let [documents, a] = ["/Home/Documents", "/Home/a"].map(|path| case.numbers[path]);
    damage(&mut case.raw, Part::Node(documents), Blow::Bit, &mut rng);
    damage(&mut case.raw, Part::Node(a), Blow::Zeros, &mut rng);
    let places = [documents, a].map(|number| format!("/Recovered/folder {number}"));
    case.moves("/Home/Documents", &places[0]);
    case.moves("/Home/a", &places[1]);
    let raw = case.raw.clone();
    let report = case.repaired();
    assert_eq!((counts(&report), &report.recovered.first), ([0, 0, 2, 0], &places.to_vec()));
    // Whose it is it has from what was in it. `/Recovered` is of the system, for there are
    // things of everybody in it.
    let mut volume = mount(&raw);
    checked(&mut volume, true).unwrap();
    assert_eq!(volume.access(&places[1]), Ok(Access { owner: 1, mode: 15 }));
    assert_eq!(volume.access("/Recovered"), Ok(Access { owner: 0, mode: 3 }));
    let kept = format!("{}/plan.txt", places[0]);
    assert_eq!(volume.access(&kept), Ok(Access { owner: 7, mode: 3 }));

    // Another repair uses the same folder, and names that are taken there stay.
    volume.write("/Recovered/hello.txt", b"another one", REPLACE).unwrap();
    let raw = unmount(volume);
    let mut case = Case::new(&raw);
    case.change("/hello.txt", |node| put_u32(node, PARENT, 0));
    case.moves("/hello.txt", "/Recovered/hello 2.txt");
    let report = case.repaired();
    assert_eq!(report.recovered.first, ["/Recovered/hello 2.txt"]);

    // The name is taken by a file.
    let mut volume = mount(&base);
    volume.write("/RECOVERED", b"mine", REPLACE).unwrap();
    let raw = unmount(volume);
    let mut case = Case::new(&raw);
    case.change("/hello.txt", |node| put_u32(node, PARENT, 0));
    case.moves("/hello.txt", "/Recovered 2/hello.txt");
    assert_eq!(counts(&case.repaired()), [0, 0, 1, 0]);

    // The root folder itself, and the attic with it: everybody can use it then.
    let mut case = Case::new(&base);
    damage(&mut case.raw, Part::Node(1), Blow::Bit, &mut rng);
    damage(&mut case.raw, Part::Node(2), Blow::Bit, &mut rng);
    let mut volume = mount(&case.raw);
    assert!(volume.list("/").is_err());
    assert_eq!(counts(&checked(&mut volume, true).unwrap()), [0; 4]);
    assert_eq!(volume.access("/"), Ok(Access { owner: 0, mode: 15 }));
    assert_eq!(counts(&case.repaired()), [0; 4]);
}

#[test]
fn names_that_cannot_be_are_replaced() {
    let base = volume_with_everything();
    // The same as another one, in any spelling. The one that its folder knows by
    // that name keeps it, though the other one is in the folder as well.
    let mut case = Case::new(&base);
    case.change("/Home/Documents/plan.txt", |node| put_name(node, b"LETTER.txt"));
    case.moves("/Home/Documents/plan.txt", "/Home/Documents/LETTER 2.txt");
    let report = case.repaired();
    assert_eq!((counts(&report), report.damage), ([0, 0, 0, 1], Some("a name that is there twice")));

    // Many with one name, and one that has the next name already.
    let mut case = Case::new(&base);
    case.change("/crowd/7", |node| put_name(node, b"same 2"));
    case.moves("/crowd/7", "/crowd/same 2");
    let mut paths: Vec<String> = (100..104).map(|number| format!("/crowd/{number}")).collect();
    paths.sort_by_key(|path| case.numbers[path]);
    for (path, name) in paths.iter().zip(["same", "same 3", "same 4", "same 5"]) {
        case.change(path, |node| put_name(node, b"same"));
        case.moves(path, &format!("/crowd/{name}"));
    }
    let report = case.repaired();
    assert_eq!(report.renamed.first, ["/crowd/same 3", "/crowd/same 4", "/crowd/same 5"]);

    // As long as a name can be, with letters that must not be cut in two.
    let long = "é".repeat(127);
    let mut case = Case::new(&base);
    let mut paths = ["/crowd/1", "/crowd/2"];
    paths.sort_by_key(|path| case.numbers[*path]);
    for (path, name) in paths.iter().zip([long.clone(), format!("{} 2", "é".repeat(126))]) {
        case.change(path, |node| put_name(node, long.as_bytes()));
        case.moves(path, &format!("/crowd/{name}"));
    }
    assert_eq!(counts(&case.repaired()), [0, 0, 0, 1]);

    // None at all, or none that can be.
    for name in [&b""[..], b"..", b"a/b", b"\xFF\xFE", b"dot.", b" x"] {
        let mut case = Case::new(&base);
        let numbers = ["/Home/Documents", "/Home/a/b/beside.txt"].map(|path| case.numbers[path]);
        case.change("/Home/Documents", |node| put_name(node, name));
        case.change("/Home/a/b/beside.txt", |node| put_name(node, name));
        case.moves("/Home/Documents", &format!("/Home/folder {}", numbers[0]));
        case.moves("/Home/a/b/beside.txt", &format!("/Home/a/b/file {}", numbers[1]));
        assert_eq!(counts(&case.repaired()), [0, 0, 0, 2], "{name:?}");
    }
}

#[test]
fn a_node_that_contradicts_itself_keeps_what_makes_sense() {
    let base = volume_with_everything();
    let put_size = |size: u64| move |node: &mut [u8]| node[SIZE..SIZE + 8].copy_from_slice(&size.to_le_bytes());
    // Longer than its blocks, and shorter.
    for size in [70_000 + BLOCK as u64, u64::MAX] {
        let mut case = Case::new(&base);
        case.change("/big.bin", put_size(size));
        let raw = case.raw.clone();
        let report = Case { tree: longer(&case.tree, &raw, case.start("/big.bin")), ..case }.repaired();
        assert_eq!(counts(&report), [1, 0, 0, 0]);
    }
    let mut case = Case::new(&base);
    case.change("/big.bin", put_size(9000));
    case.cut("/big.bin", 9000);
    assert_eq!(counts(&case.repaired()), [0; 4]);
    for (path, size) in [("/Home", 4000), ("/Home", 0), ("/crowd", 1 << 40), ("/", 9 << 50), ("/", 1)] {
        let mut case = Case::new(&base);
        case.change(path, put_size(size));
        assert_eq!(counts(&case.repaired()), [0; 4], "{path}, {size}");
    }

    // The number of extents, the first of them, the first extent block.
    let mut case = Case::new(&base);
    case.change("/Home/pieces", |node| put_u32(node, EXTENTS, 14));
    case.cut("/Home/pieces", 14 * BLOCK);
    assert_eq!(counts(&case.repaired()), [1, 0, 0, 0]);
    let mut case = Case::new(&base);
    case.change("/Home/pieces", |node| put_u32(node, EXTENTS, 20));
    // An extent block that has more of them than that is not the right one.
    case.cut("/Home/pieces", 14 * BLOCK);
    assert_eq!(counts(&case.repaired()), [1, 0, 0, 0]);
    let mut case = Case::new(&base);
    case.change("/Home/pieces", |node| node[EXTENTS_HERE] = 5);
    case.cut("/Home/pieces", 5 * BLOCK);
    assert_eq!(counts(&case.repaired()), [1, 0, 0, 0]);
    let mut case = Case::new(&base);
    case.change("/big.bin", |node| {
        node[EXTENTS] = 0;
        node[EXTENTS_HERE] = 200;
    });
    assert_eq!(counts(&case.repaired()), [0; 4]);
    for (start, count) in [(5, 18), (BLOCKS as u32 - 3, 18), (u32::MAX, u32::MAX), (0, 0)] {
        let mut case = Case::new(&base);
        case.change("/big.bin", |node| {
            put_u32(node, FIRST_EXTENT, start);
            put_u32(node, FIRST_EXTENT + 4, count);
        });
        case.cut("/big.bin", 0);
        assert_eq!(counts(&case.repaired()), [1, 0, 0, 0], "{start}, {count}");
    }

    // Extent blocks that lead back, to nothing, or have too much in them.
    let first = Case::new(&base).extent_block("/Home/pieces", 0);
    for (index, at, value, left) in [
        (0, 16, first, 14 + 509),
        (0, 16, 0, 14 + 509),
        (0, 16, 3, 14 + 509),
        (0, 12, 1, 14),
        (0, 8, 1, 14),
        (0, 20, 600, 14),
        (0, 24 + 8 * 100, 0, 14 + 100),
        (1, 16, first, 0),
        (1, 20, 0, 14 + 509),
    ] {
        let mut case = Case::new(&base);
        let block = case.extent_block("/Home/pieces", index);
        case.raw.change_block(block, |raw| put_u32(raw, at, value));
        if left > 0 {
            case.cut("/Home/pieces", left * BLOCK);
        }
        // One that has something behind its end has lost nothing.
        assert_eq!(counts(&case.repaired()), [u32::from(left > 0), 0, 0, 0], "{index}, {at}, {value}");
    }

    // Bits in the mode that mean nothing, a number that is another one, and what
    // is neither a file nor a folder.
    let mut case = Case::new(&base);
    case.change("/hello.txt", |node| node[MODE + 1] = 0xFF);
    assert_eq!(counts(&case.repaired()), [0; 4]);
    let mut case = Case::new(&base);
    case.change("/hello.txt", |node| node[4] ^= 1);
    assert_eq!(counts(&case.repaired()), [0; 4]);
    let mut case = Case::new(&base);
    case.change("/hello.txt", |node| node[KIND] = 7);
    case.tree.remove("/hello.txt");
    let report = case.repaired();
    assert_eq!((counts(&report), &report.lost.first[..]), ([0, 1, 0, 0], &["/".to_string()][..]));
    // One that says that it is free, though there is something in a folder with
    // that number.
    let mut case = Case::new(&base);
    case.change("/Home/a/b/beside.txt", |node| node[KIND] = 0);
    case.tree.remove("/home/a/b/beside.txt");
    let report = case.repaired();
    assert_eq!((counts(&report), &report.lost.first[..]), ([0, 1, 0, 0], &["/Home/a/b".to_string()][..]));
    for (kind, name) in [(1, &b""[..]), (2, b"root"), (9, b"")] {
        let mut case = Case::new(&base);
        case.change("/", |node| {
            node[KIND] = kind;
            put_name(node, name);
            put_u32(node, PARENT, 5);
        });
        assert_eq!(counts(&case.repaired()), [0; 4], "{kind}");
    }
}

/// The tree with a `/big.bin` that goes on to the end of its last block.
fn longer(tree: &Tree, raw: &Raw, start: u32) -> Tree {
    let mut tree = tree.clone();
    let contents = raw.bytes[start as usize * BLOCK..][..18 * BLOCK].to_vec();
    tree.insert("/big.bin".into(), ("big.bin".into(), Node::File(contents)));
    tree
}

#[test]
fn folders_and_maps_say_what_the_nodes_say() {
    let base = volume_with_everything();
    let case = Case::new(&base);
    let numbers = case.numbers.clone();
    let (root, documents) = (case.folder_block("/"), case.folder_block("/Home/Documents"));
    let place = |index: usize| 16 + index * 8;
    let hello = (0..510).find(|index| {
        u32_at(&base.bytes, root as usize * BLOCK + place(*index) + 4) == numbers["/hello.txt"]
    });
    let hello = place(hello.unwrap());
    type Change = Box<dyn Fn(&mut [u8])>;
    let changes: Vec<(u32, Change)> = vec![
        // Out of the folder, in it with another hash, in it twice.
        (root, Box::new(move |raw| raw[hello..hello + 8].fill(0))),
        (root, Box::new(move |raw| raw[hello] ^= 1)),
        (root, Box::new(move |raw| raw.copy_within(hello..hello + 8, place(400)))),
        // What is in another folder, what is free, what is not on the volume.
        (documents, Box::new(move |raw| raw[place(7) + 4] = 1)),
        (documents, Box::new(move |raw| put_u32(raw, place(7) + 4, 1000))),
        (documents, Box::new(move |raw| put_u32(raw, place(7) + 4, u32::MAX))),
        // The number of places, and whose block it is.
        (documents, Box::new(|raw| raw[12] += 1)),
        (documents, Box::new(|raw| put_u32(raw, 12, 511))),
        (documents, Box::new(|raw| raw[8] ^= 1)),
        (documents, Box::new(|raw| raw[4] = b'X')),
        // Something in use that is said to be free, and the other way round.
        (259, Box::new(|raw| raw[16 + 60] = 0)),
        (259, Box::new(|raw| raw[16 + 511] = 0xFF)),
        (260, Box::new(|raw| raw[16] = 0)),
        (260, Box::new(|raw| raw[16 + 127] = 0xFF)),
        (260, Box::new(|raw| raw[16 + 900] = 0)),
        (260, Box::new(|raw| raw[8] = 1)),
    ];
    for (index, (block, change)) in changes.iter().enumerate() {
        let mut case = Case::new(&base);
        case.raw.change_block(*block, change);
        // Nodes that were never used count as lost if a folder or the map says
        // that they are in use: there is no telling.
        let lost = match index {
            4 => 1,
            13 => 8,
            _ => 0,
        };
        assert_eq!(counts(&case.repaired()), [0, lost, 0, 0], "change {index}");
    }
}

/// A small volume can say that there is any number of things in a folder, by naming the
/// same ones over and over again.
#[test]
fn what_a_folder_has_twice_is_listed_once() {
    let base = volume_with_everything();
    let case = Case::new(&base);
    let documents = case.folder_block("/Home/Documents");
    let is_listed = mount(&base).list("/Home/Documents").unwrap();
    let place = |index: usize| 16 + index * 8;

    let mut twice = Case::new(&base);
    twice.change("/Home/Documents", |node| {
        put_u32(node, SIZE, 2 * BLOCK as u32);
        put_u32(node, EXTENTS, 2);
        node[EXTENTS_HERE] = 2;
        node.copy_within(FIRST_EXTENT..FIRST_EXTENT + 8, FIRST_EXTENT + 8);
    });
    let mut again = Case::new(&base);
    again.raw.change_block(documents, |block| {
        for index in 200..500 {
            block.copy_within(place(0)..place(1), place(index));
        }
        put_u32(block, 12, u32_at(block, 12) + 300);
    });
    for (raw, what) in
        [(twice.raw, "a folder has a block twice"), (again.raw, "a folder leads to something twice")]
    {
        let mut volume = mount(&raw);
        assert_eq!(volume.list("/Home/Documents"), Err(FsError::Corrupt(what)));
        // What is right can be read.
        let listing = volume.list_readable("/Home/Documents").unwrap();
        assert_eq!((listing.entries, listing.missing), (is_listed.clone(), Some(FsError::Corrupt(what))));
        let (report, _) = repair(&raw);
        assert!(report.damage.is_some());
    }
}

// --- Damage by random ---------------------------------------------------------

/// A volume as small as one can be, with something of every kind on it.
fn small_volume() -> Raw {
    let mut rng = Rng::new(5);
    let mut volume = new_volume(2048);
    for folder in ["/Home", "/Home/one", "/Home/one/two", "/Home/one/two/three", "/Home/empty"] {
        volume.create_dir(folder).unwrap();
    }
    for number in 0..40 {
        let folder = *rng.pick(&["", "/Home", "/Home/one", "/Home/one/two", "/Home/one/two/three"]);
        let bytes = if rng.chance(20) { 0 } else { rng.below(20_000) };
        volume.write(&format!("{folder}/file {number}.txt"), &rng.bytes(bytes), REPLACE).unwrap();
    }
    for _ in 0..540 {
        volume.write("/pieces", &rng.bytes(BLOCK), WriteMode::Append).unwrap();
        volume.write("/Home/one/gaps", &[1; 1], WriteMode::Append).unwrap();
        volume.write("/gap", &rng.bytes(1), REPLACE).unwrap();
        volume.write("/Home/hole", &rng.bytes(1), REPLACE).unwrap();
    }
    unmount(volume)
}

/// Holds a repaired volume against the damaged one: files that nothing was wrong
/// with are as they were, and what is gone or shorter was counted.
fn nothing_is_lost_unsaid(base: &Raw, damaged: &Raw, after: &Raw, report: &DuffReport) -> Result<usize, String> {
    let in_use: Vec<u32> = (1..base.field(56)).filter(|number| damaged.is_in_use(*number)).collect();
    // Who says that a block is its own.
    let mut owners: BTreeMap<u32, u32> = BTreeMap::new();
    let mut blocks_of = BTreeMap::new();
    for number in &in_use {
        let (extents, mut blocks) = extents_of(damaged, *number);
        blocks.extend(extents.iter().flat_map(|(start, count)| *start..start + count));
        blocks.iter().for_each(|block| *owners.entry(*block).or_default() += 1);
        blocks_of.insert(*number, (extents, blocks));
    }
    let is_undisturbed = |number: &u32| {
        base.node(*number) == damaged.node(*number)
            && extents_of(base, *number).1.iter().all(|number| base.block(*number) == damaged.block(*number))
            && blocks_of[number].1.iter().all(|block| owners[block] == 1)
    };
    let (mut whole, mut shorter, mut elsewhere, mut renamed) = (0, 0, 0, 0);
    for number in in_use.iter().filter(|number| **number > 2) {
        let (old, new) = (damaged.node(*number), after.node(*number));
        let is_gone = !after.is_in_use(*number);
        if is_undisturbed(number) {
            whole += 1;
            if is_gone || what_is(damaged, *number) != what_is(after, *number) {
                return Err(format!("node {number} was whole"));
            }
            elsewhere += u32::from(old[PARENT..PARENT + 4] != new[PARENT..PARENT + 4]);
            renamed += u32::from(name_of(damaged, *number) != name_of(after, *number));
        }
        // Nothing was in the attic. So whatever can be read is still there, also
        // if its node says that it is in the attic now.
        if is_gone && old[KIND] <= 2 {
            return Err(format!("node {number} could be read"));
        }
        if !is_gone && old[KIND] == 1 {
            shorter += u32::from(new[SIZE..SIZE + 8] != old[SIZE..SIZE + 8]);
        }
    }
    if elsewhere > report.recovered.count || renamed > report.renamed.count + report.recovered.count {
        return Err(format!("{elsewhere} are elsewhere, {renamed} have other names"));
    }
    if shorter > report.shortened.count {
        return Err(format!("{shorter} files are shorter"));
    }
    let map = base.field(44);
    if base.block(map) == damaged.block(map) {
        // A node with a right sum that says it is free was removed, as far as
        // anybody can tell, unless its folder still leads to it.
        let knows = |folder: u32| {
            let is_same = |(start, count): &(u32, u32)| {
                (*start..start + count).all(|block| base.block(block) == damaged.block(block))
            };
            damaged.is_in_use(folder) && is_undisturbed(&folder) && extents_of(base, folder).0.iter().all(is_same)
        };
        let seems_free = |number: u32| damaged.is_whole(number) && damaged.node(number)[KIND] == 0;
        let is_gone = |number: &u32| {
            base.is_in_use(*number)
                && !after.is_in_use(*number)
                && (!seems_free(*number) || knows(u32_at(base.node(*number), PARENT)))
        };
        let gone = (3..base.field(56)).filter(is_gone).count() as u32;
        if gone > report.lost.count {
            return Err(format!("{gone} are gone"));
        }
    }
    Ok(whole)
}

fn volumes_with_random_damage(count: u64, seed: u64) {
    let base = small_volume();
    let nodes: Vec<u32> = (1..base.field(56)).filter(|number| base.is_in_use(*number)).collect();
    let (mut refused, mut sound, mut whole) = (0, 0, 0);
    let mut sums = [0; 4];
    for number in seed..seed + count {
        let mut rng = Rng::new(number);
        let mut raw = base.clone();
        let hits: Vec<String> = (0..1 + rng.below(6)).map(|_| hit(&mut raw, &nodes, &mut rng)).collect();
        let Ok(volume) = Duff::mount(MemoryDisk::from_vec(raw.bytes.clone()), clock) else {
            refused += 1;
            continue;
        };
        let mounted = Raw::new(volume.into_device().into_vec());
        let result = std::panic::catch_unwind(|| {
            let (report, after) = repair(&raw);
            nothing_is_lost_unsaid(&base, &mounted, &after, &report)
                .map(|whole| (whole, report.clone()))
                .unwrap_or_else(|error| panic!("{error}: {report:?}"))
        });
        let (untouched, report) = result.unwrap_or_else(|_| panic!("volume {number}, {hits:#?}"));
        whole += untouched;
        sound += u32::from(report.damage.is_none());
        sums.iter_mut().zip(counts(&report)).for_each(|(sum, count)| *sum += count);
    }
    println!("{count} volumes, {refused} without a superblock, {sound} without damage; {whole} things were whole");
    println!("shorter, lost, recovered, renamed: {sums:?}");
    assert!(whole > count as usize * 20 && sums.iter().all(|sum| *sum as u64 > count / 20));
}

#[test]
fn volumes_with_any_damage_are_put_in_order() {
    volumes_with_random_damage(400, 0);
}

#[test]
#[ignore = "takes many minutes"]
fn many_more_volumes_with_any_damage() {
    volumes_with_random_damage(20_000, 1_000_000);
}

// --- Disks that fail ----------------------------------------------------------

#[derive(Default)]
struct State {
    /// The blocks that cannot be read until they are written.
    bad: BTreeSet<u32>,
    /// The blocks that can neither be read nor written any more.
    dead: BTreeSet<u32>,
    /// The blocks that were read.
    read: BTreeSet<u32>,
    /// Writes and flushes since the last one that was to fail was set, and which
    /// ones fail.
    told: usize,
    fail: Vec<usize>,
    /// Whether nothing can be written any more.
    is_protected: bool,
    /// A block that changes by itself, and what it becomes.
    rots: Option<(u32, Vec<u8>)>,
}

/// A disk that does not do everything it is told.
struct Bad {
    disk: MemoryDisk,
    state: Rc<RefCell<State>>,
}

impl Bad {
    fn blocks(lba: u64, bytes: usize) -> std::ops::Range<u32> {
        let sectors = (bytes / SECTOR_SIZE) as u64;
        (lba / 8) as u32..(lba + sectors).div_ceil(8) as u32
    }

    fn next(&mut self) -> Result<(), BlockError> {
        let mut state = self.state.borrow_mut();
        state.told += 1;
        if state.is_protected {
            return Err(BlockError::Unsupported);
        }
        if state.fail.contains(&(state.told - 1)) { Err(BlockError::Timeout) } else { Ok(()) }
    }
}

impl BlockDevice for Bad {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        let mut state = self.state.borrow_mut();
        if let Some((block, bytes)) = state.rots.take() {
            self.disk.write(block as u64 * 8, &bytes)?;
        }
        for block in Self::blocks(lba, buffer.len()) {
            state.read.insert(block);
            if state.bad.contains(&block) || state.dead.contains(&block) {
                return Err(BlockError::DeviceError);
            }
        }
        self.disk.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.next()?;
        for block in Self::blocks(lba, data.len()) {
            if self.state.borrow().dead.contains(&block) {
                return Err(BlockError::DeviceError);
            }
            self.state.borrow_mut().bad.remove(&block);
        }
        self.disk.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.next()
    }
}

fn bad_disk(raw: &Raw, state: State) -> (Bad, Rc<RefCell<State>>) {
    let state = Rc::new(RefCell::new(state));
    (Bad { disk: MemoryDisk::from_vec(raw.bytes.clone()), state: state.clone() }, state)
}

/// A volume with damage of many kinds.
fn damaged_volume(base: &Raw) -> Raw {
    let mut case = Case::new(base);
    let mut rng = Rng::new(6);
    let gone = case.numbers["/Home/one"];
    damage(&mut case.raw, Part::Node(gone), Blow::Zeros, &mut rng);
    let block = base.field(36);
    damage(&mut case.raw, Part::Block(block), Blow::Bit, &mut rng);
    let start = case.start("/pieces");
    case.change("/gap", |node| put_u32(node, FIRST_EXTENT, start));
    case.change("/Home/empty", |node| put_name(node, b"hole"));
    case.raw
}

#[test]
fn a_disk_that_cannot_read_something_is_not_written_to() {
    let base = small_volume();
    let damaged = damaged_volume(&base);
    let (_, repaired) = repair(&damaged);
    let tree = driver_tree(&mut mount(&repaired));
    // What a check reads. The contents of files are not among it.
    let (disk, state) = bad_disk(&damaged, State::default());
    let mut volume = Duff::mount(disk, clock).unwrap();
    checked(&mut volume, false).unwrap();
    let read: Vec<u32> = state.borrow().read.iter().copied().collect();
    let layout = [damaged.field(28), damaged.field(36), damaged.field(60)];
    assert!((0..layout[2]).all(|number| (3..layout[1]).contains(&number) || read.contains(&number)));
    assert!(read.len() < layout[2] as usize + 40, "{} blocks", read.len());

    let (mut errors, mut given_up) = (0, 0);
    for block in read {
        let (disk, state) = bad_disk(&damaged, State { bad: [block].into(), ..State::default() });
        let mut volume = match Duff::mount(disk, clock) {
            Ok(volume) => volume,
            Err(error) => panic!("{block}: {error}"),
        };
        let told = state.borrow().told;
        let result = checked(&mut volume, false);
        assert_eq!(state.borrow().told, told, "a check writes to the disk");
        // The journal is not needed for a look, and of the superblocks one is enough.
        let is_superblock = block == 0 || block as usize == damaged.bytes.len() / BLOCK - 1;
        let is_journal = (1..layout[1]).contains(&block);
        if !is_journal && !is_superblock {
            assert_eq!(result, Err(FsError::Disk(BlockError::DeviceError)), "{block}");
            assert_eq!(checked(&mut volume, true), Err(FsError::Disk(BlockError::DeviceError)), "{block}");
            assert_eq!(state.borrow().told, told, "a repair writes to a disk that cannot be read");
            errors += 1;
            continue;
        }
        // A repair gives up what cannot be read of the journal, and writes the
        // superblock again. What is in its place then can be read.
        checked(&mut volume, true).unwrap();
        given_up += 1;
        assert!(state.borrow().bad.is_empty() && !volume.needs_check());
        let found = driver_tree(&mut volume);
        assert!(found == tree, "block {block}: {}", difference(&tree, &found));
        volume.write("/later", b"it works", REPLACE).unwrap();
        volume.unmount().unwrap();
        check_image(volume.into_device().disk.as_slice()).unwrap();
    }
    assert!(errors > 60 && given_up > 0, "{errors} errors, {given_up} given up");
}

/// One of the two superblocks is where the disk can neither read nor write any more. The other one
/// is enough for everything, and a check does not take that away.
#[test]
fn one_superblock_is_enough_if_the_other_cannot_be_written_again() {
    let base = small_volume();
    let last = (base.bytes.len() / BLOCK - 1) as u32;
    for dead in [0, last] {
        let (disk, _) = bad_disk(&base, State { dead: [dead].into(), ..State::default() });
        let mut volume = Duff::mount(disk, clock).unwrap();
        volume.write("/before", b"it works", REPLACE).unwrap();
        assert_eq!(checked(&mut volume, false).unwrap().damage, Some("superblock"), "{dead}");
        assert_eq!(checked(&mut volume, true).unwrap().damage, Some("superblock"), "{dead}");
        volume.write("/after", b"it still works", REPLACE).unwrap();
        volume.unmount().unwrap();
        let mut volume = Duff::mount(volume.into_device(), clock).unwrap();
        assert!(!volume.needs_check() && volume.wants_repair().is_none(), "{dead}");
        volume.write("/later", b"and later", REPLACE).unwrap();
        volume.unmount().unwrap();
    }
}

/// That a volume needs a check is not forgotten with one header of the journal.
#[test]
fn both_headers_say_that_a_volume_is_damaged() {
    let mut case = Case::new(&volume_with_everything());
    let block = case.folder_block("/Home/Documents");
    damage(&mut case.raw, Part::Folder(block), Blow::Bit, &mut Rng::new(10));
    let mut volume = mount(&case.raw);
    assert!(!volume.needs_check() && volume.list("/Home/Documents").is_err());
    // It is not unmounted.
    let found = Raw::new(volume.into_device().into_vec());
    for header in [1, 2] {
        let mut raw = found.clone();
        damage(&mut raw, Part::Block(header), Blow::Zeros, &mut Rng::new(10));
        assert!(mount(&raw).needs_check(), "header {header}");
        let mut volume = mount(&raw);
        assert_eq!(counts(&checked(&mut volume, true).unwrap()), [0; 4]);
        assert!(driver_tree(&mut volume) == case.tree);
    }
}

/// What the driver has read of the journal is not given up because the disk
/// cannot read it once more.
#[test]
fn a_journal_that_was_read_once_is_enough() {
    let mut volume = new_volume(2048);
    volume.create_dir("/folder").unwrap();
    volume.settle().unwrap();
    // These are only in the log.
    for number in 0..5 {
        volume.write(&format!("/folder/{number}"), &[number; 5000], REPLACE).unwrap();
    }
    let tree = driver_tree(&mut volume);
    volume.sync().unwrap();
    let raw = Raw::new(volume.into_device().into_vec());
    // Then it is the first record that cannot be read either, or a later one.
    for (header, block) in [(1, 3), (1, 8), (2, 3), (2, 8)] {
        // One header cannot be read at the start, so nothing is written.
        let (disk, state) = bad_disk(&raw, State { bad: [header].into(), ..State::default() });
        let mut volume = Duff::mount(disk, clock).unwrap();
        assert!(volume.replayed() == 5 && volume.health().read_only.is_some());
        assert!(driver_tree(&mut volume) == tree);
        // Without the other one there is nothing to begin with.
        state.borrow_mut().bad.insert(3 - header);
        assert_eq!(checked(&mut volume, true), Err(FsError::Disk(BlockError::DeviceError)));
        assert!(state.borrow().told == 0 && driver_tree(&mut volume) == tree);

        state.borrow_mut().bad = [header, block].into();
        checked(&mut volume, true).unwrap();
        assert!(driver_tree(&mut volume) == tree && !volume.needs_check(), "{header}, {block}");
        volume.write("/later", b"it works", REPLACE).unwrap();
        volume.unmount().unwrap();
        assert!(state.borrow().bad.is_empty());
        check_image(volume.into_device().disk.as_slice()).unwrap();
    }
}

/// A header is lost, and with it the first record of its epoch. The head of the
/// second one is in a block that cannot be read now, but can be read later. It
/// must not follow a record that is written meanwhile.
#[test]
fn a_record_that_cannot_be_read_does_not_come_back() {
    let mut volume = new_volume(2048);
    volume.create_dir("/folder").unwrap();
    volume.settle().unwrap();
    let write = |volume: &mut Duff<Bad>, name: &str| volume.write(name, name.as_bytes(), REPLACE).unwrap();
    let mut volume = Duff::mount(bad_disk(&unmount(volume), State::default()).0, clock).unwrap();
    write(&mut volume, "/one");
    write(&mut volume, "/two");
    let mut raw = Raw::new(volume.into_device().disk.into_vec());
    let is_record = |number: &u32| raw.block(*number)[4..8] == *b"DJRC";
    let heads: Vec<u32> = (3..raw.field(36)).filter(is_record).collect();
    let epoch = u32_at(raw.block(heads[0]), 8);
    assert!(heads.len() == 2 && u32_at(raw.block(heads[1]), 8) == epoch);
    raw.bytes[(1 + epoch as usize % 2) * BLOCK + 100] ^= 1;
    raw.bytes[heads[0] as usize * BLOCK + 100] ^= 1;

    let (disk, state) = bad_disk(&raw, State { bad: [heads[1]].into(), ..State::default() });
    let mut volume = Duff::mount(disk, clock).unwrap();
    assert!(volume.replayed() == 0 && volume.health().read_only.is_none());
    // As long as the first one was.
    write(&mut volume, "/one");
    let tree = driver_tree(&mut volume);
    assert!(state.borrow().bad.contains(&heads[1]) && !tree.contains_key("/two"));
    let raw = Raw::new(volume.into_device().disk.into_vec());
    let mut later = mount(&raw);
    assert_eq!(later.replayed(), 1);
    assert!(driver_tree(&mut later) == tree);
    check_image(&unmount(later).bytes).unwrap();
}

/// How far it is has to say something while all the nodes are read, which is
/// what takes long on a large volume.
#[test]
fn a_check_is_not_at_its_end_before_it_is() {
    let mut case = Case::new(&small_volume());
    case.change("/pieces", |node| node[MODE + 1] = 1);
    for repair in [false, true] {
        let (disk, state) = bad_disk(&case.raw, State::default());
        let mut volume = Duff::mount(disk, clock).unwrap();
        // Nothing is known of the damage before the first look has found it.
        assert!(!volume.needs_check());
        state.borrow_mut().read.clear();
        let mut said = Vec::new();
        volume.check(repair, &mut |now| said.push((now, state.borrow().read.len()))).unwrap();
        let all = state.borrow().read.len();
        // The first look leaves most of the nodes out.
        let late = said.iter().filter(|(_, read)| *read > all / 2).count();
        assert!(late > said.len() / 3, "{said:?} of {all}");
    }
}

#[test]
fn a_superblock_that_is_damaged_later_is_written_anew() {
    let base = small_volume();
    for number in [0, 2047] {
        let mut damaged = base.clone();
        damage(&mut damaged, Part::Block(number), Blow::Bit, &mut Rng::new(9));
        let (disk, state) = bad_disk(&base, State::default());
        // The driver has read it by then.
        let mut volume = Duff::mount(disk, clock).unwrap();
        state.borrow_mut().rots = Some((number, damaged.block(number).to_vec()));
        let found = checked(&mut volume, false).unwrap();
        assert_eq!(found.damage, Some("superblock"));
        assert_eq!(checked(&mut volume, true), Ok(found));
        volume.unmount().unwrap();
        let after = Raw::new(volume.into_device().disk.into_vec());
        assert!(after.block(number) == base.block(number));
        check_image(&after.bytes).unwrap();
    }
    // They differ in bytes of which nobody knows what they are for.
    let mut raw = base.clone();
    raw.change_block(0, |block| block[1000] = 1);
    let mut volume = mount(&raw);
    assert!(!volume.superblock_restored());
    assert_eq!(checked(&mut volume, true).unwrap().damage, Some("superblock"));
    let right = unmount(volume);
    assert_eq!(right.block(2047)[1000], 1);
    // One that is damaged gets them back as well, whoever finds that.
    for number in [0, 2047] {
        let mut damaged = right.clone();
        damage(&mut damaged, Part::Block(number), Blow::Zeros, &mut Rng::new(9));
        let mut volume = mount(&damaged);
        assert!(volume.superblock_restored());
        assert_eq!(checked(&mut volume, false).unwrap().damage, None);
        assert!(unmount(volume).block(number) == right.block(number));
    }
}

#[test]
fn a_repair_that_fails_can_be_done_again() {
    let base = small_volume();
    let damaged = damaged_volume(&base);
    let (_, repaired) = repair(&damaged);
    let tree = driver_tree(&mut mount(&repaired));
    let mut failed = 0;
    for first in 0.. {
        let (disk, state) = bad_disk(&damaged, State::default());
        let mut volume = Duff::mount(disk, clock).unwrap();
        *state.borrow_mut() = State { fail: vec![first], ..State::default() };
        let result = checked(&mut volume, true);
        if state.borrow().told <= first {
            break;
        }
        // Some of them are tried again by themselves.
        if result.is_err() {
            failed += 1;
            assert_eq!(result, Err(FsError::Disk(BlockError::Timeout)));
            assert!(volume.needs_check() && volume.write("/new", b"x", REPLACE).is_err());
        }
        // At once, or after the next start.
        let device = MemoryDisk::from_vec(volume.into_device().disk.into_vec());
        let mut later = Duff::mount(device, clock).unwrap();
        checked(&mut later, true).unwrap();
        assert!(driver_tree(&mut later) == tree, "request {first}");
        check_image(&unmount(later).bytes).unwrap();

        let (disk, state) = bad_disk(&damaged, State::default());
        let mut volume = Duff::mount(disk, clock).unwrap();
        *state.borrow_mut() = State { fail: vec![first], ..State::default() };
        let _ = checked(&mut volume, true);
        checked(&mut volume, true).unwrap();
        assert!(!volume.needs_check() && volume.health().read_only.is_none());
        assert!(driver_tree(&mut volume) == tree, "request {first}");
        volume.write("/later", b"it works", REPLACE).unwrap();
        volume.unmount().unwrap();
        check_image(volume.into_device().disk.as_slice()).unwrap();
    }
    assert!(failed > 4, "only {failed} repairs failed");

    // One that takes no writes at all stays as it is, and can be read.
    let (disk, state) = bad_disk(&damaged, State { is_protected: true, ..State::default() });
    let mut volume = Duff::mount(disk, clock).unwrap();
    checked(&mut volume, false).unwrap();
    assert_eq!(checked(&mut volume, true), Err(FsError::Disk(BlockError::Unsupported)));
    assert!(state.borrow().told > 0 && volume.list("/").is_ok());
    assert!(volume.into_device().disk.as_slice() == damaged.bytes);
}

// --- What cannot be repaired --------------------------------------------------

/// A volume with a file in a folder, a small file and a larger one, and with one more that has all
/// the rest: every block of it with `to_the_last`, or those that the driver gives out.
fn full_volume(to_the_last: bool) -> Case {
    let mut volume = new_volume(2048);
    volume.create_dir("/folder").unwrap();
    volume.write("/folder/file", &[1; 100], REPLACE).unwrap();
    volume.write("/small", &[3; 5 * BLOCK], REPLACE).unwrap();
    volume.write("/large", &[4; 20 * BLOCK], REPLACE).unwrap();
    volume.write("/all", &[2; BLOCK], REPLACE).unwrap();
    while !to_the_last && volume.write("/all", &[2; BLOCK], WriteMode::Append).is_ok() {}
    let mut raw = unmount(volume);
    if to_the_last {
        let all = raw.numbers()["/all"];
        fill_up(&mut raw, all);
    }
    let case = Case::new(&raw);
    assert_eq!(mount(&case.raw).info().unwrap().free_bytes, 0);
    case
}

impl Case {
    /// Its folder is gone, and a file says that the block of that is its own: so there is none
    /// for the folder that has to be made again, and none for `/Recovered`.
    fn lose_the_folder(&mut self) {
        let (folder, block) = (self.numbers["/folder"], self.folder_block("/folder"));
        damage(&mut self.raw, Part::Node(folder), Blow::Zeros, &mut Rng::new(7));
        self.change("/folder/file", |node| {
            node[SIZE..SIZE + 8].copy_from_slice(&(2 * BLOCK as u64).to_le_bytes());
            node[EXTENTS] = 2;
            node[EXTENTS_HERE] = 2;
            put_u32(node, FIRST_EXTENT + 8, block);
            put_u32(node, FIRST_EXTENT + 12, 1);
        });
        let taken = self.raw.block(block).to_vec();
        let Node::File(contents) = &mut self.tree.get_mut("/folder/file").unwrap().1 else { panic!() };
        contents.resize(BLOCK, 0);
        contents.extend(taken);
        self.moves("/folder", &format!("/Recovered/folder {folder}"));
    }

    /// The file says that it is longer than it can be.
    fn lose_the_end(&mut self, path: &str) {
        self.change(path, |node| {
            let size = u64::from_le_bytes(node[SIZE..SIZE + 8].try_into().unwrap());
            node[SIZE..SIZE + 8].copy_from_slice(&(size + BLOCK as u64).to_le_bytes());
        });
    }

    /// A repair that nobody has allowed to delete anything says that there is no room, and
    /// changes nothing.
    #[track_caller]
    fn is_refused(&self) -> DuffReport {
        let mounted = mount(&self.raw).into_device().into_vec();
        let mut volume = mount(&self.raw);
        let report = checked(&mut volume, false).unwrap();
        assert_eq!(checked(&mut volume, true), Err(FsError::NoSpace));
        assert!(volume.into_device().into_vec() == mounted);
        report
    }

    /// With that allowed the volume holds what is expected.
    #[track_caller]
    fn repaired_without_some(mut self, left_out: &[&str]) -> DuffReport {
        let said = self.is_refused();
        assert_eq!((said.left_out.first.iter().map(String::as_str).collect::<Vec<_>>(), said.has_no_room), (left_out.to_vec(), false));
        left_out.iter().for_each(|path| drop(self.tree.remove(*path).unwrap()));
        let mut volume = mount(&self.raw);
        volume.may_leave_out();
        let report = checked(&mut volume, true).unwrap();
        assert_eq!(report, said);
        let after = unmount(volume);
        check_image(&after.bytes).unwrap();
        let mut volume = mount(&after);
        let tree = driver_tree(&mut volume);
        assert!(tree == self.tree, "{}, with {report:?}", difference(&self.tree, &tree));
        assert_eq!(checked(&mut volume, false).unwrap().damage, None);
        report
    }
}

#[test]
fn without_room_nothing_is_changed() {
    let mut case = full_volume(true);
    case.lose_the_folder();
    let report = case.is_refused();
    assert_eq!((report.damage, report.has_no_room, report.left_out.count), (Some("node"), true, 0));
    // Nobody can allow what there is not.
    let mut volume = mount(&case.raw);
    volume.may_leave_out();
    assert_eq!(checked(&mut volume, true), Err(FsError::NoSpace));
    assert_eq!(read_all(&mut volume, "/small"), [3; 5 * BLOCK]);
}

#[test]
fn a_volume_that_nobody_can_write_to_any_more_can_be_repaired() {
    let mut case = full_volume(false);
    case.lose_the_folder();
    let report = case.repaired();
    assert_eq!((counts(&report), report.left_out.count), ([0, 0, 1, 0], 0));
    assert_eq!(report.folder.as_deref(), Some("/Recovered"));
}

#[test]
fn a_damaged_file_goes_if_there_is_no_room_without_that() {
    // The smallest one that is enough: two blocks are missing.
    let mut case = full_volume(true);
    case.lose_the_folder();
    ["/small", "/large"].into_iter().for_each(|path| case.lose_the_end(path));
    let report = case.repaired_without_some(&["/small"]);
    assert_eq!((report.shortened.first.as_slice(), report.recovered.count), (&["/large".to_string()][..], 1));

    // One that is not enough alone goes only if none is, and then the largest.
    let mut case = full_volume(true);
    case.lose_the_folder();
    case.lose_the_end("/large");
    case.repaired_without_some(&["/large"]);

    // What is in the folder that is gone has that name in it by then.
    let mut case = full_volume(true);
    let folder = case.numbers["/folder"];
    let inside = case.folder_block("/folder");
    damage(&mut case.raw, Part::Node(folder), Blow::Zeros, &mut Rng::new(7));
    case.change("/small", |node| put_u32(node, PARENT, folder));
    case.change("/large", |node| {
        node[SIZE..SIZE + 8].copy_from_slice(&(21 * BLOCK as u64).to_le_bytes());
        node[EXTENTS] = 2;
        node[EXTENTS_HERE] = 2;
        put_u32(node, FIRST_EXTENT + 8, inside);
        put_u32(node, FIRST_EXTENT + 12, 1);
    });
    case.lose_the_end("/small");
    let mut volume = mount(&case.raw);
    let report = checked(&mut volume, false).unwrap();
    assert_eq!(report.left_out.first, [format!("/Recovered/folder {folder}/small")]);
}

/// What is in the attic is gone after a repair in any case.
#[test]
fn what_was_removed_makes_room_first() {
    let mut case = full_volume(true);
    case.lose_the_folder();
    case.remove("/small", false);
    case.lose_the_end("/large");
    case.mark();
    case.tree.remove("/small");
    let report = case.repaired();
    assert_eq!((report.shortened.count, report.left_out.count, report.lost.count), (1, 0, 0));
}

/// There is room, but no node for `/Recovered`: only the one that nobody gets is left, and
/// something has that one.
#[test]
fn a_damaged_file_goes_if_there_is_no_node_without_that() {
    let mut volume = new_volume(2048);
    volume.create_dir("/folder").unwrap();
    volume.write("/folder/file", &[1; 100], REPLACE).unwrap();
    volume.write("/damaged", &[3; 5 * BLOCK], REPLACE).unwrap();
    volume.write("/larger", &[3; 6 * BLOCK], REPLACE).unwrap();
    for index in 0.. {
        if volume.write(&format!("/{index}"), b"", REPLACE).is_err() {
            break;
        }
    }
    let mut case = Case::new(&unmount(volume));
    let folder = case.numbers["/folder"];
    damage(&mut case.raw, Part::Node(folder), Blow::Zeros, &mut Rng::new(7));
    case.moves("/folder", &format!("/Recovered/folder {folder}"));
    // One is left for this.
    let mut other = Case { raw: case.raw.clone(), numbers: case.numbers.clone(), tree: case.tree.clone() };
    let node = case.raw.node(case.numbers["/1"]).to_vec();
    case.repaired();
    let last = (3..).find(|number| *number != folder && !other.raw.is_in_use(*number)).unwrap();
    other.raw.change_node(last, |new| {
        new.copy_from_slice(&node);
        put_u32(new, 4, last);
        put_name(new, b"last");
    });
    other.tree.insert("/last".into(), ("last".into(), Node::File(Vec::new())));
    assert!(other.is_refused().has_no_room);
    ["/damaged", "/larger"].into_iter().for_each(|path| other.lose_the_end(path));
    let report = other.repaired_without_some(&["/damaged"]);
    assert_eq!(report.shortened.first, ["/larger"]);
}

#[test]
fn a_repair_leaves_a_report() {
    let base = volume_with_everything();
    let write = |volume: &mut Duff<MemoryDisk>, report: &DuffReport| {
        let text = report_text(report, false, "23 December 2026, 21:30", &|text| text);
        (leave_report(volume, report, &text), text)
    };
    // A folder is gone, so there is one for the report.
    let mut case = Case::new(&base);
    damage(&mut case.raw, Part::Node(case.numbers["/Home/Documents"]), Blow::Zeros, &mut Rng::new(7));
    case.lose_the_end("/big.bin");
    let mut volume = mount(&case.raw);
    let report = checked(&mut volume, true).unwrap();
    let (path, text) = write(&mut volume, &report);
    assert_eq!(path.as_deref(), Some("/Recovered/report.txt"));
    assert!(read_all(&mut volume, "/Recovered/report.txt") == text.as_bytes());
    assert!(text.contains("\n    /big.bin\n") && text.contains("\n    /Recovered/folder "), "{text}");
    // It is for whoever may read what is beside it.
    assert_eq!(volume.access("/Recovered/report.txt").unwrap(), Access { owner: 0, mode: 3 });
    // The next one has another name, and finds the folder of this one.
    let again = DuffReport { folder: None, ..report };
    assert_eq!(write(&mut volume, &again).0.as_deref(), Some("/Recovered/report 2.txt"));

    // One is made if there is none. A file can have its name.
    let mut case = Case::new(&base);
    case.lose_the_end("/big.bin");
    let mut volume = mount(&case.raw);
    let report = checked(&mut volume, true).unwrap();
    volume.write("/recovered", b"mine", REPLACE).unwrap();
    assert_eq!(write(&mut volume, &report).0.as_deref(), Some("/Recovered 2/report.txt"));
    assert_eq!(volume.access("/Recovered 2").unwrap(), Access { owner: 0, mode: 3 });

    // Nobody has lost anything: there is none. Nor is there half of one if there is no room.
    assert_eq!(write(&mut volume, &DuffReport { damage: Some("node map"), ..DuffReport::default() }).0, None);
    let mut volume = mount(&full_volume(false).raw);
    assert_eq!(write(&mut volume, &report).0, None);
    assert!(volume.metadata("/Recovered").is_err());
    check_image(&unmount(volume).bytes).unwrap();
}

#[test]
fn a_volume_of_a_newer_version_is_not_repaired() {
    let mut raw = small_volume();
    for number in [0, 2047] {
        raw.change_block(number, |block| block[17] = 0x80);
    }
    damage(&mut raw, Part::Node(5), Blow::Zeros, &mut Rng::new(8));
    let mut volume = mount(&raw);
    // Somebody who knows that version has to.
    assert!(matches!(checked(&mut volume, true), Err(FsError::Unsupported(_))));
    assert!(checked(&mut volume, false).unwrap().damage.is_some());
    assert!(volume.into_device().into_vec() == raw.bytes);
}
