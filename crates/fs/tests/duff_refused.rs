//! What a DuffFS volume does where there is no memory for what it needs: the operation
//! ends with [`FsError::NoMemory`], and the volume is as it was, in memory and on the
//! disk. The next attempt succeeds.
//!
//! This is a test program of its own because it has an allocator of its own, which
//! refuses: for each operation the first request, then the second one alone, and so on
//! until the operation needs no more of them, and once more with all that come after it.
//! What cannot be refused, and is large enough that it has to be possible, ends the
//! program ("memory allocation failed").

/// Only these of what the tests with power cuts have.
mod cut {
    pub mod model;
    mod rng;
    pub use rng::Rng;
}
#[path = "common/duff_check.rs"]
mod duff_check;
#[path = "common/raw.rs"]
mod raw;
#[path = "common/refusing.rs"]
mod refusing;

use duffos_fs::access::Who;
use duffos_fs::block::MemoryDisk;
use duffos_fs::duff::{Duff, Format, FormatError, format};
use duffos_fs::{Access, FileSystem, FsError, Timestamp, WriteMode};

use cut::Rng;
use cut::model::{difference, driver_tree, read_all};
use duff_check::check_image;
use raw::{BLOWS, Blow, Part, Raw, damage, extents_of, hit, put_name, put_u32, u32_at};
use raw::{EXTENTS, EXTENTS_HERE, FIRST_EXTENT, KIND, PARENT, SIZE};
use refusing::with_refusals;

const REPLACE: WriteMode = WriteMode::Replace;
const APPEND: WriteMode = WriteMode::Append;
const CLOCK: Timestamp = Timestamp { year: 2026, month: 12, day: 24, hour: 18, minute: 30, second: 0 };
const FORMAT: Format<'static> = Format { label: "SMALL", id: *b"little memory 01", made: CLOCK, owner: 1 };
/// Somebody who has nothing on it, and can read all of it.
const SOMEBODY: Who<'static> = Who { user: 9, ..Who::SYSTEM };
/// More than anybody asks for.
const ALL: usize = usize::MAX;

type Volume<'d> = Duff<&'d mut MemoryDisk>;

fn clock() -> Timestamp {
    CLOCK
}

fn mount(disk: &mut MemoryDisk) -> Volume<'_> {
    Duff::mount(disk, clock).unwrap()
}

/// Takes steps on a volume, and leaves the log as it is then.
fn after(image: Vec<u8>, steps: impl FnOnce(&mut Volume)) -> Vec<u8> {
    let mut disk = MemoryDisk::from_vec(image);
    steps(&mut mount(&mut disk));
    disk.into_vec()
}

/// A volume of 16 MiB on which there is something of every kind: files in one piece and
/// in many, so many that they need an extent block, and a folder whose block is full.
fn volume_with_everything() -> Vec<u8> {
    let mut disk = MemoryDisk::new(4096 * 8);
    format(&mut disk, &FORMAT, &mut |_, _| {}).unwrap();
    after(disk.into_vec(), |volume| {
        let mut rng = Rng::new(1);
        for folder in ["/Home", "/Home/a", "/Home/a/b", "/crowd"] {
            volume.create_dir(folder).unwrap();
        }
        for (path, bytes) in [("/hello.txt", 900), ("/big.bin", 300_000), ("/Home/a/b/deep.txt", 12_000)] {
            volume.write(path, &rng.bytes(bytes), REPLACE).unwrap();
        }
        (0..510).for_each(|number| volume.write(&format!("/crowd/{number}"), b"", REPLACE).unwrap());
        for _ in 0..40 {
            volume.write("/Home/pieces", &rng.bytes(4096), APPEND).unwrap();
            volume.write("/Home/a/gaps", &rng.bytes(4096), APPEND).unwrap();
        }
        volume.unmount().unwrap();
    })
}

/// The same with changes in the log that are nowhere else yet.
fn volume_with_a_log() -> Vec<u8> {
    after(volume_with_everything(), |volume| {
        volume.write("/hello.txt", &[7; 100_000], APPEND).unwrap();
        (0..9).for_each(|number| volume.create_dir(&format!("/Home/{number}")).unwrap());
        volume.remove("/crowd/7").unwrap();
    })
}

/// The numbers of requests to refuse from: every one at first, and then one in so many.
fn moments() -> impl Iterator<Item = usize> {
    std::iter::successors(Some(0), |number| Some(number + if *number < 40 { 1 } else { 13 + number / 5 }))
}

/// How many requests are refused at each moment.
const HOW_MANY: [usize; 2] = [1, ALL];

/// What was done with a volume before, with nobody refusing anything. The first time
/// something is in the log and not at its place, and there are sums of what is in a file.
/// The second time the log is so full that it has to be emptied in the middle of what comes
/// next.
const BEFORE: [fn(&mut Volume); 2] = [
    |volume| {
        volume.write("/hello.txt", &[7; 70_000], APPEND).unwrap();
        volume.create_dir("/Home/first").unwrap();
    },
    |volume| {
        volume.write("/hello.txt", &[7; 70_000], APPEND).unwrap();
        (0..90).for_each(|owner| volume.set_access("/crowd", Access { owner, mode: 15 }).unwrap());
    },
];

/// Does something with a volume, and refuses it the memory at every moment.
fn refuse(image: &[u8], (what, action): &Operation, prepare: fn(&mut Volume)) {
    let mut disk = MemoryDisk::from_vec(image.to_vec());
    let mut volume = mount(&mut disk);
    prepare(&mut volume);
    let before = driver_tree(&mut volume);
    action(&mut volume).unwrap_or_else(|error| panic!("{what}: {error}"));
    let after = driver_tree(&mut volume);

    let mut counts = [0; 2];
    for many in HOW_MANY {
        for moment in moments() {
            let name = || format!("{what}, {many} refused after {moment}");
            let mut disk = MemoryDisk::from_vec(image.to_vec());
            let mut volume = mount(&mut disk);
            prepare(&mut volume);
            let (result, refused) = with_refusals(moment, many, || action(&mut volume));
            // Some can do without, more slowly.
            let expected = match result {
                Ok(()) => &after,
                Err(FsError::NoMemory) if refused > 0 => &before,
                Err(error) => panic!("{}: {error}", name()),
            };
            counts[usize::from(result.is_err())] += 1;
            let found = driver_tree(&mut volume);
            assert!(found == *expected, "{}: {}", name(), difference(expected, &found));
            assert_eq!(volume.check(false, &mut |_| {}).unwrap().damage, None, "{}", name());
            // Now there is memory. What was not done has left nothing in the way, and it is
            // all there when the volume is mounted again.
            if result.is_err() {
                action(&mut volume).unwrap_or_else(|error| panic!("{} and tried again: {error}", name()));
            }
            volume.unmount().unwrap();
            drop(volume);
            check_image(disk.as_slice()).unwrap_or_else(|error| panic!("{}: {error}", name()));
            let found = driver_tree(&mut mount(&mut disk));
            assert!(found == after, "{} and mounted again: {}", name(), difference(&after, &found));
            if refused == 0 {
                break;
            }
        }
    }
    println!("{what}: refused {}, done {}", counts[1], counts[0]);
}

/// Everything that is done with files, beside its name.
type Operation = (&'static str, fn(&mut Volume) -> Result<(), FsError>);

const OPERATIONS: [Operation; 28] = [
    ("list the root folder", |volume| volume.list("/").map(drop)),
    ("list a full folder", |volume| volume.list("/crowd").map(drop)),
    ("ask for metadata", |volume| volume.metadata("/Home/a/b/deep.txt").map(drop)),
    ("read a large file", |volume| volume.read_at("/big.bin", 3, &mut [0; 1000]).map(drop)),
    ("read a file in many pieces", |volume| {
        let mut read = [0; 9000];
        volume.read_at("/Home/pieces", 5000, &mut read).map(|bytes| assert_eq!(bytes, 9000))
    }),
    ("write a small file", |volume| volume.write("/Home/new", b"small", REPLACE)),
    ("write a large file", |volume| volume.write("/Home/new", &LARGE, REPLACE)),
    ("write a file into a full folder", |volume| volume.write("/crowd/new", b"one more", REPLACE)),
    ("replace a small file", |volume| volume.write("/hello.txt", &LARGE[..5000], REPLACE)),
    ("replace a file in many pieces", |volume| volume.write("/Home/pieces", b"in one", REPLACE)),
    ("add a little to a file", |volume| volume.write("/hello.txt", b"more", APPEND)),
    ("add much to a file in many pieces", |volume| volume.write("/Home/pieces", &LARGE, APPEND)),
    ("change a file where it is", |volume| volume.overwrite("/hello.txt", 700, &LARGE[..60_001])),
    ("make a folder", |volume| volume.create_dir("/Home/a/new")),
    ("remove a file", |volume| volume.remove("/big.bin")),
    ("remove a file in many pieces", |volume| volume.remove("/Home/a/gaps")),
    ("give a file another name", |volume| volume.rename("/hello.txt", "/good day.txt")),
    ("move a folder", |volume| volume.rename("/Home/a", "/crowd/a")),
    ("put a file in the place of another one", |volume| volume.replace("/hello.txt", "/Home/pieces")),
    ("make a file in one piece", |volume| volume.create_contiguous("/swap", 300_001)),
    ("ask where a file is", |volume| volume.runs("/Home/pieces").map(drop)),
    ("ask for the real name", |volume| volume.real_name("/HOME/PIECES").map(|name| assert_eq!(name, "/Home/pieces"))),
    ("change the rights", |volume| volume.set_access("/Home/a", Access { owner: 7, mode: 3 })),
    ("ask for the rights", |volume| volume.rights("/Home/a/b/deep.txt", &SOMEBODY).map(drop)),
    ("ask what is closed in a folder", |volume| volume.closed_in("/", &SOMEBODY).map(|closed| assert_eq!(closed, None))),
    ("settle", |volume| volume.settle()),
    ("sync", |volume| volume.sync()),
    ("check", |volume| volume.check(false, &mut |_| {}).map(|report| assert_eq!(report.damage, None))),
];

static LARGE: [u8; 200_000] = [0xA5; 200_000];

#[test]
fn an_operation_without_memory_has_not_happened() {
    let image = volume_with_everything();
    OPERATIONS.iter().for_each(|operation| refuse(&image, operation, BEFORE[0]));
}

#[test]
fn nor_has_it_where_the_log_is_emptied_in_the_middle() {
    let image = volume_with_everything();
    let changes = OPERATIONS.iter().filter(|(what, _)| !["list", "ask", "read"].iter().any(|word| what.starts_with(word)));
    changes.for_each(|operation| refuse(&image, operation, BEFORE[1]));
}

/// Who mounts a volume has changed nothing on it as long as it is not mounted.
#[test]
fn a_volume_that_cannot_be_mounted_stays_as_it_is() {
    let whole = volume_with_a_log();
    let zeros = |blocks: &[usize]| {
        let mut image = whole.clone();
        blocks.iter().for_each(|block| image[block * 4096..][..4096].fill(0));
        image
    };
    let last = whole.len() / 4096 - 1;
    let images = [
        ("a log", whole.clone()),
        ("one journal header", zeros(&[1])),
        ("no journal header", zeros(&[1, 2])),
        ("the copy of the superblock", zeros(&[0])),
        ("a superblock without a copy", zeros(&[last])),
        ("a damaged map", zeros(&[1, u32_at(&whole, 36) as usize])),
    ];
    for (what, image) in images {
        let expected = {
            let mut disk = MemoryDisk::from_vec(image.clone());
            let mut volume = mount(&mut disk);
            (driver_tree(&mut volume), volume.wants_repair())
        };
        let mut refusals = 0;
        for many in HOW_MANY {
            for moment in moments() {
                let mut disk = MemoryDisk::from_vec(image.clone());
                let (volume, refused) = with_refusals(moment, many, || Duff::mount(&mut disk, clock));
                match volume {
                    Ok(mut volume) => {
                        assert_eq!(read_all(&mut volume, "/hello.txt").len(), 100_900);
                        assert!((driver_tree(&mut volume), volume.wants_repair()) == expected, "{what}, {many} after {moment}");
                    }
                    Err(error) => {
                        assert_eq!(error, FsError::NoMemory, "{what}, {many} after {moment}");
                        assert!(disk.as_slice() == image, "{what}, {many} after {moment}: it was written to");
                        refusals += 1;
                    }
                }
                if refused == 0 {
                    break;
                }
            }
        }
        println!("{what}: refused {refusals}");
    }
}

/// Two things at once: the root folder is damaged, and there is no memory for counting what is
/// free. That nobody has counted is not to be passed over for the damage.
#[test]
fn a_volume_with_damage_is_not_mounted_without_the_memory_for_it_either() {
    let mut raw = Raw::new(volume_with_everything());
    damage(&mut raw, Part::Node(1), Blow::Bit, &mut Rng::new(1));
    let seen = |volume: &mut Volume| (volume.wants_repair(), volume.info().unwrap().free_bytes);
    let expected = seen(&mut mount(&mut MemoryDisk::from_vec(raw.bytes.clone())));
    assert!(expected.0.is_some() && expected.1 > 0, "{expected:?}");
    let mut refusals = 0;
    for many in HOW_MANY {
        for moment in moments() {
            let mut disk = MemoryDisk::from_vec(raw.bytes.clone());
            let (volume, refused) = with_refusals(moment, many, || Duff::mount(&mut disk, clock));
            match volume {
                Ok(mut volume) => assert_eq!(seen(&mut volume), expected, "{many} after {moment}"),
                Err(error) => {
                    assert_eq!(error, FsError::NoMemory, "{many} after {moment}");
                    assert!(disk.as_slice() == raw.bytes, "{many} after {moment}: it was written to");
                    refusals += 1;
                }
            }
            if refused == 0 {
                break;
            }
        }
    }
    assert!(refusals > 0);
}

#[test]
fn a_disk_that_cannot_be_formatted_stays_as_it_is() {
    let image = volume_with_everything();
    let mut refusals = 0;
    for moment in 0.. {
        let mut disk = MemoryDisk::from_vec(image.clone());
        let (result, refused) = with_refusals(moment, 1, || format(&mut disk, &FORMAT, &mut |_, _| {}));
        if refused == 0 {
            result.unwrap();
            assert!(driver_tree(&mut mount(&mut disk)).is_empty());
            break;
        }
        assert_eq!(result, Err(FormatError::NoMemory));
        assert!(disk.as_slice() == image);
        refusals += 1;
    }
    assert_eq!(refusals, 2);
}

/// Repairs a volume and refuses it the memory at every moment. What was not repaired is
/// repaired by the next attempt, and what comes of it is what the first one would have
/// made. Returns how many attempts were refused.
fn refuse_repair(raw: &Raw, what: &str) -> usize {
    let repair = |volume: &mut Volume| volume.check(true, &mut |_| {});
    // Mounting it can put something right by itself.
    let mounted = after(raw.bytes.clone(), |_| {});
    let mut disk = MemoryDisk::from_vec(raw.bytes.clone());
    let mut volume = mount(&mut disk);
    let Ok(expected) = repair(&mut volume) else { return 0 };
    let tree = driver_tree(&mut volume);
    let mut refusals = 0;
    for many in HOW_MANY {
        for moment in moments() {
            let name = || format!("{what}, {many} refused after {moment}");
            let mut disk = MemoryDisk::from_vec(raw.bytes.clone());
            let mut volume = mount(&mut disk);
            let (result, refused) = with_refusals(moment, many, || repair(&mut volume));
            match &result {
                Ok(report) => assert_eq!(*report, expected, "{}", name()),
                Err(error) => {
                    assert_eq!(*error, FsError::NoMemory, "{}", name());
                    refusals += 1;
                    // Half of the attempts go on with the volume as it is, the others mount
                    // it anew. If anything was changed on it, it says so and lets nobody change
                    // more.
                    if moment % 2 == 0 {
                        drop(volume);
                        let is_changed = disk.as_slice() != mounted;
                        volume = mount(&mut disk);
                        assert!(!is_changed || volume.wants_repair().is_some(), "{}: it does not say so", name());
                    }
                    if volume.wants_repair().is_some() {
                        assert!(volume.write("/not now", b"", REPLACE).is_err(), "{}", name());
                    }
                    repair(&mut volume).unwrap_or_else(|error| panic!("{} and tried again: {error}", name()));
                }
            }
            let found = driver_tree(&mut volume);
            assert!(found == tree, "{}: {}", name(), difference(&tree, &found));
            assert_eq!(volume.wants_repair(), None, "{}", name());
            volume.unmount().unwrap();
            drop(volume);
            check_image(disk.as_slice()).unwrap_or_else(|error| panic!("{}: {error}", name()));
            if refused == 0 {
                break;
            }
        }
    }
    println!("{what}: {:?}, refused {refusals}", expected.damage);
    refusals
}

#[test]
fn a_repair_without_memory_is_done_by_the_next_attempt() {
    let base = Raw::new(volume_with_everything());
    let numbers = base.numbers();
    let mut rng = Rng::new(3);
    let mut try_case = |what: &str, change: &mut dyn FnMut(&mut Raw, &mut Rng)| {
        let mut raw = base.clone();
        change(&mut raw, &mut rng);
        refuse_repair(&raw, what)
    };
    let folder_block = |path: &str| extents_of(&base, numbers[path]).0[0].0;
    let extent_block = |path: &str| extents_of(&base, numbers[path]).1[0];
    let start = |path: &str| u32_at(base.node(numbers[path]), FIRST_EXTENT);

    // Nothing at all is wrong.
    let mut refusals = try_case("a sound volume", &mut |_, _| {});
    refusals += try_case("both maps", &mut |raw, rng| {
        for map in [raw.field(36), raw.field(44)] {
            damage(raw, Part::Block(map), Blow::Bit, rng);
        }
    });
    refusals += try_case("the full folder", &mut |raw, rng| {
        damage(raw, Part::Folder(folder_block("/crowd")), Blow::Zeros, rng);
    });
    refusals += try_case("a list of extents", &mut |raw, rng| {
        damage(raw, Part::Extents(numbers["/Home/pieces"], extent_block("/Home/pieces")), Blow::Bit, rng);
    });
    refusals += try_case("a folder that is gone", &mut |raw, rng| {
        damage(raw, Part::Node(numbers["/Home/a"]), Blow::Bit, rng);
    });
    // Everything in the full folder has lost it, and has names to get.
    refusals += try_case("what has no name", &mut |raw, _| {
        for (path, number) in numbers.iter().filter(|(path, _)| path.starts_with("/crowd/")) {
            let is_even = path.ends_with(['0', '2', '4', '6', '8']);
            raw.change_node(*number, |node| {
                if is_even { put_name(node, b"") } else { put_name(node, b"all the same") }
                put_u32(node, PARENT, 700);
            });
        }
    });
    refusals += try_case("a block of two files", &mut |raw, _| {
        raw.change_node(numbers["/hello.txt"], |node| put_u32(node, FIRST_EXTENT, start("/big.bin") + 5));
    });
    // The deep file loses its only block to a list of extents.
    refusals += try_case("an extent block of two files", &mut |raw, _| {
        let block = extent_block("/Home/a/gaps");
        raw.change_node(numbers["/Home/a/b/deep.txt"], |node| {
            put_u32(node, SIZE, 4096);
            put_u32(node, EXTENTS, 1);
            node[EXTENTS_HERE] = 1;
            put_u32(node, FIRST_EXTENT, block);
            put_u32(node, FIRST_EXTENT + 4, 1);
        });
    });
    refusals += try_case("nodes that are nothing", &mut |raw, _| {
        (560..600).for_each(|number| raw.change_node(number, |node| node[KIND] = 9));
    });
    assert!(refusals > 200, "{refusals}");
}

/// The repair takes more blocks than the log has room for, so that it is several changes,
/// and the memory can be gone in the middle.
#[test]
fn a_long_repair_goes_on_where_the_memory_ended() {
    let folders = 300;
    let image = after(volume_with_everything(), |volume| {
        // As many nodes as this takes.
        (0..folders).for_each(|number| volume.remove(&format!("/crowd/{number}")).unwrap());
        for number in 0..folders {
            volume.create_dir(&format!("/Home/a/{number}")).unwrap();
            volume.write(&format!("/Home/a/{number}/file"), b"", REPLACE).unwrap();
        }
        volume.unmount().unwrap();
    });
    let mut raw = Raw::new(image);
    let numbers = raw.numbers();
    for number in 0..folders {
        let block = extents_of(&raw, numbers[&format!("/Home/a/{number}")]).0[0].0;
        damage(&mut raw, Part::Folder(block), Blow::Zeros, &mut Rng::new(1));
    }
    assert!(refuse_repair(&raw, "300 folders") > 20);
}

fn random_damage(seeds: std::ops::Range<u64>) {
    let base = Raw::new(volume_with_everything());
    let nodes: Vec<u32> = base.numbers().into_values().chain([1, 2]).collect();
    for seed in seeds {
        let mut rng = Rng::new(seed);
        let mut raw = base.clone();
        let mut what = format!("seed {seed}");
        for _ in 0..1 + rng.below(4) {
            what = format!("{what}, {}", hit(&mut raw, &nodes, &mut rng));
        }
        if rng.chance(30) {
            what += ", a journal header";
            damage(&mut raw, Part::Block(1 + rng.below(2) as u32), *rng.pick(&BLOWS), &mut rng);
        }
        refuse_repair(&raw, &what);
    }
}

#[test]
fn random_damage_is_repaired_when_there_is_memory_again() {
    random_damage(0..4);
}

#[test]
#[ignore = "takes many minutes"]
fn much_more_random_damage() {
    random_damage(100..400);
}
