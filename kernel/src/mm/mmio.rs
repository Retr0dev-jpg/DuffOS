//! Access to memory-mapped device registers.

use core::ptr::{read_volatile, write_volatile};

use super::paging::{self, MapError};

/// What a register of a device can be read and written as: a number of 8,
/// 16, 32 or 64 bits.
///
/// # Safety
///
/// Every pattern of bits has to be a value of the type, for nobody knows
/// what a device puts into a register.
pub unsafe trait Register: Copy {}
// SAFETY: every pattern of bits is a number.
unsafe impl Register for u8 {}
// SAFETY: as above.
unsafe impl Register for u16 {}
// SAFETY: as above.
unsafe impl Register for u32 {}
// SAFETY: as above.
unsafe impl Register for u64 {}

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

    /// Memory of the firmware instead of registers, where the kernel has it
    /// already: cached like all memory, which is how the firmware uses it too.
    /// `None` if it is not mapped.
    ///
    /// # Safety
    ///
    /// Nothing in the kernel may have a reference to this memory that is written
    /// to here; and what a write does to the firmware is the responsibility of
    /// the caller.
    pub unsafe fn memory(phys: u64, len: usize) -> Option<Self> {
        paging::is_identity_mapped(phys, len as u64).then_some(Self { base: phys, len })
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
    fn register<T: Register>(&self, offset: usize) -> *mut T {
        let bytes = size_of::<T>();
        assert!(
            offset.checked_add(bytes).is_some_and(|end| end <= self.len),
            "device register {offset:#x} is outside of its mapped block"
        );
        // It is the address that has to be aligned, and not the offset: a
        // block begins where its owner says.
        let address = self.base + offset as u64;
        assert!(
            address.is_multiple_of(bytes as u64),
            "device register at {address:#x} is not where one of {bytes} bytes can be"
        );
        address as *mut T
    }

    /// Reads the register at `offset`, which is as wide as `T`: a device
    /// is to be asked for a register in one access of its own width.
    #[track_caller]
    pub fn read<T: Register>(&self, offset: usize) -> T {
        // SAFETY: the register lies inside the block that `map` made
        // accessible and is aligned, and whatever it holds is a `T` (see
        // `Register`); device memory has no Rust aliasing rules.
        unsafe { read_volatile(self.register(offset)) }
    }

    /// Writes the register at `offset`, which is as wide as `T`.
    #[track_caller]
    pub fn write<T: Register>(&self, offset: usize, value: T) {
        // SAFETY: as in `read`. What the write does to the device is the
        // responsibility `map` put on its caller.
        unsafe { write_volatile(self.register(offset), value) }
    }

    /// Reads the 32-bit register at `offset`: the width nearly all have.
    #[track_caller]
    pub fn read32(&self, offset: usize) -> u32 {
        self.read(offset)
    }

    /// Writes the 32-bit register at `offset`.
    #[track_caller]
    pub fn write32(&self, offset: usize, value: u32) {
        self.write(offset, value)
    }
}
