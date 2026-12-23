//! Threads that wait at a place in the memory of their program.
//!
//! A program decides in its own memory whether a thread has to wait: a lock is a number
//! there, and nobody asks the system as long as it is free. Only a thread that has found
//! it taken comes to the kernel, and says at which address it waits; whoever changes the
//! number afterwards says at which one to wake somebody. Here is who waits where, for one
//! program.
//!
//! No wake-up is lost as long as the two sides keep to this order. The one that waits
//! enters the list first and looks at the number afterwards, and does not begin to wait if
//! it is not what it has seen before. The one that wakes changes the number first and
//! looks at the list afterwards. Whichever comes first, one of the two sees the other.

use crate::tasks::TaskSet;

/// The threads of one program that wait, `N` at most: those that have waited longest
/// first.
pub struct Waiters<const N: usize> {
    /// The address and the slot of each. Those from `count` on mean nothing.
    waiting: [(u64, usize); N],
    count: usize,
}

impl<const N: usize> Waiters<N> {
    /// Nobody waits.
    pub const fn new() -> Self {
        Self { waiting: [(0, 0); N], count: 0 }
    }

    /// The thread whose task has the slot `slot` waits at `address` from here on. It stands
    /// in the list once at most. Returns whether there was room for it, which there is if `N`
    /// threads are all there can be.
    pub fn enter(&mut self, address: u64, slot: usize) -> bool {
        self.leave(slot);
        let Some(free) = self.waiting.get_mut(self.count) else {
            return false;
        };
        *free = (address, slot);
        self.count += 1;
        true
    }

    /// Whether the thread still waits: nobody has woken it.
    pub fn waits(&self, slot: usize) -> bool {
        self.place_of(slot).is_some()
    }

    /// The thread does not wait any more. Returns whether it still did: if not, somebody has
    /// woken it, and counts on it.
    pub fn leave(&mut self, slot: usize) -> bool {
        let Some(place) = self.place_of(slot) else {
            return false;
        };
        self.waiting.copy_within(place + 1..self.count, place);
        self.count -= 1;
        true
    }

    /// Takes those out of the list that wait at `address`, `most` of them at most and those
    /// that have waited longest first, and returns them, to be woken.
    pub fn wake(&mut self, address: u64, most: u64) -> TaskSet {
        let mut woken = TaskSet::EMPTY;
        let mut left = most;
        let mut kept = 0;
        for place in 0..self.count {
            let (at, slot) = self.waiting[place];
            if at == address && left > 0 {
                left -= 1;
                woken.insert(slot);
            } else {
                self.waiting[kept] = (at, slot);
                kept += 1;
            }
        }
        self.count = kept;
        woken
    }

    fn place_of(&self, slot: usize) -> Option<usize> {
        self.waiting[..self.count].iter().position(|&(_, other)| other == slot)
    }
}

impl<const N: usize> Default for Waiters<N> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(set: TaskSet) -> Vec<usize> {
        set.slots().collect()
    }

    #[test]
    fn whoever_has_waited_longest_is_woken_first() {
        let mut waiters = Waiters::<4>::new();
        for slot in [9, 3, 7] {
            assert!(waiters.enter(0x1000, slot));
        }
        assert_eq!(slots(waiters.wake(0x1000, 1)), [9]);
        assert!(!waiters.waits(9) && waiters.waits(3));
        assert_eq!(slots(waiters.wake(0x1000, 1)), [3]);
        assert_eq!(slots(waiters.wake(0x1000, 5)), [7]);
        assert_eq!(slots(waiters.wake(0x1000, u64::MAX)), []);
    }

    #[test]
    fn those_at_another_address_wait_on() {
        let mut waiters = Waiters::<4>::new();
        waiters.enter(0x1000, 1);
        waiters.enter(0x1004, 2);
        waiters.enter(0x1000, 3);
        assert_eq!(slots(waiters.wake(0x1008, 9)), []);
        assert_eq!(slots(waiters.wake(0x1000, 0)), []);
        assert_eq!(slots(waiters.wake(0x1000, 9)), [1, 3]);
        assert!(waiters.waits(2));
        assert_eq!(slots(waiters.wake(0x1004, 1)), [2]);
    }

    #[test]
    fn one_that_gives_up_knows_whether_somebody_was_faster() {
        let mut waiters = Waiters::<4>::new();
        waiters.enter(0x1000, 1);
        waiters.enter(0x1000, 2);
        waiters.enter(0x1000, 3);
        assert!(waiters.leave(2));
        assert!(!waiters.leave(2));
        assert_eq!(slots(waiters.wake(0x1000, 1)), [1]);
        assert!(!waiters.leave(1));
        assert_eq!(slots(waiters.wake(0x1000, 1)), [3]);
    }

    #[test]
    fn a_thread_waits_at_one_place() {
        let mut waiters = Waiters::<2>::new();
        assert!(waiters.enter(0x1000, 1));
        assert!(waiters.enter(0x2000, 1));
        assert!(waiters.enter(0x2000, 2));
        assert_eq!(slots(waiters.wake(0x1000, 9)), []);
        assert!(!waiters.enter(0x2000, 3));
        assert_eq!(slots(waiters.wake(0x2000, 9)), [1, 2]);
        assert!(waiters.enter(0x2000, 3));
    }
}
