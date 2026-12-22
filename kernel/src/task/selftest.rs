//! The self-test of the scheduler, run once at boot.

use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::{TaskError, join, sleep_ms, spawn, switch_count, yield_now};
use crate::time;

/// Result of [`self_test`].
pub struct SelfTest {
    /// Task switches the test caused.
    pub switches: usize,
    /// Milliseconds the test took.
    pub elapsed_ms: u64,
}

/// Why [`self_test`] failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelfTestError {
    Spawn(TaskError),
    /// Tasks that take turns voluntarily did not all get to run.
    Cooperation,
    /// A task that never gives up the CPU was not interrupted by the timer.
    Preemption,
    /// A task did not end.
    Join,
}

impl fmt::Display for SelfTestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SelfTestError::Spawn(error) => write!(f, "cannot create a task: {error}"),
            SelfTestError::Cooperation => f.write_str("tasks that yield to each other lost steps"),
            SelfTestError::Preemption => f.write_str("the timer does not take the CPU from a busy task"),
            SelfTestError::Join => f.write_str("a finished task was not cleaned up"),
        }
    }
}

/// Proves that tasks can be created, switched and ended before the desktop
/// depends on it: two tasks take turns, then the timer has to take the CPU
/// away from a task that never gives it up.
pub fn self_test() -> Result<SelfTest, SelfTestError> {
    const ROUNDS: usize = 100;
    static STEPS: AtomicUsize = AtomicUsize::new(0);
    static STOP: AtomicBool = AtomicBool::new(false);
    static SPINS: AtomicUsize = AtomicUsize::new(0);

    let started = time::ticks();
    let switches_before = switch_count();

    STEPS.store(0, Ordering::SeqCst);
    let worker = || {
        for _ in 0..ROUNDS {
            STEPS.fetch_add(1, Ordering::SeqCst);
            yield_now();
        }
    };
    let first = spawn("self-test 1", worker).map_err(SelfTestError::Spawn)?;
    let second = spawn("self-test 2", worker).map_err(SelfTestError::Spawn)?;
    if !join(first, 2000) || !join(second, 2000) {
        return Err(SelfTestError::Join);
    }
    if STEPS.load(Ordering::SeqCst) != 2 * ROUNDS {
        return Err(SelfTestError::Cooperation);
    }

    // A task that only stops when it is told to, or after half a second.
    STOP.store(false, Ordering::SeqCst);
    SPINS.store(0, Ordering::SeqCst);
    let spinner = spawn("self-test 3", || {
        let give_up = time::Deadline::after_ms(500);
        while !STOP.load(Ordering::SeqCst) && !give_up.expired() {
            SPINS.fetch_add(1, Ordering::Relaxed);
            core::hint::spin_loop();
        }
    })
    .map_err(SelfTestError::Spawn)?;
    let asleep = time::ticks();
    sleep_ms(3 * time::MS_PER_TICK);
    let slept = time::ticks() - asleep;
    STOP.store(true, Ordering::SeqCst);
    if !join(spinner, 2000) {
        return Err(SelfTestError::Join);
    }
    // Without preemption the sleeper only continues once the spinner has
    // given up by itself, far too late; and the spinner must have run.
    if slept > 20 || SPINS.load(Ordering::SeqCst) == 0 {
        return Err(SelfTestError::Preemption);
    }

    Ok(SelfTest {
        switches: switch_count() - switches_before,
        elapsed_ms: (time::ticks() - started) * time::MS_PER_TICK,
    })
}
