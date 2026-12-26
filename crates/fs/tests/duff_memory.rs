//! How much memory a DuffFS volume takes, measured.
//!
//! This is a test program of its own because it has an allocator of its own,
//! which counts.

#[path = "common/counting.rs"]
mod counting;
#[path = "common/sparse.rs"]
mod sparse;

use duffos_fs::access::{Who, ask_to_take};
use duffos_fs::duff::{Duff, Format, format};
use duffos_fs::{Access, FileSystem, Timestamp, WriteMode};

use counting::{Aside, MIB, in_use, measure};
use sparse::SparseDisk;

fn clock() -> Timestamp {
    Timestamp::EPOCH
}

fn new_disk(bytes: u64) -> Aside {
    let mut disk = Aside::new(SparseDisk::new(bytes, 512));
    format(&mut disk, &Format { label: "", id: [3; 16], made: clock(), owner: 0 }, &mut |_, _| {}).unwrap();
    disk
}

#[test]
fn memory_stays_within_its_limits() {
    // 1 TiB: the largest log there is, and a long map.
    let disk = new_disk(1 << 40);
    let mut volume = None;
    let (most, _) = measure("mount 1 TiB", || volume = Some(Duff::mount(disk, clock).unwrap()));
    let mut volume = volume.unwrap();
    assert!(most < 300, "{most} KiB for a mounted volume");

    // Contents are not copied, however many there are.
    let mut data = vec![1; 32 * MIB];
    let (most, _) = measure("write 32 MiB", || volume.write("/large", &data, WriteMode::Replace).unwrap());
    assert!(most < 300, "{most} KiB for writing");
    let (most, _) = measure("read 32 MiB", || assert_eq!(volume.read_at("/large", 0, &mut data), Ok(32 * MIB)));
    assert!(most < 100, "{most} KiB for reading");

    // Nor are they where they are changed in place.
    let (most, _) = measure("change 30 MiB in place", || volume.overwrite("/large", 1001, &data[..30 * MIB]).unwrap());
    assert!(most < 300, "{most} KiB for changing");

    // Nor is there anything as large as a gap is.
    volume.write("/gap", b"", WriteMode::Replace).unwrap();
    let (most, _) = measure("write behind a gap of 2 GiB", || volume.write_at("/gap", 2 << 30, b"end").unwrap());
    assert!(most < 300, "{most} KiB for a gap");
    let (most, _) = measure("make it longer and shorter", || {
        volume.set_len("/gap", 3 << 30).unwrap();
        volume.set_len("/gap", 1).unwrap();
        volume.write_at("/large", 1001, &data[..30 * MIB]).unwrap();
    });
    assert!(most < 600, "{most} KiB for a length");
    volume.remove("/gap").unwrap();

    // Blocks that were read are kept up to a limit: 4 MiB, and what it takes
    // to keep account of them.
    measure("make 40,000 files", || {
        for folder in 0..40 {
            volume.create_dir(&format!("/{folder}")).unwrap();
            for file in 0..1000 {
                volume.write(&format!("/{folder}/{file}"), b"", WriteMode::Replace).unwrap();
            }
        }
        volume.settle().unwrap();
    });
    let disk = volume.into_device();
    let mut volume = Duff::mount(disk, clock).unwrap();
    let list_all = |volume: &mut Duff<Aside>| {
        for folder in 0..40 {
            assert_eq!(volume.list(&format!("/{folder}")).unwrap().len(), 1000);
        }
    };
    let (_, left) = measure("list them", || list_all(&mut volume));
    assert!((3000..4500).contains(&left), "{left} KiB kept of what was read");
    let (_, left) = measure("list them again", || list_all(&mut volume));
    assert!(left < 300, "{left} KiB more the second time");

    // One folder with very many files: no more than what is returned, and that
    // twice while it grows.
    volume.create_dir("/many").unwrap();
    for file in 0..20_000 {
        volume.write(&format!("/many/{file}"), b"", WriteMode::Replace).unwrap();
    }
    volume.settle().unwrap();
    let list_many = |volume: &mut Duff<Aside>| assert_eq!(volume.list("/many").unwrap().len(), 20_000);
    list_many(&mut volume);
    let (most, _) = measure("list 20,000 files in one folder", || list_many(&mut volume));
    assert!(most < 5000, "{most} KiB for a list");

    // To look through a folder before it goes to somebody's home folder takes a few numbers for
    // each of those in it, and not their paths, which can be long.
    let mut path = String::from("/shared");
    volume.create_dir(&path).unwrap();
    for _ in 0..15 {
        path = format!("{path}/{}", "long".repeat(60));
        volume.create_dir(&path).unwrap();
    }
    for folder in 0..5000 {
        volume.create_dir(&format!("{path}/{folder}")).unwrap();
    }
    volume.settle().unwrap();
    let bruno = Who { user: 2, home: Some("/home"), ..Who::SYSTEM };
    let ask_for_it = |volume: &mut Duff<Aside>| assert_eq!(ask_to_take(volume, &bruno, "/shared", "/home", false), Ok(()));
    ask_for_it(&mut volume);
    let (most, _) = measure("look through 5,000 folders with long paths", || ask_for_it(&mut volume));
    assert!(most < 1000, "{most} KiB to look through a folder");

    // Every change alters another block, and the log is filled up to the
    // moment at which it is emptied: 6,144 blocks.
    let (most, left) = measure("change something in 3,000 blocks", || {
        for number in 0..3000 {
            let path = format!("/{}/{}", number / 125, number % 125 * 8);
            volume.set_access(&path, Access { owner: 1, mode: 7 }).unwrap();
        }
    });
    assert!((8_000..32 * 1024 + 5000).contains(&most), "{most} KiB for what is not at home yet");
    let (_, after) = measure("settle", || volume.settle().unwrap());
    assert!(left - after < 5000 || after == 0, "{after} KiB more after settling");
    assert!(in_use() < 40 * MIB as isize);

    // A check keeps a few numbers of each file. One of a volume with damage
    // looks at every node there can be, four million, and keeps nothing of those
    // that are not in use.
    let (most, _) = measure("check a volume with 60,000 files", || {
        assert_eq!(volume.check(false, &mut |_| {}).unwrap().damage, None);
    });
    assert!(most < 4000, "{most} KiB for a check");
    volume.unmount().unwrap();
    let mut disk = volume.into_device();
    // The first block of the block map.
    disk.disk.put(8195 * 4096, &[0; 4096]);
    let mut volume = Duff::mount(disk, clock).unwrap();
    let (most, _) = measure("repair it", || {
        let report = volume.check(true, &mut |_| {}).unwrap();
        assert_eq!((report.damage, report.files, report.folders), (Some("block map"), 60_001, 5057));
    });
    assert!(most < 8000, "{most} KiB for a repair");
    assert_eq!(volume.list("/many").unwrap().len(), 20_000);
    volume.write("/later", b"it works", WriteMode::Replace).unwrap();
}
