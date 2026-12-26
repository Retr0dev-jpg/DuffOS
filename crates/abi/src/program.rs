//! A program: where it lives, what it is told when it starts, how it starts
//! others, and how it comes to its end.

use crate::Plain;

/// The address space of a program.
pub mod layout {
    /// Size of a page.
    pub const PAGE_SIZE: u64 = 4096;
    /// First address that belongs to a program.
    pub const USER_BASE: u64 = 0x0000_4000_0000_0000;
    /// First address above the part of a program.
    pub const USER_END: u64 = 0x0000_8000_0000_0000;
    /// Where a program begins that is linked to a fixed address, as all of them were up to DuffOS
    /// 0.6. One that can run anywhere is loaded at another address each time.
    pub const IMAGE_BASE: u64 = USER_BASE + 0x40_0000;
    /// Where the memory starts that a program asks for while it runs
    /// ([`crate::call::MEMORY_MAP`]), if it is linked to a fixed address. For others the kernel
    /// chooses a place above this at each start, as it chooses the addresses from there on.
    pub const HEAP_BASE: u64 = 0x0000_5000_0000_0000;
    /// First address above the stack of a program that is linked to a fixed address; for others the
    /// kernel chooses a place below this at each start. The stack grows down from there; below
    /// its last page lies a page that is never mapped.
    pub const STACK_TOP: u64 = 0x0000_7000_0000_0000;
    /// Size of the stack of a program.
    pub const STACK_BYTES: u64 = 256 * 1024;
}

/// The note inside an executable that says that it is a DuffOS program.
/// Its contents are text, `key = value` on each line; the key `abi` names
/// the [`crate::ABI_VERSION`] the program was built against.
pub mod note {
    /// The name of the note, with the zero byte that ends it.
    pub const NAME: &[u8] = b"DuffOS\0";
    /// The type of the note.
    pub const TYPE: u32 = 1;
}

/// What the kernel hands a program when it starts: `rdi` points at this.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct StartInfo {
    /// [`crate::ABI_VERSION`] of the kernel.
    pub abi: u32,
    /// The number of the program, which no other program had since boot.
    pub program: u32,
    /// [`START_SYSTEM`] and others.
    pub flags: u64,
    /// The arguments: texts in UTF-8, each ended by a zero byte.
    pub arguments: u64,
    /// Length of all arguments together, zero bytes included.
    pub arguments_len: u64,
    /// The path the program was started from.
    pub path: u64,
    pub path_len: u64,
}

// SAFETY: integers and arrays of them, one behind the other; the test
// `plain_structures_have_no_gaps` adds them up.
unsafe impl Plain for StartInfo {}

/// [`StartInfo::flags`]: the program was started from the folder of the
/// system's own programs and may do what only those may.
pub const START_SYSTEM: u64 = 1 << 0;
/// [`StartInfo::flags`]: the system is a test build, in which
/// [`crate::call::TEST_LINE`] works.
pub const START_TEST: u64 = 1 << 1;
/// [`StartInfo::flags`]: the system is a test build, in which
/// [`crate::call::TEST_KERNEL`] works.
pub const START_CRASH_TEST: u64 = 1 << 2;

/// [`crate::call::SPAWN`]: keep what the new program writes for the one that
/// started it, to be read with [`crate::call::OUTPUT_READ`].
pub const SPAWN_CAPTURE: u64 = 1 << 0;
/// [`crate::call::SPAWN`]: start the program and let go of it at once. It
/// cannot be waited for, and it does not end with the program that started
/// it.
pub const SPAWN_DETACHED: u64 = 1 << 1;

/// How much memory a program has.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct MemoryInfo {
    /// Bytes mapped for the program right now: its image, its stack and what
    /// it asked for. The pipes it has made are counted as well.
    pub used: u64,
    /// The most it may have.
    pub limit: u64,
}

// SAFETY: as above.
unsafe impl Plain for MemoryInfo {}

/// How a program came to its end; see [`ExitInfo::kind`].
pub mod ended {
    /// It ended by itself; `code` is what it passed to [`crate::call::EXIT`].
    pub const EXITED: u32 = 0;
    /// The system ended it because it did something it may not do; `reason`
    /// says what.
    pub const FAULTED: u32 = 1;
    /// It was ended from outside.
    pub const KILLED: u32 = 2;
}

/// The end of a program, as [`crate::call::WAIT`] writes it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct ExitInfo {
    /// One of [`ended`].
    pub kind: u32,
    pub code: i32,
    /// Length of the reason, in bytes.
    pub reason_len: u32,
    pub reserved: u32,
    /// What the program did, in words and in the language of the user, if the
    /// system ended it.
    pub reason: [u8; 160],
}

// SAFETY: as above.
unsafe impl Plain for ExitInfo {}

impl ExitInfo {
    /// The reason as text.
    pub fn reason(&self) -> &str {
        let len = (self.reason_len as usize).min(self.reason.len());
        core::str::from_utf8(&self.reason[..len]).unwrap_or("")
    }
}

/// The exit code of a program that ended because its own code panicked.
pub const EXIT_PANIC: i32 = 101;

#[cfg(test)]
mod tests {
    use super::layout::*;

    #[test]
    fn the_layout_is_in_order() {
        const { assert!(USER_BASE < IMAGE_BASE && IMAGE_BASE < HEAP_BASE) };
        const { assert!(HEAP_BASE < STACK_TOP - STACK_BYTES && STACK_TOP < USER_END) };
        // The part of a program is whole entries of the table that maps
        // 512 GiB each, in both paging modes.
        assert_eq!(USER_BASE % (1 << 39), 0);
        assert_eq!(USER_END % (1 << 39), 0);
        assert_eq!(IMAGE_BASE % PAGE_SIZE, 0);
    }
}
