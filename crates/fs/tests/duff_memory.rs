//! How much memory a DuffFS volume takes, measured.
//!
//! This is a test program of its own because it has an allocator of its own,
//! which counts.

#[path = "common/sparse.rs"]
mod sparse;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use duffos_fs::block::{BlockDevice, BlockError};
use duffos_fs::duff::{Duff, Format, format};
use duffos_fs::{Access, FileSystem, Timestamp, WriteMode};

use sparse::SparseDisk;

const MIB: usize = 1024 * 1024;

thread_local! {
    /// Bytes that this thread has now, and the most it had. The disk is in
    /// memory here, which is not the driver's fault: it does not count.
    static NOW: Cell<isize> = const { Cell::new(0) };
    static MOST: Cell<isize> = const { Cell::new(0) };
    static COUNTS: Cell<bool> = const { Cell::new(true) };
}

/// The allocator of the system, with a count.
struct Counting;

fn count(bytes: isize) {
    if COUNTS.get() {
        NOW.set(NOW.get() + bytes);
        MOST.set(MOST.get().max(NOW.get()));
    }
}

// SAFETY: Everything is passed on to the allocator of the system as it came.
// Counting does not allocate: the cells are constants that need no destructor.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        // SAFETY: The caller keeps the rules of `GlobalAlloc::alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        count(-(layout.size() as isize));
        // SAFETY: The caller keeps the rules of `GlobalAlloc::dealloc`, and
        // the pointer came from the allocator of the system.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// A disk whose memory does not count.
struct Aside(SparseDisk);

impl Aside {
    fn aside<T>(&mut self, action: impl FnOnce(&mut SparseDisk) -> T) -> T {
        COUNTS.set(false);
        let result = action(&mut self.0);
        COUNTS.set(true);
        result
    }
}

impl BlockDevice for Aside {
    fn sector_count(&self) -> u64 {
        self.0.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.aside(|disk| disk.read(lba, buffer))
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.aside(|disk| disk.write(lba, data))
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        Ok(())
    }
}

fn clock() -> Timestamp {
    Timestamp::EPOCH
}

fn new_disk(bytes: u64) -> Aside {
    let mut disk = Aside(SparseDisk::new(bytes, 512));
    format(&mut disk, &Format { label: "", id: [3; 16], made: clock(), owner: 0 }, &mut |_, _| {}).unwrap();
    disk
}

/// What an action needs at its peak and what is left of that afterwards, in
/// KiB.
fn measure(name: &str, action: impl FnOnce()) -> (usize, usize) {
    let before = NOW.get();
    MOST.set(before);
    action();
    let (most, left) = (MOST.get() - before, NOW.get() - before);
    println!("{name}: at most {} KiB, {} KiB afterwards", most / 1024, left / 1024);
    (most as usize / 1024, left.max(0) as usize / 1024)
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
    assert!(NOW.get() < 40 * MIB as isize);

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
    disk.0.put(8195 * 4096, &[0; 4096]);
    let mut volume = Duff::mount(disk, clock).unwrap();
    let (most, _) = measure("repair it", || {
        let report = volume.check(true, &mut |_| {}).unwrap();
        assert_eq!((report.damage, report.files, report.folders), (Some("block map"), 60_001, 41));
    });
    assert!(most < 8000, "{most} KiB for a repair");
    assert_eq!(volume.list("/many").unwrap().len(), 20_000);
    volume.write("/later", b"it works", WriteMode::Replace).unwrap();
}
