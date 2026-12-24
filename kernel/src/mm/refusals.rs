//! Test builds only: requests of the kernel for memory that find none, although there is some.
//!
//! That memory runs out happens seldom, and at places that nobody chooses. Here it happens as
//! often as a test wants, everywhere in the kernel, while the system is used as always. What
//! is asked for here then goes the same ways as if it were true: something large is refused,
//! something small is met from the cushion ([`super::cushion`]), and when that is empty,
//! whoever wants it waits for the memory keeper. No way may end in a panic.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use super::cushion;

/// How many of a thousand requests are refused.
static PER_MILLE: AtomicU32 = AtomicU32::new(0);
/// How many are met before that begins.
static LEFT: AtomicU64 = AtomicU64::new(0);
/// How many requests there were since.
static SEEN: AtomicU64 = AtomicU64::new(0);
/// How many small ones and how many larger ones found no memory in the usual place.
static REFUSED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// From the request after the next `first` on, refuses `per_mille` of a thousand, which can be all.
/// Returns how many small ones and how many larger ones were refused since the last time.
pub fn begin(per_mille: u32, first: u64) -> [u32; 2] {
    PER_MILLE.store(0, Ordering::SeqCst);
    LEFT.store(first, Ordering::SeqCst);
    let refused = [0, 1].map(|kind: usize| REFUSED[kind].swap(0, Ordering::SeqCst));
    PER_MILLE.store(per_mille, Ordering::SeqCst);
    refused
}

/// Whether a request for `bytes` is to be refused.
pub(super) fn is_refused(bytes: usize) -> bool {
    let per_mille = PER_MILLE.load(Ordering::Relaxed);
    if per_mille == 0 || LEFT.try_update(Ordering::Relaxed, Ordering::Relaxed, |left| left.checked_sub(1)).is_ok() {
        return false;
    }
    // Numbers that look like chance and are the same ones in every run.
    let number = SEEN.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let chance = (number ^ number >> 29).wrapping_mul(0xBF58_476D_1CE4_E5B9) >> 32;
    let is_refused = (chance * 1000) >> 32 < u64::from(per_mille);
    if is_refused {
        REFUSED[usize::from(bytes > cushion::MOST_BYTES)].fetch_add(1, Ordering::Relaxed);
    }
    is_refused
}
