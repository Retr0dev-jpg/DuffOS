//! How much memory the shell uses for what it holds.
//!
//! There are ways to have it hold more and more that no limit for one thing
//! ends: a script can be nothing but the shortest commands, each of which is
//! hundreds of bytes in the tree; a loop can make function after function;
//! and what stands inside of each other has its words, its arguments and its
//! copy of the variables once for each level. A program that asks the system
//! for more than it may have is over, and the window with it. So whatever
//! can grow like that is counted here, and there is an end of it with words
//! before the system has to say no.
//!
//! What is counted are estimates, and rather too large than too small.

use alloc::rc::Rc;
use alloc::string::String;
use core::cell::Cell;

use duffos_lang::{Word, t};

/// The part of the memory of the program that the shell may count: one in
/// this many bytes. The rest is for what is not counted: a text that grows
/// is there twice while it is moved, and what was freed in small pieces is
/// of no use for a large one.
const ONE_IN: usize = 4;

/// Of that, what may stay when a command is over, such as a variable or a
/// function, in quarters. The rest is for the commands that come next: one
/// that takes such a thing away again has to fit as well.
const QUARTERS_TO_KEEP: usize = 3;

/// What one word takes beyond its text.
const WORD_BYTES: usize = 48;

/// What is said when there is no more.
pub(crate) const NO_MEMORY: Word = Word(t!("this takes more memory than there is for it"));

/// What all shells of a prompt hold together, and the most they may.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Memory(Rc<Count>);

#[derive(Debug, PartialEq)]
struct Count {
    held: Cell<usize>,
    most: Cell<usize>,
}

impl Memory {
    /// Without a limit, until somebody sets one.
    pub fn new() -> Self {
        Self::with_most(usize::MAX)
    }

    /// With room for this many bytes.
    pub fn with_most(most: usize) -> Self {
        Self(Rc::new(Count {
            held: Cell::new(0),
            most: Cell::new(most),
        }))
    }

    /// Sets the limit for a program that may have this many bytes.
    pub fn set_program(&self, bytes: usize) {
        self.0.most.set(bytes / ONE_IN);
    }

    /// Whether nothing more is to be begun.
    pub fn is_full(&self) -> bool {
        self.0.held.get() > self.0.most.get()
    }

    /// How much there is room for.
    pub fn left(&self) -> usize {
        self.0.most.get().saturating_sub(self.0.held.get())
    }

    /// Whether something of this size may be kept when the command that
    /// makes it is over.
    pub fn can_keep(&self, bytes: usize) -> bool {
        self.0.held.get().saturating_add(bytes) <= self.0.most.get() / 4 * QUARTERS_TO_KEEP
    }

    /// Counts something that is there already. Whether it was too much is
    /// found by whoever asks [`Memory::is_full`] next.
    pub fn hold(&self, bytes: usize) -> Room {
        self.0.held.set(self.0.held.get() + bytes);
        Room {
            taken: bytes,
            memory: self.clone(),
        }
    }

    /// The same for words.
    pub fn hold_words(&self, words: &[String]) -> Room {
        self.hold(size_of_words(words))
    }
}

/// What these words take.
pub(crate) fn size_of_words(words: &[String]) -> usize {
    words.iter().map(|word| word.len() + WORD_BYTES).sum()
}

/// The room something takes. It is free again when this is gone.
#[derive(Debug, PartialEq)]
pub(crate) struct Room {
    taken: usize,
    memory: Memory,
}

impl Room {
    pub fn taken(&self) -> usize {
        self.taken
    }

    /// What it is a part of.
    pub fn memory(&self) -> &Memory {
        &self.memory
    }

    /// Takes so much more. `false` if there is not that much.
    #[must_use]
    pub fn take(&mut self, bytes: usize) -> bool {
        let count = &self.memory.0;
        let held = count.held.get().saturating_add(bytes);
        if held > count.most.get() {
            return false;
        }
        count.held.set(held);
        self.taken += bytes;
        true
    }

    /// The room of something that stays has another size now. `false`, and
    /// nothing has changed, if it is larger and there is not that much.
    #[must_use]
    pub fn resize(&mut self, bytes: usize) -> bool {
        if bytes > self.taken && !self.memory.can_keep(bytes - self.taken) {
            return false;
        }
        let held = &self.memory.0.held;
        held.set(held.get() - self.taken + bytes);
        self.taken = bytes;
        true
    }

    /// The room of a part that goes on alone from here.
    pub fn split(&mut self, bytes: usize) -> Self {
        let bytes = bytes.min(self.taken);
        self.taken -= bytes;
        Self {
            taken: bytes,
            memory: self.memory.clone(),
        }
    }
}

/// What is copied is there twice.
impl Clone for Room {
    fn clone(&self) -> Self {
        self.memory.hold(self.taken)
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let count = &self.memory.0;
        count.held.set(count.held.get() - self.taken);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_is_taken_and_given_back() {
        let memory = Memory::with_most(100);
        let mut room = memory.hold(0);
        assert!(room.take(60) && !room.take(41) && room.take(40));
        assert!(!memory.is_full());
        // What is there already is counted in any case.
        let more = memory.hold(1);
        assert!(memory.is_full());
        // Giving back works even then. What stays gets three quarters.
        assert!(room.resize(99) && !room.resize(100) && room.resize(50));
        assert!(room.resize(74) && !room.resize(75) && !memory.can_keep(1) && memory.can_keep(0));
        assert!(room.take(25) && !room.take(1));
        drop(more);
        assert!(!memory.is_full());
        // A part goes on alone, and a copy is there once more.
        let part = room.split(30);
        let copy = part.clone();
        assert_eq!((room.taken(), part.taken(), copy.taken(), memory.0.held.get()), (69, 30, 30, 129));
        drop((room, part, copy));
        assert_eq!(memory.0.held.get(), 0);
    }

    #[test]
    fn the_limit_can_change() {
        let memory = Memory::new();
        let _room = memory.hold(1000);
        assert!(!memory.is_full());
        memory.set_program(3999);
        assert!(memory.is_full());
        memory.set_program(4000);
        assert!(!memory.is_full());
    }
}
