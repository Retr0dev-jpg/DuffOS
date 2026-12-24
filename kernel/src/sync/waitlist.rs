//! Everybody who waits for the same thing.

use core::sync::atomic::{AtomicU64, Ordering};

use duffos_kcore::tasks::TaskSet;

use crate::task::{self, MAX_TASKS};

/// Bits of a word.
const BITS: usize = u64::BITS as usize;

/// The tasks that wait for something: that a program writes, that there is room in a pipe,
/// that something happens to a window. Whoever brings it about wakes them all, and each
/// looks for itself whether it was meant.
///
/// The one that waits enters the list first and looks afterwards, in every round, because
/// whoever wakes it has taken it out:
///
/// ```text
/// loop {
///     list.enter();
///     if let Some(result) = look() {
///         list.leave();
///         return result;
///     }
///     task::wait();
/// }
/// ```
///
/// The other side changes what is looked at first, and wakes afterwards. So at least one of
/// the two notices the other, and nobody waits for something that has happened. Both change
/// the same words in one step each, and what was done before such a step is seen by whoever
/// comes after it.
///
/// Whoever leaves the loop without [`WaitList::leave`] is woken once more for nothing, which
/// every loop that waits has to bear anyway.
pub struct WaitList([AtomicU64; MAX_TASKS / BITS]);

impl WaitList {
    pub const fn new() -> Self {
        Self([const { AtomicU64::new(0) }; MAX_TASKS / BITS])
    }

    /// The calling task waits from here on, or goes on with it.
    pub fn enter(&self) {
        if let Some((word, bit)) = self.place() {
            word.fetch_or(bit, Ordering::SeqCst);
        }
    }

    /// The calling task does not wait any more.
    pub fn leave(&self) {
        if let Some((word, bit)) = self.place() {
            word.fetch_and(!bit, Ordering::SeqCst);
        }
    }

    /// Whether somebody waits this moment.
    pub fn is_anybody_there(&self) -> bool {
        self.0.iter().any(|word| word.load(Ordering::SeqCst) != 0)
    }

    /// Wakes everybody who waits, as [`task::wake`] does. May be called from everywhere, also
    /// with a spin lock held that comes before that of the scheduler.
    pub fn wake_all(&self) {
        task::wake_all(self.take());
    }

    /// Wakes everybody who waits, as [`task::wake_soon`] does.
    pub fn wake_all_soon(&self) {
        task::wake_all_soon(self.take());
    }

    fn take(&self) -> TaskSet {
        TaskSet::from_words(self.0.each_ref().map(|word| word.swap(0, Ordering::SeqCst)))
    }

    /// Where the calling task stands. An idle task has no place: it never waits.
    fn place(&self) -> Option<(&AtomicU64, u64)> {
        let slot = task::current().index();
        self.0.get(slot / BITS).map(|word| (word, 1 << (slot % BITS)))
    }
}
