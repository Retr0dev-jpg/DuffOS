//! What `core` and the compiler expect to find in the C library of the target,
//! which a program of DuffOS does not have: copying, filling and comparing
//! memory, and two names that have to do with unwinding.
//!
//! They are found by their names when the program is linked. For the target the
//! other programs are built for, a crate of Rust brings them.
//!
//! What copies and fills is written with the string instructions. A loop in Rust
//! is what the compiler recognises and turns into a call of the very function it
//! stands in.
//!
//! The tests run on the build machine, where the functions have no names for the
//! linker: there the ones of its own C library stay.

use core::arch::asm;
use core::ffi::{c_char, c_void};

/// Copies `count` bytes between places that do not overlap, and returns the
/// first.
///
/// # Safety
///
/// `from` can be read and `to` written for `count` bytes.
#[cfg_attr(not(test), unsafe(no_mangle))]
unsafe extern "C" fn memcpy(to: *mut c_void, from: *const c_void, count: usize) -> *mut c_void {
    // SAFETY: the caller's promise is the one of `forwards`.
    unsafe { forwards(to.cast(), from.cast(), count) };
    to
}

/// Copies `count` bytes between places that may overlap, and returns the first.
///
/// # Safety
///
/// As for `memcpy`.
#[cfg_attr(not(test), unsafe(no_mangle))]
unsafe extern "C" fn memmove(to: *mut c_void, from: *const c_void, count: usize) -> *mut c_void {
    // Only when the copy begins inside of what is copied would it write over
    // bytes that it has yet to read. Then it goes from the end to the beginning.
    if (to as usize).wrapping_sub(from as usize) >= count {
        // SAFETY: the caller's promise is the one of `forwards`.
        unsafe { forwards(to.cast(), from.cast(), count) };
    } else {
        // SAFETY: and the one of `backwards`.
        unsafe { backwards(to.cast(), from.cast(), count) };
    }
    to
}

/// Fills `count` bytes with the lowest byte of `value`, and returns the first.
///
/// # Safety
///
/// `to` can be written for `count` bytes.
#[cfg_attr(not(test), unsafe(no_mangle))]
unsafe extern "C" fn memset(to: *mut c_void, value: i32, count: usize) -> *mut c_void {
    let eight = u64::from(value as u8) * 0x0101_0101_0101_0101;
    // SAFETY: eight bytes at a time and then the rest, `count` together, which
    // are the caller's to write. The direction flag is clear between functions.
    unsafe {
        asm!(
            "rep stosq",
            "mov rcx, {rest}",
            "rep stosb",
            rest = in(reg) count % 8,
            inout("rcx") count / 8 => _,
            inout("rdi") to => _,
            in("rax") eight,
            options(nostack, preserves_flags)
        );
    }
    to
}

/// Compares `count` bytes: 0 if they are the same, otherwise whether the first
/// byte that differs is smaller in `one` or larger.
///
/// # Safety
///
/// Both can be read for `count` bytes.
#[cfg_attr(not(test), unsafe(no_mangle))]
unsafe extern "C" fn memcmp(one: *const c_void, other: *const c_void, count: usize) -> i32 {
    let (one, other) = (one.cast::<u8>(), other.cast::<u8>());
    let mut at = 0;
    while at + 8 <= count {
        // SAFETY: the eight bytes from `at` on lie below `count`.
        let (a, b) = unsafe { (one.add(at).cast::<u64>().read_unaligned(), other.add(at).cast::<u64>().read_unaligned()) };
        if a != b {
            // The first byte is the lowest one; turned round, it counts most.
            return if a.swap_bytes() < b.swap_bytes() { -1 } else { 1 };
        }
        at += 8;
    }
    while at < count {
        // SAFETY: `at` lies below `count`.
        let (a, b) = unsafe { (one.add(at).read(), other.add(at).read()) };
        if a != b {
            return i32::from(a) - i32::from(b);
        }
        at += 1;
    }
    0
}

/// Whether `count` bytes differ: 0 if they are the same.
///
/// # Safety
///
/// As for `memcmp`.
#[cfg_attr(not(test), unsafe(no_mangle))]
unsafe extern "C" fn bcmp(one: *const c_void, other: *const c_void, count: usize) -> i32 {
    // SAFETY: the caller's promise is the one of `memcmp`.
    unsafe { memcmp(one, other, count) }
}

/// The length of a text that ends with a zero byte.
///
/// # Safety
///
/// `text` can be read up to its zero byte.
#[cfg_attr(not(test), unsafe(no_mangle))]
unsafe extern "C" fn strlen(text: *const c_char) -> usize {
    let mut length = 0;
    // SAFETY: nothing is read behind the zero byte. A volatile read, because the
    // compiler knows this loop as `strlen`.
    while unsafe { text.add(length).read_volatile() } != 0 {
        length += 1;
    }
    length
}

// --- Unwinding -----------------------------------------------------------------
//
// `core` and `alloc` come ready-made with the target, for programs in which a
// panic goes back through the functions that called each other and drops what
// they own. So functions of theirs name the two that a system would do it with.
// A panic here ends the program at once, and neither is ever called. Should one
// be all the same, the program ends the way a panic ends it.

/// Goes on to the next function after one has dropped what it owns.
#[cfg(not(test))]
#[unsafe(no_mangle)]
extern "C" fn _Unwind_Resume() -> ! {
    crate::process::exit(duffos_abi::EXIT_PANIC)
}

/// Says what a function of Rust has to do when a panic goes through it.
#[cfg(not(test))]
#[unsafe(no_mangle)]
extern "C" fn rust_eh_personality() -> ! {
    crate::process::exit(duffos_abi::EXIT_PANIC)
}

// --- What copies ---------------------------------------------------------------

/// Copies from the first byte to the last.
///
/// # Safety
///
/// `from` can be read and `to` written for `count` bytes, and `to` does not lie
/// inside of what is copied.
#[inline(always)]
unsafe fn forwards(to: *mut u8, from: *const u8, count: usize) {
    // SAFETY: eight bytes at a time and then the rest, `count` together. The
    // direction flag is clear between functions.
    unsafe {
        asm!(
            "rep movsq",
            "mov rcx, {rest}",
            "rep movsb",
            rest = in(reg) count % 8,
            inout("rcx") count / 8 => _,
            inout("rdi") to => _,
            inout("rsi") from => _,
            options(nostack, preserves_flags)
        );
    }
}

/// Copies from the last byte to the first.
///
/// # Safety
///
/// `from` can be read and `to` written for `count` bytes.
#[inline(always)]
unsafe fn backwards(to: *mut u8, from: *const u8, count: usize) {
    // SAFETY: the rest and then eight bytes at a time, `count` together. With the
    // direction flag set, the instructions begin at the last byte of what they
    // copy and go down; the flag is clear again at the end.
    unsafe {
        asm!(
            "std",
            "rep movsb",
            "sub rsi, 7",
            "sub rdi, 7",
            "mov rcx, {eights}",
            "rep movsq",
            "cld",
            eights = in(reg) count / 8,
            inout("rcx") count % 8 => _,
            inout("rdi") to.wrapping_add(count).wrapping_sub(1) => _,
            inout("rsi") from.wrapping_add(count).wrapping_sub(1) => _,
            options(nostack)
        );
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;

    /// Lengths around the eight bytes that are taken at a time.
    const LENGTHS: [usize; 12] = [0, 1, 2, 7, 8, 9, 15, 16, 17, 31, 64, 1003];

    /// Bytes that are all different from their neighbours.
    fn row(length: usize) -> Vec<u8> {
        (0..length).map(|at| (at * 37 + at / 256 + 5) as u8).collect()
    }

    #[test]
    fn copies_what_is_asked_for_and_nothing_beside_it() {
        for length in LENGTHS {
            for (into, from) in [(8, 8), (9, 8), (8, 11), (13, 10)] {
                let source = row(length + 32);
                let mut found = std::vec![0xEE; length + 32];
                let mut wanted = found.clone();
                wanted[into..into + length].copy_from_slice(&source[from..from + length]);
                // SAFETY: both have 32 bytes more than are copied.
                let answer = unsafe { memcpy(found.as_mut_ptr().add(into).cast(), source.as_ptr().add(from).cast(), length) };
                assert_eq!(answer.cast(), found.as_mut_ptr().wrapping_add(into));
                assert!(found == wanted, "{length} bytes from {from} to {into}");
            }
        }
    }

    #[test]
    fn moves_between_places_that_overlap() {
        for length in LENGTHS {
            for (into, from) in [(8, 8), (8, 9), (9, 8), (8, 16), (16, 8), (8, 21), (21, 8), (8, 15), (15, 8)] {
                let mut found = row(length + 32);
                let mut wanted = found.clone();
                wanted.copy_within(from..from + length, into);
                let start = found.as_mut_ptr();
                // SAFETY: there are 32 bytes more than are copied.
                let answer = unsafe { memmove(start.add(into).cast(), start.add(from).cast(), length) };
                assert_eq!(answer.cast(), start.wrapping_add(into));
                assert!(found == wanted, "{length} bytes from {from} to {into}");
            }
        }
    }

    #[test]
    fn fills_with_the_lowest_byte() {
        for length in LENGTHS {
            for value in [0, 0xA5, 0x1FF, -1] {
                let mut found = std::vec![0x11; length + 24];
                let mut wanted = found.clone();
                wanted[9..9 + length].fill(value as u8);
                // SAFETY: there are 24 bytes more than are filled.
                let answer = unsafe { memset(found.as_mut_ptr().add(9).cast(), value, length) };
                assert_eq!(answer.cast(), found.as_mut_ptr().wrapping_add(9));
                assert!(found == wanted, "{length} times {value}");
            }
        }
    }

    #[test]
    fn compares_by_the_first_byte_that_differs() {
        for length in LENGTHS {
            let one = row(length);
            // SAFETY: here and below, both have this many bytes.
            assert_eq!(unsafe { memcmp(one.as_ptr().cast(), one.clone().as_ptr().cast(), length) }, 0);
            for at in 0..length {
                let mut other = one.clone();
                other[at] = one[at].wrapping_add(1);
                // What comes behind does not matter.
                if let Some(last) = other.last_mut().filter(|_| at + 1 < length) {
                    *last = last.wrapping_add(99);
                }
                let wanted = one[at].cmp(&other[at]);
                // SAFETY: as above.
                let (there, back, differs) = unsafe {
                    (
                        memcmp(one.as_ptr().cast(), other.as_ptr().cast(), length),
                        memcmp(other.as_ptr().cast(), one.as_ptr().cast(), length),
                        bcmp(one.as_ptr().cast(), other.as_ptr().cast(), length),
                    )
                };
                assert_eq!(there.cmp(&0), wanted, "byte {at} of {length}");
                assert_eq!(back.cmp(&0), wanted.reverse(), "byte {at} of {length}");
                assert_ne!(differs, 0);
            }
        }
    }

    #[test]
    fn measures_a_text() {
        for (text, length) in [(&b"\0"[..], 0), (b"a\0b\0", 1), (b"DuffOS\0", 6)] {
            // SAFETY: each has a zero byte.
            assert_eq!(unsafe { strlen(text.as_ptr().cast()) }, length);
        }
    }
}
