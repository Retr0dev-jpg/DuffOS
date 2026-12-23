//! What an interrupt handler says and one task waits for.

use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::arch::cpu;
use crate::mm::tlb;
use crate::task::{self, TaskId};
use crate::time;

/// Says that something has happened, for example that a device has done what it
/// was asked for. A handler raises it, and the one task that waits goes on.
///
/// A driver that waits does it in the task of whoever wants something from the
/// device, a program that reads a file or the desktop. That task gets wake-ups
/// that have nothing to do with the device, and needs them later. So the wait
/// here is not ended by them and does not use them up ([`task::hold`]).
///
/// An interrupt can get lost, so whoever waits looks at the device itself now
/// and then:
///
/// ```text
/// while !done() && !deadline.expired() {
///     signal.wait(10);
/// }
/// ```
pub struct Signal {
    raised: AtomicBool,
    /// The task that waits, as its slot plus one; zero for none.
    waiter: AtomicUsize,
}

impl Signal {
    pub const fn new() -> Self {
        Self {
            raised: AtomicBool::new(false),
            waiter: AtomicUsize::new(0),
        }
    }

    /// Says that it has happened. May be called from everywhere, also from
    /// interrupt handlers and with a spin lock held.
    pub fn raise(&self) {
        // First this, then the look for somebody who waits. The other side does
        // it the other way round, and all four in one order that everybody sees:
        // at least one of the two notices the other.
        self.raised.store(true, Ordering::SeqCst);
        if let Some(slot) = self.waiter.load(Ordering::SeqCst).checked_sub(1) {
            task::release(TaskId::from_index(slot));
        }
    }

    /// Waits until it has happened, `at_most_ms` milliseconds at the longest,
    /// and returns whether it has. If it had happened before, since the last
    /// time it was waited for, it returns at once. The other tasks run
    /// meanwhile, even if a device answers within a moment: whoever is released goes on
    /// before those of its level that compute, so that there is nothing to win by
    /// keeping the processor until then.
    ///
    /// Where nobody can wait, because interrupts are masked or there is no
    /// scheduler yet, it returns after a moment, so that the loop around it
    /// asks the device again and again.
    pub fn wait(&self, at_most_ms: u64) -> bool {
        let masked = !cpu::interrupts_enabled();
        if masked || !task::can_wait() {
            if masked {
                // Another processor may want something of this one meanwhile.
                tlb::serve();
            }
            cpu::pause();
            return self.take();
        }
        let end = time::ticks().saturating_add(at_most_ms.div_ceil(time::MS_PER_TICK).max(1));
        self.waiter.store(task::current().index() + 1, Ordering::SeqCst);
        let raised = loop {
            if self.take() {
                break true;
            }
            if time::ticks() >= end {
                break false;
            }
            task::hold(end);
        };
        self.waiter.store(0, Ordering::SeqCst);
        raised
    }

    /// Whether it has happened; from here on it has not any more.
    fn take(&self) -> bool {
        self.raised.swap(false, Ordering::SeqCst)
    }
}
