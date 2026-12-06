//! Kernel stacks for tasks.
//!
//! Every stack is carved out of the stack region and sits directly above an
//! unmapped guard page. Running off the end of a stack therefore faults
//! instead of silently corrupting whatever lies below.

use core::sync::atomic::{AtomicU64, Ordering};

use super::memmap::PAGE_SIZE;
use super::paging::{self, MapError};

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
        paging::unmap_kernel_pages(self.bottom, ((self.top - self.bottom) / PAGE_SIZE) as usize);
    }
}

/// Next unused address in the stack region. Address space is never reused,
/// which keeps stale pointers into old stacks faulting.
static NEXT_SLOT: AtomicU64 = AtomicU64::new(paging::STACKS_BASE);

/// Allocates a stack of `pages` pages with a guard page below it.
pub fn allocate(pages: usize) -> Result<KernelStack, MapError> {
    let bytes = pages as u64 * PAGE_SIZE;
    let slot = NEXT_SLOT.fetch_add(bytes + PAGE_SIZE, Ordering::Relaxed);
    let bottom = slot + PAGE_SIZE;
    paging::map_kernel_pages(bottom, pages)?;
    Ok(KernelStack {
        bottom,
        top: bottom + bytes,
    })
}

/// Returns whether `address` is an unmapped address inside the stack region,
/// i.e. a guard page or a stack that no longer exists.
pub fn is_guard_address(address: u64) -> bool {
    address >= paging::STACKS_BASE
        && address < NEXT_SLOT.load(Ordering::Relaxed)
        && paging::translate(address).is_none()
}
