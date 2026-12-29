//! Ending a program because the memory of the computer runs out: which one, and how its memory
//! comes back.
//!
//! This is the work of the memory keeper (`mm/keeper.rs`), and nobody else's. Others may be waiting
//! for it with any mutex in their hands, among them those that the rest of [`super`] uses to
//! look at programs. So nothing here waits for one, but for the memory of the program that is to go,
//! and that with a limit; how much memory each has is looked up where nobody is working on it. The
//! programs are found by their threads.
//!
//! # The memory first, then the program
//!
//! A program ends when each of its threads has come to the border of the kernel. One of them may be
//! in the middle of a call and wait for something that somebody has who waits for memory. So
//! its memory is not left until then. As soon as the program is told to end, none of its threads runs
//! any of its code for longer than it takes to interrupt it. And what the kernel
//! does with its memory it does with the lock of that memory held, from the look at an entry to
//! the end of the copy. Whoever has the lock can take the pages away. Taken is what the program has
//! asked for while it ran, which is nearly all that large programs have; what it was loaded
//! into and its stacks go with the rest of it.
//!
//! A thread that was about to touch such a page in the moment in which it is taken has a page fault, in
//! a program that is ending. That is not a mistake of the program ([`super::ending`]).

use alloc::sync::Arc;
use core::sync::atomic::Ordering;

use duffos_desk::notices::Kind;
use duffos_kcore::memory::{self, Candidate, Swap};
use duffos_lang::{shown, tf, tr};

use super::telling::About;
use super::{BY_TASK, Ended, Fault, MAX_PROGRAMS, Process, ending, level};
use crate::gui::desktop::{self, Notification};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::swap;

/// A program that is to give its memory.
pub struct Program(Arc<Process>);

/// Calls `f` for each thread of each program, with the program.
pub(super) fn for_each_thread(mut f: impl FnMut(&Arc<Process>)) {
    for place in &BY_TASK {
        // Not with the lock held: this may be the last hold on the thread.
        let thread = place.lock().clone();
        if let Some(thread) = thread {
            f(&thread.process);
        }
    }
}

/// Whether there is a program that is over and whose memory has not come back yet. The kernel's own
/// task sees to that.
pub fn is_any_ended() -> bool {
    ending::is_any_ended()
}

/// The program that has to go next. Not one of `tried`, which have done what they could.
pub fn next_to_go(tried: &[u32]) -> Option<Program> {
    let swap = match (swap::is_full(), swap::is_on()) {
        (true, _) => Swap::Full,
        (false, true) => Swap::Goes,
        // Or there is none: then nobody has anything there.
        (false, false) => Swap::GivenUp,
    };
    let mut candidates = [Candidate::default(); MAX_PROGRAMS];
    let mut count = 0;
    for_each_thread(|process| {
        let is_known = candidates[..count].iter().any(|known| known.number == process.id);
        if count < MAX_PROGRAMS && !is_known && !tried.contains(&process.id) {
            let pages = process.pages_to_come_back() as u64;
            let away = process.away.load(Ordering::Relaxed) as u64;
            let program = Candidate {
                number: process.id,
                system: process.system,
                front: level::is_in_front(process),
                unsaved: process.windows.all().any(|window| window.has_unsaved()),
                ending: process.is_killed(),
                backdrop: process.backdrop,
                ..Candidate::default()
            };
            candidates[count] = program.with_memory(pages, away, swap);
            count += 1;
        }
    });
    let chosen = memory::choose(&candidates[..count])?;
    let mut found = None;
    for_each_thread(|process| {
        if process.id == chosen {
            found = Some(Program(process.clone()));
        }
    });
    found
}

impl Program {
    pub fn id(&self) -> u32 {
        self.0.id
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }

    /// How much memory it has that comes back with it: what others have as well does not.
    pub fn bytes(&self) -> u64 {
        self.0.pages.load(Ordering::Relaxed) as u64 * PAGE_SIZE
    }

    /// Writes a line of the log about it ([`super::telling`]).
    pub fn tells(&self, write: impl FnOnce()) {
        self.0.tells(About::Programs, write);
    }

    /// Has the program end. Returns `false` if somebody else has done so before.
    pub fn end(&self) -> bool {
        if self.0.is_killed() {
            return false;
        }
        self.0.for_memory.store(true, Ordering::Release);
        self.0.kill();
        true
    }

    /// Takes the memory back that the program has asked for while it ran. It must have been told to
    /// end. If somebody is working on that memory for longer than `timeout_ms`, it stays.
    pub fn take_memory(&self, timeout_ms: u64) {
        if let Some(mut memory) = self.0.memory.lock_timeout(timeout_ms)
            && let Some(memory) = memory.as_mut()
        {
            memory.give_up();
            self.0.note_memory(memory);
        }
    }

    /// Whether it is over and everything it had has come back.
    pub fn is_gone(&self) -> bool {
        self.0.is_gone()
    }
}

/// Tells the user, if the program with the title `title` was ended for its memory, or because a part of
/// that did not come back from the disk: it has not closed itself, nor has it done anything wrong. For
/// the kernel's own task, once it is over.
pub fn tell(process: &Process, title: &str) {
    if let Some(Ended::Faulted(fault @ Fault::LostMemory)) = process.ended() {
        desktop::notice(&tf!("{name} was closed by the system: {reason}.", name = title, reason = shown(&fault)));
    } else if process.for_memory.load(Ordering::Acquire) {
        desktop::notify_as(Kind::Warning, Notification {
            title: &tf!("{name} was ended because the memory of the computer ran out", name = title),
            text: tr("Close programs you do not need."),
        });
    }
}
