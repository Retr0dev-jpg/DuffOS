//! Large pieces of the kernel's memory, each with pages of its own.
//!
//! The heap ([`super::heap`]) keeps what it has grown by: somewhere in it there is always
//! something small that stays. That is no harm for small things. But the pixels of a
//! window are some megabytes, and so is a file that a program writes in one go, and what
//! was needed once for a moment would be gone for the rest of the day. So whatever has
//! [`LEAST_BYTES`] or more gets pages of its own here, and with the piece the pages
//! go back, to whoever needs them next, a program for instance.
//!
//! Behind each piece is a page with nothing in it: whoever writes past the end of its piece
//! is stopped there, and does not spoil the next one.
//!
//! The addresses are kept in a [`RangeList`], which needs no memory. As many pieces as it has
//! places for are more than there is a use for; one more than that is the heap's again.
//!
//! # Where a spin lock is held
//!
//! Before a page goes to somebody else, every processor has to forget it ([`super::tlb`]), and
//! nobody asks for that with a spin lock held. A piece that is given back in such a place
//! waits: it is hung into a list that is kept in the pieces themselves. Whoever comes next
//! without a lock takes the pages away. Nor does anybody get a new piece with a spin
//! lock held: to clear its pages takes too long for that.

use core::alloc::Layout;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

use duffos_kcore::ranges::RangeList;

use super::memmap::PAGE_SIZE;
use super::paging;
use crate::arch::cpu::IrqGuard;
use crate::sync::{self, SpinLock};

/// Requests of so many bytes and more get pages of their own.
pub const LEAST_BYTES: usize = 64 * 1024;
/// Size of the region, in pages: 16 TiB.
const REGION_PAGES: u64 = (16 << 40) / PAGE_SIZE;
/// First address behind the region.
const REGION_END: u64 = paging::LARGE_BASE + REGION_PAGES * PAGE_SIZE;
/// Most pieces that can be there at the same time, and one.
const PLACES: usize = 1024;

/// Which pages of the region are free, by their numbers in it.
static ADDRESSES: SpinLock<RangeList<PLACES>> = SpinLock::new("large-pieces", RangeList::new(0, REGION_PAGES));
/// How many pages all pieces have together.
static PAGES: AtomicUsize = AtomicUsize::new(0);
/// The first of the pieces that nobody uses any more and that still have their pages.
static WAITING: AtomicPtr<Waiting> = AtomicPtr::new(core::ptr::null_mut());

/// What stands at the beginning of a piece that waits for its pages to be taken away.
struct Waiting {
    next: *mut Waiting,
    pages: Pages,
}

/// Pages that are to be taken away.
#[derive(Clone, Copy)]
struct Pages {
    count: usize,
    /// They are the end of a piece that goes on being used. The first of the addresses stays
    /// taken then: it is the empty page behind the piece from now on.
    are_an_end: bool,
}

/// Whether the caller holds no spin lock.
fn may_wait_for_processors() -> bool {
    let _irq = IrqGuard::new();
    sync::spin_locks_held() == 0
}

/// Whether `address` is that of a piece.
pub fn is_large(address: usize) -> bool {
    (paging::LARGE_BASE..REGION_END).contains(&(address as u64))
}

fn address_of(place: u64) -> u64 {
    paging::LARGE_BASE + place * PAGE_SIZE
}

/// A piece for `layout`, filled with zeros. `None` if there is no memory for it, or if it is
/// one that the heap has to see to.
pub fn allocate(layout: Layout) -> Option<NonNull<u8>> {
    if layout.size() < LEAST_BYTES || layout.align() as u64 > PAGE_SIZE || !may_wait_for_processors() {
        return None;
    }
    // What waits may be just what is missing.
    unmap_waiting();
    let pages = layout.size().div_ceil(PAGE_SIZE as usize);
    let length = pages as u64 + 1;
    let place = ADDRESSES.lock().take(length)?;
    let start = address_of(place);
    if paging::map_kernel_pages(start, pages).is_err() {
        ADDRESSES.lock().give_back(place, length);
        return None;
    }
    PAGES.fetch_add(pages, Ordering::Relaxed);
    NonNull::new(start as *mut u8)
}

/// Takes a piece back.
///
/// # Safety
///
/// `piece` came from [`allocate`], for a layout of `bytes`, and nobody uses it any more.
pub unsafe fn free(piece: NonNull<u8>, bytes: usize) {
    let count = bytes.div_ceil(PAGE_SIZE as usize);
    // SAFETY: the piece is nobody's any more, as the caller has made sure.
    unsafe { take_away(piece, Pages { count, are_an_end: false }) };
}

/// Makes a piece smaller, where it is. It may become as small as one likes.
///
/// # Safety
///
/// `piece` came from [`allocate`] and has `bytes` bytes. From now on it has `new_bytes`, which
/// are not more, and nobody uses what is behind them.
pub unsafe fn shrink(piece: NonNull<u8>, bytes: usize, new_bytes: usize) {
    let [old, new] = [bytes, new_bytes].map(|bytes| bytes.div_ceil(PAGE_SIZE as usize));
    if new < old {
        // SAFETY: the pages behind the new end belong to the piece, and nobody uses them, as
        // the caller has made sure.
        unsafe { take_away(piece.add(new * PAGE_SIZE as usize), Pages { count: old - new, are_an_end: true }) };
    }
}

/// Takes pages away, at once or as soon as somebody can.
///
/// # Safety
///
/// The pages from `start` on are there, belong to one piece, and nobody uses them any more.
unsafe fn take_away(start: NonNull<u8>, pages: Pages) {
    if may_wait_for_processors() {
        // SAFETY: as the caller has made sure.
        unsafe { release(start.as_ptr() as u64, pages) };
        unmap_waiting();
        return;
    }
    let waiting = start.as_ptr().cast::<Waiting>();
    let mut next = WAITING.load(Ordering::Relaxed);
    loop {
        // SAFETY: there is a whole page at this address, it is nobody's any more, and it is
        // in no list yet.
        unsafe { waiting.write(Waiting { next, pages }) };
        match WAITING.compare_exchange_weak(next, waiting, Ordering::Release, Ordering::Relaxed) {
            Ok(_) => return,
            Err(now) => next = now,
        }
    }
}

/// Takes pages away, and then their addresses are free for others.
///
/// # Safety
///
/// The pages from `start` on are there, and nobody uses them any more. No spin lock is held.
unsafe fn release(start: u64, pages: Pages) {
    paging::unmap_kernel_pages(start, pages.count);
    PAGES.fetch_sub(pages.count, Ordering::Relaxed);
    let (place, count) = ((start - paging::LARGE_BASE) / PAGE_SIZE, pages.count as u64);
    let mut addresses = ADDRESSES.lock();
    if pages.are_an_end {
        addresses.give_back_end(place + 1, count);
    } else {
        // A piece has as many addresses as it has pages, and the empty page behind it.
        addresses.give_back(place, count + 1);
    }
}

/// Whether there are pieces that wait for their pages to be taken away.
pub fn is_any_waiting() -> bool {
    !WAITING.load(Ordering::Relaxed).is_null()
}

/// Takes the pages of the pieces away that wait for it. Returns how many pages those were. No spin
/// lock may be held.
pub fn unmap_waiting() -> usize {
    if !is_any_waiting() {
        return 0;
    }
    let mut taken = 0;
    // All of them at once. What is hung into the list from now on begins a new one.
    let mut next = WAITING.swap(core::ptr::null_mut(), Ordering::Acquire);
    while let Some(piece) = NonNull::new(next) {
        // SAFETY: the list holds pieces that nobody uses and that have their pages still, and
        // it is this function's alone now. The record is read before its page goes.
        unsafe {
            let waiting = piece.read();
            next = waiting.next;
            taken += waiting.pages.count;
            release(piece.as_ptr() as u64, waiting.pages);
        }
    }
    taken
}

/// Returns how many pieces there are, and how many bytes they have together.
pub fn usage() -> (usize, u64) {
    let pieces = ADDRESSES.lock().out();
    (pieces, PAGES.load(Ordering::Relaxed) as u64 * PAGE_SIZE)
}

/// Shows that a piece has the memory it says, that nothing is behind it, also when it was made
/// smaller, and that all of it comes back, also from a place where a spin lock is held. For the
/// start of the system, while nobody else has pieces that come and go.
pub fn self_test() -> Result<(), &'static str> {
    static LOCK: SpinLock<()> = SpinLock::new("large-pieces test", ());
    const BYTES: usize = 3 * LEAST_BYTES + 1;
    const FEWER_BYTES: usize = LEAST_BYTES + 1;
    let layout = Layout::from_size_align(BYTES, 16).map_err(|_| "the test asks for something that cannot be")?;
    // The first one makes page tables, which stay.
    for round in 0..2 {
        // Whether what `f` gives back is taken away when it should be: at once, or in the second
        // round, where `f` runs with a lock held, afterwards.
        let is_in_time = |f: &dyn Fn()| {
            let held = (round == 1).then(|| LOCK.lock());
            f();
            drop(held);
            let waits = is_any_waiting();
            unmap_waiting();
            waits == (round == 1)
        };
        let (frames_before, _) = super::phys::frame_counts();
        let (pieces_before, bytes_before) = usage();
        let piece = allocate(layout).ok_or("there is no memory for a large piece")?;
        let words = piece.as_ptr().cast::<u64>();
        // SAFETY: the piece has so many words, and it is this function's.
        let is_empty = unsafe { (0..BYTES / size_of::<u64>()).all(|index| words.add(index).read() == 0) };
        let length = |bytes: usize| bytes.next_multiple_of(PAGE_SIZE as usize) as u64;
        let ends_behind = |bytes: usize| {
            let end = piece.as_ptr() as u64 + length(bytes);
            paging::translate(end).is_none()
                && paging::translate(end - 1).is_some()
                && usage() == (pieces_before + 1, bytes_before + length(bytes))
        };
        let has_end = ends_behind(BYTES);
        // SAFETY: the piece has as many bytes, and nobody uses its end.
        let mut in_time = is_in_time(&|| unsafe { shrink(piece, BYTES, FEWER_BYTES) });
        let has_new_end = ends_behind(FEWER_BYTES);
        // SAFETY: it has as many bytes now, and is not used after this.
        in_time &= is_in_time(&|| unsafe { free(piece, FEWER_BYTES) });
        if !is_empty {
            return Err("a large piece holds something already when it is new");
        }
        if !has_end {
            return Err("a large piece has not the pages that it should have");
        }
        if !has_new_end {
            return Err("a large piece that was made smaller has not the pages that it should have");
        }
        if !in_time {
            return Err("a large piece is not taken away when it should be");
        }
        if paging::translate(piece.as_ptr() as u64).is_some()
            || usage() != (pieces_before, bytes_before)
            || round == 1 && super::phys::frame_counts().0 != frames_before
        {
            return Err("a large piece does not come back");
        }
    }
    Ok(())
}
