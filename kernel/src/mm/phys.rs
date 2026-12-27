//! Physical memory manager: hands out 4 KiB page frames.
//!
//! Only memory the firmware reported as conventional (free) RAM is managed.
//! The bookkeeping is a bitmap with one bit per frame, stored in the first
//! free region large enough to hold it. Frames below 1 MiB are never handed
//! out: that area holds legacy firmware data, and keeping frame 0 unused
//! makes a zero address always mean "no frame".

use core::fmt;

use duffos_kcore::bitmap::{self, FrameBitmap};

use super::memmap::{PAGE_SIZE, PhysicalMemoryMap, RegionKind};
use crate::sync::SpinLock;

/// Frames below this address are never allocated.
const LOW_MEMORY_LIMIT: u64 = 0x10_0000;

static ALLOCATOR: SpinLock<Option<FrameBitmap<'static>>> = SpinLock::new("frame-allocator", None);

/// Why the frame allocator could not be started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PmmError {
    /// The memory map contains no usable RAM above 1 MiB.
    NoUsableMemory,
    /// No free region is large enough to hold the bitmap.
    NoRoomForBitmap,
    /// The allocator was already started.
    AlreadyInitialized,
}

impl fmt::Display for PmmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PmmError::NoUsableMemory => "no usable RAM above 1 MiB",
            PmmError::NoRoomForBitmap => "no free region can hold the frame bitmap",
            PmmError::AlreadyInitialized => "already initialized",
        })
    }
}

/// Facts about the allocator, for the boot log.
#[derive(Debug, Clone, Copy)]
pub struct PmmReport {
    /// Frames free after initialization.
    pub free_frames: usize,
    /// Physical address of the bitmap.
    pub bitmap_address: u64,
    /// Size of the bitmap in bytes.
    pub bitmap_bytes: usize,
}

/// Start and end of the allocatable part of a usable region.
fn allocatable_range(start: u64, end: u64) -> Option<(u64, u64)> {
    let start = start.max(LOW_MEMORY_LIMIT);
    (start < end).then_some((start, end))
}

/// Builds the frame bitmap from the firmware memory map. Of the memory that is free only the first `most`
/// bytes are taken, whole pages of them; the rest belongs to nobody. That is all of it but in a test.
pub fn init(map: &PhysicalMemoryMap, most: u64) -> Result<PmmReport, PmmError> {
    let mut allocator = ALLOCATOR.lock();
    if allocator.is_some() {
        return Err(PmmError::AlreadyInitialized);
    }

    let usable = || {
        let all = map
            .regions()
            .iter()
            .filter(|region| region.kind == RegionKind::Usable)
            .filter_map(|region| allocatable_range(region.start, region.end()));
        bitmap::first_of(all, most / PAGE_SIZE * PAGE_SIZE)
    };
    let top = usable().map(|(_, end)| end).max().ok_or(PmmError::NoUsableMemory)?;
    let frames = (top / PAGE_SIZE) as usize;
    let words = FrameBitmap::words_for(frames);
    let bitmap_bytes = words * 8;
    let bitmap_pages = (bitmap_bytes as u64).div_ceil(PAGE_SIZE);

    let bitmap_address = usable()
        .find(|&(start, end)| end - start >= bitmap_pages * PAGE_SIZE)
        .map(|(start, _)| start)
        .ok_or(PmmError::NoRoomForBitmap)?;

    // SAFETY: the range is free conventional RAM according to the firmware,
    // it is identity mapped (UEFI guarantees this for all memory in the map,
    // and the kernel's own page tables keep it), it is page aligned and thus
    // aligned for u64, and it is marked as used below so nothing else will
    // ever get it.
    let storage = unsafe { core::slice::from_raw_parts_mut(bitmap_address as *mut u64, words) };
    let mut bitmap = FrameBitmap::new(storage, frames);
    for (start, end) in usable() {
        bitmap.mark_free((start / PAGE_SIZE) as usize, ((end - start) / PAGE_SIZE) as usize);
    }
    bitmap.mark_used((bitmap_address / PAGE_SIZE) as usize, bitmap_pages as usize);

    let report = PmmReport {
        free_frames: bitmap.free_count(),
        bitmap_address,
        bitmap_bytes,
    };
    *allocator = Some(bitmap);
    Ok(report)
}

/// Allocates one frame and returns its physical address. The contents are
/// undefined.
pub fn alloc_frame() -> Option<u64> {
    let frame = ALLOCATOR.lock().as_mut()?.alloc()?;
    Some(frame as u64 * PAGE_SIZE)
}

/// Allocates one frame filled with zeros.
pub fn alloc_zeroed_frame() -> Option<u64> {
    alloc_zeroed_frame_beyond(0)
}

/// Allocates one frame filled with zeros, if more than `kept` are free. The look
/// and the taking are one step: several processors may ask at the same time, and
/// if each of them looked first, all would find the same last one free.
pub fn alloc_zeroed_frame_beyond(kept: usize) -> Option<u64> {
    let frame = {
        let mut allocator = ALLOCATOR.lock();
        let bitmap = allocator.as_mut()?;
        if bitmap.free_count() <= kept {
            return None;
        }
        bitmap.alloc()?
    };
    let address = frame as u64 * PAGE_SIZE;
    // SAFETY: the frame was just allocated, so nothing else references it,
    // and all RAM is identity mapped.
    unsafe { core::ptr::write_bytes(address as *mut u8, 0, PAGE_SIZE as usize) };
    Some(address)
}

/// Allocates a frame filled with zeros whose number is even, if more than `kept` are
/// free, or with `pair` two of them, the second right after the first. For the tables
/// that CR3 leads to: see [`super::split`].
pub fn alloc_zeroed_even_beyond(kept: usize, pair: bool) -> Option<u64> {
    let frames = if pair { 2 } else { 1 };
    let frame = {
        let mut allocator = ALLOCATOR.lock();
        let bitmap = allocator.as_mut()?;
        if bitmap.free_count() < kept.saturating_add(frames) {
            return None;
        }
        bitmap.alloc_even(pair)?
    };
    let address = frame as u64 * PAGE_SIZE;
    // SAFETY: as above.
    unsafe { core::ptr::write_bytes(address as *mut u8, 0, frames * PAGE_SIZE as usize) };
    Some(address)
}

/// Allocates `count` physically contiguous frames that lie entirely below
/// `below`, aligned to `align_frames` frames. Used for DMA buffers.
pub fn alloc_contiguous(count: usize, align_frames: usize, below: u64) -> Option<u64> {
    let limit = (below / PAGE_SIZE).min(usize::MAX as u64) as usize;
    let frame = ALLOCATOR
        .lock()
        .as_mut()?
        .alloc_run(count, align_frames, limit)?;
    Some(frame as u64 * PAGE_SIZE)
}

/// Returns `count` frames starting at `address` to the allocator.
///
/// Invalid or double frees are ignored and reported by the return value.
pub fn free_frames(address: u64, count: usize) -> bool {
    if !address.is_multiple_of(PAGE_SIZE) {
        return false;
    }
    match ALLOCATOR.lock().as_mut() {
        Some(bitmap) => bitmap.free((address / PAGE_SIZE) as usize, count).is_ok(),
        None => false,
    }
}

/// Returns `(free, tracked)` frame counts.
pub fn frame_counts() -> (usize, usize) {
    match ALLOCATOR.lock().as_ref() {
        Some(bitmap) => (bitmap.free_count(), bitmap.frame_count()),
        None => (0, 0),
    }
}
