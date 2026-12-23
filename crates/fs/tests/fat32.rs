//! Tests of the FAT32 driver against things it did not produce itself:
//!
//! * the independent `fatfs` crate must read what the driver wrote, and the
//!   driver must read what `fatfs` wrote;
//! * a consistency checker written only for these tests ([`check`]) inspects
//!   the raw volume after every scenario, also after a simulated power loss;
//! * damaged volumes must produce errors, never panics or endless loops;
//! * the power goes at every moment of a session ([`power_cuts`]);
//! * a volume whose boot sector or first FAT is damaged comes back from the
//!   second copies ([`rescue`]);
//! * the report of a panic gets to the next start, or there is none
//!   ([`reports`]).

mod cut;
#[path = "cut/fat32.rs"]
mod power_cuts;
#[path = "cut/reports.rs"]
mod reports;
#[path = "cut/rescue.rs"]
mod rescue;

use std::cell::Cell;
use std::collections::HashSet;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::rc::Rc;

use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, Partition, SECTOR_SIZE, Whole};
use duffos_fs::fat32::Fat32;
use duffos_fs::{FileSystem, FsError, Health, Timestamp, VolumeKind, WriteMode, path};

use cut::Rng;
use cut::model::{Node, Tree, driver_tree, read_all};
use cut::story::random_story;

// --- Common helpers -------------------------------------------------------

/// Sectors of the volumes `fatfs` formats: just large enough to count as
/// FAT32 with 512-byte clusters by the official rule (65525 clusters or more).
const BIG_VOLUME_SECTORS: usize = 72 * 1024;

const CLOCK: Timestamp = Timestamp {
    year: 2026,
    month: 3,
    day: 14,
    hour: 15,
    minute: 9,
    second: 26,
};

fn clock() -> Timestamp {
    CLOCK
}

fn mount(image: Vec<u8>) -> Fat32<MemoryDisk> {
    Fat32::mount(MemoryDisk::from_vec(image), clock).unwrap()
}

fn unmount(mut volume: Fat32<MemoryDisk>) -> Vec<u8> {
    volume.unmount().unwrap();
    volume.into_device().into_vec()
}

/// The path of a tree entry in the spelling that is stored on the volume.
fn stored_path(tree: &Tree, key: &str) -> String {
    let mut stored = String::new();
    let mut prefix = String::new();
    for component in key.split('/').filter(|component| !component.is_empty()) {
        prefix.push('/');
        prefix.push_str(component);
        stored.push('/');
        stored.push_str(&tree[&prefix].0);
    }
    stored
}

// --- The other implementation ---------------------------------------------

type Other<'a> = fatfs::FileSystem<Cursor<&'a mut [u8]>>;

/// The clock `fatfs` uses in these tests.
#[derive(Debug)]
struct OtherClock;

const OTHER_TIME: Timestamp = Timestamp {
    year: 2025,
    month: 7,
    day: 4,
    hour: 13,
    minute: 37,
    second: 42,
};

impl fatfs::TimeProvider for OtherClock {
    fn get_current_date(&self) -> fatfs::Date {
        fatfs::Date {
            year: OTHER_TIME.year,
            month: OTHER_TIME.month as u16,
            day: OTHER_TIME.day as u16,
        }
    }

    fn get_current_date_time(&self) -> fatfs::DateTime {
        fatfs::DateTime {
            date: self.get_current_date(),
            time: fatfs::Time {
                hour: OTHER_TIME.hour as u16,
                min: OTHER_TIME.minute as u16,
                sec: OTHER_TIME.second as u16,
                millis: 0,
            },
        }
    }
}

static OTHER_CLOCK: OtherClock = OtherClock;

fn format_with_fatfs(sectors: usize) -> Vec<u8> {
    format_with_fatfs_and(sectors, SECTOR_SIZE)
}

/// A volume of `sectors` sectors of `sector_bytes` bytes, and with clusters
/// of one sector.
fn format_with_fatfs_and(sectors: usize, sector_bytes: usize) -> Vec<u8> {
    let mut image = vec![0u8; sectors * sector_bytes];
    let options = fatfs::FormatVolumeOptions::new()
        .fat_type(fatfs::FatType::Fat32)
        .bytes_per_sector(sector_bytes as u16)
        .bytes_per_cluster(sector_bytes as u32)
        .volume_label(*b"TESTVOLUME ");
    fatfs::format_volume(Cursor::new(&mut image[..]), options).unwrap();
    image
}

fn with_fatfs<R>(image: &mut [u8], action: impl FnOnce(&Other<'_>) -> R) -> R {
    let options = fatfs::FsOptions::new().time_provider(&OTHER_CLOCK);
    let fs = fatfs::FileSystem::new(Cursor::new(image), options).unwrap();
    assert_eq!(fs.fat_type(), fatfs::FatType::Fat32);
    let result = action(&fs);
    fs.unmount().unwrap();
    result
}

fn fatfs_tree(fs: &Other<'_>) -> Tree {
    fn walk(dir: &fatfs::Dir<'_, Cursor<&mut [u8]>>, prefix: &str, tree: &mut Tree) {
        for entry in dir.iter() {
            let entry = entry.unwrap();
            let name = entry.file_name();
            if name == "." || name == ".." {
                continue;
            }
            let path = format!("{prefix}/{name}");
            let node = if entry.is_dir() {
                walk(&entry.to_dir(), &path, tree);
                Node::Folder
            } else {
                let mut data = Vec::new();
                entry.to_file().read_to_end(&mut data).unwrap();
                assert_eq!(data.len() as u64, entry.len(), "{path}");
                Node::File(data)
            };
            assert!(tree.insert(path.to_lowercase(), (name, node)).is_none(), "{path} is listed twice");
        }
    }
    let mut tree = Tree::new();
    walk(&fs.root_dir(), "", &mut tree);
    tree
}

// --- A small FAT32 formatter ------------------------------------------------

/// Formats a small FAT32 volume by hand, with 512-byte clusters.
fn format_small(sectors: usize) -> Vec<u8> {
    format_small_with(sectors, SECTOR_SIZE)
}

/// The same with sectors, and clusters, of `sector_bytes` bytes.
///
/// `fatfs` cannot be used for this: by the official rule a volume with fewer
/// than 65525 clusters is FAT16, whatever its layout says. The driver goes by
/// the layout, like Windows and Linux do, so these volumes are FAT32 to it.
/// Being small, they make it cheap to try thousands of variants.
fn format_small_with(sectors: usize, sector_bytes: usize) -> Vec<u8> {
    let reserved = 32;
    let fat_sectors = sectors / (sector_bytes / 4) + 1;
    let clusters = sectors - reserved - 2 * fat_sectors;
    let mut image = vec![0u8; sectors * sector_bytes];

    let boot = &mut image[..SECTOR_SIZE];
    boot[0..3].copy_from_slice(&[0xEB, 0x58, 0x90]);
    boot[3..11].copy_from_slice(b"DUFFTEST");
    boot[11..13].copy_from_slice(&(sector_bytes as u16).to_le_bytes());
    boot[13] = 1; // sectors per cluster
    boot[14..16].copy_from_slice(&(reserved as u16).to_le_bytes());
    boot[16] = 2; // FAT copies
    boot[21] = 0xF8; // media type
    boot[32..36].copy_from_slice(&(sectors as u32).to_le_bytes());
    boot[36..40].copy_from_slice(&(fat_sectors as u32).to_le_bytes());
    boot[44..48].copy_from_slice(&2u32.to_le_bytes()); // root folder
    boot[48..50].copy_from_slice(&1u16.to_le_bytes()); // FSInfo sector
    boot[50..52].copy_from_slice(&6u16.to_le_bytes()); // copy of this sector
    boot[66] = 0x29;
    boot[71..82].copy_from_slice(b"SMALLVOLUME");
    boot[82..90].copy_from_slice(b"FAT32   ");
    boot[510] = 0x55;
    boot[511] = 0xAA;

    let info = &mut image[sector_bytes..sector_bytes + SECTOR_SIZE];
    info[0..4].copy_from_slice(&0x4161_5252u32.to_le_bytes());
    info[484..488].copy_from_slice(&0x6141_7272u32.to_le_bytes());
    info[488..492].copy_from_slice(&(clusters as u32 - 1).to_le_bytes());
    info[492..496].copy_from_slice(&3u32.to_le_bytes());
    info[508..512].copy_from_slice(&0xAA55_0000u32.to_le_bytes());

    // The copies of both.
    image.copy_within(..2 * sector_bytes, 6 * sector_bytes);

    for copy in 0..2 {
        let fat = (reserved + copy * fat_sectors) * sector_bytes;
        image[fat..fat + 4].copy_from_slice(&0x0FFF_FFF8u32.to_le_bytes());
        image[fat + 4..fat + 8].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes());
        // The root folder occupies cluster 2.
        image[fat + 8..fat + 12].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes());
    }
    image
}

// --- An independent consistency checker ------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Strictness {
    /// The volume was unmounted: everything has to add up.
    Clean,
    /// The volume was cut off in the middle of an operation. Lost clusters,
    /// unequal FAT copies, stale hints and long-name entries without their
    /// short entry are what that may leave behind; damage is not.
    Interrupted,
}

/// What [`check`] found on a volume.
#[derive(Debug)]
struct Checked {
    cluster_count: u32,
    free_clusters: u32,
    /// Clusters that are allocated but belong to nothing.
    lost_clusters: u32,
    files: usize,
    folders: usize,
    /// The clusters of all folders, the root folder's first.
    folder_clusters: Vec<u32>,
    /// Byte offset of the first FAT.
    fat_offset: usize,
    /// Byte offset of cluster 2.
    data_offset: usize,
}

struct Chains {
    fat: Vec<u32>,
    owned: Vec<bool>,
}

impl Chains {
    /// Follows a chain and records its clusters as belonging to `what`.
    fn claim(&mut self, first: u32, what: &str) -> Vec<u32> {
        let limit = self.fat.len() as u32;
        let mut clusters = Vec::new();
        let mut cluster = first;
        loop {
            assert!(cluster >= 2 && cluster < limit, "{what}: cluster {cluster} does not exist");
            assert!(!self.owned[cluster as usize], "{what}: cluster {cluster} is used twice");
            self.owned[cluster as usize] = true;
            clusters.push(cluster);
            let next = self.fat[cluster as usize];
            assert!(next != 0, "{what}: the chain leads to cluster {cluster}, which is free");
            assert!(next != 0x0FFF_FFF7, "{what}: the chain contains the defective cluster {cluster}");
            if next >= 0x0FFF_FFF8 {
                return clusters;
            }
            cluster = next;
        }
    }
}

/// Checks a raw FAT32 volume for consistency. Written without any code of
/// the driver on purpose, and panics with a description of what is wrong.
fn check(image: &[u8], strictness: Strictness) -> Checked {
    let u16_at = |offset: usize| u16::from_le_bytes([image[offset], image[offset + 1]]) as usize;
    let u32_at = |offset: usize| {
        u32::from_le_bytes([image[offset], image[offset + 1], image[offset + 2], image[offset + 3]])
    };
    let clean = strictness == Strictness::Clean;

    assert_eq!(&image[510..512], &[0x55, 0xAA], "boot sector signature");
    let sector_bytes = u16_at(11);
    let cluster_bytes = image[13] as usize * sector_bytes;
    let fat_copies = image[16] as usize;
    let fat_bytes = u32_at(36) as usize * sector_bytes;
    let fat_offset = u16_at(14) * sector_bytes;
    let data_offset = fat_offset + fat_copies * fat_bytes;
    let cluster_count = ((u32_at(32) as usize * sector_bytes - data_offset) / cluster_bytes) as u32;
    let root_cluster = u32_at(44);

    if clean {
        assert_eq!(image[0x41] & 1, 0, "the volume is still marked dirty");
        for copy in 1..fat_copies {
            let other = fat_offset + copy * fat_bytes;
            assert!(
                image[fat_offset..fat_offset + fat_bytes] == image[other..other + fat_bytes],
                "FAT copy {copy} differs from the first"
            );
        }
    }

    let mut chains = Chains {
        fat: image[fat_offset..fat_offset + fat_bytes]
            .as_chunks::<4>().0.iter()
            .take(cluster_count as usize + 2)
            .map(|entry| u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]) & 0x0FFF_FFFF)
            .collect(),
        owned: vec![false; cluster_count as usize + 2],
    };
    assert_eq!(chains.fat.len(), cluster_count as usize + 2, "the FAT is too small");

    let mut checked = Checked {
        cluster_count,
        free_clusters: 0,
        lost_clusters: 0,
        files: 0,
        folders: 0,
        folder_clusters: Vec::new(),
        fat_offset,
        data_offset,
    };

    // (first cluster, what `..` must point to, path)
    let mut pending = vec![(root_cluster, None, String::from("/"))];
    while let Some((first, parent, path)) = pending.pop() {
        let clusters = chains.claim(first, &path);
        checked.folder_clusters.extend(&clusters);
        let mut raw = Vec::new();
        for &cluster in &clusters {
            let start = data_offset + (cluster as usize - 2) * cluster_bytes;
            raw.extend_from_slice(&image[start..start + cluster_bytes]);
        }

        let mut short_names = HashSet::new();
        // Long-name entries seen since the last short entry: (sequence, checksum).
        let mut long: Vec<(u8, u8)> = Vec::new();
        for slot in raw.as_chunks::<32>().0 {
            if slot[0] == 0x00 {
                break;
            }
            if slot[0] == 0xE5 {
                long.clear();
                continue;
            }
            let attributes = slot[11];
            if attributes & 0x3F == 0x0F {
                long.push((slot[0], slot[13]));
                continue;
            }
            let name: [u8; 11] = slot[..11].try_into().unwrap();
            let text = String::from_utf8_lossy(&name).into_owned();
            if !long.is_empty() {
                let sum = name.iter().fold(0u8, |sum, &byte| sum.rotate_right(1).wrapping_add(byte));
                let count = long.len();
                let well_formed = long[0].0 == 0x40 | count as u8
                    && long.iter().enumerate().all(|(index, &(sequence, checksum))| {
                        sequence & 0x3F == (count - index) as u8 && checksum == sum
                    });
                assert!(well_formed || !clean, "{path}: malformed long name before {text:?}: {long:x?}");
                long.clear();
            }
            if attributes & 0x08 != 0 {
                // The volume label.
                continue;
            }

            let first_cluster = (u16::from_le_bytes([slot[20], slot[21]]) as u32) << 16
                | u16::from_le_bytes([slot[26], slot[27]]) as u32;
            let size = u32::from_le_bytes([slot[28], slot[29], slot[30], slot[31]]) as usize;
            if name[0] == b'.' {
                let expected = match &name {
                    b".          " => Some(first),
                    b"..         " => parent,
                    _ => panic!("{path}: unexpected entry {text:?}"),
                };
                // The root folder is written as cluster 0 in a `..` entry;
                // `fatfs` writes its real cluster number, which is tolerated.
                let root_by_number = expected == Some(0) && first_cluster == root_cluster;
                assert!(
                    Some(first_cluster) == expected || root_by_number,
                    "{path}: {text:?} points to cluster {first_cluster} instead of {expected:?}"
                );
                continue;
            }
            assert!(short_names.insert(name), "{path}: short name {text:?} appears twice");
            let child = format!("{path}{}", text.trim_end());
            if attributes & 0x10 != 0 {
                assert_eq!(size, 0, "{child}: a folder has no size");
                checked.folders += 1;
                // In a `..` entry the root folder is written as cluster 0.
                let link = if first == root_cluster { 0 } else { first };
                pending.push((first_cluster, Some(link), format!("{child}/")));
            } else {
                checked.files += 1;
                let chain = if first_cluster == 0 { Vec::new() } else { chains.claim(first_cluster, &child) };
                let needed = size.div_ceil(cluster_bytes);
                if clean {
                    assert_eq!(chain.len(), needed, "{child}: {size} bytes in {} clusters", chain.len());
                } else {
                    assert!(chain.len() >= needed, "{child}: {size} bytes in only {} clusters", chain.len());
                }
            }
        }
        assert!(long.is_empty() || !clean, "{path}: long-name entries without a short entry");
    }

    for cluster in 2..cluster_count as usize + 2 {
        match (chains.fat[cluster], chains.owned[cluster]) {
            (0, _) => checked.free_clusters += 1,
            (0x0FFF_FFF7, false) | (_, true) => {}
            (_, false) => checked.lost_clusters += 1,
        }
    }
    if clean {
        assert_eq!(checked.lost_clusters, 0, "clusters are allocated but belong to nothing");
        let info = u16_at(48) * sector_bytes;
        if u32_at(info) == 0x4161_5252 && u32_at(info + 484) == 0x6141_7272 {
            let hint = u32_at(info + 488);
            assert!(
                hint == 0xFFFF_FFFF || hint == checked.free_clusters,
                "FSInfo says {hint} clusters are free, the FAT says {}",
                checked.free_clusters
            );
        }
    }
    checked
}

// --- Reading and writing across implementations -----------------------------

#[test]
fn reads_volumes_written_by_fatfs() {
    let mut rng = Rng(0x5EED_0001);
    let big = rng.bytes(300_000);
    let long_name = "A long file name with spaces, commas and CAPITALS.text";
    let mut image = format_with_fatfs(BIG_VOLUME_SECTORS);

    let (expected, free_clusters, alias) = with_fatfs(&mut image, |fs| {
        let root = fs.root_dir();
        root.create_file("hello.txt").unwrap().write_all(b"Hello from fatfs\n").unwrap();
        root.create_file("EMPTY").unwrap();
        root.create_file(long_name).unwrap().write_all(b"long").unwrap();
        root.create_file("Grüße aus Köln.txt").unwrap().write_all("Viele Grüße".as_bytes()).unwrap();
        let level3 = root
            .create_dir("docs")
            .unwrap()
            .create_dir("Deeply Nested")
            .unwrap()
            .create_dir("level3")
            .unwrap();
        level3.create_file("deep.bin").unwrap().write_all(&big[..5000]).unwrap();
        root.create_file("big.bin").unwrap().write_all(&big).unwrap();

        // Two files that grow in turns end up interleaved on disk.
        let mut left = root.create_file("left.dat").unwrap();
        let mut right = root.create_file("right.dat").unwrap();
        for round in 0..40 {
            left.write_all(&big[round * 700..][..700]).unwrap();
            right.write_all(&big[round * 900..][..900]).unwrap();
        }
        drop((left, right));

        let many = root.create_dir("many").unwrap();
        for index in 0..300 {
            let mut file = many.create_file(&format!("file number {index:03} with a long name.txt")).unwrap();
            file.write_all(index.to_string().as_bytes()).unwrap();
        }

        let alias = root
            .iter()
            .map(|entry| entry.unwrap())
            .find(|entry| entry.file_name() == long_name)
            .map(|entry| entry.short_file_name())
            .unwrap();
        (fatfs_tree(fs), fs.stats().unwrap().free_clusters(), alias)
    });
    check(&image, Strictness::Clean);

    let mut volume = mount(image);
    assert!(!volume.was_dirty());
    assert_eq!(driver_tree(&mut volume), expected);

    let info = volume.info().unwrap();
    assert_eq!(info.label, "TESTVOLUME");
    assert_eq!(info.cluster_bytes, 512);
    assert_eq!(info.free_bytes, free_clusters as u64 * 512);
    assert!(info.total_bytes > info.free_bytes);

    // Random access, also into the fragmented files.
    for name in ["big.bin", "left.dat", "right.dat"] {
        let Node::File(contents) = &expected[&format!("/{name}")].1 else {
            panic!("{name} is not a file");
        };
        for _ in 0..200 {
            let offset = rng.below(contents.len());
            let wanted = rng.below(3000) + 1;
            let mut buffer = vec![0u8; wanted];
            let read = volume.read_at(&format!("/{name}"), offset as u64, &mut buffer).unwrap();
            assert_eq!(read, wanted.min(contents.len() - offset));
            assert_eq!(&buffer[..read], &contents[offset..offset + read], "{name} at {offset}");
        }
    }

    // Names are found whatever their case, and also by their 8.3 alias.
    assert_eq!(volume.metadata("/HELLO.TXT").unwrap().name, "hello.txt");
    assert_eq!(volume.metadata("/docs/deeply nested/LEVEL3/Deep.Bin").unwrap().size, 5000);
    assert!(alias.contains('~'), "{alias}");
    assert_eq!(volume.metadata(&format!("/{alias}")).unwrap().name, long_name);
    assert_eq!(volume.metadata("/hello.txt").unwrap().modified, Some(OTHER_TIME));
    assert_eq!(volume.metadata("/docs").unwrap().modified, Some(OTHER_TIME));

    // A session that only reads leaves the disk untouched.
    volume.unmount().unwrap();
    assert_eq!(volume.into_device().writes, 0);
}

#[test]
fn fatfs_reads_volumes_written_by_the_driver() {
    let mut rng = Rng(0x5EED_0002);
    let big = rng.bytes(400_000);
    let longest = "y".repeat(255);
    let mut volume = mount(format_with_fatfs(BIG_VOLUME_SECTORS));

    let replace = WriteMode::Replace;
    volume.write("/hello.txt", b"Hello from DuffOS\n", replace).unwrap();
    volume.write("/EMPTY", b"", replace).unwrap();
    volume.write("/UPPER.TXT", b"upper", replace).unwrap();
    volume.write("/lower.TXT", b"lower base", replace).unwrap();
    volume.write("/Mixed.Txt", b"mixed", replace).unwrap();
    volume.write("/A long file name with spaces, commas and CAPITALS.text", b"one", replace).unwrap();
    volume.write("/A long file name with spaces, commas and capitals (2).text", b"two", replace).unwrap();
    volume.write("/Grüße aus Köln.txt", "Viele Grüße".as_bytes(), replace).unwrap();
    volume.write(&format!("/{longest}"), b"the longest possible name", replace).unwrap();
    volume.create_dir("/docs").unwrap();
    volume.create_dir("/docs/Deeply Nested").unwrap();
    volume.create_dir("/docs/Deeply Nested/level3").unwrap();
    volume.write("/docs/Deeply Nested/level3/deep.bin", &big[..5000], replace).unwrap();
    volume.write("/big.bin", &big, replace).unwrap();
    for round in 0..40 {
        volume.write("/left.dat", &big[round * 700..][..700], WriteMode::Append).unwrap();
        volume.write("/right.dat", &big[round * 900..][..900], WriteMode::Append).unwrap();
    }
    volume.write("/shrink.bin", &big[..50_000], replace).unwrap();
    volume.write("/shrink.bin", &big[..10], replace).unwrap();
    volume.write("/grow.bin", b"x", replace).unwrap();
    volume.write("/grow.bin", &big[..70_000], replace).unwrap();
    volume.write("/emptied.bin", &big[..3000], replace).unwrap();
    volume.write("/emptied.bin", b"", replace).unwrap();

    volume.create_dir("/many").unwrap();
    let numbered = |index: usize| format!("/many/file number {index:03} with a long name.txt");
    for index in 0..300 {
        volume.write(&numbered(index), index.to_string().as_bytes(), replace).unwrap();
    }
    for index in (0..300).step_by(3) {
        volume.remove(&numbered(index)).unwrap();
    }
    for index in 0..50 {
        volume.write(&format!("/many/n{index}.txt"), b"new", replace).unwrap();
    }
    volume.create_dir("/gone").unwrap();
    volume.write("/gone/file", b"x", replace).unwrap();
    volume.remove("/gone/file").unwrap();
    volume.remove("/gone").unwrap();

    let ours = driver_tree(&mut volume);
    assert_eq!(ours.len(), 16 + 4 + 200 + 50);
    assert_eq!(ours["/lower.txt"].0, "lower.TXT");
    assert_eq!(ours["/left.dat"].1, Node::File(big[..40 * 700].to_vec()));
    assert_eq!(ours["/grow.bin"].1, Node::File(big[..70_000].to_vec()));
    assert_eq!(ours["/shrink.bin"].1, Node::File(big[..10].to_vec()));
    let free = volume.info().unwrap().free_bytes / 512;

    let mut image = unmount(volume);
    let checked = check(&image, Strictness::Clean);
    assert_eq!(checked.free_clusters as u64, free);
    assert_eq!(checked.files, ours.values().filter(|(_, node)| *node != Node::Folder).count());

    with_fatfs(&mut image, |fs| {
        assert!(!fs.read_status_flags().unwrap().dirty());
        assert_eq!(fs.volume_label(), "TESTVOLUME");
        assert_eq!(fatfs_tree(fs), ours);
        assert_eq!(fs.stats().unwrap().free_clusters() as u64, free);

        let entries: Vec<_> = fs.root_dir().iter().map(|entry| entry.unwrap()).collect();
        let entry = |name: &str| entries.iter().find(|entry| entry.file_name() == name).unwrap();
        let modified = entry("hello.txt").modified();
        assert_eq!(
            (modified.date.year, modified.date.month, modified.date.day),
            (CLOCK.year, CLOCK.month as u16, CLOCK.day as u16)
        );
        assert_eq!(
            (modified.time.hour, modified.time.min, modified.time.sec),
            (CLOCK.hour as u16, CLOCK.minute as u16, CLOCK.second as u16)
        );
        // Names that fit the 8.3 form need no long entries.
        assert_eq!(entry("UPPER.TXT").short_file_name(), "UPPER.TXT");
        assert_eq!(entry("lower.TXT").short_file_name(), "LOWER.TXT");
        assert_eq!(entry("Mixed.Txt").short_file_name(), "MIXED~1.TXT");
    });
}

// --- Random operations against a model ---------------------------------------

/// Names used by the random tests. Several differ only in case, which must
/// address the same file.
const NAMES: &[&str] = &[
    "a.txt",
    "A.TXT",
    "B.TXT",
    "notes.md",
    "Notes.MD",
    "x",
    "UPPER",
    "lower",
    "data.bin",
    "Mixed Case Name.txt",
    "mixed case name.TXT",
    "a much longer file name that needs several long entries.text",
    "a much longer file name that needs several long entries (copy).text",
    "dots.in.the.name.tar.gz",
    ".hidden",
    "Grüße aus Köln.txt",
    "日本語のファイル.txt",
    "with space",
    "semi;colon+plus,comma.txt",
    "12345678.123",
    "123456789.1234",
];

/// Picks a folder of the model (as key, the root being "") and a name in it.
fn random_target(model: &Tree, rng: &mut Rng) -> (String, &'static str, String) {
    let mut folders = vec![String::new()];
    folders.extend(model.iter().filter(|(_, (_, node))| *node == Node::Folder).map(|(key, _)| key.clone()));
    let folder = rng.pick(&folders).clone();
    let name = *rng.pick(NAMES);
    let key = format!("{folder}/{}", name.to_lowercase());
    (folder, name, key)
}

fn random_data(rng: &mut Rng) -> Vec<u8> {
    let len = match rng.below(100) {
        0..=9 => 0,
        10..=59 => rng.below(1500),
        60..=91 => rng.below(20_000),
        _ => rng.below(150_000),
    };
    rng.bytes(len)
}

fn has_children(model: &Tree, key: &str) -> bool {
    let prefix = format!("{key}/");
    model.range(prefix.clone()..).next().is_some_and(|(other, _)| other.starts_with(&prefix))
}

fn folder_count(model: &Tree) -> usize {
    model.values().filter(|(_, node)| *node == Node::Folder).count()
}

/// Performs one random operation with the driver and checks that it behaves
/// as the model says it must.
fn driver_operation(volume: &mut impl FileSystem, model: &mut Tree, rng: &mut Rng) {
    let (folder, name, key) = random_target(model, rng);
    // Either spelling of the folder must work.
    let path = if rng.chance(50) {
        format!("{}/{name}", stored_path(model, &folder))
    } else {
        format!("{folder}/{name}")
    };
    let existing = model.get(&key).map(|(_, node)| node.clone());

    match rng.below(100) {
        0..=49 => {
            let mode = if rng.chance(60) { WriteMode::Replace } else { WriteMode::Append };
            let data = random_data(rng);
            let result = volume.write(&path, &data, mode);
            match existing {
                Some(Node::Folder) => assert_eq!(result, Err(FsError::IsAFolder), "{path}"),
                Some(Node::File(mut contents)) => {
                    result.unwrap();
                    if mode == WriteMode::Replace {
                        contents.clear();
                    }
                    contents.extend_from_slice(&data);
                    model.get_mut(&key).unwrap().1 = Node::File(contents);
                }
                None => {
                    result.unwrap();
                    model.insert(key, (name.into(), Node::File(data)));
                }
            }
        }
        50..=59 => {
            let depth = key.matches('/').count();
            if existing.is_none() && (depth > 3 || folder_count(model) >= 10) {
                return;
            }
            let result = volume.create_dir(&path);
            match existing {
                Some(_) => assert_eq!(result, Err(FsError::AlreadyExists), "{path}"),
                None => {
                    result.unwrap();
                    model.insert(key, (name.into(), Node::Folder));
                }
            }
        }
        60..=79 => {
            let result = volume.remove(&path);
            match existing {
                None => assert_eq!(result, Err(FsError::NotFound), "{path}"),
                Some(Node::Folder) if has_children(model, &key) => {
                    assert_eq!(result, Err(FsError::FolderNotEmpty), "{path}")
                }
                Some(_) => {
                    result.unwrap();
                    model.remove(&key);
                }
            }
        }
        80..=91 => {
            let mut buffer = vec![0u8; rng.below(5000) + 1];
            let result = volume.read_at(&path, 0, &mut buffer);
            match existing {
                None => assert_eq!(result, Err(FsError::NotFound), "{path}"),
                Some(Node::Folder) => assert_eq!(result, Err(FsError::IsAFolder), "{path}"),
                Some(Node::File(contents)) => {
                    let offset = rng.below(contents.len() + 1);
                    let read = volume.read_at(&path, offset as u64, &mut buffer).unwrap();
                    assert_eq!(read, buffer.len().min(contents.len() - offset), "{path}");
                    assert_eq!(&buffer[..read], &contents[offset..offset + read], "{path} at {offset}");
                }
            }
        }
        92..=95 => {
            let (to_folder, to_name, to_key) = random_target(model, rng);
            let to_path = format!("{}/{to_name}", stored_path(model, &to_folder));
            let replacing = rng.chance(50);
            let result = if replacing { volume.replace(&path, &to_path) } else { volume.rename(&path, &to_path) };
            match existing {
                None => assert_eq!(result, Err(FsError::NotFound), "{path} to {to_path}"),
                // The thing itself: at most its spelling changes.
                Some(_) if to_key == key => {
                    result.unwrap();
                    model.get_mut(&key).unwrap().0 = to_name.into();
                }
                Some(Node::File(contents)) if replacing && matches!(model.get(&to_key), Some((_, Node::File(_)))) => {
                    result.unwrap();
                    model.remove(&key);
                    // The name stays as it is spelled.
                    model.get_mut(&to_key).unwrap().1 = Node::File(contents);
                }
                Some(_) if model.contains_key(&to_key) => {
                    assert_eq!(result, Err(FsError::AlreadyExists), "{path} to {to_path}")
                }
                Some(Node::Folder) if to_key.starts_with(&format!("{key}/")) => {
                    assert_eq!(result, Err(FsError::IntoItself), "{path} to {to_path}")
                }
                Some(_) => {
                    result.unwrap();
                    // Everything inside goes along.
                    let prefix = format!("{key}/");
                    let moved: Vec<String> =
                        model.keys().filter(|other| **other == key || other.starts_with(&prefix)).cloned().collect();
                    for old in moved {
                        let (stored, node) = model.remove(&old).unwrap();
                        let stored = if old == key { to_name.to_string() } else { stored };
                        model.insert(format!("{to_key}{}", &old[key.len()..]), (stored, node));
                    }
                }
            }
        }
        _ => {
            let listing = volume.list(&format!("{folder}/")).unwrap();
            let mut listed: Vec<(String, bool, u64)> =
                listing.into_iter().map(|entry| (entry.name, entry.is_dir, entry.size)).collect();
            listed.sort();
            let prefix = format!("{folder}/");
            let mut expected: Vec<(String, bool, u64)> = model
                .range(prefix.clone()..)
                .take_while(|(other, _)| other.starts_with(&prefix))
                .filter(|(other, _)| !other[prefix.len()..].contains('/'))
                .map(|(_, (name, node))| match node {
                    Node::Folder => (name.clone(), true, 0),
                    Node::File(contents) => (name.clone(), false, contents.len() as u64),
                })
                .collect();
            expected.sort();
            assert_eq!(listed, expected, "listing of {folder}/");
        }
    }
}

/// Lets `fatfs` change the volume, and the model with it.
fn fatfs_operation(fs: &Other<'_>, model: &mut Tree, rng: &mut Rng) {
    let (folder, name, key) = random_target(model, rng);
    let path = format!("{}/{name}", stored_path(model, &folder));
    let relative = path.trim_start_matches('/');
    let existing = model.get(&key).map(|(_, node)| node.clone());
    let root = fs.root_dir();

    match (rng.below(100), existing) {
        (0..=39, Some(Node::File(_)) | None) => {
            let data = random_data(rng);
            let mut file = root.create_file(relative).unwrap();
            file.truncate().unwrap();
            file.write_all(&data).unwrap();
            model.entry(key).or_insert_with(|| (name.into(), Node::Folder)).1 = Node::File(data);
        }
        (40..=59, Some(Node::File(mut contents))) => {
            let data = random_data(rng);
            let mut file = root.open_file(relative).unwrap();
            file.seek(SeekFrom::End(0)).unwrap();
            file.write_all(&data).unwrap();
            contents.extend_from_slice(&data);
            model.get_mut(&key).unwrap().1 = Node::File(contents);
        }
        (60..=69, None) if key.matches('/').count() <= 3 && folder_count(model) < 10 => {
            root.create_dir(relative).unwrap();
            model.insert(key, (name.into(), Node::Folder));
        }
        (70.., Some(node)) if node != Node::Folder || !has_children(model, &key) => {
            root.remove(relative).unwrap();
            model.remove(&key);
        }
        _ => {}
    }
}

#[test]
fn random_operations_agree_with_fatfs() {
    let mut rng = Rng(0x5EED_0003);
    let mut model = Tree::new();
    let mut image = format_with_fatfs(BIG_VOLUME_SECTORS);
    let cluster_count = check(&image, Strictness::Clean).cluster_count;

    for round in 0..10 {
        let mut volume = mount(image);
        for _ in 0..300 {
            driver_operation(&mut volume, &mut model, &mut rng);
        }
        assert_eq!(driver_tree(&mut volume), model, "round {round}");
        let free = volume.info().unwrap().free_bytes / 512;
        image = unmount(volume);
        assert_eq!(check(&image, Strictness::Clean).free_clusters as u64, free, "round {round}");

        with_fatfs(&mut image, |fs| {
            assert_eq!(fatfs_tree(fs), model, "round {round}");
            assert_eq!(fs.stats().unwrap().free_clusters() as u64, free, "round {round}");
            for _ in 0..40 {
                fatfs_operation(fs, &mut model, &mut rng);
            }
        });
        check(&image, Strictness::Clean);
    }
    assert!(model.len() > 20, "the test did not build up a tree");

    // Removing everything gives all space back, except for the clusters the
    // root folder has grown by: a folder never shrinks.
    let mut volume = mount(image);
    assert_eq!(driver_tree(&mut volume), model);
    let mut keys: Vec<String> = model.keys().cloned().collect();
    keys.sort_by_key(|key| std::cmp::Reverse(key.matches('/').count()));
    for key in keys {
        volume.remove(&key).unwrap();
    }
    assert_eq!(volume.list("/"), Ok(Vec::new()));
    let image = unmount(volume);
    let checked = check(&image, Strictness::Clean);
    assert_eq!((checked.files, checked.folders), (0, 0));
    assert_eq!(checked.free_clusters + checked.folder_clusters.len() as u32, cluster_count);
}

// --- Disks and volumes with larger sectors --------------------------------------

#[test]
fn fatfs_and_the_driver_agree_on_volumes_with_larger_sectors() {
    let mut rng = Rng(0x5EED_0010);
    for sector_bytes in [1024, 2048, 4096] {
        let mut model = Tree::new();
        // Just enough sectors for FAT32, which is 264 MiB for the largest.
        let mut image = format_with_fatfs_and(66 * 1024, sector_bytes);
        with_fatfs(&mut image, |fs| {
            for _ in 0..30 {
                fatfs_operation(fs, &mut model, &mut rng);
            }
        });
        let disk = MemoryDisk::from_vec(image).with_sectors_of(sector_bytes as u32);
        let mut volume = Fat32::mount(Whole::new(disk).unwrap(), clock).unwrap();
        assert_eq!(volume.info().unwrap().cluster_bytes as usize, sector_bytes);
        assert_eq!(driver_tree(&mut volume), model, "{sector_bytes}");
        for _ in 0..200 {
            driver_operation(&mut volume, &mut model, &mut rng);
        }
        let free = volume.info().unwrap().free_bytes / sector_bytes as u64;
        volume.unmount().unwrap();
        let mut image = volume.into_device().into_inner().into_vec();
        assert_eq!(check(&image, Strictness::Clean).free_clusters as u64, free, "{sector_bytes}");
        with_fatfs(&mut image, |fs| {
            assert_eq!(fatfs_tree(fs), model, "{sector_bytes}");
            assert_eq!(fs.stats().unwrap().free_clusters() as u64, free, "{sector_bytes}");
        });
    }
}

#[test]
fn any_volume_works_on_any_disk() {
    let mut rng = Rng(0x5EED_0011);
    // Also a volume that counts in smaller sectors than the disk has, as one
    // does that was made through an adapter, and one that counts in larger.
    for sector_bytes in [512, 1024, 2048, 4096] {
        for native in [512, 1024, 2048, 4096] {
            let case = format!("sectors of {sector_bytes} on a disk with {native}");
            let mut model = Tree::new();
            let mut image = format_small_with(4096, sector_bytes);
            for _ in 0..3 {
                let disk = MemoryDisk::from_vec(image).with_sectors_of(native);
                let mut volume = Fat32::mount(Whole::new(disk).unwrap(), clock).unwrap();
                assert_eq!(driver_tree(&mut volume), model, "{case}");
                for _ in 0..150 {
                    driver_operation(&mut volume, &mut model, &mut rng);
                }
                assert_eq!(driver_tree(&mut volume), model, "{case}");
                assert_eq!(volume.check().unwrap().damage, None, "{case}");
                volume.unmount().unwrap();
                image = volume.into_device().into_inner().into_vec();
                let checked = check(&image, Strictness::Clean);
                assert_eq!(checked.files + checked.folders, model.len(), "{case}");
            }
        }
    }
}

// --- Bytes in place ---------------------------------------------------------------

/// The bytes of a file, collected from the sectors that `runs` names.
fn bytes_at(runs: &[(u64, u32)], image: &[u8], size: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    for &(first, count) in runs {
        let start = first as usize * SECTOR_SIZE;
        bytes.extend_from_slice(&image[start..start + count as usize * SECTOR_SIZE]);
    }
    assert_eq!(bytes.len(), size.next_multiple_of(SECTOR_SIZE), "the sectors the file needs, and no more");
    bytes.truncate(size);
    bytes
}

#[test]
fn runs_say_where_a_file_is() {
    let mut rng = Rng(0x5EED_0020);
    for sector_bytes in [512, 4096] {
        let disk = MemoryDisk::from_vec(format_small_with(2048, sector_bytes)).with_sectors_of(sector_bytes as u32);
        let mut volume = Fat32::mount(Whole::new(disk).unwrap(), clock).unwrap();
        let data = rng.bytes(200_000);
        volume.write("/one piece.bin", &data[..70_001], WriteMode::Replace).unwrap();
        // Two files that grow in turns lie in many pieces.
        for round in 0..12 {
            volume.write("/a", &data[round * 5000..][..5000], WriteMode::Append).unwrap();
            volume.write("/b", &data[round * 6000..][..6000], WriteMode::Append).unwrap();
        }
        volume.write("/empty", b"", WriteMode::Replace).unwrap();
        volume.create_dir("/folder").unwrap();

        let one = volume.runs("/one piece.bin").unwrap();
        assert_eq!(one.len(), 1, "{one:?}");
        let (a, b) = (volume.runs("/A").unwrap(), volume.runs("/b").unwrap());
        assert!(a.len() > 10 && b.len() > 10, "{a:?} {b:?}");
        assert_eq!(volume.runs("/empty"), Ok(Vec::new()));
        assert_eq!(volume.runs("/folder"), Err(FsError::IsAFolder));
        assert_eq!(volume.runs("/"), Err(FsError::IsAFolder));
        assert_eq!(volume.runs("/nothing"), Err(FsError::NotFound));

        let image = volume.into_device().into_inner().into_vec();
        assert!(bytes_at(&one, &image, 70_001) == data[..70_001]);
        assert!(bytes_at(&a, &image, 60_000) == data[..60_000]);
        assert!(bytes_at(&b, &image, 72_000) == data[..72_000]);
    }
}

#[test]
fn overwriting_changes_the_bytes_and_nothing_else() {
    let mut rng = Rng(0x5EED_0021);
    let mut volume = mount(format_small(4096));
    let mut contents = rng.bytes(30_000);
    for piece in contents.chunks(1000) {
        volume.write("/file.bin", piece, WriteMode::Append).unwrap();
        volume.write("/other.bin", piece, WriteMode::Append).unwrap();
    }
    let other = contents.clone();
    let mut image = unmount(volume);

    for round in 0..200 {
        let offset = rng.below(contents.len());
        let length = rng.below((contents.len() - offset).min(4000)) + 1;
        let data = rng.bytes(length);
        let mut volume = mount(image.clone());
        volume.overwrite("/FILE.bin", offset as u64, &data).unwrap();
        contents[offset..offset + length].copy_from_slice(&data);
        assert!(read_all(&mut volume, "/file.bin") == contents, "round {round}");
        // The volume does not count as changed, and what was written is
        // known not to be on the medium yet.
        assert_eq!(volume.health(), Health { read_only: None, marked: false, unsynced: true });
        let runs = volume.runs("/file.bin").unwrap();
        let after = unmount(volume);
        // Outside the sectors with those bytes nothing is different: not in
        // the FAT, not in the folder, not in the marks of the volume.
        let touched: HashSet<usize> = runs
            .iter()
            .flat_map(|&(first, count)| first as usize..first as usize + count as usize)
            .enumerate()
            .filter(|(index, _)| (index + 1) * SECTOR_SIZE > offset && index * SECTOR_SIZE < offset + length)
            .map(|(_, sector)| sector)
            .collect();
        for sector in 0..image.len() / SECTOR_SIZE {
            let range = sector * SECTOR_SIZE..(sector + 1) * SECTOR_SIZE;
            assert!(image[range.clone()] == after[range] || touched.contains(&sector), "sector {sector} changed");
        }
        image = after;
    }
    check(&image, Strictness::Clean);

    let mut volume = mount(image);
    let writes = volume.health();
    for (path, offset, length, error) in [
        ("/file.bin", 29_999, 2, FsError::BeyondEnd),
        ("/file.bin", 30_001, 0, FsError::BeyondEnd),
        ("/file.bin", u64::MAX, 1, FsError::BeyondEnd),
        ("/nothing", 0, 1, FsError::NotFound),
        ("/", 0, 1, FsError::IsAFolder),
    ] {
        assert_eq!(volume.overwrite(path, offset, &vec![1; length]), Err(error), "{path} at {offset}");
    }
    assert_eq!(volume.overwrite("/file.bin", 30_000, b""), Ok(()));
    assert_eq!(volume.health(), writes, "nothing was written");
    assert!(read_all(&mut volume, "/file.bin") == contents);
    assert!(read_all(&mut volume, "/other.bin") == other);
}

#[test]
fn a_power_cut_while_overwriting_leaves_whole_sectors() {
    // The boot record: one sector, all of it the old one or all the new one.
    let mut volume = mount(format_small(4096));
    volume.write("/start.txt", &[b'o'; 512], WriteMode::Replace).unwrap();
    volume.write("/large.bin", &[b'o'; 5000], WriteMode::Replace).unwrap();
    let base = unmount(volume);
    for budget in 0..4 {
        let (disk, _) = FailingDisk::new(base.clone(), budget, false, BlockError::Timeout);
        let mut volume = Fat32::mount(disk, clock).unwrap();
        let record = volume.overwrite("/start.txt", 0, &[b'n'; 512]);
        assert_eq!(record.is_ok(), budget >= 1);
        let large = volume.overwrite("/large.bin", 700, &[b'n'; 2000]);
        assert_eq!(large.is_ok(), budget >= 4);
        let mut volume = mount(volume.into_device().inner.into_vec());
        // Nothing needs a check, wherever it stopped.
        assert!(!volume.was_dirty());
        let expected = if budget >= 1 { [b'n'; 512] } else { [b'o'; 512] };
        assert_eq!(read_all(&mut volume, "/start.txt"), expected);
        let contents = read_all(&mut volume, "/large.bin");
        for (index, &byte) in contents.iter().enumerate() {
            let sector = index / SECTOR_SIZE;
            let first = sector * SECTOR_SIZE;
            let changed = contents[first..(first + SECTOR_SIZE).min(5000)].contains(&b'n');
            let inside = (700..2700).contains(&index);
            assert_eq!(byte, if changed && inside { b'n' } else { b'o' }, "byte {index}, budget {budget}");
        }
        check(&unmount(volume), Strictness::Clean);
    }
}

#[test]
fn a_file_can_be_made_in_one_piece() {
    let mut rng = Rng(0x5EED_0022);
    let mut volume = mount(format_small(4096));
    // Leave gaps of 8 clusters between files of 8.
    for index in 0..40 {
        volume.write(&format!("/{index}"), &rng.bytes(4096), WriteMode::Replace).unwrap();
    }
    for index in (0..40).step_by(2) {
        volume.remove(&format!("/{index}")).unwrap();
    }
    let free = volume.info().unwrap().free_bytes;
    volume.create_contiguous("/The report of a panic.raw", 65_536).unwrap();
    let runs = volume.runs("/The report of a panic.raw").unwrap();
    assert_eq!((runs.len(), runs[0].1), (1, 128));
    // It is what it says and not what lay there before.
    assert_eq!(read_all(&mut volume, "/The report of a panic.raw"), vec![0; 65_536]);
    assert_eq!(volume.metadata("/The report of a panic.raw").unwrap().modified.unwrap().year, CLOCK.year);
    volume.create_contiguous("/small", 4000).unwrap();
    assert_eq!(volume.runs("/small").unwrap().len(), 1);
    volume.create_contiguous("/nothing", 0).unwrap();
    assert_eq!(volume.runs("/nothing"), Ok(Vec::new()));
    assert_eq!(volume.info().unwrap().free_bytes, free - 65_536 - 4096);

    // More than there is room for in one piece, although there is as much.
    let left = volume.info().unwrap().free_bytes;
    assert_eq!(volume.create_contiguous("/too much", left as u32), Err(FsError::NoSpace));
    assert_eq!(volume.create_contiguous("/too much", u32::MAX), Err(FsError::NoSpace));
    assert_eq!(volume.create_contiguous("/small", 1), Err(FsError::AlreadyExists));
    assert_eq!(volume.create_contiguous("/", 1), Err(FsError::AlreadyExists));
    assert_eq!(volume.create_contiguous("/none/x", 1), Err(FsError::NotFound));
    assert_eq!(volume.create_contiguous("/a:b", 1), Err(FsError::InvalidName));
    assert_eq!(volume.info().unwrap().free_bytes, left);

    // It is a file like any other: it can grow, and go.
    volume.write("/small", b"more", WriteMode::Append).unwrap();
    assert_eq!(volume.metadata("/small").unwrap().size, 4004);
    volume.remove("/The report of a panic.raw").unwrap();
    check(&unmount(volume), Strictness::Clean);
}

// --- Refusals -----------------------------------------------------------------

#[test]
fn refused_operations_change_nothing() {
    let mut volume = mount(format_small(4096));
    volume.create_dir("/docs").unwrap();
    volume.write("/docs/note.txt", b"note", WriteMode::Replace).unwrap();
    volume.write("/file.txt", b"data", WriteMode::Replace).unwrap();
    let image = unmount(volume);
    let before = image.clone();
    let mut volume = mount(image);

    let replace = WriteMode::Replace;
    let mut buffer = [0u8; 8];
    assert_eq!(volume.list("/missing"), Err(FsError::NotFound));
    assert_eq!(volume.list("/file.txt"), Err(FsError::NotAFolder));
    assert_eq!(volume.list("/file.txt/deeper"), Err(FsError::NotAFolder));
    assert_eq!(volume.metadata("/docs/missing"), Err(FsError::NotFound));
    assert_eq!(volume.metadata("/file.txt/deeper"), Err(FsError::NotAFolder));
    assert_eq!(volume.read_at("/", 0, &mut buffer), Err(FsError::IsAFolder));
    assert_eq!(volume.read_at("/docs", 0, &mut buffer), Err(FsError::IsAFolder));
    assert_eq!(volume.read_at("/missing", 0, &mut buffer), Err(FsError::NotFound));
    assert_eq!(volume.read_at("/file.txt", 0, &mut []), Ok(0));
    assert_eq!(volume.read_at("/file.txt", u64::MAX, &mut buffer), Ok(0));

    assert_eq!(volume.write("/", b"x", replace), Err(FsError::IsAFolder));
    assert_eq!(volume.write("/docs", b"x", WriteMode::Append), Err(FsError::IsAFolder));
    assert_eq!(volume.write("/missing/file", b"x", replace), Err(FsError::NotFound));
    assert_eq!(volume.write("/file.txt/file", b"x", replace), Err(FsError::NotAFolder));
    let bad_names = [
        "a*b", "a?b", "a<b", "a>b", "a|b", "a\"b", "a:b", "a\\b", "tab\tname", " leading", "trailing ", "trailing.",
        "...", "bell\u{7}",
    ];
    for bad in bad_names {
        assert_eq!(volume.write(&format!("/{bad}"), b"x", replace), Err(FsError::InvalidName), "{bad:?}");
        assert_eq!(volume.create_dir(&format!("/docs/{bad}")), Err(FsError::InvalidName), "{bad:?}");
    }
    let too_long = "x".repeat(256);
    assert_eq!(volume.write(&format!("/{too_long}"), b"x", replace), Err(FsError::NameTooLong));
    assert_eq!(volume.create_dir(&format!("/{too_long}")), Err(FsError::NameTooLong));

    assert_eq!(volume.create_dir("/"), Err(FsError::AlreadyExists));
    assert_eq!(volume.create_dir("/docs"), Err(FsError::AlreadyExists));
    assert_eq!(volume.create_dir("/DOCS/"), Err(FsError::AlreadyExists));
    assert_eq!(volume.create_dir("/file.txt"), Err(FsError::AlreadyExists));
    assert_eq!(volume.create_dir("/missing/new"), Err(FsError::NotFound));
    assert_eq!(volume.create_dir("/file.txt/new"), Err(FsError::NotAFolder));

    assert_eq!(volume.remove("/"), Err(FsError::RootFolder));
    assert_eq!(volume.remove("/docs/.."), Err(FsError::RootFolder));
    assert_eq!(volume.remove("/missing"), Err(FsError::NotFound));
    assert_eq!(volume.remove("/docs"), Err(FsError::FolderNotEmpty));
    assert_eq!(volume.remove("/file.txt/x"), Err(FsError::NotAFolder));

    assert_eq!(volume.replace("/", "/file.txt"), Err(FsError::RootFolder));
    assert_eq!(volume.replace("/file.txt", "/"), Err(FsError::RootFolder));
    assert_eq!(volume.replace("/missing", "/file.txt"), Err(FsError::NotFound));
    assert_eq!(volume.replace("/file.txt", "/missing/file.txt"), Err(FsError::NotFound));
    assert_eq!(volume.replace("/file.txt", "/a:b"), Err(FsError::InvalidName));
    assert_eq!(volume.replace("/file.txt", "/docs"), Err(FsError::AlreadyExists));
    assert_eq!(volume.replace("/docs", "/file.txt"), Err(FsError::AlreadyExists));
    assert_eq!(volume.replace("/docs", "/docs/in itself"), Err(FsError::IntoItself));
    // The file in its own place.
    assert_eq!(volume.replace("/FILE.txt", "/file.txt"), Ok(()));

    // Paths are resolved lexically.
    assert_eq!(volume.metadata("/docs/../file.txt").unwrap().name, "file.txt");
    assert_eq!(volume.metadata("//docs//./note.txt").unwrap().size, 4);
    assert_eq!(volume.metadata("docs/note.txt").unwrap().size, 4);
    assert_eq!(volume.metadata("/../..").unwrap().name, "/");
    assert!(volume.metadata("/").unwrap().is_dir);

    volume.unmount().unwrap();
    let disk = volume.into_device();
    assert_eq!(disk.writes, 0, "a refused operation wrote to the disk");
    assert!(disk.as_slice() == &before[..]);
}

#[test]
fn names_are_matched_without_regard_to_case() {
    let mut volume = mount(format_small(4096));
    let replace = WriteMode::Replace;
    volume.write("/Readme.TXT", b"first", replace).unwrap();
    volume.write("/README.txt", b"second", replace).unwrap();
    volume.write("/readme.txt", b" third", WriteMode::Append).unwrap();
    let listing = volume.list("/").unwrap();
    assert_eq!(listing.len(), 1, "{listing:?}");
    // The spelling of the first creation stays.
    assert_eq!(listing[0].name, "Readme.TXT");
    assert_eq!(read_all(&mut volume, "/rEADME.tXT"), b"second third");

    volume.create_dir("/Folder With A Long Name").unwrap();
    assert_eq!(volume.create_dir("/FOLDER WITH A LONG NAME"), Err(FsError::AlreadyExists));
    // The generated alias names the same folder, so it is taken as well.
    assert_eq!(volume.create_dir("/FOLDER~1"), Err(FsError::AlreadyExists));
    volume.write("/folder~1/inside.txt", b"in", replace).unwrap();
    assert_eq!(read_all(&mut volume, "/folder with a long name/INSIDE.TXT"), b"in");
    assert_eq!(volume.remove("/FOLDER WITH A LONG NAME"), Err(FsError::FolderNotEmpty));
    volume.remove("/Folder with a long name/Inside.txt").unwrap();
    volume.remove("/FOLDER WITH A LONG NAME").unwrap();
    assert_eq!(volume.list("/").unwrap().len(), 1);
    check(&unmount(volume), Strictness::Clean);
}

// --- Space ---------------------------------------------------------------------

#[test]
fn a_full_volume_reports_no_space_and_recovers() {
    let mut volume = mount(format_small(4096));
    volume.create_dir("/dir").unwrap();
    volume.write("/keep.txt", b"keep", WriteMode::Replace).unwrap();
    let before = volume.info().unwrap();
    assert_eq!(before.label, "SMALLVOLUME");
    let free = before.free_bytes as usize;
    let data: Vec<u8> = (0..free + 10_000).map(|index| (index % 251) as u8).collect();

    assert_eq!(volume.write("/fill.bin", &data, WriteMode::Replace), Err(FsError::NoSpace));
    // What fitted is there.
    assert_eq!(volume.metadata("/fill.bin").unwrap().size as usize, free);
    assert_eq!(read_all(&mut volume, "/fill.bin"), &data[..free]);
    assert_eq!(volume.info().unwrap().free_bytes, 0);

    // Nothing that needs a cluster works any more...
    assert_eq!(volume.create_dir("/dir/sub"), Err(FsError::NoSpace));
    assert_eq!(volume.list("/dir"), Ok(Vec::new()));
    assert_eq!(volume.write("/keep.txt", &[b'!'; 600], WriteMode::Append), Err(FsError::NoSpace));
    // ...although the room left in a file's last cluster is still used.
    assert_eq!(volume.metadata("/keep.txt").unwrap().size, 512);
    // An empty file only needs an entry in its folder.
    volume.write("/dir/empty", b"", WriteMode::Replace).unwrap();
    assert_eq!(volume.write("/dir/one-byte", b"1", WriteMode::Replace), Err(FsError::NoSpace));
    assert_eq!(volume.metadata("/dir/one-byte").unwrap().size, 0);

    // Removing the big file gives everything back.
    volume.remove("/fill.bin").unwrap();
    assert_eq!(volume.info().unwrap().free_bytes, before.free_bytes);
    volume.write("/after.bin", &data[..100_000], WriteMode::Replace).unwrap();
    assert_eq!(read_all(&mut volume, "/after.bin"), &data[..100_000]);

    let free_after = volume.info().unwrap().free_bytes;
    let checked = check(&unmount(volume), Strictness::Clean);
    assert_eq!(checked.free_clusters as u64 * 512, free_after);
}

/// A disk that counts what it is asked to read.
struct CountingDisk {
    disk: MemoryDisk,
    reads: Rc<Cell<u64>>,
}

impl BlockDevice for CountingDisk {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.reads.set(self.reads.get() + 1);
        self.disk.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.disk.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.disk.flush()
    }
}

#[test]
fn a_file_that_is_copied_piece_by_piece_is_not_looked_through_at_every_piece() {
    const PIECE: usize = 4096;
    // More clusters than the sectors of the table in memory have room for, so
    // that whoever goes through all of them has to ask the disk.
    let data: Vec<u8> = (0..3_000_000u32).map(|index| (index % 253) as u8).collect();
    let mut volume = mount(format_small(16 * 1024));
    volume.write("/from.bin", &data, WriteMode::Replace).unwrap();
    let reads = Rc::new(Cell::new(0));
    let disk = CountingDisk { disk: MemoryDisk::from_vec(unmount(volume)), reads: reads.clone() };
    let mut volume = Fat32::mount(disk, clock).unwrap();

    volume.write("/to.bin", b"", WriteMode::Replace).unwrap();
    let mut buffer = vec![0u8; PIECE];
    let mut asked = Vec::new();
    for place in (0..data.len()).step_by(PIECE) {
        let before = reads.get();
        let count = volume.read_at("/from.bin", place as u64, &mut buffer).unwrap();
        volume.write("/to.bin", &buffer[..count], WriteMode::Append).unwrap();
        asked.push(reads.get() - before);
    }
    // Two times the folder, the contents, and now and then a sector of the
    // table; the first piece also finds out where the file is.
    let most = asked[1..].iter().max().unwrap();
    assert!(*most <= 8, "{most} requests for one piece");
    assert_eq!(read_all(&mut volume, "/to.bin"), data);
    volume.unmount().unwrap();
    check(volume.into_device().disk.as_slice(), Strictness::Clean);
}

#[test]
fn a_file_with_the_end_of_another_one_grows_from_where_that_one_has_grown_to() {
    let mut volume = mount(format_small(4096));
    volume.write("/one.bin", &[1u8; 1024], WriteMode::Replace).unwrap();
    volume.write("/two.bin", &[2u8; 1024], WriteMode::Replace).unwrap();
    let mut image = unmount(volume);
    let fat = check(&image, Strictness::Clean).fat_offset;
    let link = |image: &[u8], cluster: usize| {
        u32::from_le_bytes(image[fat + cluster * 4..fat + cluster * 4 + 4].try_into().unwrap())
    };
    assert_eq!([3, 4, 5, 6].map(|cluster| link(&image, cluster)), [4, 0x0FFF_FFFF, 6, 0x0FFF_FFFF]);
    // The damage: both files end with cluster 6.
    image[fat + 3 * 4..fat + 4 * 4].copy_from_slice(&6u32.to_le_bytes());

    let mut volume = mount(image);
    // From here on it is remembered where both of them are.
    read_all(&mut volume, "/one.bin");
    read_all(&mut volume, "/two.bin");
    volume.write("/two.bin", &[2u8; 512], WriteMode::Append).unwrap();
    let free = volume.info().unwrap().free_bytes;
    volume.write("/one.bin", &[1u8; 512], WriteMode::Append).unwrap();
    // The cluster the other one has got is not lost for another new one.
    assert_eq!(volume.info().unwrap().free_bytes, free);
    let image = unmount(volume);
    assert_eq!([3, 5, 6, 7].map(|cluster| link(&image, cluster)), [6, 6, 7, 0x0FFF_FFFF]);
}

#[test]
fn folders_grow_and_reuse_freed_entries() {
    let mut volume = mount(format_small(16_384));
    volume.create_dir("/many").unwrap();
    let name = |index: usize| format!("/many/entry number {index:04} with a name that needs long entries.txt");
    for index in 0..500 {
        volume.write(&name(index), index.to_string().as_bytes(), WriteMode::Replace).unwrap();
    }
    assert_eq!(volume.list("/many").unwrap().len(), 500);
    let free_when_full = volume.info().unwrap().free_bytes;

    for index in (0..500).step_by(2) {
        volume.remove(&name(index)).unwrap();
    }
    assert_eq!(volume.list("/many").unwrap().len(), 250);
    // Entries of the same length fit into the gaps: the folder does not grow,
    // so the same number of one-cluster files uses the same space again.
    for index in 500..750 {
        volume.write(&name(index), index.to_string().as_bytes(), WriteMode::Replace).unwrap();
    }
    assert_eq!(volume.info().unwrap().free_bytes, free_when_full);
    for index in (1..500).step_by(2).chain(500..750) {
        assert_eq!(read_all(&mut volume, &name(index)), index.to_string().as_bytes());
    }
    for index in (0..500).step_by(2) {
        assert_eq!(volume.metadata(&name(index)), Err(FsError::NotFound));
    }

    let checked = check(&unmount(volume), Strictness::Clean);
    assert_eq!((checked.files, checked.folders), (500, 1));
}

#[test]
fn mounts_through_a_partition_view() {
    let small = format_small(4096);
    let mut disk = MemoryDisk::new(10_000);
    disk.write(3000, &small).unwrap();
    let partition = Partition::new(disk, 3000, 4096).unwrap();
    let mut volume = Fat32::mount(partition, clock).unwrap();
    volume.write("/inside.txt", b"partition", WriteMode::Replace).unwrap();
    volume.unmount().unwrap();
    let disk = volume.into_device().into_inner();

    // Everything outside of the partition is untouched.
    assert!(disk.as_slice()[..3000 * SECTOR_SIZE].iter().all(|&byte| byte == 0));
    assert!(disk.as_slice()[7096 * SECTOR_SIZE..].iter().all(|&byte| byte == 0));
    let image = disk.as_slice()[3000 * SECTOR_SIZE..7096 * SECTOR_SIZE].to_vec();
    check(&image, Strictness::Clean);
    assert_eq!(read_all(&mut mount(image), "/inside.txt"), b"partition");
}

#[test]
fn rejects_volumes_it_cannot_use() {
    let unsupported = |image: Vec<u8>| match Fat32::mount(MemoryDisk::from_vec(image), clock) {
        Err(error) => error,
        Ok(_) => panic!("mounted a volume that should have been rejected"),
    };
    assert!(matches!(unsupported(vec![0u8; 4096 * SECTOR_SIZE]), FsError::Unsupported(_)));
    assert!(matches!(unsupported(Vec::new()), FsError::Disk(BlockError::OutOfRange)));

    // A FAT16 volume, as `fatfs` makes it for this size.
    let mut fat16 = vec![0u8; 8 * 1024 * 1024];
    fatfs::format_volume(Cursor::new(&mut fat16[..]), fatfs::FormatVolumeOptions::new()).unwrap();
    assert_eq!(unsupported(fat16), FsError::Unsupported("not a FAT32 volume"));

    // A volume that claims to be larger than its partition.
    let mut truncated = format_small(4096);
    truncated.truncate(2000 * SECTOR_SIZE);
    assert!(matches!(unsupported(truncated), FsError::Corrupt(_)));
}

#[test]
fn operations_the_driver_does_not_offer_say_so() {
    let mut volume = mount(format_small(4096));
    volume.write("/a", b"text", WriteMode::Replace).unwrap();
    let before = volume.health();
    let refused = [
        volume.real_name("/A").map(drop),
        volume.access("/a").map(drop),
        volume.rights("/a", 1).map(drop),
        volume.write_at("/a", 1, b"x"),
        volume.set_len("/a", 1),
        volume.set_modified("/a", CLOCK),
    ];
    for result in refused {
        assert!(matches!(result, Err(FsError::Unsupported(_))), "{result:?}");
    }
    assert_eq!(volume.health(), before);
    assert_eq!(read_all(&mut volume, "/a"), b"text");
}

// --- Unclean shutdown -------------------------------------------------------------

#[test]
fn a_volume_says_how_it_is_doing() {
    let mut volume = mount(format_small(4096));
    assert_eq!(volume.kind(), VolumeKind::Fat32);
    let health = |marked, unsynced| Health { read_only: None, marked, unsynced };
    assert_eq!(volume.health(), health(false, false));
    // Looking at a volume leaves it as it is.
    volume.list("/").unwrap();
    volume.info().unwrap();
    assert_eq!(volume.health(), health(false, false));
    volume.write("/a.txt", b"a", WriteMode::Replace).unwrap();
    assert_eq!(volume.health(), health(true, true));
    volume.sync().unwrap();
    assert_eq!(volume.health(), health(true, false));
    volume.remove("/a.txt").unwrap();
    assert_eq!(volume.health(), health(true, true));
    volume.settle().unwrap();
    assert_eq!(volume.health(), health(false, false));
    volume.write("/a.txt", b"a", WriteMode::Replace).unwrap();
    assert_eq!(volume.health(), health(true, true));
    volume.unmount().unwrap();
    assert_eq!(volume.health(), health(false, false));

    // The mark that a session before this one has left.
    volume.write("/b.txt", b"b", WriteMode::Replace).unwrap();
    let image = volume.into_device().into_vec();
    let (disk, writes_left) = FailingDisk::new(image, u64::MAX, false, BlockError::Timeout);
    let mut volume = Fat32::mount(disk, clock).unwrap();
    assert_eq!(volume.health(), health(true, false));

    // What the disk did not confirm is not taken for done.
    volume.write("/c.txt", b"c", WriteMode::Replace).unwrap();
    writes_left.set(0);
    assert!(volume.write("/d.txt", b"d", WriteMode::Replace).is_err());
    assert!(volume.sync().is_err());
    assert_eq!(volume.health(), health(true, true));
}

#[test]
fn the_dirty_flag_follows_the_session() {
    let mut volume = mount(format_small(4096));
    assert!(!volume.was_dirty());
    volume.write("/a.txt", b"a", WriteMode::Replace).unwrap();
    // While a session with changes is open, the disk says so.
    let disk = volume.into_device();
    assert_eq!(disk.as_slice()[0x41] & 1, 1);

    // The next mount notices. Without a check, the mark stays.
    let mut volume = Fat32::mount(disk, clock).unwrap();
    assert!(volume.was_dirty());
    assert_eq!(read_all(&mut volume, "/a.txt"), b"a");
    volume.write("/b.txt", b"b", WriteMode::Replace).unwrap();
    volume.unmount().unwrap();
    let disk = volume.into_device();
    assert_eq!(disk.as_slice()[0x41] & 1, 1, "an unchecked volume must stay marked");

    // A check that finds nothing wrong lets the next unmount clear it.
    let mut volume = Fat32::mount(disk, clock).unwrap();
    assert!(volume.was_dirty());
    let report = volume.check().unwrap();
    assert_eq!((report.files, report.folders, report.reclaimed_clusters, report.damage), (2, 0, 0, None));
    let image = unmount(volume);
    check(&image, Strictness::Clean);
    assert!(!mount(image).was_dirty());
}

#[test]
fn a_settled_volume_can_be_switched_off() {
    let mut volume = mount(format_small(4096));
    volume.write("/a.txt", &[1u8; 5000], WriteMode::Replace).unwrap();
    volume.settle().unwrap();
    check(volume.into_device().as_slice(), Strictness::Clean);

    // The same after every change, however often. What is only looked at
    // needs no settling, and settling again writes nothing.
    let mut volume = mount(format_small(4096));
    for round in 0..4 {
        volume.write("/a.txt", &[round; 3000], WriteMode::Append).unwrap();
        volume.settle().unwrap();
        assert!(!volume.is_marked_dirty());
        assert_eq!(volume.metadata("/a.txt").unwrap().size, 3000 * (round as u64 + 1));
    }
    let disk = volume.into_device();
    check(disk.as_slice(), Strictness::Clean);
    let writes = disk.writes;
    let mut volume = Fat32::mount(disk, clock).unwrap();
    assert!(!volume.was_dirty());
    volume.settle().unwrap();
    assert_eq!(volume.into_device().writes, writes);

    // A volume that has to be checked is not settled by this.
    let mut volume = mount(format_small(4096));
    volume.write("/a.txt", b"a", WriteMode::Replace).unwrap();
    let mut volume = Fat32::mount(volume.into_device(), clock).unwrap();
    assert!(volume.was_dirty());
    volume.write("/b.txt", b"b", WriteMode::Replace).unwrap();
    assert_eq!(volume.settle(), Ok(()));
    assert!(volume.is_marked_dirty());
    volume.check().unwrap();
    volume.settle().unwrap();
    check(volume.into_device().as_slice(), Strictness::Clean);
}

/// A disk that keeps what it is told to write in a cache and writes nothing
/// to the medium until it is told to empty that.
struct CachingDisk {
    cached: MemoryDisk,
    medium: Vec<u8>,
}

impl BlockDevice for CachingDisk {
    fn sector_count(&self) -> u64 {
        self.cached.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.cached.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.cached.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.medium.copy_from_slice(self.cached.as_slice());
        Ok(())
    }
}

#[test]
fn the_mark_is_on_the_medium_before_the_first_change() {
    let base = format_small(4096);
    let mut marked = base.clone();
    marked[0x41] |= 1;
    // What a power cut leaves of these disks is their medium.
    let after = |steps: fn(&mut Fat32<CachingDisk>)| {
        let disk = CachingDisk {
            cached: MemoryDisk::from_vec(base.clone()),
            medium: base.clone(),
        };
        let mut volume = Fat32::mount(disk, clock).unwrap();
        steps(&mut volume);
        volume.into_device().medium
    };

    let medium = after(|volume| volume.write("/a.txt", b"a", WriteMode::Replace).unwrap());
    assert!(medium == marked, "the mark and nothing else");
    let medium = after(|volume| {
        volume.write("/a.txt", b"a", WriteMode::Replace).unwrap();
        volume.create_dir("/b").unwrap();
        volume.sync().unwrap();
        volume.remove("/a.txt").unwrap();
    });
    let mut volume = mount(medium);
    assert!(volume.was_dirty());
    assert_eq!(read_all(&mut volume, "/a.txt"), b"a");
    // After the volume was settled it is the same again.
    let medium = after(|volume| {
        volume.write("/a.txt", b"a", WriteMode::Replace).unwrap();
        volume.settle().unwrap();
        volume.remove("/a.txt").unwrap();
    });
    let mut volume = mount(medium);
    assert!(volume.was_dirty());
    assert_eq!(read_all(&mut volume, "/a.txt"), b"a");
}

/// A disk that cannot empty its cache, and says so.
struct NeverFlushes(MemoryDisk);

impl BlockDevice for NeverFlushes {
    fn sector_count(&self) -> u64 {
        self.0.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.0.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.0.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        Err(BlockError::DeviceError)
    }
}

/// A disk that fails some of its writes and flushes, one after the other. It
/// carries the writes out all the same: only its answers are wrong.
struct WrongAnswers {
    inner: MemoryDisk,
    /// The numbers of the requests that fail, counted from now on.
    failing: Range<u32>,
    answered: u32,
}

impl WrongAnswers {
    fn answer(&mut self) -> Result<(), BlockError> {
        let fails = self.failing.contains(&self.answered);
        self.answered += 1;
        if fails { Err(BlockError::Timeout) } else { Ok(()) }
    }
}

impl BlockDevice for WrongAnswers {
    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.inner.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.inner.write(lba, data)?;
        self.answer()
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.answer()
    }
}

#[test]
fn a_change_after_a_settling_that_failed_is_marked() {
    let mut volume = mount(format_small(4096));
    volume.write("/a.txt", b"a", WriteMode::Replace).unwrap();
    let base = volume.into_device().into_vec();
    let (mut unsettled, mut changed) = (0, 0);
    for (first, count) in (0..8).flat_map(|first| (1..5).map(move |count| (first, count))) {
        let mut volume = mount(base.clone());
        volume.check().unwrap();
        // The requests are counted from the settling on.
        let disk = WrongAnswers {
            inner: volume.into_device(),
            failing: first..first + count,
            answered: 0,
        };
        let mut volume = Fat32::mount(disk, clock).unwrap();
        volume.check().unwrap();
        let settled = volume.settle().is_ok();
        assert_eq!(volume.is_marked_dirty(), !settled);
        unsettled += u32::from(!settled);
        if first % 2 == 0 && volume.write("/b.txt", &[2; 3000], WriteMode::Replace).is_ok() {
            changed += 1;
        } else if settled || volume.unmount().is_err() {
            continue;
        }
        // The power goes after the change, or the volume is unmounted after
        // the failure. Either way somebody has to look at it.
        let image = volume.into_device().inner.into_vec();
        assert_eq!(image[0x41] & 1, 1, "failures {first} to {}: the volume says that it is clean", first + count - 1);
    }
    assert!(unsettled >= 8 && changed >= 3, "{unsettled} times not settled, {changed} times changed");
}

#[test]
fn a_disk_that_cannot_empty_its_cache_can_be_used() {
    let mut volume = Fat32::mount(NeverFlushes(MemoryDisk::from_vec(format_small(4096))), clock).unwrap();
    volume.write("/a.txt", b"a", WriteMode::Replace).unwrap();
    assert_eq!(read_all(&mut volume, "/a.txt"), b"a");
    let refused = Err(FsError::Disk(BlockError::DeviceError));
    assert_eq!(volume.sync(), refused);
    assert_eq!(volume.settle(), refused);
    assert_eq!(volume.unmount(), refused);
    // Nobody knows what it made of the changes, and the volume says so.
    let mut volume = mount(volume.into_device().0.into_vec());
    assert!(volume.was_dirty());
    assert_eq!(volume.check().unwrap().damage, None);
    assert_eq!(read_all(&mut volume, "/a.txt"), b"a");
}

#[test]
fn check_frees_lost_clusters_and_refuses_to_touch_damage() {
    let mut volume = mount(format_small(4096));
    volume.create_dir("/dir").unwrap();
    volume.write("/dir/file.bin", &[7u8; 5000], WriteMode::Replace).unwrap();
    volume.write("/other.bin", &[9u8; 3000], WriteMode::Replace).unwrap();
    let free = volume.info().unwrap().free_bytes;
    let image = unmount(volume);
    let layout = check(&image, Strictness::Clean);
    let set_fat = |image: &mut Vec<u8>, cluster: u32, value: u32| {
        let offset = layout.fat_offset + cluster as usize * 4;
        image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    };

    // Three clusters that are allocated but belong to nothing, only in the
    // first FAT copy, as an interrupted write would leave them.
    let mut lost = image.clone();
    lost[0x41] |= 1;
    set_fat(&mut lost, 1000, 1001);
    set_fat(&mut lost, 1001, 0x0FFF_FFFF);
    set_fat(&mut lost, 2000, 0x0FFF_FFFF);
    assert_eq!(check(&lost, Strictness::Interrupted).lost_clusters, 3);
    let mut volume = mount(lost);
    assert!(volume.was_dirty());
    assert_eq!(volume.info().unwrap().free_bytes, free - 3 * 512);
    let report = volume.check().unwrap();
    assert_eq!((report.files, report.folders, report.reclaimed_clusters, report.damage), (2, 1, 3, None));
    assert_eq!(volume.info().unwrap().free_bytes, free);
    assert_eq!(read_all(&mut volume, "/dir/file.bin"), [7u8; 5000]);
    // Apart from the hint where to look for free space, the volume is
    // exactly what it was before the damage.
    let mut repaired = unmount(volume);
    let hint = SECTOR_SIZE + 492..SECTOR_SIZE + 496;
    repaired[hint.clone()].copy_from_slice(&image[hint]);
    assert!(repaired == image, "the repaired volume should equal the original");

    // Two files that share a cluster by both FATs are damage: nothing is
    // changed.
    let fat_bytes = u32::from_le_bytes(image[36..40].try_into().unwrap()) as usize * SECTOR_SIZE;
    let mut crossed = image.clone();
    crossed[0x41] |= 1;
    let first_of = |name: &[u8; 11]| {
        let root = layout.data_offset;
        let slot = (0..16).map(|index| root + index * 32).find(|&slot| &crossed[slot..slot + 11] == name).unwrap();
        u16::from_le_bytes([crossed[slot + 26], crossed[slot + 27]]) as u32
    };
    let other_first = first_of(b"OTHER   BIN");
    let dir_first = first_of(b"DIR        ");
    set_fat(&mut crossed, other_first, dir_first);
    crossed.copy_within(layout.fat_offset..layout.fat_offset + fat_bytes, layout.fat_offset + fat_bytes);
    let before = crossed.clone();
    let mut volume = mount(crossed);
    let report = volume.check().unwrap();
    assert_eq!(report.damage, Some("two chains share a cluster"));
    volume.unmount().unwrap();
    let disk = volume.into_device();
    assert_eq!(disk.writes, 0);
    assert!(disk.as_slice() == &before[..], "a damaged volume must be left as it is");
}

/// A disk that stops working after a number of requests, like a machine
/// that loses power. Each request is served completely or not at all.
struct FailingDisk {
    inner: MemoryDisk,
    /// Number of counted requests that still succeed.
    budget: Rc<Cell<u64>>,
    /// Whether reads use up the budget too, or only writes.
    count_reads: bool,
    error: BlockError,
    failed: bool,
}

impl FailingDisk {
    fn new(image: Vec<u8>, budget: u64, count_reads: bool, error: BlockError) -> (Self, Rc<Cell<u64>>) {
        let budget = Rc::new(Cell::new(budget));
        let disk = Self {
            inner: MemoryDisk::from_vec(image),
            budget: budget.clone(),
            count_reads,
            error,
            failed: false,
        };
        (disk, budget)
    }

    fn admit(&mut self, counted: bool) -> Result<(), BlockError> {
        if counted && !self.failed {
            match self.budget.get() {
                0 => self.failed = true,
                left => self.budget.set(left - 1),
            }
        }
        if self.failed { Err(self.error) } else { Ok(()) }
    }
}

impl BlockDevice for FailingDisk {
    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.admit(self.count_reads)?;
        self.inner.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.admit(true)?;
        self.inner.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.admit(false)?;
        self.inner.flush()
    }
}

/// The operations of the power-loss test, each with the path whose state
/// is undefined if the operation is interrupted.
type Step = (&'static str, fn(&mut dyn FileSystem, &[u8]) -> Result<(), FsError>);

const POWER_LOSS_STEPS: &[Step] = &[
    ("/new.txt", |volume, data| volume.write("/new.txt", &data[..300], WriteMode::Replace)),
    ("/big.bin", |volume, data| volume.write("/big.bin", &data[..150_000], WriteMode::Replace)),
    ("/big.bin", |volume, data| volume.write("/big.bin", &data[..90_000], WriteMode::Append)),
    ("/stable.txt", |volume, data| volume.write("/stable.txt", &data[..700], WriteMode::Append)),
    ("/new folder", |volume, _| volume.create_dir("/new folder")),
    ("/new folder/a file with a long name.txt", |volume, data| {
        volume.write("/new folder/a file with a long name.txt", &data[..2000], WriteMode::Replace)
    }),
    ("/big.bin", |volume, data| volume.write("/big.bin", &data[..40_000], WriteMode::Replace)),
    ("/crowd/one more entry with a long name to make the folder grow.txt", |volume, data| {
        volume.write(
            "/crowd/one more entry with a long name to make the folder grow.txt",
            &data[..100],
            WriteMode::Replace,
        )
    }),
    ("/crowd/another entry with a long name to make the folder grow.txt", |volume, _| {
        volume.create_dir("/crowd/another entry with a long name to make the folder grow.txt")
    }),
    ("/report.raw", |volume, _| volume.create_contiguous("/report.raw", 20_000)),
    ("/doomed.bin", |volume, _| volume.remove("/doomed.bin")),
    ("/new folder/a file with a long name.txt", |volume, _| {
        volume.remove("/new folder/a file with a long name.txt")
    }),
    ("/new folder", |volume, _| volume.remove("/new folder")),
    ("/stable.txt", |volume, _| volume.write("/stable.txt", b"", WriteMode::Replace)),
];

#[test]
fn power_loss_at_any_point_only_leaks_clusters() {
    let mut rng = Rng(0x5EED_0004);
    let data = rng.bytes(200_000);

    // A volume with some history: files, a fragmented one, and a folder
    // whose only cluster is nearly full.
    let mut volume = mount(format_small(4096));
    volume.write("/stable.txt", &data[..1000], WriteMode::Replace).unwrap();
    volume.write("/doomed.bin", &data[..30_000], WriteMode::Replace).unwrap();
    volume.create_dir("/crowd").unwrap();
    for index in 0..13 {
        volume.write(&format!("/crowd/{index}"), b"c", WriteMode::Replace).unwrap();
    }
    for round in 0..20 {
        volume.write("/frag-a.bin", &data[round * 600..][..600], WriteMode::Append).unwrap();
        volume.write("/frag-b.bin", &data[round * 800..][..800], WriteMode::Append).unwrap();
    }
    volume.remove("/frag-a.bin").unwrap();
    let base = unmount(volume);
    check(&base, Strictness::Clean);

    // The uninterrupted run tells how many write requests there are, and
    // what the volume holds after each step.
    let mut volume = mount(base.clone());
    let mut trees = vec![driver_tree(&mut volume)];
    for (_, step) in POWER_LOSS_STEPS {
        step(&mut volume, &data).unwrap();
        trees.push(driver_tree(&mut volume));
    }
    volume.unmount().unwrap();
    let total_writes = volume.into_device().writes;
    assert!(total_writes > 100, "only {total_writes} writes");

    let mut interrupted_steps = HashSet::new();
    for budget in 0..total_writes {
        let (disk, writes_left) = FailingDisk::new(base.clone(), budget, false, BlockError::Timeout);
        let mut volume = Fat32::mount(disk, clock).unwrap();
        let mut completed = 0;
        for (_, step) in POWER_LOSS_STEPS {
            match step(&mut volume, &data) {
                Ok(()) => completed += 1,
                Err(error) => {
                    assert_eq!(error, FsError::Disk(BlockError::Timeout), "budget {budget}");
                    break;
                }
            }
        }
        if completed == POWER_LOSS_STEPS.len() {
            // Every step got through, so the power fails during the unmount.
            assert_eq!(volume.unmount(), Err(FsError::Disk(BlockError::Timeout)), "budget {budget}");
        } else {
            interrupted_steps.insert(completed);
        }
        assert_eq!(writes_left.get(), 0, "budget {budget}");
        let crashed = volume.into_device().inner.into_vec();

        // The raw volume has nothing worse than lost clusters.
        check(&crashed, Strictness::Interrupted);

        // The driver sees the same, repairs it, and everything that was not
        // being changed at that moment is exactly as it was.
        let mut volume = mount(crashed);
        let report = volume.check().unwrap();
        assert_eq!(report.damage, None, "budget {budget}");
        let tree = driver_tree(&mut volume);
        let undefined = POWER_LOSS_STEPS.get(completed).map_or(String::new(), |(path, _)| path.to_lowercase());
        let (before, after) = (&trees[completed], trees.get(completed + 1).unwrap_or(&trees[completed]));
        for key in before.keys().chain(after.keys()).chain(tree.keys()) {
            if *key == undefined {
                continue;
            }
            assert_eq!(tree.get(key), before.get(key), "budget {budget}: {key} changed");
        }
        // The interrupted operation may have happened, not happened, or
        // stopped half way, but never produces contents from elsewhere.
        if let Some((_, Node::File(contents))) = tree.get(&undefined) {
            let old = match before.get(&undefined) {
                Some((_, Node::File(old))) => old.as_slice(),
                _ => &[],
            };
            let plausible = contents.is_empty()
                || contents.as_slice() == old
                || after.get(&undefined).is_some_and(|(_, new)| *new == Node::File(contents.clone()))
                || (contents.len() >= old.len() && contents.starts_with(old));
            assert!(plausible, "budget {budget}: {undefined} has unexpected contents");
        }

        // After the repair the volume is fully consistent again.
        volume.write("/after the crash.txt", b"still works", WriteMode::Replace).unwrap();
        check(&unmount(volume), Strictness::Clean);
    }
    // Every step was interrupted at least once.
    assert_eq!(interrupted_steps.len(), POWER_LOSS_STEPS.len());
}

/// The renamings of the power-loss test below: from, to.
const RENAME_STEPS: &[(&str, &str)] = &[
    // Another name in the same folder, a long one.
    ("/report.txt", "/The report of this year.txt"),
    // Into another folder.
    ("/The report of this year.txt", "/Archive/r.txt"),
    // A folder into another folder, and from there to the top.
    ("/Projects/House", "/Archive/House"),
    ("/Archive/House", "/House of ours"),
    // Into a folder that has to grow for it.
    ("/Archive/r.txt", "/crowd/a name that is long enough to make the folder grow.txt"),
    // Only the spelling.
    ("/House of ours", "/HOUSE OF OURS"),
    // Back to a short name, out of a folder that is spread over two clusters.
    ("/crowd/a name that is long enough to make the folder grow.txt", "/crowd/r"),
];

#[test]
fn power_loss_during_a_rename_leaves_one_of_the_two_names() {
    let mut rng = Rng(0x5EED_0012);
    let data = rng.bytes(40_000);

    let mut volume = mount(format_small(4096));
    volume.write("/report.txt", &data[..30_000], WriteMode::Replace).unwrap();
    volume.create_dir("/Archive").unwrap();
    volume.create_dir("/Projects").unwrap();
    volume.create_dir("/Projects/House").unwrap();
    volume.write("/Projects/House/plan with a long name.txt", &data[..5000], WriteMode::Replace).unwrap();
    volume.write("/Projects/House/b", &data[..10], WriteMode::Replace).unwrap();
    volume.create_dir("/Projects/House/Garden").unwrap();
    volume.write("/Projects/House/Garden/trees.txt", &data[..900], WriteMode::Replace).unwrap();
    // A folder whose only cluster is nearly full.
    volume.create_dir("/crowd").unwrap();
    for index in 0..13 {
        volume.write(&format!("/crowd/{index}"), b"c", WriteMode::Replace).unwrap();
    }
    let base = unmount(volume);
    check(&base, Strictness::Clean);

    // The uninterrupted run tells how many write requests there are, and
    // what the volume holds after each step.
    let mut volume = mount(base.clone());
    let mut trees = vec![driver_tree(&mut volume)];
    for (from, to) in RENAME_STEPS {
        volume.rename(from, to).unwrap();
        trees.push(driver_tree(&mut volume));
    }
    volume.unmount().unwrap();
    let total_writes = volume.into_device().writes;
    assert!(total_writes > 20, "only {total_writes} writes");
    check(&volume_image_after(&base), Strictness::Clean);

    let mut interrupted_steps = HashSet::new();
    let mut second_names = 0;
    for budget in 0..total_writes {
        let (disk, _) = FailingDisk::new(base.clone(), budget, false, BlockError::Timeout);
        let mut volume = Fat32::mount(disk, clock).unwrap();
        let mut completed = 0;
        for (from, to) in RENAME_STEPS {
            match volume.rename(from, to) {
                Ok(()) => completed += 1,
                Err(error) => {
                    assert_eq!(error, FsError::Disk(BlockError::Timeout), "budget {budget}");
                    break;
                }
            }
        }
        if completed < RENAME_STEPS.len() {
            interrupted_steps.insert(completed);
        }
        let crashed = volume.into_device().inner.into_vec();

        // After the check, the renaming has either happened or not: there
        // is nothing in between, and nothing else has changed.
        let mut volume = mount(crashed);
        let report = volume.check().unwrap();
        assert_eq!(report.damage, None, "budget {budget}");
        second_names += report.second_names;
        let tree = driver_tree(&mut volume);
        let (before, after) = (&trees[completed], trees.get(completed + 1).unwrap_or(&trees[completed]));
        assert!(
            tree == *before || tree == *after,
            "budget {budget}: the volume is neither as before nor as after step {completed}: {:?}",
            tree.keys().collect::<Vec<_>>()
        );
        volume.write("/after the crash.txt", b"still works", WriteMode::Replace).unwrap();
        check(&unmount(volume), Strictness::Clean);
    }
    assert_eq!(interrupted_steps.len(), RENAME_STEPS.len());
    // The state with two names was met, and dealt with.
    assert!(second_names >= RENAME_STEPS.len() as u32, "only {second_names} second names");
}

/// A clock that is a minute further every time somebody looks at it.
fn running_clock() -> Timestamp {
    thread_local!(static MINUTES: Cell<u32> = const { Cell::new(0) });
    let minutes = MINUTES.get();
    MINUTES.set(minutes + 1);
    Timestamp {
        hour: (minutes / 60 % 24) as u8,
        minute: (minutes % 60) as u8,
        day: (minutes / (24 * 60) % 28) as u8 + 1,
        month: (minutes / (28 * 24 * 60) % 12) as u8 + 1,
        ..CLOCK
    }
}

/// Files that are put in the place of others: from, to.
const REPLACE_STEPS: &[(&str, &str)] = &[
    // In the same folder, the new file behind the old one and before it.
    ("/settings.new", "/settings.txt"),
    ("/a", "/settings.txt"),
    // Between folders, both ways.
    ("/drafts/a letter with a long name.txt", "/letter with a name that is long as well.txt"),
    ("/letter with a name that is long as well.txt", "/drafts/old letter.txt"),
    // One that has contents by one that has none, and the other way round.
    ("/empty", "/full"),
    ("/drafts/full too", "/empty too"),
];

#[test]
fn power_loss_while_replacing_leaves_the_old_or_the_new_contents() {
    let mut rng = Rng(0x5EED_0013);
    let data = rng.bytes(40_000);
    let files: [(&str, &[u8]); 10] = [
        ("/a", &data[..700]),
        ("/settings.txt", &data[1000..9000]),
        ("/settings.new", &data[2000..13_000]),
        ("/drafts/old letter.txt", &data[3000..4000]),
        ("/letter with a name that is long as well.txt", &data[..20_000]),
        ("/drafts/a letter with a long name.txt", &data[5000..5010]),
        ("/full", &data[..5000]),
        ("/empty", b""),
        ("/empty too", b""),
        ("/drafts/full too", &data[..5000]),
    ];

    // With a clock that runs, `to` is the older of the two files except in
    // the second step. With one that stands still both are as old. It is the
    // name to keep in any case.
    for clock in [running_clock as fn() -> Timestamp, clock] {
        let mut volume = Fat32::mount(MemoryDisk::from_vec(format_small(4096)), clock).unwrap();
        volume.create_dir("/drafts").unwrap();
        for (path, contents) in files {
            volume.write(path, contents, WriteMode::Replace).unwrap();
        }
        volume.unmount().unwrap();
        let base = volume.into_device().into_vec();
        check(&base, Strictness::Clean);

        let mut volume = Fat32::mount(MemoryDisk::from_vec(base.clone()), clock).unwrap();
        let mut trees = vec![driver_tree(&mut volume)];
        for (from, to) in REPLACE_STEPS {
            volume.replace(from, to).unwrap();
            let mut expected = trees.last().unwrap().clone();
            let (_, contents) = expected.remove(*from).unwrap();
            expected.get_mut(*to).unwrap().1 = contents;
            let tree = driver_tree(&mut volume);
            assert!(tree == expected, "{from} to {to}: {:?}", tree.keys().collect::<Vec<_>>());
            trees.push(tree);
        }
        volume.unmount().unwrap();
        let disk = volume.into_device();
        check(disk.as_slice(), Strictness::Clean);

        let mut second_names = 0;
        for budget in 0..disk.writes {
            let (disk, _) = FailingDisk::new(base.clone(), budget, false, BlockError::Timeout);
            let mut volume = Fat32::mount(disk, clock).unwrap();
            let completed = REPLACE_STEPS.iter().take_while(|(from, to)| volume.replace(from, to).is_ok()).count();
            let mut volume = mount(volume.into_device().inner.into_vec());
            let report = volume.check().unwrap();
            assert_eq!(report.damage, None, "budget {budget}");
            second_names += report.second_names;
            let tree = driver_tree(&mut volume);
            let before = &trees[completed];
            let (from, _) = REPLACE_STEPS.get(completed).copied().unwrap_or_default();
            // Contents that take no room have no name to lose.
            let twice = before.get(from).is_some_and(|(_, node)| *node == Node::File(Vec::new())) && tree.contains_key(from);
            let done = trees.get(completed + 1).is_some_and(|after| tree == *after);
            assert!(done || tree == *before || twice, "budget {budget}: neither before step {completed} nor after it");
            volume.write("/after the crash.txt", b"still works", WriteMode::Replace).unwrap();
            check(&unmount(volume), Strictness::Clean);
        }
        assert!(second_names >= REPLACE_STEPS.len() as u32 - 1, "only {second_names} second names");
    }
}

#[test]
fn a_replaced_file_keeps_its_name_and_gets_the_rest() {
    let mut volume = Fat32::mount(MemoryDisk::from_vec(format_small(4096)), running_clock).unwrap();
    let replace = WriteMode::Replace;
    volume.write("/Letter to the bank.txt", &[1u8; 9000], replace).unwrap();
    volume.write("/letter.new", &[2u8; 700], replace).unwrap();
    let new = volume.metadata("/letter.new").unwrap();
    let free = volume.info().unwrap().free_bytes;
    volume.replace("/LETTER.NEW", "/letter TO the BANK.txt").unwrap();
    let after = volume.metadata("/letter to the bank.txt").unwrap();
    assert_eq!((after.name.as_str(), after.size, after.modified), ("Letter to the bank.txt", 700, new.modified));
    assert_eq!(read_all(&mut volume, "/letter to the bank.txt"), [2u8; 700]);
    assert_eq!(volume.metadata("/letter.new"), Err(FsError::NotFound));
    assert_eq!(volume.info().unwrap().free_bytes, free + 9 * 1024, "the old contents are gone");
    // Without a file in its way this is a renaming, for a folder too.
    volume.replace("/letter to the bank.txt", "/Letter.txt").unwrap();
    assert_eq!(volume.metadata("/letter.txt").unwrap().name, "Letter.txt");
    volume.create_dir("/Letters").unwrap();
    volume.replace("/Letters", "/Post").unwrap();
    assert!(volume.metadata("/post").unwrap().is_dir);
    check(&unmount(volume), Strictness::Clean);
}

#[test]
fn replacing_goes_on_after_the_disk_failed_in_the_middle() {
    let mut volume = mount(format_small(4096));
    volume.write("/old", &[1u8; 9000], WriteMode::Replace).unwrap();
    volume.write("/new", &[2u8; 9000], WriteMode::Replace).unwrap();
    let base = unmount(volume);
    let mut twice = 0;
    for position in 0..40 {
        let countdown = Rc::new(Cell::new(None));
        let disk = GlitchDisk {
            inner: MemoryDisk::from_vec(base.clone()),
            countdown: countdown.clone(),
            error: BlockError::DeviceError,
            carried_out: false,
        };
        let mut volume = Fat32::mount(disk, clock).unwrap();
        countdown.set(Some(position));
        let first = volume.replace("/new", "/old");
        countdown.set(None);
        if first.is_err() {
            twice += 1;
            match volume.replace("/new", "/old") {
                Ok(()) => {}
                // It was over but for the clusters of the old contents.
                Err(error) => assert_eq!(error, FsError::NotFound, "position {position}"),
            }
        }
        assert_eq!(read_all(&mut volume, "/old"), [2u8; 9000], "position {position}");
        assert_eq!(volume.metadata("/new"), Err(FsError::NotFound), "position {position}");
        volume.check().unwrap();
        volume.unmount().unwrap();
        check(volume.into_device().inner.as_slice(), Strictness::Clean);
    }
    assert!(twice > 5, "only {twice} failures");
}

/// What a program may do with a file whose renaming the disk has cut short:
/// `from` is the name it had and `to` the one it was to have.
type Afterwards = (&'static str, fn(&mut dyn FileSystem, from: &str, to: &str) -> Result<(), FsError>);

const AFTERWARDS: &[Afterwards] = &[
    ("removes the new file", |volume, from, _| volume.remove(from)),
    ("removes the file at the other name", |volume, _, to| volume.remove(to)),
    // As the registry does it, while somebody else writes a file as well.
    ("begins again", |volume, from, to| {
        volume.write(from, &[3; 5000], WriteMode::Replace)?;
        volume.write("/of somebody else", &[4; 9000], WriteMode::Replace)?;
        volume.replace(from, to)
    }),
    ("writes the other file anew", |volume, _, to| volume.write(to, &[3; 5000], WriteMode::Replace)),
    ("adds to one of the two", |volume, from, _| volume.write(from, &[3; 5000], WriteMode::Append)),
    ("puts a third file in the place", |volume, _, to| volume.replace("/third", to)),
    ("moves it on", |volume, from, _| volume.rename(from, "/on.txt")),
];

#[test]
fn what_a_program_does_after_a_failed_renaming_harms_no_other_file() {
    let mut volume = mount(format_small(4096));
    volume.write("/old", &[1; 9000], WriteMode::Replace).unwrap();
    volume.create_dir("/folder").unwrap();
    volume.write("/folder/old", &[1; 9000], WriteMode::Replace).unwrap();
    volume.write("/new", &[2; 9000], WriteMode::Replace).unwrap();
    volume.write("/third", &[5; 9000], WriteMode::Replace).unwrap();
    let base = unmount(volume);
    // Each file has bytes of one kind, so that no mixture goes unnoticed.
    let whole = |node: &Node| match node {
        Node::File(contents) => contents.windows(2).all(|pair| pair[0] == pair[1] || (pair[0], pair[1]) == (2, 3)),
        Node::Folder => true,
    };

    type Change = fn(&mut dyn FileSystem, &str, &str) -> Result<(), FsError>;
    let changes: [(Change, &str); 4] = [
        (|volume, from, to| volume.replace(from, to), "/old"),
        (|volume, from, to| volume.replace(from, to), "/folder/old"),
        (|volume, from, to| volume.rename(from, to), "/a free name that is long"),
        (|volume, from, to| volume.rename(from, to), "/folder/free"),
    ];
    let mut failures = 0;
    for (change, to) in changes {
        for (what, afterwards) in AFTERWARDS {
            for position in 0..60 {
                let countdown = Rc::new(Cell::new(None));
                let disk = GlitchDisk {
                    inner: MemoryDisk::from_vec(base.clone()),
                    countdown: countdown.clone(),
                    error: BlockError::Timeout,
                    carried_out: position % 2 == 1,
                };
                let mut volume = Fat32::mount(disk, clock).unwrap();
                countdown.set(Some(position / 2));
                if change(&mut volume, "/new", to).is_ok() {
                    continue;
                }
                countdown.set(None);
                failures += 1;
                // It may be refused, for want of one of the two files.
                let _ = afterwards(&mut volume, "/new", to);
                volume.write("/later", &[6; 20_000], WriteMode::Replace).unwrap();

                let what = format!("{to}, failure {position}, then the program {what}");
                let tree = driver_tree(&mut volume);
                assert!(tree.values().all(|(_, node)| whole(node)), "{what}: a file holds what is not its own");
                volume.settle().unwrap();
                let mut volume = mount(volume.into_device().inner.into_vec());
                assert!(volume.was_dirty(), "{what}");
                assert_eq!(volume.check().unwrap().damage, None, "{what}");
                assert!(driver_tree(&mut volume).values().all(|(_, node)| whole(node)), "{what}: not after the check");
                check(&unmount(volume), Strictness::Clean);
            }
        }
    }
    assert!(failures > 200, "only {failures} failures");
}

#[test]
fn a_disk_that_fails_now_and_then_leaves_no_damage() {
    let mut failures = 0;
    for number in 0..2000 {
        let mut dice = Rng::new(number);
        let countdown = Rc::new(Cell::new(None));
        let disk = GlitchDisk {
            inner: MemoryDisk::from_vec(format_small(1500)),
            countdown: countdown.clone(),
            error: BlockError::Timeout,
            carried_out: dice.chance(50),
        };
        let mut volume = Fat32::mount(disk, clock).unwrap();
        // What the steps are about may be missing after one that failed, and
        // the later ones fail as well then. None may do harm.
        for step in random_story(&mut dice, &Tree::new(), 30) {
            if dice.chance(20) {
                countdown.set(Some(dice.below(12) as u64));
            }
            failures += u32::from(matches!(step.take(&mut volume), Err(FsError::Disk(_))));
        }
        countdown.set(None);
        volume.settle().unwrap();

        let mut volume = mount(volume.into_device().inner.into_vec());
        if volume.was_dirty() {
            assert_eq!(volume.check().unwrap().damage, None, "story {number}");
        }
        driver_tree(&mut volume);
        check(&unmount(volume), Strictness::Clean);
    }
    assert!(failures > 5000, "only {failures} failures");
}

/// The volume of the test about renamings after all of them, unmounted.
fn volume_image_after(base: &[u8]) -> Vec<u8> {
    let mut volume = mount(base.to_vec());
    for (from, to) in RENAME_STEPS {
        volume.rename(from, to).unwrap();
    }
    unmount(volume)
}

#[test]
fn renaming_and_moving() {
    let mut rng = Rng(0x5EED_0011);
    let data = rng.bytes(5000);
    let mut volume = mount(format_with_fatfs(BIG_VOLUME_SECTORS));
    volume.write("/notes.txt", &data, WriteMode::Replace).unwrap();
    volume.create_dir("/Folder").unwrap();
    volume.create_dir("/Folder/Inner").unwrap();
    volume.write("/Folder/Inner/deep file.bin", &data[..700], WriteMode::Replace).unwrap();
    volume.create_dir("/Other").unwrap();
    let before = volume.metadata("/notes.txt").unwrap();

    // Another name in the same folder: a long one for a short one.
    volume.rename("/notes.txt", "/My notes of the day.txt").unwrap();
    assert_eq!(volume.metadata("/notes.txt"), Err(FsError::NotFound));
    let after = volume.metadata("/my notes of the day.txt").unwrap();
    assert_eq!(after.name, "My notes of the day.txt");
    assert_eq!((after.size, after.modified, after.is_dir), (before.size, before.modified, false));
    assert_eq!(read_all(&mut volume, "/My notes of the day.txt"), data);
    // And a short one for a long one.
    volume.rename("/My notes of the day.txt", "/N.TXT").unwrap();
    assert_eq!(volume.metadata("/n.txt").unwrap().name, "N.TXT");
    // Only the spelling, and then nothing at all.
    volume.rename("/N.TXT", "/n.Txt").unwrap();
    assert_eq!(volume.metadata("/N.TXT").unwrap().name, "n.Txt");
    volume.rename("/n.txt", "/n.Txt").unwrap();
    assert_eq!(volume.list("/").unwrap().len(), 3);

    // Into another folder, under another name.
    volume.rename("/n.txt", "/Folder/Inner/moved.txt").unwrap();
    assert_eq!(read_all(&mut volume, "/Folder/Inner/moved.txt"), data);
    assert_eq!(volume.metadata("/n.txt"), Err(FsError::NotFound));
    // A folder, with what is in it.
    volume.rename("/Folder/Inner", "/Other/Inner again").unwrap();
    assert_eq!(volume.list("/Folder").unwrap(), vec![]);
    assert_eq!(read_all(&mut volume, "/Other/Inner again/deep file.bin"), &data[..700]);
    assert_eq!(read_all(&mut volume, "/other/inner again/MOVED.TXT"), data);
    // To the top and down again: the way back up has to follow.
    volume.rename("/Other/Inner again", "/Top").unwrap();
    let image = unmount(volume);
    check(&image, Strictness::Clean);
    let mut volume = mount(image);
    volume.rename("/Top", "/Folder/Top").unwrap();
    volume.write("/Folder/Top/new.txt", b"new", WriteMode::Replace).unwrap();

    // What is refused changes nothing.
    let tree = driver_tree(&mut volume);
    assert_eq!(volume.rename("/missing", "/x"), Err(FsError::NotFound));
    assert_eq!(volume.rename("/Folder", "/Other"), Err(FsError::AlreadyExists));
    assert_eq!(volume.rename("/Folder", "/OTHER"), Err(FsError::AlreadyExists));
    assert_eq!(volume.rename("/Folder/Top/new.txt", "/Folder/Top/MOVED.txt"), Err(FsError::AlreadyExists));
    assert_eq!(volume.rename("/Folder", "/Folder/Top/in itself"), Err(FsError::IntoItself));
    assert_eq!(volume.rename("/Folder", "/folder/in itself"), Err(FsError::IntoItself));
    assert_eq!(volume.rename("/", "/x"), Err(FsError::RootFolder));
    assert_eq!(volume.rename("/Folder", "/"), Err(FsError::RootFolder));
    assert_eq!(volume.rename("/Folder", "/a:b"), Err(FsError::InvalidName));
    assert_eq!(volume.rename("/Folder", "/missing/x"), Err(FsError::NotFound));
    assert_eq!(volume.rename("/Folder", "/Folder/Top/moved.txt/x"), Err(FsError::NotAFolder));
    assert_eq!(driver_tree(&mut volume), tree);
    assert_eq!(tree.len(), 6);

    // The other implementation sees the same.
    let mut image = unmount(volume);
    check(&image, Strictness::Clean);
    assert_eq!(with_fatfs(&mut image, fatfs_tree), tree);
}

/// A disk on which a single request fails, as with a sector that cannot be
/// read once or a cable that lost contact for a moment. Afterwards it works
/// again.
struct GlitchDisk {
    inner: MemoryDisk,
    /// Number of requests that still succeed before the one that fails;
    /// `None` when no failure is due.
    countdown: Rc<Cell<Option<u64>>>,
    error: BlockError,
    /// Whether the write that fails is carried out all the same, and only the
    /// answer is lost.
    carried_out: bool,
}

impl GlitchDisk {
    fn admit(&mut self) -> Result<(), BlockError> {
        match self.countdown.get() {
            None => Ok(()),
            Some(0) => {
                self.countdown.set(None);
                Err(self.error)
            }
            Some(left) => {
                self.countdown.set(Some(left - 1));
                Ok(())
            }
        }
    }
}

impl BlockDevice for GlitchDisk {
    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.admit()?;
        self.inner.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let answer = self.admit();
        if answer.is_ok() || self.carried_out {
            self.inner.write(lba, data)?;
        }
        answer
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.inner.flush()
    }
}

#[test]
fn a_failed_request_leaves_the_volume_marked_for_a_check() {
    let mut rng = Rng(0x5EED_0007);
    let data = rng.bytes(200_000);

    let mut volume = mount(format_small(4096));
    volume.write("/stable.txt", &data[..1000], WriteMode::Replace).unwrap();
    volume.write("/doomed.bin", &data[..30_000], WriteMode::Replace).unwrap();
    volume.create_dir("/crowd").unwrap();
    for index in 0..13 {
        volume.write(&format!("/crowd/{index}"), b"c", WriteMode::Replace).unwrap();
    }
    let base = unmount(volume);
    check(&base, Strictness::Clean);

    // How many requests the session makes when nothing goes wrong.
    let countdown = Rc::new(Cell::new(Some(u64::MAX)));
    let disk = GlitchDisk {
        inner: MemoryDisk::from_vec(base.clone()),
        countdown: countdown.clone(),
        error: BlockError::DeviceError,
        carried_out: false,
    };
    let mut volume = Fat32::mount(disk, clock).unwrap();
    countdown.set(Some(u64::MAX));
    for (_, step) in POWER_LOSS_STEPS {
        step(&mut volume, &data).unwrap();
    }
    let requests = u64::MAX - countdown.get().unwrap();
    assert!(requests > 100, "only {requests} requests");

    // The same session over and over, with one request failing: the first
    // one, the second one, and so on, until the session is over before the
    // failure is due.
    let mut failures = 0;
    for position in 0.. {
        let countdown = Rc::new(Cell::new(None));
        let disk = GlitchDisk {
            inner: MemoryDisk::from_vec(base.clone()),
            countdown: countdown.clone(),
            error: BlockError::DeviceError,
            carried_out: false,
        };
        let mut volume = Fat32::mount(disk, clock).unwrap();
        countdown.set(Some(position));
        let mut failed_steps = 0;
        for (_, step) in POWER_LOSS_STEPS {
            // After the step that the disk failed, later ones may fail for
            // want of what it should have made. None may do harm.
            if step(&mut volume, &data).is_err() {
                failed_steps += 1;
            }
        }
        let fired = countdown.get().is_none();
        countdown.set(None);
        assert_eq!(fired, failed_steps > 0, "position {position}");

        // The disk works again, so the unmount goes through.
        assert_eq!(volume.unmount(), Ok(()), "position {position}");
        let image = volume.into_device().inner.into_vec();
        if !fired {
            check(&image, Strictness::Clean);
            assert!(!mount(image).was_dirty());
            break;
        }
        failures += 1;

        // The volume has nothing worse than lost clusters, and it says that
        // it needs to be looked at.
        check(&image, Strictness::Interrupted);
        let mut volume = mount(image);
        assert!(volume.was_dirty(), "position {position}");
        let report = volume.check().unwrap();
        assert_eq!(report.damage, None, "position {position}");
        assert_eq!(read_all(&mut volume, "/crowd/7"), b"c", "position {position}");

        // After the check it is sound, and the next unmount says so.
        volume.write("/after the failure.txt", b"still works", WriteMode::Replace).unwrap();
        let image = unmount(volume);
        check(&image, Strictness::Clean);
        assert!(!mount(image).was_dirty(), "position {position}");
    }
    assert_eq!(failures, requests, "every request of the session has to fail once");
}

// --- Damage -------------------------------------------------------------------------

/// Uses every operation of the driver on a volume that may be damaged. What
/// matters is that each call returns; the result says whether the driver
/// noticed damage.
fn exercise(volume: &mut Fat32<impl BlockDevice>) -> bool {
    let mut noticed = false;
    let mut note = |result: Result<(), FsError>| {
        match result {
            Ok(()) => {}
            Err(FsError::Corrupt(_)) => noticed = true,
            // Damage can also make things disappear, fill the volume, and so on.
            Err(FsError::Disk(error)) => panic!("the driver reached outside of the volume: {error:?}"),
            Err(_) => {}
        }
    };

    let mut pending = vec![(String::from("/"), 0)];
    let mut visited = 0;
    while let Some((folder, depth)) = pending.pop() {
        let entries = match volume.list(&folder) {
            Ok(entries) => entries,
            Err(error) => {
                note(Err(error));
                continue;
            }
        };
        for entry in entries.iter().take(40) {
            visited += 1;
            if visited > 400 {
                break;
            }
            let path = path::join(&folder, &entry.name);
            note(volume.metadata(&path).map(|_| ()));
            if entry.is_dir {
                if depth < 6 {
                    pending.push((path, depth + 1));
                }
            } else {
                let mut buffer = vec![0u8; 3000];
                note(volume.read_at(&path, 0, &mut buffer).map(|_| ()));
                note(volume.read_at(&path, entry.size.saturating_sub(100), &mut buffer).map(|_| ()));
            }
        }
    }
    note(volume.info().map(|_| ()));
    note(volume.write("/fuzz.txt", b"data", WriteMode::Replace));
    note(volume.write("/dir/fuzz with a long name.txt", &[7u8; 3000], WriteMode::Append));
    note(volume.write("/hello.txt", b"more", WriteMode::Append));
    note(volume.write("/big.bin", &[1u8; 9000], WriteMode::Append));
    note(volume.write("/hello.txt", b"new", WriteMode::Replace));
    note(volume.create_dir("/fuzzdir"));
    note(volume.create_dir("/dir/sub/fuzzdir with a long name"));
    for path in ["/hello.txt", "/big.bin", "/dir/sub/deep.txt"] {
        note(volume.runs(path).map(|_| ()));
        note(volume.overwrite(path, 0, b"over"));
        note(volume.overwrite(path, 1000, &[2u8; 900]));
    }
    note(volume.create_contiguous("/dir/one piece with a long name.raw", 20_000));
    note(volume.create_contiguous("/too much", u32::MAX));
    note(volume.replace("/fuzz.txt", "/hello.txt"));
    note(volume.settle());
    note(volume.replace("/dir/fuzz with a long name.txt", "/big.bin"));
    note(volume.remove("/big.bin"));
    note(volume.remove("/dir/sub/deep.txt"));
    note(volume.remove("/dir/sub"));
    note(volume.remove("/empty folder"));
    note(volume.check().and_then(|report| report.damage.map_or(Ok(()), |what| Err(FsError::Corrupt(what)))));
    note(volume.sync());
    note(volume.unmount());
    noticed
}

#[test]
fn damaged_volumes_produce_errors_not_panics() {
    let mut rng = Rng(0x5EED_0005);
    let mut volume = mount(format_small(2048));
    volume.write("/hello.txt", b"Hello\n", WriteMode::Replace).unwrap();
    volume.write("/big.bin", &rng.bytes(60_000), WriteMode::Replace).unwrap();
    volume.create_dir("/dir").unwrap();
    volume.create_dir("/dir/sub").unwrap();
    volume.create_dir("/empty folder").unwrap();
    volume.write("/dir/sub/deep.txt", &rng.bytes(2000), WriteMode::Replace).unwrap();
    volume.write("/dir/a file with quite a long name.txt", b"long", WriteMode::Replace).unwrap();
    for index in 0..20 {
        volume.write(&format!("/dir/file {index} with a long name.dat"), &rng.bytes(700), WriteMode::Replace).unwrap();
    }
    let base = unmount(volume);
    let layout = check(&base, Strictness::Clean);
    let used_clusters = (layout.cluster_count - layout.free_clusters) as usize + 2;

    // Values that make interesting FAT entries.
    let fat_value = |rng: &mut Rng| -> u32 {
        match rng.below(8) {
            0 => 0,
            1 => 1,
            2 => 0x0FFF_FFF7,
            3 => 0x0FFF_FFFF,
            4 => layout.cluster_count + 2 + rng.below(10) as u32,
            5 => rng.next() as u32,
            _ => rng.below(used_clusters + 4) as u32,
        }
    };

    let (mut mounted, mut noticed) = (0, 0);
    for _ in 0..4000 {
        let mut image = base.clone();
        for _ in 0..rng.below(4) + 1 {
            match rng.below(10) {
                // Anything in the boot sector's parameter block.
                0 => {
                    let offset = rng.below(90);
                    image[offset] = if rng.chance(50) { rng.next() as u8 } else { image[offset] ^ (1 << rng.below(8)) };
                }
                // The hints of the FSInfo sector.
                1 => image[SECTOR_SIZE + 484 + rng.below(12)] = rng.next() as u8,
                // A FAT entry of a cluster that is in use (or just beyond).
                2..=4 => {
                    let offset = layout.fat_offset + rng.below(used_clusters + 4) * 4;
                    let value = fat_value(&mut rng);
                    image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
                }
                // One field of a folder entry.
                5..=7 => {
                    let cluster = *rng.pick(&layout.folder_clusters) as usize;
                    let slot = layout.data_offset + (cluster - 2) * 512 + rng.below(16) * 32;
                    let (field, len) = *rng.pick(&[(0, 1), (11, 1), (12, 1), (13, 1), (20, 2), (26, 2), (28, 4), (0, 11)]);
                    let value = match rng.below(4) {
                        0 => vec![0; len],
                        1 => vec![0xFF; len],
                        2 => fat_value(&mut rng).to_le_bytes()[..len.min(4)].to_vec(),
                        _ => rng.bytes(len),
                    };
                    image[slot + field..slot + field + value.len()].copy_from_slice(&value);
                }
                // Any byte of a folder.
                _ => {
                    let cluster = *rng.pick(&layout.folder_clusters) as usize;
                    image[layout.data_offset + (cluster - 2) * 512 + rng.below(512)] = rng.next() as u8;
                }
            }
        }
        // Mounting may fail; if it works, every operation has to return.
        if let Ok((mut volume, _)) = Fat32::open(MemoryDisk::from_vec(image), clock) {
            mounted += 1;
            noticed += exercise(&mut volume) as usize;
        }
    }
    // The damage has to be of the kind that matters, or the test shows nothing.
    assert!(mounted > 3000, "only {mounted} damaged volumes could be mounted");
    assert!(noticed > 1000, "damage was noticed on only {noticed} volumes");
}

#[test]
fn disk_errors_are_reported() {
    let mut volume = mount(format_small(4096));
    volume.write("/file.txt", &[3u8; 4000], WriteMode::Replace).unwrap();
    volume.create_dir("/dir").unwrap();
    let image = unmount(volume);

    for error in [BlockError::DeviceError, BlockError::Timeout] {
        // Fail at every possible request, reads included.
        for budget in 0..400 {
            let (disk, requests_left) = FailingDisk::new(image.clone(), u64::MAX, true, error);
            let Ok(mut volume) = Fat32::mount(disk, clock) else {
                panic!("mount failed");
            };
            requests_left.set(budget);
            let results = [
                volume.write("/file.txt", &[4u8; 3000], WriteMode::Append),
                volume.write("/dir/new file with a long name.txt", &[5u8; 600], WriteMode::Replace),
                volume.create_dir("/dir/sub"),
                volume.remove("/file.txt"),
                volume.list("/dir").map(|_| ()),
                volume.info().map(|_| ()),
                volume.unmount(),
            ];
            for result in results {
                assert!(result == Ok(()) || result == Err(FsError::Disk(error)), "budget {budget}: {result:?}");
            }
        }
    }
}
