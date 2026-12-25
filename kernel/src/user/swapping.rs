//! What the task that moves memory to the disk ([`crate::mm::swap`]) wants of the programs.
//!
//! Like the memory keeper ([`super::shortage`]) it waits for none of the mutexes that programs are looked
//! after with: whoever holds one of them may be waiting for memory. So it finds the programs by their
//! threads. Only for the memory of a program it waits, and that for a moment: the program that wants most of
//! the disk is the one that is always at work on its memory, and it would never be its turn otherwise.

use alloc::sync::Arc;

use super::{Process, current_thread, level, shortage};
use crate::mm::user::Swept;

/// How many pages of a program are looked at while its memory is locked, if none of them goes. That
/// takes less than a request to a disk does.
const LOOKS: usize = 8192;

/// How long the task waits for the memory of a program. That is longer than a request to a disk takes
/// that answers. Whoever has it for longer than that waits for something himself, for the task perhaps.
const LOCK_MS: u64 = 100;

/// A program that may have pages that could go.
pub struct Program(Arc<Process>);

/// The program with the number `least`, or the next one after it. The one in which the user works is
/// only among them if `front_too` says so. `None` if there is none any more.
pub fn from(least: u32, front_too: bool) -> Option<Program> {
    let mut next: Option<Arc<Process>> = None;
    shortage::for_each_thread(|process| {
        // One that is ending gives back all it has in a moment.
        let may_be = process.id >= least && !process.is_killed() && (front_too || !level::is_in_front(process));
        if may_be && next.as_ref().is_none_or(|next| process.id < next.id) {
            next = Some(process.clone());
        }
    });
    next.map(Program)
}

impl Program {
    pub fn id(&self) -> u32 {
        self.0.id
    }

    /// Moves some of its pages to the disk, with one request. `None` if somebody does not let go of its
    /// memory.
    pub fn move_out(&self) -> Option<Swept> {
        let mut memory = self.0.memory.lock_timeout(LOCK_MS)?;
        let Some(memory) = memory.as_mut() else {
            return Some(Swept { moved: 0, is_round: true });
        };
        let swept = memory.space.move_out(LOOKS);
        self.0.note_memory(memory);
        Some(swept)
    }
}

/// Whether the calling task belongs to a program that somebody wants ended.
pub fn is_ending_here() -> bool {
    current_thread().is_some_and(|thread| thread.process.is_killed())
}
