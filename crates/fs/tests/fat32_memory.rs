//! How much memory a FAT32 volume can make the driver take, whatever it says of itself.
//!
//! This is a test program of its own because it has an allocator of its own,
//! which counts.

#[path = "common/counting.rs"]
mod counting;
#[path = "common/sparse.rs"]
mod sparse;

use duffos_fs::fat32::{Fat32, Format, format};
use duffos_fs::{FileSystem, FsError, Timestamp, WriteMode};

use counting::{Aside, measure};
use sparse::SparseDisk;

const GIB: u64 = 1024 * 1024 * 1024;
/// The sectors in front of the first FAT, and those of a FAT.
const RESERVED: u64 = 32;

fn clock() -> Timestamp {
    Timestamp::EPOCH
}

/// A volume of 16 GiB with clusters as small as they can be: 33 million of them.
fn new_disk() -> Aside {
    let mut disk = Aside(SparseDisk::new(16 * GIB, 512));
    let options =
        Format { label: "STRANGE", serial: 1, hidden_sectors: 0, cluster_bytes: Some(512), made: clock() };
    format(&mut disk, &options, &mut |_, _| {}).unwrap();
    disk
}

/// Changes what the FAT says about a cluster. The second FAT is told the same.
fn link(disk: &mut Aside, cluster: u32, next: u32) {
    let mut boot = [0; 512];
    disk.0.get(0, &mut boot);
    let number = |at: usize| u32::from_le_bytes(boot[at..at + 4].try_into().unwrap()) as u64;
    let reserved = u16::from_le_bytes([boot[14], boot[15]]) as u64;
    assert!(reserved >= RESERVED);
    for copy in 0..2 {
        let place = (reserved + copy * number(36)) * 512 + cluster as u64 * 4;
        disk.0.put(place, &next.to_le_bytes());
    }
}

/// The first cluster of the only thing whose short name begins with these letters, in the
/// root folder.
fn first_cluster(disk: &Aside, name: &[u8]) -> u32 {
    let mut boot = [0; 512];
    disk.0.get(0, &mut boot);
    let number = |at: usize| u32::from_le_bytes(boot[at..at + 4].try_into().unwrap()) as u64;
    let reserved = u16::from_le_bytes([boot[14], boot[15]]) as u64;
    let mut root = [0; 512];
    disk.0.get((reserved + 2 * number(36) + number(44) - 2) * 512, &mut root);
    let entry = root.as_chunks::<32>().0.iter().find(|entry| entry.starts_with(name)).unwrap();
    (u16::from_le_bytes([entry[20], entry[21]]) as u32) << 16 | u16::from_le_bytes([entry[26], entry[27]]) as u32
}

#[test]
fn a_chain_takes_no_more_than_what_it_is_for() {
    let mut volume = Fat32::mount(new_disk(), clock).unwrap();
    volume.create_dir("/FOLDER").unwrap();
    volume.write("/FILE", &[7; 1500], WriteMode::Replace).unwrap();
    volume.write("/FILE2", b"in order", WriteMode::Replace).unwrap();
    volume.unmount().unwrap();
    let good = volume.into_device();
    let (folder, file) = (first_cluster(&good, b"FOLDER"), first_cluster(&good, b"FILE  "));

    // Both run in a circle, right behind their first cluster.
    let mut disk = Aside(good.0.clone());
    link(&mut disk, folder, folder);
    link(&mut disk, file + 2, file + 1);
    let mut volume = Fat32::mount(disk, clock).unwrap();
    let loops = FsError::Corrupt("cluster chain loops");
    let (most, _) = measure("chains that run in a circle", || {
        assert_eq!(volume.list("/FOLDER"), Err(loops));
        assert_eq!(volume.read_at("/FILE", 0, &mut [0; 100]), Err(loops));
        assert_eq!(volume.write("/FILE", b"more", WriteMode::Append), Err(loops));
        assert_eq!(volume.write("/FOLDER/x", b"", WriteMode::Replace), Err(loops));
        assert_eq!(volume.list("/").unwrap().len(), 3);
        assert_eq!(volume.read_at("/FILE2", 0, &mut [0; 100]), Ok(8));
    });
    assert!(most < 200, "{most} KiB");

    // A folder that says that it has ten million clusters: 5 GiB.
    let mut disk = good;
    for cluster in 1000..10_001_000 {
        link(&mut disk, cluster, if cluster == 10_000_999 { u32::MAX } else { cluster + 1 });
    }
    link(&mut disk, folder, 1000);
    link(&mut disk, file, 1000);
    let mut volume = Fat32::mount(disk, clock).unwrap();
    let (most, _) = measure("a folder that is too large", || {
        assert_eq!(volume.list("/FOLDER"), Err(FsError::Corrupt("folder is too large")));
    });
    assert!(most < 200, "{most} KiB");
    // What a file can have at the most are eight million clusters.
    let (most, _) = measure("a file with more than a file can have", || {
        assert_eq!(volume.read_at("/FILE", 0, &mut [0; 100]), Err(loops));
    });
    assert!(most < 100 * 1024, "{most} KiB");
    // A check needs a bit for each cluster, and finds the damage.
    let (most, _) = measure("a check", || assert!(volume.check().unwrap().damage.is_some()));
    assert!(most < 15 * 1024, "{most} KiB");
}
