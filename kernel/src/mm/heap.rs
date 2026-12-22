//! The kernel heap: backs `alloc` (Box, Vec, String, ...).
//!
//! The heap is a virtual region starting at [`paging::HEAP_BASE`]. It starts
//! small and grows by mapping more pages whenever an allocation does not fit.
//! Free space is tracked by the free-list allocator from `duffos-kcore`.
//!
//! To grow means to clear at least a megabyte, which takes long. So it is done
//! without the lock of the heap: whoever finds no room lets go of it, sets
//! addresses aside that nobody else gets, maps memory there, and takes the lock
//! again to add it. Two tasks may find no room at the same moment, and both
//! grow the heap. That costs memory, which the next ones use, and nothing else.

use core::alloc::{GlobalAlloc, Layout};
use core::ptr::NonNull;
use core::sync::atomic::{AtomicU64, Ordering};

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

static HEAP: SpinLock<FreeList> = SpinLock::new("kernel-heap", FreeList::new());

/// First address of the heap region that is not set aside yet; zero before
/// [`init`].
static END: AtomicU64 = AtomicU64::new(0);

/// Memory that was mapped for the heap and that nobody uses yet.
struct Region {
    start: u64,
    bytes: u64,
}

impl Region {
    /// Maps at least `bytes` of new memory in the heap region. Must not be
    /// called with the lock of the heap held.
    fn map(bytes: u64) -> Result<Self, MapError> {
        let bytes = bytes.checked_next_multiple_of(PAGE_SIZE).ok_or(MapError::BadAddress)?;
        let limit = paging::HEAP_BASE + MAX_BYTES;
        let start = END
            .try_update(Ordering::AcqRel, Ordering::Acquire, |end| {
                if end == 0 {
                    return None;
                }
                end.checked_add(bytes).filter(|&end| end <= limit)
            })
            .map_err(|end| if end == 0 { MapError::NotReady } else { MapError::OutOfMemory })?;
        if let Err(error) = paging::map_kernel_pages(start, (bytes / PAGE_SIZE) as usize) {
            // The addresses are free again, unless somebody has set aside the
            // ones after them by now. Then they stay unused for good, and there
            // are enough others.
            let _ = END.compare_exchange(start + bytes, start, Ordering::AcqRel, Ordering::Relaxed);
            return Err(error);
        }
        Ok(Self { start, bytes })
    }

    /// Hands the memory to the heap.
    fn add_to(self, heap: &mut FreeList) {
        // SAFETY: the range was just mapped to fresh frames, at addresses that
        // were set aside for this region alone.
        unsafe { heap.add_region(self.start as usize, self.bytes as usize) };
    }
}

/// Creates the heap. Returns the number of bytes initially mapped.
pub fn init() -> Result<u64, MapError> {
    END.compare_exchange(0, paging::HEAP_BASE, Ordering::AcqRel, Ordering::Relaxed)
        .map_err(|_| MapError::NotReady)?;
    match Region::map(INITIAL_BYTES) {
        Ok(region) => {
            region.add_to(&mut HEAP.lock());
            Ok(INITIAL_BYTES)
        }
        Err(error) => {
            END.store(0, Ordering::Release);
            Err(error)
        }
    }
}

/// Returns `(mapped, free)` heap bytes.
pub fn usage() -> (usize, usize) {
    let heap = HEAP.lock();
    (heap.total_bytes(), heap.free_bytes())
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
        let take = |heap: &mut FreeList| heap.alloc(layout.size(), layout.align());
        let pointer = |block: Option<NonNull<u8>>| block.map_or(core::ptr::null_mut(), NonNull::as_ptr);
        let block = take(&mut HEAP.lock());
        if block.is_some() {
            return pointer(block);
        }
        // Not enough contiguous space: grow, preferably by a generous step,
        // otherwise by the bare minimum.
        let needed = (layout.size() as u64).saturating_add(layout.align() as u64);
        let region = Region::map(needed.max(GROW_BYTES)).or_else(|_| Region::map(needed));
        let mut heap = HEAP.lock();
        if let Ok(region) = region {
            // Added and used in one hold of the lock, so that nobody comes in
            // between: there is room now.
            region.add_to(&mut heap);
        }
        // If there was no memory to grow with, it may be because somebody else
        // has just grown the heap with the last of it.
        pointer(take(&mut heap))
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if let Some(block) = NonNull::new(ptr) {
            // SAFETY: `ptr` came from `alloc` with the same layout.
            unsafe { HEAP.lock().dealloc(block, layout.size(), layout.align()) };
        }
    }
}

#[global_allocator]
static ALLOCATOR: KernelAllocator = KernelAllocator;
