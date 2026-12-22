//! The self-test of the interrupts of devices, run once at boot.

use alloc::boxed::Box;
use core::fmt;
use core::sync::atomic::{AtomicU32, Ordering};

use super::{TABLE, User, release, vector};
use crate::arch::{apic, percpu};
use crate::sync::Signal;
use crate::task::{self, TaskError};
use crate::time;

/// How long everything in the test gets. It takes no time at all.
const TIMEOUT_MS: u64 = 500;

/// Why [`self_test`] failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelfTestError {
    /// All vectors are taken already.
    NoVector,
    /// There is no task that could interrupt this one while it waits.
    Spawn(TaskError),
    /// The interrupt did not end the wait.
    NoSignal,
    /// Not every handler was called, or one more than once.
    Handlers(u32, u32),
    /// The wait for the interrupt has used up a wake-up that was not for it.
    LostWakeUp,
    /// The task did not end.
    Join,
}

impl fmt::Display for SelfTestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SelfTestError::NoVector => f.write_str("there is no vector for them"),
            SelfTestError::Spawn(error) => write!(f, "cannot create a task: {error}"),
            SelfTestError::NoSignal => f.write_str("the task that waited for one did not go on"),
            SelfTestError::Handlers(first, second) => {
                write!(f, "one came for two devices, and their handlers were called {first} and {second} times")
            }
            SelfTestError::LostWakeUp => f.write_str("a task that waited for one has lost what else it was told"),
            SelfTestError::Join => f.write_str("a finished task was not cleaned up"),
        }
    }
}

static ARRIVED: Signal = Signal::new();
static CALLED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

fn on_interrupt(context: usize) -> bool {
    CALLED[context].fetch_add(1, Ordering::Relaxed);
    // The last one says it: the task that waits may go on at once, on another
    // processor, and then both have been called.
    if context == CALLED.len() - 1 {
        ARRIVED.raise();
    }
    true
}

/// Proves that an interrupt on a vector for devices reaches each of the handlers
/// there, that a task which waits for it goes on, and that this wait leaves what
/// the task is told otherwise for later. The interrupt is one the processor
/// sends itself, as a device would.
pub fn self_test() -> Result<(), SelfTestError> {
    let user = |context| {
        Box::new(User {
            what: "self-test",
            handler: on_interrupt,
            context,
            before: None,
        })
    };
    let users = [user(0), user(1)];
    let places = {
        let mut table = TABLE.lock();
        let [first, second] = users;
        let first = table.add(first).map_err(|_| SelfTestError::NoVector)?;
        let second = table.share(first.slot, second).map_err(|_| SelfTestError::NoVector)?;
        [first, second]
    };
    let result = interrupt_and_wait(vector(places[0].slot));
    for place in places {
        release(place);
    }
    result
}

fn interrupt_and_wait(vector: u8) -> Result<(), SelfTestError> {
    let me = task::current();
    // A device could not send to every number of a processor, and is looked at
    // then. The processor can, whatever its own is: that is no reason to stop.
    let target = percpu::of(0).apic_id.load(Ordering::Relaxed);
    let other = task::spawn("self-test 5", move || {
        // Runs while the first task waits, which this must not end, and must
        // not be forgotten over it.
        task::wake(me);
        task::yield_now();
        apic::send(target, vector);
    })
    .map_err(SelfTestError::Spawn)?;
    if !ARRIVED.wait(TIMEOUT_MS) {
        return Err(SelfTestError::NoSignal);
    }
    let [first, second] = CALLED.each_ref().map(|called| called.load(Ordering::Relaxed));
    if (first, second) != (1, 1) {
        return Err(SelfTestError::Handlers(first, second));
    }
    let start = time::ticks();
    task::wait_timeout(TIMEOUT_MS);
    if (time::ticks() - start) * time::MS_PER_TICK >= TIMEOUT_MS / 2 {
        return Err(SelfTestError::LostWakeUp);
    }
    if !task::join(other, TIMEOUT_MS) {
        return Err(SelfTestError::Join);
    }
    Ok(())
}
