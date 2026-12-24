//! The driver of DuffFS against a second reader (`tests/duff_reader`), which
//! was made from `docs/DUFFFS.md` by somebody who had not seen the driver.
//!
//! * [`by_hand`]: volumes that were made from the document as well, with
//!   everything it allows. Both read them, and both find nothing wrong.
//! * [`sessions`]: what the driver leaves after random sessions, and what is in
//!   the log while they last.
//! * [`damage`]: volumes with one thing wrong, which the second reader has to
//!   find; and volumes with any damage, on which both have to agree.
//!
//! What a power cut leaves is read by both in `src/duff/tests/second.rs`, and the
//! checker that the other tests of the driver use (`common/duff_check.rs`) lets
//! the second reader look at each volume as well.
//!
//! Where a test says that the two differ, neither is right because it is the
//! older one: the document decides, and it has to be clear enough for that.

mod by_hand;
#[path = "../common/mod.rs"]
mod common;
/// Only these of what the tests with power cuts have.
#[path = "../cut"]
mod cut {
    pub mod model;
    mod rng;
    pub use rng::Rng;
}
mod damage;
mod sessions;
#[path = "../common/sparse.rs"]
mod sparse;

use std::cell::Cell;
use std::collections::BTreeMap;

use cut::model::Node;
use duffos_duff_reader::{self as reader, Date, Kind, Source, Volume};
use duffos_fs::block::{BlockDevice, MemoryDisk, Whole};
use duffos_fs::duff::{Duff, Format, format};
use duffos_fs::{Access, FileSystem, Timestamp};

/// A file or a folder as both the driver and the reader can describe it.
#[derive(Clone, PartialEq, Eq)]
struct Seen {
    /// Nothing for a folder.
    contents: Option<Vec<u8>>,
    /// Nothing for a time that is in no year of the driver.
    changed: Option<Date>,
    access: (u32, u16),
}

/// Everything on a volume by its path, as it is spelled.
type Tree = BTreeMap<String, Seen>;

thread_local! {
    /// The seconds since 1970 that the clock of the driver shows. It goes on
    /// with each look at it, so that no two changes have the same time.
    static NOW: Cell<i64> = const { Cell::new(1_798_031_107) };
}

fn clock() -> Timestamp {
    let now = NOW.replace(NOW.get() + 12_345);
    let Date { year, month, day, hour, minute, second } = Date::of(now);
    Timestamp { year: year as u16, month, day, hour, minute, second }
}

/// Mounts an image, on a disk with sectors of this many bytes.
fn mount(image: Vec<u8>, sector: u32) -> Duff<Whole<MemoryDisk>> {
    let disk = MemoryDisk::from_vec(image).with_sectors_of(sector);
    Duff::mount(Whole::new(disk).unwrap(), clock).unwrap()
}

/// What such a disk has in the end.
fn image_of(volume: Duff<Whole<MemoryDisk>>) -> Vec<u8> {
    volume.into_device().into_inner().into_vec()
}

/// An empty volume in `bytes` bytes, made by the driver.
fn made_by_driver(bytes: usize, id: u8) -> MemoryDisk {
    let mut disk = MemoryDisk::from_vec(vec![0; bytes]);
    let wanted = Format { label: "Second look", id: [id; 16], made: clock(), owner: 1000 };
    format(&mut disk, &wanted, &mut |_, _| ()).unwrap();
    disk
}

/// Everything the driver finds.
fn seen_by_driver<D: BlockDevice>(volume: &mut Duff<D>) -> Tree {
    let mut tree = Tree::new();
    let mut ahead = vec![String::new()];
    while let Some(folder) = ahead.pop() {
        for entry in volume.list(&format!("{folder}/")).unwrap() {
            let path = format!("{folder}/{}", entry.name);
            let Access { owner, mode } = volume.access(&path).unwrap();
            let mut seen = Seen {
                contents: None,
                changed: entry.modified.map(|time| {
                    let Timestamp { year, month, day, hour, minute, second } = time;
                    Date { year: year.into(), month, day, hour, minute, second }
                }),
                access: (owner, mode),
            };
            if entry.is_dir {
                ahead.push(path.clone());
            } else {
                let mut contents = vec![0; entry.size as usize];
                assert_eq!(volume.read_at(&path, 0, &mut contents), Ok(contents.len()), "{path}");
                seen.contents = Some(contents);
            }
            assert!(tree.insert(path.clone(), seen).is_none(), "{path} is listed twice");
        }
    }
    tree
}

/// Everything the second reader finds.
fn seen_by_reader(source: &mut dyn Source, volume: &Volume) -> Tree {
    let mut tree = Tree::new();
    for item in volume.tree() {
        let node = item.node;
        let seen = Seen {
            contents: (node.kind == Kind::File).then(|| volume.contents(source, node).unwrap()),
            changed: Some(Date::of(node.changed)).filter(|date| (0..10_000).contains(&date.year)),
            access: (node.owner, node.mode),
        };
        assert_eq!(volume.find(&item.path).map(|node| node.number), Some(node.number), "{}", item.path);
        assert!(tree.insert(item.path.clone(), seen).is_none(), "{} is there twice", item.path);
    }
    tree
}

/// The same without what the tests of all file systems do not know of. (Their
/// own way to the lower case knows of a Greek letter that looks another way at
/// the end of a word, which is not how names are compared.)
fn as_model(tree: &Tree) -> cut::model::Tree {
    let entry = |(path, seen): (&String, &Seen)| {
        let node = seen.contents.clone().map_or(Node::Folder, Node::File);
        (reader::name::lower(path), (path.rsplit('/').next().unwrap().to_string(), node))
    };
    tree.iter().map(entry).collect()
}

/// In a few words, what two readings of a volume have that is not the same.
fn difference(one: &Tree, other: &Tree) -> Option<String> {
    let mut words = Vec::new();
    for (path, seen) in one {
        let Some(also) = other.get(path) else {
            words.push(format!("{path} is only in the first"));
            continue;
        };
        for (what, same) in [
            ("the contents", seen.contents == also.contents),
            ("the time", seen.changed == also.changed),
            ("the rights", seen.access == also.access),
        ] {
            if !same {
                words.push(format!("{what} of {path}"));
            }
        }
    }
    words.extend(other.keys().filter(|path| !one.contains_key(*path)).map(|path| format!("{path} is only in the second")));
    (!words.is_empty()).then(|| words.join(", "))
}

/// Whether anything is wrong that a check has to find: it need not look at the
/// nodes that are free.
fn is_wrong(volume: &Volume) -> bool {
    volume.faults.list.iter().any(|fault| fault.section != "8, 9")
}

/// Reads a volume that has to be in order.
fn read_whole(source: &mut dyn Source) -> Volume {
    let volume = reader::read(source).unwrap();
    assert!(!is_wrong(&volume), "faults:\n{}{:?}", volume.faults, volume.journal);
    volume
}

/// Looks at a volume that was never damaged: there is nothing to say of it.
fn assert_tidy(volume: &Volume) {
    assert!(volume.faults.is_empty() && volume.remarks.is_empty(), "{}{}", volume.faults, volume.remarks);
}

/// Reads an image with both, and holds what they say against each other. The
/// driver gets a copy, because it may write to it.
fn read_by_both(image: &[u8], sector: u32) -> (Volume, Tree) {
    let mut source = image;
    let volume = read_whole(&mut source);
    let tree = seen_by_reader(&mut source, &volume);
    let mut driver = mount(image.to_vec(), sector);
    assert_eq!(driver.replayed() as usize, volume.journal.records.len(), "records that count");
    let other = seen_by_driver(&mut driver);
    if let Some(difference) = difference(&tree, &other) {
        panic!("the reader and the driver differ: {difference}");
    }
    let info = driver.info().unwrap();
    assert_eq!(info.label, volume.superblock.name);
    assert_eq!(driver.check(false, &mut |_| ()).unwrap().damage, None, "the driver finds a fault, the reader none");
    (volume, tree)
}
