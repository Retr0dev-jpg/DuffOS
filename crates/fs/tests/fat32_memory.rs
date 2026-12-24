//! How much memory a FAT32 volume can make the driver take, whatever it says of itself: to
//! use it, to look at it and to repair it. And how often the disk is asked for something.
//!
//! This is a test program of its own because it has an allocator of its own, which counts.

#[path = "common/counting.rs"]
mod counting;
#[path = "common/sparse.rs"]
mod sparse;

use duffos_fs::fat32::{Fat32, Format, Repair, format};
use duffos_fs::{FileSystem, FsError, Timestamp, WriteMode};

use counting::{Aside, MIB, in_use, measure};
use sparse::SparseDisk;

const GIB: u64 = 1024 * 1024 * 1024;
/// The sectors in front of the first FAT.
const RESERVED: u64 = 32;

fn clock() -> Timestamp {
    Timestamp::EPOCH
}

fn report_text(repair: &Repair) -> String {
    format!("{} shortened\n", repair.shortened.count)
}

/// A volume with some folders full of files.
fn new_volume(bytes: u64, cluster_bytes: u32, folders: usize, files: usize) -> Aside {
    let mut disk = Aside::new(SparseDisk::new(bytes, 512));
    let layout = Format {
        label: "LARGE",
        serial: 0x1234_5678,
        hidden_sectors: 0,
        cluster_bytes: Some(cluster_bytes),
        made: clock(),
    };
    format(&mut disk, &layout, &mut |_, _| {}).unwrap();
    let mut volume = Fat32::mount(disk, clock).unwrap();
    let contents = vec![0x5A; 3 * cluster_bytes as usize / 2];
    for folder in 0..folders {
        volume.create_dir(&format!("/{folder}")).unwrap();
        for file in 0..files {
            volume.write(&format!("/{folder}/a file with number {file}.txt"), &contents, WriteMode::Replace).unwrap();
        }
    }
    volume.unmount().unwrap();
    volume.into_device()
}

/// Where the two FATs of a volume begin, where its first cluster does, and the number of
/// its last one.
fn places(disk: &Aside) -> ([u64; 2], u64, u32) {
    let mut boot = [0; 512];
    disk.disk.get(0, &mut boot);
    let long = |at: usize| u32::from_le_bytes(boot[at..at + 4].try_into().unwrap()) as u64;
    let first = u16::from_le_bytes([boot[14], boot[15]]) as u64;
    let data = first + 2 * long(36);
    let clusters = (long(32) - data) / boot[13] as u64;
    ([first * 512, (first + long(36)) * 512], data * 512, clusters as u32 + 1)
}

/// Has the volume say that it was in use.
fn mark(disk: &mut Aside) {
    let mut state = [0];
    disk.disk.get(0x41, &mut state);
    disk.disk.put(0x41, &[state[0] | 1]);
}

#[test]
fn a_look_at_a_volume_and_a_repair_stay_within_their_limits() {
    // The largest volume with sectors of 512 bytes has one sector less than 2048 GiB. For
    // the numbers in the documents: `DUFFOS_GIB=2047`.
    let largest = std::env::var("DUFFOS_GIB").ok().and_then(|number| number.parse().ok()).unwrap_or(64);
    for (gib, cluster_kib, folders, files) in [(1, 4, 20, 100), (32, 16, 20, 100), (largest, 32, 100, 100)] {
        let what = format!("{gib} GiB in clusters of {cluster_kib} KiB, {} files", folders * files);
        let mut disk = new_volume(gib * GIB, cluster_kib * 1024, folders, files);
        let clusters = (gib * GIB / (cluster_kib as u64 * 1024)) as usize;
        // Three bits for each cluster, a folder, and what is in it.
        let limit = clusters * 3 / 8 + 3 * MIB;
        // How often the whole FAT is read.
        let fat = clusters.div_ceil(64 * 128);

        mark(&mut disk);
        (disk.reads, disk.read_bytes) = (0, 0);
        let mut volume = Fat32::mount(disk, clock).unwrap();
        let (most, _) = measure(&format!("{what}: check"), || assert_eq!(volume.check().unwrap().damage, None));
        assert!(most * 1024 < limit, "{most} KiB");
        let mut disk = volume.into_device();
        println!("  {} requests to read, {} KiB", disk.reads, disk.read_bytes / 1024);
        // Once to see what is in use, and both of them to see whether they are the same.
        assert!(disk.reads < 3 * fat + 5 * folders + 200, "{} requests", disk.reads);

        // The last cluster belongs to nothing.
        let (fats, data, last) = places(&disk);
        mark(&mut disk);
        for fat in fats {
            disk.disk.put(fat + last as u64 * 4, &[0xFF, 0xFF, 0xFF, 0x0F]);
        }
        (disk.reads, disk.read_bytes) = (0, 0);
        let mut volume = Fat32::mount(disk, clock).unwrap();
        let (most, left) = measure(&format!("{what}: check, and free a cluster"), || {
            assert_eq!(volume.check().unwrap().reclaimed_clusters, 1);
        });
        // What was read ahead is not kept.
        assert!(most * 1024 < limit && left < 100, "{most} KiB, {left} KiB afterwards");
        let mut disk = volume.into_device();
        println!("  {} requests to read, {} KiB", disk.reads, disk.read_bytes / 1024);
        assert!(disk.reads < 6 * fat + 5 * folders + 200, "{} requests", disk.reads);

        // The entry of a folder in the middle leads nowhere, and all that is free is at the
        // end.
        mark(&mut disk);
        if gib <= 64 {
            let mut table = vec![0; (last as usize - 200) * 4];
            for fat in fats {
                disk.disk.get(fat, &mut table);
                for entry in table.as_chunks_mut::<4>().0.iter_mut().filter(|entry| **entry == [0; 4]) {
                    *entry = 0x0FFF_FFF7u32.to_le_bytes();
                }
                disk.disk.put(fat, &table);
            }
        }
        let mut root = vec![0; cluster_kib as usize * 1024];
        disk.disk.get(data, &mut root);
        let slot = root.chunks(32).position(|slot| &slot[..11] == b"10         ").unwrap();
        disk.disk.put(data + slot as u64 * 32 + 26, &[0, 0]);
        (disk.reads, disk.read_bytes, disk.writes) = (0, 0, 0);
        let mut volume = Fat32::mount(disk, clock).unwrap();
        let (most, _) = measure(&format!("{what}: look at the damage"), || {
            assert_eq!(volume.look(&mut |_| {}).unwrap().recovered.count, 1);
        });
        assert!(most * 1024 < limit, "{most} KiB");
        let mut disk = volume.into_device();
        println!("  {} requests to read, {} KiB", disk.reads, disk.read_bytes / 1024);
        assert_eq!(disk.writes, 0);
        assert!(disk.reads < 10 * fat + 200 * folders + 400, "{} requests", disk.reads);

        (disk.reads, disk.read_bytes, disk.writes) = (0, 0, 0);
        let mut volume = Fat32::mount(disk, clock).unwrap();
        let (most, _) = measure(&format!("{what}: repair"), || {
            let damage = volume.check().unwrap().damage.unwrap();
            assert_eq!(volume.repair(damage, &report_text, &mut |_| {}).unwrap().recovered.count, 1);
        });
        assert!(most * 1024 < limit, "{most} KiB");
        assert_eq!(volume.list("/Recovered/folder-0001").unwrap().len(), files);
        let disk = volume.into_device();
        println!("  {} requests to read, {} KiB; {} to write", disk.reads, disk.read_bytes / 1024, disk.writes);
        assert!(disk.reads < 16 * fat + 400 * folders + 800, "{} requests", disk.reads);
        assert!(disk.writes < 100, "{} writes", disk.writes);
    }
    assert!(in_use() < MIB as isize, "{} bytes are left", in_use());
}

/// A volume of 16 GiB with clusters as small as they can be: 33 million of them.
fn new_disk() -> Aside {
    let mut disk = Aside::new(SparseDisk::new(16 * GIB, 512));
    let options =
        Format { label: "STRANGE", serial: 1, hidden_sectors: 0, cluster_bytes: Some(512), made: clock() };
    format(&mut disk, &options, &mut |_, _| {}).unwrap();
    disk
}

/// Changes what the FAT says about a cluster. The second FAT is told the same.
fn link(disk: &mut Aside, cluster: u32, next: u32) {
    let mut boot = [0; 512];
    disk.disk.get(0, &mut boot);
    let number = |at: usize| u32::from_le_bytes(boot[at..at + 4].try_into().unwrap()) as u64;
    let reserved = u16::from_le_bytes([boot[14], boot[15]]) as u64;
    assert!(reserved >= RESERVED);
    for copy in 0..2 {
        let place = (reserved + copy * number(36)) * 512 + cluster as u64 * 4;
        disk.disk.put(place, &next.to_le_bytes());
    }
}

/// The first cluster of the only thing whose short name begins with these letters, in the
/// root folder.
fn first_cluster(disk: &Aside, name: &[u8]) -> u32 {
    let mut boot = [0; 512];
    disk.disk.get(0, &mut boot);
    let number = |at: usize| u32::from_le_bytes(boot[at..at + 4].try_into().unwrap()) as u64;
    let reserved = u16::from_le_bytes([boot[14], boot[15]]) as u64;
    let mut root = [0; 512];
    disk.disk.get((reserved + 2 * number(36) + number(44) - 2) * 512, &mut root);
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
    let mut disk = Aside::new(good.disk.clone());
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
