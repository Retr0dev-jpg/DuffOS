//! Whether a controller still interrupts.
//!
//! Whoever waits for a controller sleeps until its interrupt, and looks at it itself now and then,
//! because an interrupt can get lost. If none comes any more, everything goes on working in this way and
//! takes longer, and nothing says why. So it is counted how often something was only found by looking
//! since the last interrupt.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// So much is found by looking, without one interrupt in between, before the controller is said not to
/// interrupt any more. One that gets lost, or a few on a busy computer, are nothing to talk of.
pub const LIMIT: u32 = 200;

/// The count for one controller.
#[derive(Debug, Default)]
pub struct Unheard {
    since_interrupt: AtomicU32,
    is_told: AtomicBool,
}

impl Unheard {
    pub const fn new() -> Self {
        Self { since_interrupt: AtomicU32::new(0), is_told: AtomicBool::new(false) }
    }

    /// The controller has interrupted.
    pub fn has_interrupted(&self) {
        self.since_interrupt.store(0, Ordering::Relaxed);
    }

    /// Something was found by looking for which there should have been an interrupt. `weight` is for how many it
    /// counts. Returns whether this is the moment to say that there are none any more, which it is
    /// once.
    pub fn found_by_looking(&self, weight: u32) -> bool {
        let before = self.since_interrupt.fetch_add(weight, Ordering::Relaxed);
        before.saturating_add(weight) >= LIMIT && !self.is_told.swap(true, Ordering::Relaxed)
    }

    /// Whether it was that moment already.
    pub fn is_told(&self) -> bool {
        self.is_told.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_told_once() {
        let unheard = Unheard::new();
        assert!((1..LIMIT).all(|_| !unheard.found_by_looking(1)));
        assert!(!unheard.is_told());
        assert!(unheard.found_by_looking(1));
        assert!(unheard.is_told());
        assert!((0..3 * LIMIT).all(|_| !unheard.found_by_looking(1)));
        // Also if there was one more in between.
        unheard.has_interrupted();
        assert!((0..3 * LIMIT).all(|_| !unheard.found_by_looking(1)));
        assert!(unheard.is_told());
    }

    #[test]
    fn one_interrupt_in_between_is_enough() {
        let unheard = Unheard::new();
        for _ in 0..10 {
            assert!((1..LIMIT).all(|_| !unheard.found_by_looking(1)));
            unheard.has_interrupted();
        }
        assert!(!unheard.is_told());
    }

    #[test]
    fn what_took_long_counts_for_more() {
        let unheard = Unheard::new();
        assert!((0..3).all(|_| !unheard.found_by_looking(50)));
        assert!(unheard.found_by_looking(50));
        assert!(Unheard::new().found_by_looking(u32::MAX));
    }
}
