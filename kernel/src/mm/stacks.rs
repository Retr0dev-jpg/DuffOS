//! Kernel stacks for tasks.
//!
//! Every stack is carved out of the stack region and sits directly above an
//! unmapped guard page. Running off the end of a stack therefore faults
//! instead of silently corrupting whatever lies below.
//!
//! The place of a stack that was freed is used again for the next stack of
//! the same size. Programs are tasks, and they come and go all day: places
//! that were never used again would leave a page table behind for every few
//! starts, and the memory of the machine would slowly drain away. What is
//! given up for it: a stale pointer into a stack that is gone may hit the
//! stack of another task instead of faulting.

use core::sync::atomic::{AtomicU64, Ordering};

use super::memmap::PAGE_SIZE;
use super::paging::{self, MapError};
use crate::sync::SpinLock;

/// A mapped kernel stack: `[bottom, top)`.
#[derive(Debug, Clone, Copy)]
pub struct KernelStack {
    pub bottom: u64,
    pub top: u64,
}

impl KernelStack {
    /// Unmaps the stack and frees its memory. The caller must not be running
    /// on it.
    pub fn free(self) {
        let pages = ((self.top - self.bottom) / PAGE_SIZE) as usize;
        paging::unmap_kernel_pages(self.bottom, pages);
        let mut free = FREE_PLACES.lock();
        // If the list is full the place is not used again, which costs
        // nothing but address space.
        if let Some(slot) = free.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some((self.bottom, pages));
        }
    }
}

/// Next unused address in the stack region.
static NEXT_SLOT: AtomicU64 = AtomicU64::new(paging::STACKS_BASE);

/// Places of stacks that were freed: the address of the lowest page and the
/// number of pages. As many as there can be tasks.
static FREE_PLACES: SpinLock<[Option<(u64, usize)>; crate::task::MAX_TASKS]> =
    SpinLock::new("stack-places", [None; crate::task::MAX_TASKS]);

/// Allocates a stack of `pages` pages with a guard page below it.
pub fn allocate(pages: usize) -> Result<KernelStack, MapError> {
    let bytes = pages as u64 * PAGE_SIZE;
    let reused = {
        let mut free = FREE_PLACES.lock();
        free.iter_mut()
            .find(|slot| slot.is_some_and(|(_, size)| size == pages))
            .and_then(Option::take)
            .map(|(bottom, _)| bottom)
    };
    let bottom = match reused {
        Some(bottom) => bottom,
        None => NEXT_SLOT.fetch_add(bytes + PAGE_SIZE, Ordering::Relaxed) + PAGE_SIZE,
    };
    let stack = KernelStack {
        bottom,
        top: bottom + bytes,
    };
    if let Err(error) = paging::map_kernel_pages(bottom, pages) {
        // Nothing is mapped; the place can serve the next attempt.
        let mut free = FREE_PLACES.lock();
        if let Some(slot) = free.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some((bottom, pages));
        }
        return Err(error);
    }
    Ok(stack)
}

/// Returns whether `address` is an unmapped address inside the stack region,
/// i.e. a guard page or a stack that no longer exists.
pub fn is_guard_address(address: u64) -> bool {
    address >= paging::STACKS_BASE
        && address < NEXT_SLOT.load(Ordering::Relaxed)
        && paging::translate(address).is_none()
}
