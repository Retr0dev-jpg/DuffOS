//! Access to hardware registers described by ACPI generic addresses.
//!
//! ACPI tables say where a register is (an I/O port, a memory address, ...).
//! These functions perform the access and report whether it was possible, so
//! callers can fall back to another mechanism.

use duffos_kcore::acpi::{AddressSpace, GenericAddress};

use crate::arch::port;
use crate::mm::mmio::{MmioRegion, Register};

/// Maps a memory-space register as wide as `T`: a block with nothing in it
/// but that register. No device has one across the boundary of its width: a
/// table that says so is wrong, and the access is not possible.
fn memory_register<T: Register>(register: &GenericAddress) -> Option<MmioRegion> {
    let bytes = size_of::<T>();
    if !register.address.is_multiple_of(bytes as u64) {
        return None;
    }
    // SAFETY: the firmware declared this address to be such a register. The
    // functions here are what drives it, with values ACPI defines for it.
    unsafe { MmioRegion::map(register.address, bytes) }.ok()
}

/// Writes a memory-space register. Returns whether the access was possible.
fn write_memory<T: Register>(register: &GenericAddress, value: T) -> bool {
    memory_register::<T>(register).is_some_and(|block| {
        block.write(0, value);
        true
    })
}

/// The I/O port of an I/O-space register that is `bytes` wide.
fn io_port(register: &GenericAddress, bytes: u64) -> Option<u16> {
    let last = register.address.checked_add(bytes - 1)?;
    (last <= u16::MAX as u64).then_some(register.address as u16)
}

/// Reads a 16-bit register.
pub fn read16(register: &GenericAddress) -> Option<u16> {
    match register.space {
        // SAFETY: firmware declared this port to be a 16-bit ACPI register;
        // reading it has no side effects beyond what ACPI defines.
        AddressSpace::Io => Some(unsafe { port::inw(io_port(register, 2)?) }),
        AddressSpace::Memory => Some(memory_register::<u16>(register)?.read(0)),
        _ => None,
    }
}

/// Writes a 16-bit register. Returns whether the access was possible.
pub fn write16(register: &GenericAddress, value: u16) -> bool {
    match register.space {
        AddressSpace::Io => match io_port(register, 2) {
            Some(port) => {
                // SAFETY: as in `read16`; the caller writes a value that ACPI
                // defines for this register.
                unsafe { port::outw(port, value) };
                true
            }
            None => false,
        },
        AddressSpace::Memory => write_memory(register, value),
        _ => false,
    }
}

/// Reads a 32-bit register.
pub fn read32(register: &GenericAddress) -> Option<u32> {
    match register.space {
        // SAFETY: as in `read16`, for a 32-bit register.
        AddressSpace::Io => Some(unsafe { port::inl(io_port(register, 4)?) }),
        AddressSpace::Memory => Some(memory_register::<u32>(register)?.read(0)),
        _ => None,
    }
}

/// Writes an 8-bit register. Returns whether the access was possible.
pub fn write8(register: &GenericAddress, value: u8) -> bool {
    match register.space {
        AddressSpace::Io => match io_port(register, 1) {
            Some(port) => {
                // SAFETY: as in `write16`.
                unsafe { port::outb(port, value) };
                true
            }
            None => false,
        },
        AddressSpace::Memory => write_memory(register, value),
        _ => false,
    }
}
