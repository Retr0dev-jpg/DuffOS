//! Memory straight from the system, in whole pages. A program rarely comes
//! here: `Box`, `Vec` and `String` get their memory from the allocator of
//! the SDK, which asks here when it runs out.

use core::ptr::NonNull;

pub use duffos_abi::MemoryInfo;
use duffos_abi::{Error, call};

use crate::sys;

/// Size of a page.
pub const PAGE_BYTES: usize = duffos_abi::layout::PAGE_SIZE as usize;

/// `bytes` rounded up to whole pages; `None` if that is more than an
/// address can count.
pub const fn whole_pages(bytes: usize) -> Option<usize> {
    bytes.checked_next_multiple_of(PAGE_BYTES)
}

/// Asks the system for memory, filled with zeros. What comes back begins
/// at a page and is `bytes` rounded up to whole pages long. The system
/// refuses with [`Error::NoMemory`] what would take the program over the
/// most it may have ([`info`]).
pub fn map(bytes: usize) -> Result<NonNull<u8>, Error> {
    let address = sys::ask_plain(call::MEMORY_MAP, [bytes as u64, 0, 0, 0, 0, 0])?;
    NonNull::new(address as *mut u8).ok_or(Error::NoMemory)
}

/// Gives memory back that [`map`] handed out: the whole block, named by
/// its address and the size it was asked with.
///
/// # Safety
///
/// Nothing uses the memory any more.
pub unsafe fn unmap(address: NonNull<u8>, bytes: usize) -> Result<(), Error> {
    sys::ask_plain(call::MEMORY_UNMAP, [address.as_ptr() as u64, bytes as u64, 0, 0, 0, 0]).map(|_| ())
}

/// How much memory the program has, and the most it may have.
pub fn info() -> MemoryInfo {
    let mut info = MemoryInfo::default();
    // SAFETY: the kernel writes one `MemoryInfo` to the address, which is
    // that of a `MemoryInfo` of this function.
    let _ = unsafe { sys::ask(call::MEMORY_INFO, [(&raw mut info) as u64, 0, 0, 0, 0, 0]) };
    info
}
