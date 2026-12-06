//! Access to memory-mapped device registers.

use core::ptr::{read_volatile, write_volatile};

use super::paging::{self, MapError};

/// A block of device registers mapped into the kernel's address space.
///
/// Every access is bounds-checked and volatile. The mapping is never removed:
/// DuffOS does not unload drivers.
#[derive(Clone)]
pub struct MmioRegion {
    base: u64,
    len: usize,
}

impl MmioRegion {
    /// Maps the registers at the physical address `phys`.
    ///
    /// # Safety
    ///
    /// `[phys, phys + len)` must be the register block of a device that the
    /// caller drives, for example as described by one of its PCI BARs. Reads
    /// and writes of device registers have side effects that the compiler
    /// knows nothing about; the caller is responsible for what they do.
    pub unsafe fn map(phys: u64, len: usize) -> Result<Self, MapError> {
        let base = paging::map_mmio(phys, len as u64)?;
        Ok(Self { base, len })
    }

    /// A part of this block, for example the registers of one port.
    pub fn subregion(&self, offset: usize, len: usize) -> Option<Self> {
        let end = offset.checked_add(len)?;
        (end <= self.len).then(|| Self {
            base: self.base + offset as u64,
            len,
        })
    }

    #[track_caller]
    fn register(&self, offset: usize) -> *mut u32 {
        assert!(
            offset.is_multiple_of(4) && offset.checked_add(4).is_some_and(|end| end <= self.len),
            "device register {offset:#x} is outside of its mapped block"
        );
        (self.base + offset as u64) as *mut u32
    }

    /// Reads the 32-bit register at `offset`.
    #[track_caller]
    pub fn read32(&self, offset: usize) -> u32 {
        // SAFETY: the register lies inside the block that `map` made
        // accessible and is aligned; device memory has no Rust aliasing rules.
        unsafe { read_volatile(self.register(offset)) }
    }

    /// Writes the 32-bit register at `offset`.
    #[track_caller]
    pub fn write32(&self, offset: usize, value: u32) {
        // SAFETY: as in `read32`. What the write does to the device is the
        // responsibility `map` put on its caller.
        unsafe { write_volatile(self.register(offset), value) }
    }
}
