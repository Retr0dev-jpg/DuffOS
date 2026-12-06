//! The kernel heap: backs `alloc` (Box, Vec, String, ...).
//!
//! The heap is a virtual region starting at [`paging::HEAP_BASE`]. It starts
//! small and grows by mapping more pages whenever an allocation does not fit.
//! Free space is tracked by the free-list allocator from `duffos-kcore`.

use core::alloc::{GlobalAlloc, Layout};
use core::ptr::NonNull;

use duffos_kcore::heap::FreeList;

use super::memmap::PAGE_SIZE;
use super::paging::{self, MapError};
use crate::sync::SpinLock;

/// Bytes mapped when the heap is created.
const INITIAL_BYTES: u64 = 1024 * 1024;
/// Minimum amount the heap grows by when it runs out of space.
const GROW_BYTES: u64 = 1024 * 1024;
/// Upper bound of the heap region.
const MAX_BYTES: u64 = 64 * 1024 * 1024 * 1024;

struct Heap {
    list: FreeList,
    /// First address above the mapped part of the heap; zero before `init`.
    end: u64,
}

impl Heap {
    /// Maps at least `bytes` more memory at the end of the heap.
    fn grow(&mut self, bytes: u64) -> Result<(), MapError> {
        if self.end == 0 {
            return Err(MapError::NotReady);
        }
        let bytes = bytes.checked_next_multiple_of(PAGE_SIZE).ok_or(MapError::BadAddress)?;
        if self.end - paging::HEAP_BASE + bytes > MAX_BYTES {
            return Err(MapError::OutOfMemory);
        }
        paging::map_kernel_pages(self.end, (bytes / PAGE_SIZE) as usize)?;
        // SAFETY: the range was just mapped to fresh frames and belongs to
        // the heap exclusively; it directly follows the previous end.
        unsafe { self.list.add_region(self.end as usize, bytes as usize) };
        self.end += bytes;
        Ok(())
    }
}

static HEAP: SpinLock<Heap> = SpinLock::new(
    "kernel-heap",
    Heap {
        list: FreeList::new(),
        end: 0,
    },
);

/// Creates the heap. Returns the number of bytes initially mapped.
pub fn init() -> Result<u64, MapError> {
    let mut heap = HEAP.lock();
    if heap.end != 0 {
        return Err(MapError::NotReady);
    }
    heap.end = paging::HEAP_BASE;
    match heap.grow(INITIAL_BYTES) {
        Ok(()) => Ok(INITIAL_BYTES),
        Err(error) => {
            heap.end = 0;
            Err(error)
        }
    }
}

/// Returns `(mapped, free)` heap bytes.
pub fn usage() -> (usize, usize) {
    let heap = HEAP.lock();
    (heap.list.total_bytes(), heap.list.free_bytes())
}

/// Exercises the heap: a small allocation, an allocation larger than the
/// initial mapping (which forces the heap to grow) and the release of both.
/// Returns the number of bytes mapped afterwards.
pub fn self_test() -> Result<usize, &'static str> {
    use alloc::boxed::Box;
    use alloc::vec::Vec;

    let (mapped_before, free_before) = usage();
    {
        let small = Box::new(0x5AA5_C33C_0FF0_1234u64);
        if *small != 0x5AA5_C33C_0FF0_1234 {
            return Err("a boxed value read back wrong");
        }
        let words = 2 * INITIAL_BYTES as usize / 8;
        let mut large: Vec<u64> = Vec::new();
        if large.try_reserve_exact(words).is_err() {
            return Err("the heap could not grow");
        }
        large.extend((0..words as u64).map(|index| index.wrapping_mul(0x9E37_79B9_7F4A_7C15)));
        let intact = large
            .iter()
            .enumerate()
            .all(|(index, &word)| word == (index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        if !intact {
            return Err("a large allocation read back wrong");
        }
    }
    let (mapped_after, free_after) = usage();
    // Everything allocated above has been dropped, so all memory the heap
    // gained must show up as free.
    if mapped_after <= mapped_before || free_after - free_before != mapped_after - mapped_before {
        return Err("freed memory did not return to the heap");
    }
    Ok(mapped_after)
}

struct KernelAllocator;

// SAFETY: the free list returns non-overlapping blocks of at least the
// requested size and alignment from memory owned by the heap, and all access
// is serialized by the heap lock.
unsafe impl GlobalAlloc for KernelAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let mut heap = HEAP.lock();
        if let Some(block) = heap.list.alloc(layout.size(), layout.align()) {
            return block.as_ptr();
        }
        // Not enough contiguous space: grow, preferably by a generous step,
        // otherwise by the bare minimum.
        let needed = (layout.size() as u64).saturating_add(layout.align() as u64);
        if heap.grow(needed.max(GROW_BYTES)).is_err() && heap.grow(needed).is_err() {
            return core::ptr::null_mut();
        }
        heap.list
            .alloc(layout.size(), layout.align())
            .map_or(core::ptr::null_mut(), NonNull::as_ptr)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if let Some(block) = NonNull::new(ptr) {
            // SAFETY: `ptr` came from `alloc` with the same layout.
            unsafe { HEAP.lock().list.dealloc(block, layout.size(), layout.align()) };
        }
    }
}

#[global_allocator]
static ALLOCATOR: KernelAllocator = KernelAllocator;
