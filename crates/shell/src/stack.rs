//! How much of the stack is in use.
//!
//! Commands stand inside of commands, brackets inside of brackets, and a
//! function can call itself. Each of these levels takes some of the stack of
//! the program, more for some than for others, and nobody else stops at its
//! end: the system ends a program that goes past it. So everything here that
//! can go deeper and deeper asks first how much there is left. Counting the
//! levels would have to allow for the largest of them, and leave most of
//! the stack unused for the others.

use core::hint::black_box;
use core::ptr;

use duffos_lang::{Word, t};

/// The most that reading and running commands takes, in bytes. A program
/// has 256 KiB; the rest is for the command at the bottom of it all, and
/// for what the system does for that.
const MAX_BYTES: usize = 168 * 1024;

/// What a command that takes more than others can go up to, for the same
/// reasons.
const ALL_BYTES: usize = 244 * 1024;

/// What is said when nothing more is to be started inside of what runs.
pub(crate) const TOO_DEEP: Word =
    Word(t!("too many things stand inside of each other: does something start itself?"));

/// Where the stack stood when a line of the prompt began.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Stack(usize);

impl Stack {
    /// To be called where a line begins.
    pub fn new() -> Self {
        Self(place())
    }

    /// Whether nothing more is to be started inside of what runs.
    pub fn is_full(self) -> bool {
        self.0.abs_diff(place()) > MAX_BYTES
    }

    /// Whether a command can take so many bytes of what is left.
    pub fn has_room_for(self, bytes: usize) -> bool {
        self.0.abs_diff(place()) + bytes <= ALL_BYTES
    }
}

/// The address of something that lies on the stack right now.
#[inline(never)]
fn place() -> usize {
    let here = 0u8;
    ptr::from_ref(black_box(&here)).addr()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Goes deeper until there is no room, and says how many levels that
    /// were. The room it takes for itself is what makes it a level.
    fn levels(stack: Stack) -> usize {
        let room = black_box([0u8; 1024]);
        if stack.is_full() { 0 } else { levels(stack) + 1 + room[0] as usize }
    }

    #[test]
    fn there_is_an_end_of_it() {
        let stack = Stack::new();
        assert!(!stack.is_full());
        let levels = levels(stack);
        assert!((MAX_BYTES / 4096..=MAX_BYTES / 1024).contains(&levels), "{levels} levels");
        // What was taken is free again.
        assert!(!stack.is_full());
    }
}
