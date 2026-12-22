//! Raw x86 I/O port access.
//!
//! These are the only functions in the kernel that execute `in`/`out`
//! instructions. Drivers wrap them in safe methods for the specific ports they
//! own.
//!
//! A write to a port can start a device that reads memory, so what the kernel
//! wrote there has to be in place by then: `out` is written without `nomem`,
//! like the instructions in [`super::cpu`], where the reason is explained.

use core::arch::asm;

/// Writes a byte to an I/O port.
///
/// # Safety
///
/// Writing to an I/O port can reconfigure hardware in arbitrary ways. The
/// caller must own the device behind `port` and write a value it accepts.
#[inline]
pub unsafe fn outb(port: u16, value: u8) {
    // SAFETY: guaranteed by the caller.
    unsafe { asm!("out dx, al", in("dx") port, in("al") value, options(nostack, preserves_flags)) }
}

/// Reads a byte from an I/O port.
///
/// # Safety
///
/// Reading an I/O port can have side effects (for example acknowledging data).
/// The caller must own the device behind `port`.
#[inline]
pub unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    // SAFETY: guaranteed by the caller.
    unsafe { asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack, preserves_flags)) }
    value
}

/// Writes a 16-bit word to an I/O port.
///
/// # Safety
///
/// See [`outb`].
#[inline]
pub unsafe fn outw(port: u16, value: u16) {
    // SAFETY: guaranteed by the caller.
    unsafe { asm!("out dx, ax", in("dx") port, in("ax") value, options(nostack, preserves_flags)) }
}

/// Reads a 16-bit word from an I/O port.
///
/// # Safety
///
/// See [`inb`].
#[inline]
pub unsafe fn inw(port: u16) -> u16 {
    let value: u16;
    // SAFETY: guaranteed by the caller.
    unsafe { asm!("in ax, dx", in("dx") port, out("ax") value, options(nomem, nostack, preserves_flags)) }
    value
}

/// Writes a 32-bit word to an I/O port.
///
/// # Safety
///
/// See [`outb`].
#[inline]
pub unsafe fn outl(port: u16, value: u32) {
    // SAFETY: guaranteed by the caller.
    unsafe { asm!("out dx, eax", in("dx") port, in("eax") value, options(nostack, preserves_flags)) }
}

/// Reads a 32-bit word from an I/O port.
///
/// # Safety
///
/// See [`inb`].
#[inline]
pub unsafe fn inl(port: u16) -> u32 {
    let value: u32;
    // SAFETY: guaranteed by the caller.
    unsafe { asm!("in eax, dx", in("dx") port, out("eax") value, options(nomem, nostack, preserves_flags)) }
    value
}

/// Waits roughly one microsecond by writing to the unused POST code port.
#[inline]
pub fn io_wait() {
    // SAFETY: port 0x80 is the POST diagnostic port; writes to it have no
    // effect other than taking one bus cycle.
    unsafe { outb(0x80, 0) }
}
