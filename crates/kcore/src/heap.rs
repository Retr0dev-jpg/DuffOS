//! First-fit free-list allocator used for the kernel heap.
//!
//! Free memory is kept as a singly linked list of "holes" sorted by address.
//! Each hole stores its own size and the address of the next hole inside the
//! free memory itself, so the allocator needs no storage of its own.
//!
//! Invariants that make splitting and merging simple:
//!
//! * every hole starts at a multiple of [`GRANULE`] and has a size that is a
//!   non-zero multiple of [`GRANULE`];
//! * every allocation is rounded up to a multiple of [`GRANULE`] and aligned
//!   to at least [`GRANULE`];
//! * adjacent holes are always merged.
//!
//! Because `GRANULE` equals the size of a hole header, any leftover piece
//! produced by a split is either empty or large enough to be a hole.

use core::ptr::NonNull;

/// Allocation granularity and minimum alignment, in bytes.
pub const GRANULE: usize = 16;

#[repr(C)]
struct Hole {
    size: usize,
    next: *mut Hole,
}

const _: () = assert!(core::mem::size_of::<Hole>() == GRANULE);

/// Address-ordered free list.
pub struct FreeList {
    head: *mut Hole,
    free_bytes: usize,
    total_bytes: usize,
}

// SAFETY: the list only points into memory regions handed to `add_region`,
// which the caller promised are exclusively owned by this allocator. Moving
// the list to another thread does not invalidate them.
unsafe impl Send for FreeList {}

impl Default for FreeList {
    fn default() -> Self {
        Self::new()
    }
}

/// Rounds an allocation request up to the allocator's granularity.
/// Returns `None` on arithmetic overflow.
fn round_request(size: usize, align: usize) -> Option<(usize, usize)> {
    if !align.is_power_of_two() {
        return None;
    }
    let size = size.max(1).checked_next_multiple_of(GRANULE)?;
    Some((size, align.max(GRANULE)))
}

impl FreeList {
    /// Creates an allocator that manages no memory yet.
    pub const fn new() -> Self {
        Self {
            head: core::ptr::null_mut(),
            free_bytes: 0,
            total_bytes: 0,
        }
    }

    /// Bytes currently available for allocation.
    pub fn free_bytes(&self) -> usize {
        self.free_bytes
    }

    /// Bytes managed by the allocator (free and allocated).
    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Size of the largest hole.
    pub fn largest_free(&self) -> usize {
        let mut largest = 0;
        let mut current = self.head;
        while !current.is_null() {
            // SAFETY: every pointer in the list refers to a live hole header.
            unsafe {
                largest = largest.max((*current).size);
                current = (*current).next;
            }
        }
        largest
    }

    /// Number of holes in the free list (a measure of fragmentation).
    pub fn hole_count(&self) -> usize {
        let mut count = 0;
        let mut current = self.head;
        while !current.is_null() {
            count += 1;
            // SAFETY: every pointer in the list refers to a live hole header.
            current = unsafe { (*current).next };
        }
        count
    }

    /// Hands the memory range `[start, start + size)` to the allocator.
    ///
    /// The range is shrunk inward to [`GRANULE`] boundaries. Ranges that are
    /// too small after rounding are ignored.
    ///
    /// # Safety
    ///
    /// The range must be valid, writable memory that is not used by anything
    /// else for as long as the allocator exists, and it must not overlap any
    /// range added before.
    pub unsafe fn add_region(&mut self, start: usize, size: usize) {
        let Some(end) = start.checked_add(size) else {
            return;
        };
        let Some(aligned_start) = start.checked_next_multiple_of(GRANULE) else {
            return;
        };
        let aligned_end = end / GRANULE * GRANULE;
        if aligned_end <= aligned_start {
            return;
        }
        let size = aligned_end - aligned_start;
        self.total_bytes += size;
        // SAFETY: the caller guarantees the range is unused and owned by us.
        unsafe { self.insert_hole(aligned_start, size) };
    }

    /// Allocates `size` bytes aligned to `align` (a power of two).
    pub fn alloc(&mut self, size: usize, align: usize) -> Option<NonNull<u8>> {
        let (size, align) = round_request(size, align)?;

        let mut previous: *mut Hole = core::ptr::null_mut();
        let mut current = self.head;
        while !current.is_null() {
            // SAFETY: `current` is a live hole header (list invariant).
            let (hole_size, next) = unsafe { ((*current).size, (*current).next) };
            let hole_start = current as usize;
            let fit = hole_start
                .checked_next_multiple_of(align)
                .and_then(|start| Some((start, start.checked_add(size)?)))
                .filter(|&(_, end)| end <= hole_start + hole_size);

            if let Some((alloc_start, alloc_end)) = fit {
                let front = alloc_start - hole_start;
                let back = hole_start + hole_size - alloc_end;

                // The piece after the allocation, if any, becomes a hole.
                let after = if back > 0 {
                    let hole = alloc_end as *mut Hole;
                    // SAFETY: `[alloc_end, alloc_end + back)` lies inside the
                    // current hole, is GRANULE-aligned and at least GRANULE
                    // bytes long.
                    unsafe { hole.write(Hole { size: back, next }) };
                    hole
                } else {
                    next
                };

                if front > 0 {
                    // The piece before the allocation stays in place as a
                    // (smaller) hole.
                    // SAFETY: `current` is still a valid header.
                    unsafe {
                        (*current).size = front;
                        (*current).next = after;
                    }
                } else if previous.is_null() {
                    self.head = after;
                } else {
                    // SAFETY: `previous` is a live hole header.
                    unsafe { (*previous).next = after };
                }

                self.free_bytes -= size;
                return NonNull::new(alloc_start as *mut u8);
            }

            previous = current;
            current = next;
        }
        None
    }

    /// Returns an allocation to the free list.
    ///
    /// # Safety
    ///
    /// `ptr` must have been returned by [`Self::alloc`] on this allocator with
    /// the same `size` and `align`, and must not be used afterwards.
    pub unsafe fn dealloc(&mut self, ptr: NonNull<u8>, size: usize, align: usize) {
        let Some((size, _)) = round_request(size, align) else {
            return;
        };
        // SAFETY: per the contract the block is unused and owned by us.
        unsafe { self.insert_hole(ptr.as_ptr() as usize, size) };
    }

    /// Makes an allocation smaller, where it is. That never fails, because it takes
    /// nothing.
    ///
    /// # Safety
    ///
    /// `ptr` must have been returned by [`Self::alloc`] on this allocator with
    /// `size` and `align`. From now on the block has `new_size` bytes, which are not
    /// more than `size`, and nothing behind them may be used.
    pub unsafe fn shrink(&mut self, ptr: NonNull<u8>, size: usize, align: usize, new_size: usize) {
        let (Some((size, _)), Some((new_size, _))) = (round_request(size, align), round_request(new_size, align)) else {
            return;
        };
        if new_size < size {
            // SAFETY: per the contract the end of the block is unused and owned by us, and
            // both sizes are multiples of GRANULE.
            unsafe { self.insert_hole(ptr.as_ptr() as usize + new_size, size - new_size) };
        }
    }

    /// Inserts a hole in address order and merges it with its neighbours.
    ///
    /// # Safety
    ///
    /// `[start, start + size)` must be unused memory owned by the allocator,
    /// GRANULE-aligned, with `size` a non-zero multiple of GRANULE.
    unsafe fn insert_hole(&mut self, start: usize, size: usize) {
        let mut previous: *mut Hole = core::ptr::null_mut();
        let mut current = self.head;
        while !current.is_null() && (current as usize) < start {
            previous = current;
            // SAFETY: `current` is a live hole header.
            current = unsafe { (*current).next };
        }

        let mut hole = start as *mut Hole;
        // SAFETY: the caller guarantees the memory is ours and large enough
        // for a header.
        unsafe {
            hole.write(Hole {
                size,
                next: current,
            });
        }

        // Merge with the following hole if they touch.
        if !current.is_null() && start + size == current as usize {
            // SAFETY: both headers are live.
            unsafe {
                (*hole).size += (*current).size;
                (*hole).next = (*current).next;
            }
        }

        if previous.is_null() {
            self.head = hole;
        } else {
            // SAFETY: `previous` is a live hole header.
            unsafe {
                if previous as usize + (*previous).size == start {
                    // Merge with the preceding hole.
                    (*previous).size += (*hole).size;
                    (*previous).next = (*hole).next;
                    hole = previous;
                } else {
                    (*previous).next = hole;
                }
            }
        }
        let _ = hole;
        self.free_bytes += size;
    }
}

#[cfg(test)]
mod tests {
    // SAFETY, for every `unsafe` block in these tests: the regions handed to
    // an allocator are parts of an `Arena` that the test owns, that nothing
    // else uses and that outlives the allocator; blocks are read and written
    // only while they are allocated, and given back once, with the size and
    // the alignment they were asked for.
    use super::*;

    /// Owns an aligned arena for a test allocator.
    struct Arena {
        memory: Vec<u128>,
    }

    impl Arena {
        fn new(bytes: usize) -> Self {
            Self {
                memory: vec![0u128; bytes / 16],
            }
        }

        fn range(&mut self) -> (usize, usize) {
            (self.memory.as_mut_ptr() as usize, self.memory.len() * 16)
        }
    }

    fn xorshift(seed: &mut u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    }

    #[test]
    fn empty_allocator_fails_cleanly() {
        let mut list = FreeList::new();
        assert!(list.alloc(1, 1).is_none());
        assert_eq!(list.free_bytes(), 0);
        assert_eq!(list.largest_free(), 0);
    }

    #[test]
    fn rejects_bad_requests() {
        let mut arena = Arena::new(4096);
        let (start, size) = arena.range();
        let mut list = FreeList::new();
        unsafe { list.add_region(start, size) };
        assert!(list.alloc(usize::MAX, 16).is_none());
        assert!(list.alloc(usize::MAX - 4, 16).is_none());
        assert!(list.alloc(16, 3).is_none());
        assert!(list.alloc(1 << 40, 16).is_none());
        assert_eq!(list.free_bytes(), 4096);
    }

    #[test]
    fn region_is_rounded_inward() {
        let mut arena = Arena::new(1024);
        let (start, _) = arena.range();
        let mut list = FreeList::new();
        unsafe { list.add_region(start + 1, 100) };
        // [start+1, start+101) shrinks to [start+16, start+96).
        assert_eq!(list.total_bytes(), 80);
        unsafe { list.add_region(start + 512, 7) };
        assert_eq!(list.total_bytes(), 80);
    }

    #[test]
    fn allocations_are_aligned_and_disjoint() {
        let mut arena = Arena::new(64 * 1024);
        let (start, size) = arena.range();
        let mut list = FreeList::new();
        unsafe { list.add_region(start, size) };

        let mut blocks = Vec::new();
        for (bytes, align) in [(1, 1), (24, 8), (100, 64), (4096, 4096), (17, 32), (3, 256)] {
            let ptr = list.alloc(bytes, align).expect("allocation fits");
            let addr = ptr.as_ptr() as usize;
            assert_eq!(addr % align.max(GRANULE), 0);
            assert!(addr >= start && addr + bytes <= start + size);
            blocks.push((addr, bytes, align));
        }
        for (i, a) in blocks.iter().enumerate() {
            for b in &blocks[i + 1..] {
                assert!(a.0 + a.1 <= b.0 || b.0 + b.1 <= a.0, "blocks overlap");
            }
        }
        for (addr, bytes, align) in blocks {
            unsafe { list.dealloc(NonNull::new(addr as *mut u8).unwrap(), bytes, align) };
        }
        assert_eq!(list.free_bytes(), size);
        assert_eq!(list.hole_count(), 1);
        assert_eq!(list.largest_free(), size);
    }

    #[test]
    fn exhausts_and_recovers() {
        let mut arena = Arena::new(4096);
        let (start, size) = arena.range();
        let mut list = FreeList::new();
        unsafe { list.add_region(start, size) };

        let mut blocks = Vec::new();
        while let Some(ptr) = list.alloc(48, 16) {
            blocks.push(ptr);
        }
        assert_eq!(blocks.len(), 4096 / 48);
        assert!(list.alloc(48, 16).is_none());
        // Free every other block: no merging is possible yet.
        for ptr in blocks.iter().step_by(2) {
            unsafe { list.dealloc(*ptr, 48, 16) };
        }
        assert!(list.alloc(96, 16).is_none() || list.largest_free() >= 96);
        for ptr in blocks.iter().skip(1).step_by(2) {
            unsafe { list.dealloc(*ptr, 48, 16) };
        }
        assert_eq!(list.free_bytes(), size);
        assert_eq!(list.hole_count(), 1);
    }

    #[test]
    fn multiple_regions_merge_only_when_adjacent() {
        let mut arena = Arena::new(8192);
        let (start, _) = arena.range();
        let mut list = FreeList::new();
        unsafe {
            list.add_region(start + 4096, 1024);
            list.add_region(start, 1024);
        }
        assert_eq!(list.hole_count(), 2);
        unsafe { list.add_region(start + 1024, 3072) };
        assert_eq!(list.hole_count(), 1);
        assert_eq!(list.largest_free(), 5120);
        assert!(list.alloc(5120, 16).is_some());
        assert!(list.alloc(16, 16).is_none());
    }

    #[test]
    fn randomized_against_a_model() {
        let mut arena = Arena::new(256 * 1024);
        let (start, size) = arena.range();
        let mut list = FreeList::new();
        unsafe { list.add_region(start, size) };

        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        // (address, size, align, fill byte)
        let mut live: Vec<(usize, usize, usize, u8)> = Vec::new();
        for round in 0..40_000u32 {
            let roll = xorshift(&mut seed) % 100;
            if roll < 55 || live.is_empty() {
                let bytes = (xorshift(&mut seed) % 2000 + 1) as usize;
                let align = 1usize << (xorshift(&mut seed) % 8);
                if let Some(ptr) = list.alloc(bytes, align) {
                    let addr = ptr.as_ptr() as usize;
                    assert_eq!(addr % align, 0);
                    assert!(addr >= start && addr + bytes <= start + size);
                    let fill = (round % 251) as u8;
                    unsafe { core::ptr::write_bytes(ptr.as_ptr(), fill, bytes) };
                    live.push((addr, bytes, align, fill));
                }
            } else if roll < 70 {
                // Smaller, where it is: what it still has stays what it was.
                let index = (xorshift(&mut seed) as usize) % live.len();
                let (addr, bytes, align, _) = live[index];
                let fewer = (xorshift(&mut seed) as usize) % bytes + 1;
                unsafe { list.shrink(NonNull::new(addr as *mut u8).unwrap(), bytes, align, fewer) };
                live[index].1 = fewer;
            } else {
                let index = (xorshift(&mut seed) as usize) % live.len();
                let (addr, bytes, align, fill) = live.swap_remove(index);
                let block = unsafe { core::slice::from_raw_parts(addr as *const u8, bytes) };
                assert!(
                    block.iter().all(|&b| b == fill),
                    "allocation was overwritten by the allocator"
                );
                unsafe { list.dealloc(NonNull::new(addr as *mut u8).unwrap(), bytes, align) };
            }
            let used: usize = live
                .iter()
                .map(|b| b.1.next_multiple_of(GRANULE))
                .sum();
            assert_eq!(list.free_bytes(), size - used);
        }
        for (addr, bytes, align, fill) in live.drain(..) {
            let block = unsafe { core::slice::from_raw_parts(addr as *const u8, bytes) };
            assert!(block.iter().all(|&b| b == fill));
            unsafe { list.dealloc(NonNull::new(addr as *mut u8).unwrap(), bytes, align) };
        }
        assert_eq!(list.free_bytes(), size);
        assert_eq!(list.hole_count(), 1);
    }
}
