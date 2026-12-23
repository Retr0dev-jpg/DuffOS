//! Threads: several tasks in the memory of one program.

use crate::Plain;

/// How a thread is to begin, for [`crate::call::THREAD_START`].
///
/// It begins at `entry` as if that were a function of the C calling convention that
/// something has called, with two arguments, the one that is named here and its number. It
/// has a stack of its own: the stack pointer is 8 below a multiple of 16, and where the
/// address to return to would be there is a zero. It never returns from there, but calls
/// [`crate::call::THREAD_EXIT`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct ThreadSpec {
    /// The address of the first instruction.
    pub entry: u64,
    /// What it finds in its first argument register.
    pub argument: u64,
    /// How large its stack is to be, in bytes: [`thread::LEAST_STACK_BYTES`] to
    /// [`thread::MAX_STACK_BYTES`], rounded up to whole pages, or 0 for
    /// [`thread::USUAL_STACK_BYTES`].
    pub stack_bytes: u64,
    /// Where the segment register `fs` points for it ([`crate::call::THREAD_BASE`]).
    pub base: u64,
    /// The address of its name, a text for people. An empty one stands for the name of the
    /// program.
    pub name: u64,
    /// The length of its name.
    pub name_len: u32,
    /// How urgent it is ([`crate::level`]), with [`thread::WITH_LEVEL`]; zero without.
    pub level: u32,
    /// [`thread::WITH_LEVEL`] or nothing.
    pub flags: u32,
    /// Zero.
    pub reserved: u32,
}

// SAFETY: integers, one behind the other; the test `plain_structures_have_no_gaps` adds
// them up.
unsafe impl Plain for ThreadSpec {}

/// Numbers that go with threads.
pub mod thread {
    /// Among the flags of a [`super::ThreadSpec`]: it says how urgent the thread is.
    /// Otherwise the thread is as urgent as the one that starts it.
    pub const WITH_LEVEL: u32 = 1;

    /// Threads a program can have at the same time. The one it was started with is one
    /// of them, and so is one that has ended and whose value nobody has asked for yet.
    pub const MAX_THREADS: usize = 32;
    /// The largest stack a thread can have.
    pub const MAX_STACK_BYTES: u64 = 3 * 1024 * 1024;
    /// The smallest stack a thread can have.
    pub const LEAST_STACK_BYTES: u64 = 16 * 1024;
    /// The stack of a thread that asks for none in particular.
    pub const USUAL_STACK_BYTES: u64 = 64 * 1024;
}
