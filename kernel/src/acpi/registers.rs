//! Access to hardware registers described by ACPI generic addresses.
//!
//! ACPI tables say where a register is (an I/O port, a memory address, ...).
//! These functions perform the access and report whether it was possible, so
//! callers can fall back to another mechanism.
//!
//! A register that is used again and again, or by an interrupt handler, is a
//! [`Reached`]: where it is has been looked at once, and what had to be mapped for
//! it is mapped.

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

/// A register of 8 or 16 bits that is known to be there for the kernel.
#[derive(Clone)]
pub struct Reached {
    place: Place,
    /// 16 bits, and not 8.
    wide: bool,
}

#[derive(Clone)]
enum Place {
    Port(u16),
    /// Nothing is in it but the register.
    Memory(MmioRegion),
}

impl Reached {
    /// The register of 8 bits that the firmware says is there. `None` if there is no
    /// way to it.
    pub fn narrow(register: &GenericAddress) -> Option<Self> {
        let place = match register.space {
            AddressSpace::Io => Place::Port(io_port(register, 1)?),
            AddressSpace::Memory => Place::Memory(memory_register::<u8>(register)?),
            _ => return None,
        };
        Some(Self { place, wide: false })
    }

    /// The same for one of 16 bits.
    pub fn wide(register: &GenericAddress) -> Option<Self> {
        let place = match register.space {
            AddressSpace::Io => Place::Port(io_port(register, 2)?),
            AddressSpace::Memory => Place::Memory(memory_register::<u16>(register)?),
            _ => return None,
        };
        Some(Self { place, wide: true })
    }

    pub fn read(&self) -> u16 {
        match &self.place {
            // SAFETY: the firmware declared this port to be a register of this width
            // for the system; what reading it does is known to whoever asks.
            Place::Port(at) if self.wide => unsafe { port::inw(*at) },
            // SAFETY: as above.
            Place::Port(at) => unsafe { port::inb(*at) }.into(),
            Place::Memory(block) if self.wide => block.read(0),
            Place::Memory(block) => block.read::<u8>(0).into(),
        }
    }

    /// Writes the lower 8 bits of `value`, or all of it.
    pub fn write(&self, value: u16) {
        match &self.place {
            // SAFETY: as in `read`, and the caller writes what is defined for this
            // register.
            Place::Port(at) if self.wide => unsafe { port::outw(*at, value) },
            // SAFETY: as above.
            Place::Port(at) => unsafe { port::outb(*at, value as u8) },
            Place::Memory(block) if self.wide => block.write(0, value),
            Place::Memory(block) => block.write(0, value as u8),
        }
    }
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
