//! Access to hardware registers described by ACPI generic addresses.
//!
//! ACPI tables say where a register is (an I/O port, a memory address, ...).
//! These functions perform the access and report whether it was possible, so
//! callers can fall back to another mechanism.

use duffos_kcore::acpi::{AddressSpace, GenericAddress};

use crate::arch::port;
use crate::mm::paging;

/// Maps a memory-space register and returns a pointer to it.
fn memory_register(register: &GenericAddress, bytes: u64) -> Option<u64> {
    paging::map_mmio(register.address, bytes).ok()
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
        AddressSpace::Memory => {
            let address = memory_register(register, 2)?;
            // SAFETY: the register was just mapped; it is a device register,
            // hence the volatile access.
            Some(unsafe { core::ptr::read_volatile(address as *const u16) })
        }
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
        AddressSpace::Memory => match memory_register(register, 2) {
            Some(address) => {
                // SAFETY: as in `read16`.
                unsafe { core::ptr::write_volatile(address as *mut u16, value) };
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// Reads a 32-bit register.
pub fn read32(register: &GenericAddress) -> Option<u32> {
    match register.space {
        // SAFETY: as in `read16`, for a 32-bit register.
        AddressSpace::Io => Some(unsafe { port::inl(io_port(register, 4)?) }),
        AddressSpace::Memory => {
            let address = memory_register(register, 4)?;
            // SAFETY: as in `read16`.
            Some(unsafe { core::ptr::read_volatile(address as *const u32) })
        }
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
        AddressSpace::Memory => match memory_register(register, 1) {
            Some(address) => {
                // SAFETY: as in `read16`.
                unsafe { core::ptr::write_volatile(address as *mut u8, value) };
                true
            }
            None => false,
        },
        _ => false,
    }
}
