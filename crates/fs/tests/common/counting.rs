//! An allocator that counts, for the tests that measure what a driver needs. A test
//! program that takes this in has it as its own.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use duffos_fs::block::{BlockDevice, BlockError};

use super::sparse::SparseDisk;

thread_local! {
    /// Bytes that this thread has now, and the most it had. The disk is in
    /// memory here, which is not the driver's fault: it does not count.
    pub static NOW: Cell<isize> = const { Cell::new(0) };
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
pub struct Aside(pub SparseDisk);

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

/// What an action needs at its peak and what is left of that afterwards, in
/// KiB.
pub fn measure(name: &str, action: impl FnOnce()) -> (usize, usize) {
    let before = NOW.get();
    MOST.set(before);
    action();
    let (most, left) = (MOST.get() - before, NOW.get() - before);
    println!("{name}: at most {} KiB, {} KiB afterwards", most / 1024, left / 1024);
    (most as usize / 1024, left.max(0) as usize / 1024)
}
