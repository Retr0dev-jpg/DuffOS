//! A set of tasks, by their slots in the table of the scheduler.
//!
//! For everybody who waits for the same thing: whoever brings it about takes them all
//! out in one step, and then wakes them. The set is one number, so it can be copied out
//! from under a lock, and no memory is asked for.

/// Slots there can be, at most.
pub const MOST_TASKS: usize = u128::BITS as usize;

/// A set of tasks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskSet(u128);

impl TaskSet {
    /// Nobody.
    pub const EMPTY: Self = Self(0);

    /// The set whose first 64 slots are the bits of `low`, and the next ones those of
    /// `high`.
    pub const fn from_words([low, high]: [u64; 2]) -> Self {
        Self(low as u128 | (high as u128) << 64)
    }

    /// Puts the task in the slot `slot` into the set.
    pub fn insert(&mut self, slot: usize) {
        self.0 |= Self::bit(slot);
    }

    /// Takes the task in the slot `slot` out of the set.
    pub fn remove(&mut self, slot: usize) {
        self.0 &= !Self::bit(slot);
    }

    /// The set with the task in the slot `slot` as well.
    #[must_use]
    pub fn with(mut self, slot: usize) -> Self {
        self.insert(slot);
        self
    }

    /// Everybody who is in one of the two sets.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn contains(self, slot: usize) -> bool {
        self.0 & Self::bit(slot) != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// How many there are.
    pub fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    /// Their slots, the lowest first.
    pub fn slots(self) -> impl Iterator<Item = usize> {
        let mut left = self.0;
        core::iter::from_fn(move || {
            let slot = (left != 0).then(|| left.trailing_zeros() as usize)?;
            left &= left - 1;
            Some(slot)
        })
    }

    fn bit(slot: usize) -> u128 {
        debug_assert!(slot < MOST_TASKS);
        1 << slot
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_is_in_the_set_once() {
        let mut set = TaskSet::EMPTY;
        assert!(set.is_empty());
        set.insert(5);
        set.insert(127);
        set.insert(5);
        assert_eq!(set.len(), 2);
        assert!(set.contains(5) && set.contains(127) && !set.contains(6));
        assert_eq!(set.and(TaskSet::EMPTY.with(5).with(6)).slots().collect::<Vec<_>>(), [5, 6, 127]);
        assert_eq!(set.with(64).slots().collect::<Vec<_>>(), [5, 64, 127]);
        // The set itself is as it was.
        assert_eq!(set.slots().collect::<Vec<_>>(), [5, 127]);
        set.remove(5);
        set.remove(6);
        assert_eq!(set, TaskSet::EMPTY.with(127));
        assert_eq!(TaskSet::EMPTY.slots().next(), None);
    }

    #[test]
    fn two_words_make_one_set() {
        let set = TaskSet::from_words([1 << 63 | 1, 1 << 63 | 2]);
        assert_eq!(set.slots().collect::<Vec<_>>(), [0, 63, 65, 127]);
    }
}
