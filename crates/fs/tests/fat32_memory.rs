//! How much memory a FAT32 volume can make the driver take, whatever it says of itself: to
//! use it, to look at it and to repair it. And how often the disk is asked for something.
//!
//! This is a test program of its own because it has an allocator of its own, which counts.

#[path = "common/counting.rs"]
mod counting;
#[path = "common/sparse.rs"]
mod sparse;

use std::collections::BTreeMap;

use duffos_fs::fat32::{Fat32, Format, Repair, format};
use duffos_fs::{FileSystem, FsError, Timestamp, WriteMode};

use counting::{Aside, LIMIT, MIB, in_use, measure};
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

#[test]
fn a_file_with_a_large_gap_takes_the_numbers_of_its_clusters_and_no_more() {
    // As long as a file can be, but for some bytes: 131,072 clusters.
    const SIZE: u64 = 4 * GIB - 100;
    let mut volume = Fat32::mount(new_volume(8 * GIB, 32 * 1024, 0, 0), clock).unwrap();
    volume.write("/file", b"begins", WriteMode::Replace).unwrap();
    let (most, _) = measure("write behind a gap of 4 GiB", || volume.write_at("/file", SIZE, b"end").unwrap());
    assert!(most < 2500, "{most} KiB for a gap");
    let mut found = [1; 8];
    assert_eq!(volume.read_at("/file", SIZE - 5, &mut found), Ok(8));
    assert_eq!(&found, b"\0\0\0\0\0end");
    assert_eq!(volume.write_at("/file", SIZE + 98, b"over"), Err(FsError::FileTooLarge));
    let (most, _) = measure("make it shorter", || volume.set_len("/file", 40_000).unwrap());
    assert!(most < 2500, "{most} KiB for a length");
    volume.unmount().unwrap();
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
    // As much of it is looked at as a folder can have, which is 2 MiB: there may be files in it.
    assert!(most < 2200, "{most} KiB");
    // What a file can have at the most are eight million clusters.
    let (most, _) = measure("a file with more than a file can have", || {
        assert_eq!(volume.read_at("/FILE", 0, &mut [0; 100]), Err(loops));
    });
    assert!(most < 100 * 1024, "{most} KiB");
    // A check needs a bit for each cluster, and finds the damage.
    let (most, _) = measure("a check", || assert!(volume.check().unwrap().damage.is_some()));
    assert!(most < 15 * 1024, "{most} KiB");
}

/// A volume with a folder that is full to the last: as many files as fit into it, each with
/// a cluster of its own. The last one is longer than that.
fn volume_with_a_full_folder() -> Aside {
    const CLUSTER: usize = 32 * 1024;
    const SLOTS: usize = 65_536;
    let mut disk = new_volume(4 * GIB, CLUSTER as u32, 1, 0);
    let (fats, data, last) = places(&disk);
    let mut root = vec![0; CLUSTER];
    disk.disk.get(data, &mut root);
    let entry = root.chunks(32).find(|slot| &slot[..11] == b"0          ").unwrap();
    let folder = u16::from_le_bytes([entry[26], entry[27]]) as u32;
    // The folder has the last clusters behind its first one, and the files have those in
    // front of these.
    let parts = (SLOTS * 32 / CLUSTER) as u32;
    let clusters: Vec<u32> = [folder].into_iter().chain(last + 2 - parts..=last).collect();
    let mut links: Vec<(u32, u32)> = clusters.windows(2).map(|pair| (pair[0], pair[1])).collect();
    links.push((last, 0x0FFF_FFFF));
    let mut raw = vec![0; SLOTS * 32];
    disk.disk.get(data + (folder as u64 - 2) * CLUSTER as u64, &mut raw[..64]);
    for (number, slot) in raw.chunks_mut(32).enumerate().skip(2) {
        let cluster = last + 1 - parts - number as u32;
        links.push((cluster, 0x0FFF_FFFF));
        slot[..11].copy_from_slice(format!("{number:08}TXT").as_bytes());
        slot[11] = 0x20;
        slot[20..22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
        slot[26..28].copy_from_slice(&(cluster as u16).to_le_bytes());
        let size = if number + 1 < SLOTS { 5 } else { CLUSTER as u32 + 5 };
        slot[28..].copy_from_slice(&size.to_le_bytes());
    }
    for (part, &cluster) in raw.chunks(CLUSTER).zip(&clusters) {
        disk.disk.put(data + (cluster as u64 - 2) * CLUSTER as u64, part);
    }
    for (cluster, link) in links {
        fats.iter().for_each(|fat| disk.disk.put(fat + cluster as u64 * 4, &u32::to_le_bytes(link)));
    }
    mark(&mut disk);
    disk.writes = 0;
    disk
}

/// Tries something with more and more memory until it is enough, and returns how much that
/// is, in MiB. If something is asked for that there is not, and nobody has looked whether
/// there is, the test program ends.
fn until_it_is_enough(mut action: impl FnMut() -> Result<(), FsError>) -> usize {
    for mib in 2..200 {
        LIMIT.set(in_use() + (mib * MIB) as isize);
        let result = action();
        LIMIT.set(isize::MAX);
        match result {
            Err(FsError::NoMemory) => {}
            result => {
                result.unwrap();
                return mib;
            }
        }
    }
    panic!("it is never enough");
}

#[test]
fn a_folder_for_which_there_is_no_memory_is_an_error() {
    let mut disk = Some(volume_with_a_full_folder());
    let enough = until_it_is_enough(|| {
        let mut volume = Fat32::mount(disk.take().unwrap(), clock)?;
        let result = volume.repair("it is damaged", &report_text, &mut |_| {});
        if result.is_err() {
            assert!(volume.health().read_only.is_some());
        }
        let device = volume.into_device();
        assert_eq!(device.writes == 0, result.is_err());
        disk = Some(device);
        assert_eq!(result?.shortened.first, ["/0/00065535.TXT"]);
        Ok(())
    });
    assert!(enough > 20, "{enough} MiB are enough");
    println!("a repair of a full folder: {enough} MiB");
}

/// A volume with damage of many kinds: folders that no entry leads to, chains that lead
/// into others or into nothing, and names that are there twice.
fn volume_with_all_kinds_of_damage() -> Aside {
    const CLUSTER: u64 = 1024;
    let mut disk = new_volume(GIB, CLUSTER as u32, 60, 60);
    let (fats, data, _) = places(&disk);
    let mut root = [0; CLUSTER as usize];
    disk.disk.get(data, &mut root);
    for slot in root.chunks_mut(32).skip(4).step_by(3).filter(|slot| slot[0] != 0) {
        slot[26..28].fill(0);
    }
    disk.disk.put(data, &root);
    // What was written lies at the beginning, one behind the other.
    let mut free = 2;
    while {
        let mut link = [0; 4];
        disk.disk.get(fats[0] + free as u64 * 4, &mut link);
        link != [0; 4]
    } {
        free += 1;
    }
    let mut number = 1u32;
    let mut some = |below: u32| {
        number = number.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        2 + (number >> 8) % (below - 2)
    };
    for _ in 0..400 {
        let (cluster, next) = (some(free), some(free + 100));
        fats.iter().for_each(|fat| disk.disk.put(fat + cluster as u64 * 4, &next.to_le_bytes()));
        // Two entries that are one behind the other get one name.
        let place = data + (some(free) as u64 - 2) * CLUSTER;
        let mut slots = [0; 128];
        disk.disk.get(place, &mut slots);
        if slots[0] == b'.' {
            continue;
        }
        if slots[11] == 0x0F && slots[64 + 11] == 0x0F {
            disk.disk.put(place + 64, &slots[..64]);
        }
    }
    mark(&mut disk);
    disk.writes = 0;
    disk
}

type Tree = BTreeMap<String, Vec<u8>>;

/// Everything on a volume but the reports.
fn tree(volume: &mut Fat32<Aside>) -> Tree {
    let mut tree = BTreeMap::new();
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        for found in volume.list(if folder.is_empty() { "/" } else { &folder }).unwrap() {
            let path = format!("{folder}/{}", found.name);
            let mut contents = vec![0; found.size as usize];
            if found.is_dir {
                folders.push(path.clone());
            } else {
                assert_eq!(volume.read_at(&path, 0, &mut contents), Ok(contents.len()));
            }
            if found.name != "report.txt" {
                tree.insert(path, contents);
            }
        }
    }
    tree
}

#[test]
fn a_repair_that_had_too_little_memory_can_be_taken_up_again() {
    let damaged = volume_with_all_kinds_of_damage();
    let repair = |disk: Aside| {
        let mut volume = Fat32::mount(disk, clock).unwrap();
        let result = volume.check().and_then(|found| match found.damage {
            Some(damage) => volume.repair(damage, &report_text, &mut |_| {}).map(drop),
            None => Ok(()),
        });
        (result, volume)
    };
    let (result, mut volume) = repair(Aside::new(damaged.disk.clone()));
    assert_eq!(result, Ok(()));
    let expected = tree(&mut volume);

    // For a finer look: `DUFFOS_STEP=1000`, in bytes.
    let step = std::env::var("DUFFOS_STEP").ok().and_then(|number| number.parse().ok()).unwrap_or(8 * 1024);
    let mut disk = Some(damaged);
    let (mut without, mut in_the_middle) = (0, 0);
    for room in (MIB / 8..).step_by(step) {
        let before = disk.take().unwrap();
        let writes = before.writes;
        LIMIT.set(in_use() + room as isize);
        let (result, mut volume) = repair(before);
        LIMIT.set(isize::MAX);
        if result.is_ok() {
            println!("{room} bytes are enough, after {without} times with too little, {in_the_middle} of them in the middle");
            let found = tree(&mut volume);
            let only_in = |one: &Tree, other: &Tree| one.keys().filter(|path| !other.contains_key(*path)).cloned().collect::<Vec<_>>();
            // Each repair that is taken up again has a folder of its own for its report.
            let mut reports: Vec<String> = (0..in_the_middle).map(|number| format!("/Recovered {}", number + 2)).collect();
            reports.sort_unstable();
            assert_eq!((only_in(&found, &expected), only_in(&expected, &found)), (reports, vec![]));
            assert!(expected.iter().all(|(path, contents)| found[path] == *contents));
            break;
        }
        assert_eq!(result, Err(FsError::NoMemory));
        let device = volume.into_device();
        without += 1;
        in_the_middle += u32::from(device.writes > writes);
        disk = Some(device);
    }
    assert!(without > 0);
}
