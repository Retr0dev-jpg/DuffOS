//! The self-tests of the scheduler, run once at boot, when there is one processor
//! still.

use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::{
    Level, SCHEDULER, TaskError, current, join, sleep_ms, spawn, spawn_at, switch_count, wait, wait_timeout, wake,
    yield_now,
};
use crate::sync::Mutex;
use crate::time::{self, Deadline};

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
    static GAVE_UP: AtomicBool = AtomicBool::new(false);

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

    // A task that only stops when it is told to, or gives up after two seconds.
    STOP.store(false, Ordering::SeqCst);
    SPINS.store(0, Ordering::SeqCst);
    GAVE_UP.store(false, Ordering::SeqCst);
    let spinner = spawn("self-test 3", || {
        let give_up = time::Deadline::after_ms(2_000);
        while !STOP.load(Ordering::SeqCst) {
            if give_up.expired() {
                GAVE_UP.store(true, Ordering::SeqCst);
                break;
            }
            SPINS.fetch_add(1, Ordering::Relaxed);
            core::hint::spin_loop();
        }
    })
    .map_err(SelfTestError::Spawn)?;
    // Where a virtual machine stands still right before the sleep, that is over before it has
    // begun, and the spinner had no turn yet.
    let no_turn = time::Deadline::after_ms(2_000);
    loop {
        sleep_ms(3 * time::MS_PER_TICK);
        if SPINS.load(Ordering::SeqCst) > 0 || no_turn.expired() {
            break;
        }
    }
    STOP.store(true, Ordering::SeqCst);
    if !join(spinner, 4_000) {
        return Err(SelfTestError::Join);
    }
    // Without preemption the sleeper only continues once the spinner has given up by
    // itself; and the spinner must have run. How long the sleeper has slept says less: a
    // virtual machine whose host has much to do can stand still for that long.
    if GAVE_UP.load(Ordering::SeqCst) || SPINS.load(Ordering::SeqCst) == 0 {
        return Err(SelfTestError::Preemption);
    }

    Ok(SelfTest {
        switches: switch_count() - switches_before,
        elapsed_ms: (time::ticks() - started) * time::MS_PER_TICK,
    })
}

/// Why [`self_test_levels`] failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelsError {
    Spawn(TaskError),
    /// A task that goes before another one had to wait for it.
    AtOnce,
    /// A task was woken while it waited for the end of another one, and did not hear of it.
    Unheard,
    /// A task that has a mutex did not get the level of the one that waits for it.
    Lent,
    /// A task in the background had no turn while another one was busy.
    Starved,
    /// A task did not end.
    Join,
}

impl fmt::Display for LevelsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LevelsError::Spawn(error) => write!(f, "cannot create a task: {error}"),
            LevelsError::AtOnce => f.write_str("a task that was woken waited for one of a lower level"),
            LevelsError::Unheard => f.write_str("what wakes a task that waits for the end of another one is lost"),
            LevelsError::Lent => f.write_str("a task in the background does not let go of what the system waits for"),
            LevelsError::Starved => f.write_str("a task in the background never had its turn"),
            LevelsError::Join => f.write_str("a finished task was not cleaned up"),
        }
    }
}

/// How long everything in the test of the levels gets. It takes a few ticks.
const LEVELS_TIMEOUT_MS: u64 = 2_000;

/// Proves that a task which is woken runs at once if it goes before the one that wakes
/// it, that no task misses that it was woken, that whoever has a mutex is as urgent as
/// the one that waits for it, and that nobody waits for ever, however low its level is.
///
/// None of it goes by the time that something takes: what is wrong would not happen at
/// all.
pub fn self_test_levels() -> Result<(), LevelsError> {
    let turn = time::tsc_hz() / time::TICK_HZ;
    let set_patience = |patience| SCHEDULER.lock().line.set_times(turn, patience);
    // Or the level that is not lent would not be missed.
    let patience = set_patience(u64::MAX);
    let result = test_waking().and_then(|()| {
        STOP.store(false, Ordering::SeqCst);
        test_lending_and_patience(|| {
            set_patience(2 * turn);
        })
    });
    STOP.store(true, Ordering::SeqCst);
    set_patience(patience);
    result
}

/// The tasks that compute without a pause are to end.
static STOP: AtomicBool = AtomicBool::new(false);

fn test_waking() -> Result<(), LevelsError> {
    static WOKEN: AtomicBool = AtomicBool::new(false);
    static IN_ORDER: AtomicBool = AtomicBool::new(false);

    WOKEN.store(false, Ordering::SeqCst);
    IN_ORDER.store(false, Ordering::SeqCst);
    let urgent = spawn_at("self-test 7", Level::System, || {
        wait();
        WOKEN.store(true, Ordering::SeqCst);
    })
    .map_err(LevelsError::Spawn)?;
    // It waits by the time that a task of a lower level runs.
    let program = spawn("self-test 8", move || {
        let before = WOKEN.load(Ordering::SeqCst);
        wake(urgent);
        IN_ORDER.store(!before && WOKEN.load(Ordering::SeqCst), Ordering::SeqCst);
    })
    .map_err(LevelsError::Spawn)?;
    if !join(program, LEVELS_TIMEOUT_MS) || !join(urgent, LEVELS_TIMEOUT_MS) {
        return Err(LevelsError::Join);
    }
    if !IN_ORDER.load(Ordering::SeqCst) {
        return Err(LevelsError::AtOnce);
    }

    // A task that waits for the end of another one can be woken for something else. It has to
    // find that out as soon as it waits for that.
    let me = current();
    let other = spawn("self-test 11", move || {
        wake(me);
        sleep_ms(time::MS_PER_TICK);
    })
    .map_err(LevelsError::Spawn)?;
    if !join(other, LEVELS_TIMEOUT_MS) {
        return Err(LevelsError::Join);
    }
    let end = Deadline::after_ms(LEVELS_TIMEOUT_MS / 2);
    wait_timeout(LEVELS_TIMEOUT_MS);
    if end.expired() { Err(LevelsError::Unheard) } else { Ok(()) }
}

fn test_lending_and_patience(lose_patience: impl FnOnce()) -> Result<(), LevelsError> {
    static MUTEX: Mutex<bool> = Mutex::new("self-test levels", false);
    static HELD: AtomicBool = AtomicBool::new(false);
    static ASKED: AtomicBool = AtomicBool::new(false);
    static HAD_A_TURN: AtomicBool = AtomicBool::new(false);

    let comes = |what: &AtomicBool| {
        let deadline = Deadline::after_ms(LEVELS_TIMEOUT_MS);
        while !what.load(Ordering::SeqCst) && !deadline.expired() {
            sleep_ms(time::MS_PER_TICK);
        }
        what.load(Ordering::SeqCst)
    };
    HELD.store(false, Ordering::SeqCst);
    ASKED.store(false, Ordering::SeqCst);
    HAD_A_TURN.store(false, Ordering::SeqCst);
    let background = spawn_at("self-test 9", Level::Background, || {
        {
            let mut guard = MUTEX.lock();
            HELD.store(true, Ordering::SeqCst);
            while !ASKED.load(Ordering::SeqCst) {
                sleep_ms(time::MS_PER_TICK);
            }
            *guard = true;
        }
        // Its own level again, and the other one is busy.
        HAD_A_TURN.store(true, Ordering::SeqCst);
    })
    .map_err(LevelsError::Spawn)?;
    if !comes(&HELD) {
        return Err(LevelsError::Join);
    }
    let program = spawn("self-test 10", || {
        let give_up = Deadline::after_ms(3 * LEVELS_TIMEOUT_MS);
        while !STOP.load(Ordering::SeqCst) && !give_up.expired() {
            core::hint::spin_loop();
        }
    })
    .map_err(LevelsError::Spawn)?;
    ASKED.store(true, Ordering::SeqCst);
    let lent = MUTEX.lock_timeout(LEVELS_TIMEOUT_MS).is_some_and(|guard| *guard);
    lose_patience();
    let had_a_turn = comes(&HAD_A_TURN);
    STOP.store(true, Ordering::SeqCst);
    if !join(program, 2 * LEVELS_TIMEOUT_MS) || !join(background, LEVELS_TIMEOUT_MS) {
        return Err(LevelsError::Join);
    }
    match (lent, had_a_turn) {
        (false, _) => Err(LevelsError::Lent),
        (_, false) => Err(LevelsError::Starved),
        _ => Ok(()),
    }
}
