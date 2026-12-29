//! The system calls as they are: a number and up to six values in
//! registers, an answer in one. The other modules of the SDK wrap them in
//! functions that take and return what Rust code works with; a program has
//! no need to come here.

use alloc::vec::Vec;

use duffos_abi::{Error, decode};

/// Makes a system call and returns what the kernel answered, undecoded.
///
/// # Safety
///
/// Some calls make the kernel write into memory of the program. Where a
/// call takes the address of a buffer or of a structure, that memory must
/// be the caller's to write to, for the length the call is given or the
/// size of the structure. An address that is not memory of the program at
/// all is refused by the kernel and does no harm.
#[inline]
pub unsafe fn call(number: u64, arguments: [u64; 6]) -> u64 {
    let answer: u64;
    // SAFETY: the interrupt enters the kernel, which reads the registers
    // named here and changes none but `rax`; the flags come back as they
    // were, and the stack of the program is not used. What the call does
    // to memory is the caller's part of the contract.
    unsafe {
        core::arch::asm!(
            "int 0x80",
            inlateout("rax") number => answer,
            in("rdi") arguments[0],
            in("rsi") arguments[1],
            in("rdx") arguments[2],
            in("r10") arguments[3],
            in("r8") arguments[4],
            in("r9") arguments[5],
            options(nostack, preserves_flags),
        );
    }
    answer
}

/// Makes a system call and reads its answer: the result, or the error.
///
/// # Safety
///
/// See [`call`].
#[inline]
pub unsafe fn ask(number: u64, arguments: [u64; 6]) -> Result<u64, Error> {
    // SAFETY: the contract of this function is the one of `call`.
    decode(unsafe { call(number, arguments) })
}

/// A call that takes nothing but numbers: the kernel reads and writes no
/// memory of the program for it.
#[inline]
pub fn ask_plain(number: u64, arguments: [u64; 6]) -> Result<u64, Error> {
    // SAFETY: the callers pass no addresses.
    unsafe { ask(number, arguments) }
}

/// Makes a call that writes to a buffer, with one that grows until all of it fits. `ahead`
/// is what the call takes before the buffer.
pub(crate) fn with_buffer(number: u64, ahead: &[u64]) -> Result<Vec<u8>, Error> {
    let mut buffer = alloc::vec![0u8; 1024];
    loop {
        let (buffer_at, buffer_len) = span_mut(&mut buffer);
        let mut arguments = [0; 6];
        arguments[..ahead.len()].copy_from_slice(ahead);
        arguments[ahead.len()..ahead.len() + 2].copy_from_slice(&[buffer_at, buffer_len]);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer, which is this
        // function's, and reads what `ahead` names, which the caller has lent.
        let needed = unsafe { ask(number, arguments) }? as usize;
        if needed <= buffer.len() {
            buffer.truncate(needed);
            return Ok(buffer);
        }
        // There may be more by the next call: ask again as often as it takes.
        buffer.resize(needed, 0);
    }
}

/// The number for a call that is about a window of the program: about the one with the number
/// `window`, or about the main window by zero.
#[inline]
pub fn about_window(number: u64, window: u32) -> u64 {
    number | u64::from(window) << 32
}

/// The two registers that pass a text or a row of bytes the kernel only
/// reads.
#[inline]
pub fn span(bytes: &[u8]) -> (u64, u64) {
    (bytes.as_ptr() as u64, bytes.len() as u64)
}

/// The two registers that pass a buffer the kernel writes to.
#[inline]
pub fn span_mut(bytes: &mut [u8]) -> (u64, u64) {
    (bytes.as_mut_ptr() as u64, bytes.len() as u64)
}
