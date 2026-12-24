//! A little memory for the kernel's small requests, for when there is no more to be had.
//!
//! Nearly everything in the kernel needs something small now and then: a line of text, a
//! message to the desktop, the record of a program. All of that is written as if it always got
//! it, because there is nothing sensible that each of those places could do if it did not.
//! Whoever wants something larger, or as much as somebody else has said, has to ask whether
//! it is there, and to go without if it is not (`room.rs`). So the small ones have to be
//! looked after here.
//!
//! When the heap ([`super::heap`]) needs to grow and there is no memory to grow with, a small
//! request is met from the cushion: [`BYTES`] that are kept for that and lie in a place of
//! their own. That lasts until the memory keeper ([`super::keeper`]) has made room, which is a
//! moment. It fills the cushion again as well. What was taken from it may stay for long, so
//! it is filled by adding memory, not by waiting for what comes back.
//!
//! The memory of the cushion is part of what the programs cannot have ([`super::user`]), so
//! they have as much as they would have without it.

use core::alloc::Layout;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use duffos_kcore::heap::FreeList;

use super::memmap::PAGE_SIZE;
use super::{heap, keeper, paging};
use crate::sync::SpinLock;

/// The largest request that is met from the cushion. The record of a program is among
/// those, with its table of threads.
pub const MOST_BYTES: usize = 8 * 1024;
/// How much is to be free in the cushion.
pub const BYTES: usize = 1024 * 1024;
/// What only the memory keeper gets, or it might not be able to say what it does.
const FOR_THE_KEEPER: usize = 32 * 1024;
/// The addresses of the cushion are the ones after those of the heap, and there are so many.
const BASE: u64 = paging::HEAP_BASE + heap::MAX_BYTES;
const REGION_BYTES: u64 = 1024 * 1024 * 1024;

static CUSHION: SpinLock<FreeList> = SpinLock::new("heap-cushion", FreeList::new());
/// How many bytes of the region have memory. Only [`fill`] changes it.
static MAPPED: AtomicU64 = AtomicU64::new(0);
/// A small request has found no place, although as much was free: what is free lies in pieces that
/// are too small.
static IN_PIECES: AtomicBool = AtomicBool::new(false);

/// How many bytes are free in the cushion.
pub fn free_bytes() -> usize {
    CUSHION.lock().free_bytes()
}

/// Whether so much was taken from the cushion that it has to be filled again, or what is left is of
/// no use.
pub fn is_low() -> bool {
    free_bytes() < BYTES / 2 || IN_PIECES.load(Ordering::Relaxed)
}

/// Adds what is missing in the cushion, but `most` pages at the most. Returns how many pages were
/// added. For one caller at a time: the start of the system, and from then on the memory
/// keeper.
pub fn fill(most: usize) -> usize {
    let mapped = MAPPED.load(Ordering::Relaxed);
    // One piece that has room for any request, if that is what was missing.
    let at_least = if IN_PIECES.swap(false, Ordering::Relaxed) { 2 * MOST_BYTES } else { 0 };
    let missing = BYTES.saturating_sub(free_bytes()).max(at_least).div_ceil(PAGE_SIZE as usize);
    let room = ((REGION_BYTES - mapped) / PAGE_SIZE) as usize;
    let pages = missing.min(most).min(room);
    let start = BASE + mapped;
    if pages == 0 || paging::map_kernel_pages(start, pages).is_err() {
        return 0;
    }
    let bytes = pages as u64 * PAGE_SIZE;
    MAPPED.store(mapped + bytes, Ordering::Relaxed);
    // SAFETY: the pages were just mapped to fresh frames, at addresses behind all that were
    // mapped before.
    unsafe { CUSHION.lock().add_region(start as usize, bytes as usize) };
    pages
}

/// Whether `address` is that of something that was taken from the cushion.
pub(super) fn is_in(address: usize) -> bool {
    (BASE..BASE + REGION_BYTES).contains(&(address as u64))
}

/// Meets a small request. `None` if it is not small, or if nothing is left for it.
pub(super) fn take(layout: Layout) -> Option<NonNull<u8>> {
    if layout.size() > MOST_BYTES {
        return None;
    }
    let kept = if keeper::is_running_here() { 0 } else { FOR_THE_KEEPER };
    let mut cushion = CUSHION.lock();
    if cushion.free_bytes() < kept + layout.size() {
        return None;
    }
    let block = cushion.alloc(layout.size(), layout.align());
    if block.is_none() {
        IN_PIECES.store(true, Ordering::Relaxed);
    }
    block
}

/// Takes back what [`take`] has handed out.
///
/// # Safety
///
/// `block` came from [`take`] with the same layout, and nobody uses it any more.
pub(super) unsafe fn give_back(block: NonNull<u8>, layout: Layout) {
    // SAFETY: as the caller has made sure.
    unsafe { CUSHION.lock().dealloc(block, layout.size(), layout.align()) };
}

/// Makes something smaller that [`take`] has handed out.
///
/// # Safety
///
/// `block` came from [`take`] with the same layout. From now on it has `new_size` bytes, which
/// are not more, and nobody uses what is behind them.
pub(super) unsafe fn shrink(block: NonNull<u8>, layout: Layout, new_size: usize) {
    // SAFETY: as the caller has made sure.
    unsafe { CUSHION.lock().shrink(block, layout.size(), layout.align(), new_size) };
}
