//! Pages that several programs have and none can change: the code and the constants of a
//! program that runs more than once.
//!
//! Their frames belong to no address space. Each that maps them has a hold on all of
//! them, a [`Shared`] in an [`Arc`], and with the last hold they are free again, whichever
//! program that was, on whichever processor, and however it came to its end. So nothing
//! is kept that nobody uses, and there is nothing to be looked through when memory runs out.
//!
//! What is in them is put there while there is one hold on them. From then on nobody writes there,
//! the kernel included: a [`Shared`] that others may have cannot be filled, and an address space
//! has no way to a page of one but for reading ([`super::user`]).
//!
//! # What is shared counts once
//!
//! The memory of all programs together is to be what they take of the computer. So these pages are
//! counted for one of those that have them, which is the first one, and the others are said to
//! have what each of them costs. When that one is over, they are counted for whichever of the rest is
//! asked next how much it has.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use super::memmap::PAGE_SIZE;
use super::phys;
use super::user::{UserMapError, wait_for_user_frame};

const PAGE_BYTES: usize = PAGE_SIZE as usize;
/// What [`Shared::counted_for`] says when that is none. No address space has this number.
const NOBODY: u64 = 0;

/// Pages for several programs, in the order in which they were asked for.
pub struct Shared {
    frames: Vec<u64>,
    /// The serial number of the address space that they are counted for.
    counted_for: AtomicU64,
}

impl Shared {
    /// So many pages, filled with zeros, out of the memory that programs may have.
    pub fn new(pages: usize) -> Result<Self, UserMapError> {
        let mut frames = Vec::new();
        frames.try_reserve_exact(pages).map_err(|_| UserMapError::OutOfMemory)?;
        let mut shared = Self { frames, counted_for: AtomicU64::new(NOBODY) };
        for _ in 0..pages {
            shared.frames.push(wait_for_user_frame().ok_or(UserMapError::OutOfMemory)?);
        }
        Ok(shared)
    }

    pub fn pages(&self) -> usize {
        self.frames.len()
    }

    /// The frame of a page.
    pub(super) fn frame(&self, page: usize) -> Option<u64> {
        self.frames.get(page).copied()
    }

    /// Cuts `length` bytes from `offset` on into pieces that lie in one frame each: the address of
    /// a piece, and which of the bytes it is.
    fn pieces(&self, offset: usize, length: usize) -> impl Iterator<Item = (u64, core::ops::Range<usize>)> {
        let mut done = 0;
        core::iter::from_fn(move || {
            let at = offset + done;
            let piece = (PAGE_BYTES - at % PAGE_BYTES).min(length - done);
            let bytes = done..done + piece;
            done += piece;
            (piece != 0).then(|| (self.frames[at / PAGE_BYTES] + (at % PAGE_BYTES) as u64, bytes))
        })
    }

    /// Puts `data` into the pages, `offset` bytes from the beginning of the first one.
    pub fn fill(&mut self, offset: usize, data: &[u8]) {
        for (place, bytes) in self.pieces(offset, data.len()) {
            // SAFETY: the piece lies in a frame that was taken above and that no address space has
            // yet, since that takes an `Arc` and here is the only hold. All RAM is identity mapped.
            unsafe { core::ptr::copy_nonoverlapping(data[bytes.clone()].as_ptr(), place as *mut u8, bytes.len()) };
        }
    }

    /// Whether that is what is there.
    pub fn holds(&self, offset: usize, data: &[u8]) -> bool {
        self.pieces(offset, data.len()).all(|(place, bytes)| {
            // SAFETY: as above, and nobody writes there while there is a second hold on the pages.
            let found = unsafe { core::slice::from_raw_parts(place as *const u8, bytes.len()) };
            found == &data[bytes]
        })
    }

    /// Whether the pages are counted for the address space with the number `serial`. If they are for
    /// nobody, they are for this one from now on.
    pub(super) fn counts_for(&self, serial: u64) -> bool {
        let before = self.counted_for.compare_exchange(NOBODY, serial, Ordering::Relaxed, Ordering::Relaxed);
        before.is_ok() || before == Err(serial)
    }

    /// The address space with that number goes away.
    pub(super) fn leave(&self, serial: u64) {
        let _ = self.counted_for.compare_exchange(serial, NOBODY, Ordering::Relaxed, Ordering::Relaxed);
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        for &frame in &self.frames {
            phys::free_frames(frame, 1);
        }
    }
}
