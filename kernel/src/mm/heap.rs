//! The kernel heap: backs `alloc` (Box, Vec, String, ...).
//!
//! The heap is a virtual region starting at [`paging::HEAP_BASE`]. It starts
//! small and grows by mapping more pages whenever an allocation does not fit.
//! Free space is tracked by the free-list allocator from `duffos-kcore`. What the
//! heap has grown by it keeps, so large pieces are not taken from it but have pages
//! of their own ([`super::large`]).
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

use super::large;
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

/// Exercises the heap: takes more than the initial mapping, which forces the heap to
/// grow, in pieces that are not large, and gives all of it back. Returns the number of
/// bytes mapped afterwards.
pub fn self_test() -> Result<usize, &'static str> {
    use alloc::boxed::Box;
    use alloc::vec::Vec;

    /// Words in a piece.
    const WORDS: usize = 4096;
    const PIECES: usize = 2 * INITIAL_BYTES as usize / (8 * WORDS);
    let word = |piece: usize, index: usize| ((piece * WORDS + index) as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);

    let (mapped_before, free_before) = usage();
    {
        let small = Box::new(0x5AA5_C33C_0FF0_1234u64);
        if *small != 0x5AA5_C33C_0FF0_1234 {
            return Err("a boxed value read back wrong");
        }
        let mut pieces: [Vec<u64>; PIECES] = [const { Vec::new() }; PIECES];
        for (number, piece) in pieces.iter_mut().enumerate() {
            if piece.try_reserve_exact(WORDS).is_err() {
                return Err("the heap could not grow");
            }
            piece.extend((0..WORDS).map(|index| word(number, index)));
        }
        let intact = pieces
            .iter()
            .enumerate()
            .all(|(number, piece)| piece.iter().enumerate().all(|(index, &found)| found == word(number, index)));
        if !intact {
            return Err("an allocation read back wrong");
        }
        pieces[0].truncate(1);
        pieces[0].shrink_to_fit();
        if pieces[0].capacity() != 1 || pieces[0][0] != word(0, 0) {
            return Err("an allocation did not become smaller");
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

/// Takes memory from the heap, which grows if it has to.
fn take(layout: Layout) -> Option<NonNull<u8>> {
    let take = |heap: &mut FreeList| heap.alloc(layout.size(), layout.align());
    let block = take(&mut HEAP.lock());
    if block.is_some() {
        return block;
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
    take(&mut heap)
}

fn pointer(block: Option<NonNull<u8>>) -> *mut u8 {
    block.map_or(core::ptr::null_mut(), NonNull::as_ptr)
}

// SAFETY: the free list returns non-overlapping blocks of at least the
// requested size and alignment from memory owned by the heap, and all access
// is serialized by the heap lock. A large piece has pages and addresses that nobody
// else has.
unsafe impl GlobalAlloc for KernelAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        pointer(large::allocate(layout).or_else(|| take(layout)))
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // A large piece holds nothing but zeros when it is new.
        if let Some(piece) = large::allocate(layout) {
            return piece.as_ptr();
        }
        let block = take(layout);
        if let Some(block) = block {
            // SAFETY: the block has just been taken, and has as many bytes.
            unsafe { block.write_bytes(0, layout.size()) };
        }
        pointer(block)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let Some(block) = NonNull::new(ptr) else {
            return;
        };
        if large::is_large(ptr as usize) {
            // SAFETY: `ptr` came from `large::allocate` with the same layout, since it is
            // an address there, and is not used any more.
            unsafe { large::free(block, layout.size()) };
        } else {
            // SAFETY: `ptr` came from `take` with the same layout.
            unsafe { HEAP.lock().dealloc(block, layout.size(), layout.align()) };
        }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let is_large = large::is_large(ptr as usize);
        let Some(block) = NonNull::new(ptr) else {
            return ptr;
        };
        // Nobody who gives back a part of what he has expects that to fail, so it is done
        // where the block is. Only a large piece that is not large any more moves, if there is
        // room.
        let shrinks = new_size <= layout.size();
        if shrinks && !(is_large && new_size < large::LEAST_BYTES) {
            // SAFETY: the caller has made sure that the block has this layout, and that nobody
            // uses what is behind its new end.
            unsafe {
                if is_large {
                    large::shrink(block, layout.size(), new_size);
                } else {
                    HEAP.lock().shrink(block, layout.size(), layout.align(), new_size);
                }
            }
            return ptr;
        }
        // SAFETY: the caller has made sure that the new size is one a layout can have. The two
        // blocks are not the same, and each has as many bytes as are copied.
        unsafe {
            let new = self.alloc(Layout::from_size_align_unchecked(new_size, layout.align()));
            if !new.is_null() {
                new.copy_from_nonoverlapping(ptr, layout.size().min(new_size));
                self.dealloc(ptr, layout);
                return new;
            }
            if shrinks {
                large::shrink(block, layout.size(), new_size);
                return ptr;
            }
        }
        core::ptr::null_mut()
    }
}

#[global_allocator]
static ALLOCATOR: KernelAllocator = KernelAllocator;
