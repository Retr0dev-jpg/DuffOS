//! What is set aside of the memory for a task that takes many pages at once: the rules are in
//! [`duffos_kcore::aside`].
//!
//! Programs leave free what somebody has asked for here, and whoever else wants many pages finds so
//! much less. That lasts until the task has the pages, or gives up. If the program goes that it works
//! for, it gives up as well: a program ends at the way out of the kernel, and until then everything that
//! its threads hold there is dropped as always. Whoever waits for memory meanwhile stops with that.

use core::marker::PhantomData;

use duffos_kcore::aside::{Before, Book};

use super::swap;
use crate::task::{self, TASK_SLOTS};

static BOOK: Book<TASK_SLOTS> = Book::new();

/// So many pages are asked for, as long as this is there.
pub struct SetAside {
    task: usize,
    pages: usize,
    before: Before,
    /// It belongs to the task that has made it: what that one takes is what this is for.
    _stays: PhantomData<*const ()>,
}

impl SetAside {
    /// The calling task is about to take `pages` pages.
    pub fn new(pages: usize) -> Self {
        let task = task::current().index();
        Self { task, pages, before: BOOK.ask(task, pages), _stays: PhantomData }
    }

    /// Whether the pages are there and `kept` are left then, of those that `free` counts. From then
    /// on nobody else is told that they are there.
    pub fn promise(&self, kept: usize, free: impl Fn() -> usize) -> bool {
        BOOK.promise(self.task, self.pages, kept, free)
    }
}

impl Drop for SetAside {
    fn drop(&mut self) {
        BOOK.give_up(self.task, self.before);
    }
}

/// The calling task has got a page for the kernel.
pub fn took_one() {
    // Almost always nobody has asked for anything.
    if BOOK.asked() != 0 {
        BOOK.took(task::current().index(), 1);
    }
}

/// How many pages are asked for.
pub fn asked() -> usize {
    BOOK.asked()
}

/// How many more pages programs leave free for that. Where there is swap, those are all that are asked for:
/// somebody who waits for many pages would never see them otherwise, since whoever wants one is
/// always faster. Without swap nobody waits. He is told at once whether he gets them, and programs
/// leave him what he was promised.
pub fn left_by_programs() -> usize {
    if swap::is_on() { BOOK.asked() } else { BOOK.promised() }
}

/// How many of them are as good as taken.
pub fn promised() -> usize {
    BOOK.promised()
}
