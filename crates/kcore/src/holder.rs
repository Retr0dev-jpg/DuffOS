//! Who holds a mutex, and whether somebody waits for it.
//!
//! What a mutex guards can take long, a request to a disk for example, and the task
//! that does it may sleep meanwhile. So whoever finds it taken rests until it is
//! told that the mutex is free, and does not keep a processor busy.
//!
//! All that takes no more than one word in memory as long as nobody has to wait:
//! whoever finds it free writes its number there ([`Holder::take`]), and whoever is
//! done writes a zero ([`Holder::let_go`]). Those who wait stand in the books of the
//! scheduler, and a mark in the word says that there are some. Whoever finds the mark
//! has to let go of the mutex there ([`crate::sched::Sched::let_go`]), under the lock
//! of the scheduler. That one is also held when the mark is made and the task goes to
//! rest, so nobody can go to rest behind a mutex that has just become free.

use core::sync::atomic::{AtomicU32, Ordering};

/// What the word says about the holder while nobody holds the mutex. Otherwise it
/// has the number of the task plus one.
const FREE: u32 = 0;
/// The mark: there are tasks that wait.
const AWAITED: u32 = 1 << 31;

/// The holder of a mutex.
pub struct Holder {
    word: AtomicU32,
}

/// What the word says when the task with the number `task` is the holder.
fn mark(task: usize) -> u32 {
    task as u32 + 1
}

impl Holder {
    /// Nobody.
    pub const fn new() -> Self {
        Self { word: AtomicU32::new(FREE) }
    }

    /// The number of the task that holds the mutex; `None` if it is free.
    pub fn task(&self) -> Option<usize> {
        (self.word.load(Ordering::Relaxed) & !AWAITED).checked_sub(1).map(|task| task as usize)
    }

    /// Gives the mutex to `task` if it is free, also if there are others who wait for
    /// it. They are told once it is let go of.
    pub fn take(&self, task: usize) -> bool {
        self.take_or(task, |_| None).is_none()
    }

    /// Lets go of the mutex, if nobody waits for it. Returns whether that was so;
    /// otherwise it is still held.
    pub fn let_go(&self) -> bool {
        let word = self.word.load(Ordering::Relaxed);
        word & AWAITED == 0 && self.word.compare_exchange(word, FREE, Ordering::Release, Ordering::Relaxed).is_ok()
    }

    /// Notes that `task` is going to wait, and returns the holder; or gives it the mutex
    /// if that has become free, and returns `None`.
    ///
    /// Under the lock of the scheduler, like the two that follow.
    pub(crate) fn await_or_take(&self, task: usize) -> Option<usize> {
        self.take_or(task, |word| Some(word | AWAITED))
    }

    /// Gives the mutex to `task` if it is free, and returns `None`. If it is taken,
    /// makes what `otherwise` says of the word, if anything, and returns the holder.
    fn take_or(&self, task: usize, otherwise: impl Fn(u32) -> Option<u32>) -> Option<usize> {
        let mut word = self.word.load(Ordering::Relaxed);
        loop {
            let holder = (word & !AWAITED).checked_sub(1).map(|task| task as usize);
            let to = match holder {
                None => word | mark(task),
                Some(_) => match otherwise(word) {
                    Some(to) if to != word => to,
                    _ => return holder,
                },
            };
            match self.word.compare_exchange_weak(word, to, Ordering::Acquire, Ordering::Relaxed) {
                Ok(_) => return holder,
                Err(now) => word = now,
            }
        }
    }

    /// The mutex goes from its holder to `next`, or becomes free if there is none.
    /// `awaited` says whether there are still others who wait. Only for a holder that
    /// has found the mark: nobody else changes the word then.
    pub(crate) fn pass(&self, next: Option<usize>, awaited: bool) {
        let word = next.map_or(FREE, mark) | if awaited { AWAITED } else { 0 };
        self.word.store(word, Ordering::Release);
    }

    /// Makes the mutex free, whoever holds it, and tells nobody, neither now nor when
    /// it is let go of the next time. For a moment after which no task ever runs again
    /// but the one that wants the mutex now.
    pub fn forget(&self) {
        self.word.store(FREE, Ordering::Release);
    }

    /// What tells this mutex from every other one that somebody may be waiting for.
    pub(crate) fn id(&self) -> usize {
        &raw const self.word as usize
    }
}

impl Default for Holder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_task_at_a_time_holds_it() {
        let holder = Holder::new();
        assert_eq!(holder.task(), None);
        assert!(holder.take(5));
        assert_eq!(holder.task(), Some(5));
        assert!(!holder.take(5));
        assert!(!holder.take(6));
        assert!(holder.let_go());
        assert_eq!(holder.task(), None);
        assert!(holder.take(6));
    }

    #[test]
    fn nobody_lets_go_of_it_behind_the_back_of_those_who_wait() {
        let holder = Holder::new();
        assert!(holder.take(0));
        assert_eq!(holder.await_or_take(7), Some(0));
        assert_eq!(holder.await_or_take(8), Some(0));
        assert!(!holder.let_go());
        assert_eq!(holder.task(), Some(0));
        // Free, and one of the two is told. The other one waits on.
        holder.pass(None, true);
        assert_eq!(holder.task(), None);
        // Somebody else is faster. The mark stays.
        assert!(holder.take(3));
        assert!(!holder.let_go());
        holder.pass(Some(8), false);
        assert_eq!(holder.task(), Some(8));
        assert!(holder.let_go());
    }

    #[test]
    fn whoever_wants_to_wait_for_a_free_one_has_it() {
        let holder = Holder::new();
        assert_eq!(holder.await_or_take(254), None);
        assert_eq!(holder.task(), Some(254));
        assert!(holder.let_go());
    }

    #[test]
    fn a_mutex_whose_holder_never_comes_back_can_be_had_and_given_back() {
        let holder = Holder::new();
        assert!(holder.take(1));
        assert_eq!(holder.await_or_take(2), Some(1));
        holder.forget();
        assert_eq!(holder.task(), None);
        for _ in 0..2 {
            assert!(holder.take(5));
            // Without the scheduler, for the mark of the one who waits is gone, too.
            assert!(holder.let_go());
            assert_eq!(holder.task(), None);
        }
    }
}
