//! The tasks that wait for a mutex.
//!
//! What a mutex guards can take long, a request to a disk for example, and the task
//! that does it may sleep meanwhile. So whoever finds it taken looks at it for a
//! moment, in case that it is nearly done, and then rests until it is told that the
//! mutex is free. It does not keep a processor busy, and does not get into the way of
//! the one it waits for.
//!
//! A mutex that is free goes to the first who comes. That is mostly somebody who is
//! running, such as the task that has just released it and wants it again, and not
//! one that has to wake up first. A task that has missed it a few times so says that
//! it wants to be the next ([`Waiters::rest`]), and then the mutex is handed to it and
//! is never free in between ([`Waiters::take_next`]).

use core::sync::atomic::{AtomicU64, Ordering};

use crate::task::{self, MAX_TASKS, TaskId};
use crate::time;

/// How often a task finds the mutex taken before it wants to be the next.
const PATIENCE: u32 = 3;

const _: () = assert!(MAX_TASKS <= u64::BITS as usize);

pub(super) struct Waiters {
    /// The tasks to be told when the mutex is free, a bit for each.
    resting: AtomicU64,
    /// Those that want to be the next. Whoever takes a bit out decides what becomes
    /// of that task: the one that releases the mutex hands it over, or the task itself
    /// waits no longer.
    wanting: AtomicU64,
}

/// The bit of a task that waits. Only the tasks in line do: the idle ones have
/// nothing to wait for.
fn bit_of(task: TaskId) -> u64 {
    1 << task.index()
}

impl Waiters {
    pub(super) const fn new() -> Self {
        Self {
            resting: AtomicU64::new(0),
            wanting: AtomicU64::new(0),
        }
    }

    /// Lets `task`, which is the one that runs, rest until it is told that the mutex
    /// is free or its own, or until the next tick. It has tried `tries` times to get
    /// it. `is_free` looks whether it is free by now.
    ///
    /// The task looks at the mutex again afterwards, whatever ended the rest.
    pub(super) fn rest(&self, task: TaskId, tries: u32, is_free: impl Fn() -> bool) {
        // First this, then the look. The one who releases the mutex does it the other
        // way round, and all four are seen in one order by everybody: at least one of
        // the two notices the other.
        self.resting.fetch_or(bit_of(task), Ordering::SeqCst);
        if tries >= PATIENCE {
            self.wanting.fetch_or(bit_of(task), Ordering::SeqCst);
        }
        if !is_free() {
            task::hold(time::ticks() + 1);
        }
    }

    /// `task`, which is the one that runs, waits no longer. Returns whether the mutex
    /// is about to be handed to it, after `tries` tries as in [`Self::rest`]: then
    /// it has to take it.
    pub(super) fn leave(&self, task: TaskId, tries: u32) -> bool {
        self.resting.fetch_and(!bit_of(task), Ordering::Relaxed);
        tries >= PATIENCE && self.wanting.fetch_and(!bit_of(task), Ordering::AcqRel) & bit_of(task) == 0
    }

    /// The task that the mutex has to be handed to, if there is one. The caller
    /// still holds it. The search begins behind its own place in line, so that all get
    /// their turn.
    pub(super) fn take_next(&self) -> Option<TaskId> {
        if self.wanting.load(Ordering::Relaxed) == 0 {
            return None;
        }
        let own = task::current().index() as u32 % u64::BITS;
        loop {
            let set = self.wanting.load(Ordering::Acquire);
            if set == 0 {
                return None;
            }
            let slot = (set.rotate_right(own).trailing_zeros() + own) % u64::BITS;
            let task = TaskId::from_index(slot as usize);
            if self.wanting.fetch_and(!bit_of(task), Ordering::AcqRel) & bit_of(task) != 0 {
                return Some(task);
            }
        }
    }

    /// Tells all tasks that rest that the mutex is free.
    pub(super) fn tell(&self) {
        if self.resting.load(Ordering::SeqCst) == 0 {
            return;
        }
        let mut set = self.resting.swap(0, Ordering::SeqCst);
        while set != 0 {
            task::release(TaskId::from_index(set.trailing_zeros() as usize));
            set &= set - 1;
        }
    }
}
