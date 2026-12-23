//! The self-test of the locks, run once at boot.

use core::fmt;
use core::sync::atomic::Ordering;

use super::{FREE, Mutex, SpinLock, spin_locks_held};
use crate::arch::cpu::{self, IrqGuard};
use crate::arch::percpu;
use crate::task::{self, TaskError};
use crate::time::Deadline;

/// Time the task that waits for the mutex gets to be over.
const JOIN_TIMEOUT_MS: u64 = 2_000;

/// Why [`self_test`] failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelfTestError {
    /// The lock does not name its holder, or names one though it is free.
    Holder,
    /// A lock that is held was given to somebody else.
    GivenTwice,
    /// A spin lock does not keep interrupts out, or does not let them in again.
    Interrupts,
    /// A task that waited for a mutex did not get it.
    Waiting,
    /// A mutex went to a task that waited for it although no other task could run.
    HandedOver,
    /// A task that had missed a mutex a few times was passed over once more.
    PassedOver,
    /// There is no task that could wait.
    Spawn(TaskError),
}

impl fmt::Display for SelfTestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SelfTestError::Holder => f.write_str("a lock does not know who holds it"),
            SelfTestError::GivenTwice => f.write_str("a lock that is held was given away a second time"),
            SelfTestError::Interrupts => f.write_str("a spin lock does not mask interrupts while it is held, and only then"),
            SelfTestError::Waiting => f.write_str("a task that waited for a mutex did not get it"),
            SelfTestError::HandedOver => f.write_str("a mutex was handed to a task while interrupts were masked"),
            SelfTestError::PassedOver => f.write_str("a task that has missed a mutex a few times is not the next to get it"),
            SelfTestError::Spawn(error) => write!(f, "cannot create a task: {error}"),
        }
    }
}

/// Proves that a lock knows who holds it and lets nobody else in, that a task
/// which finds a mutex taken gets it, also if somebody else is always faster than it,
/// and that it is not handed to that task while no other one than this can run.
pub fn self_test() -> Result<(), SelfTestError> {
    static SPIN_LOCK: SpinLock<u32> = SpinLock::new("self-test spin lock", 0);
    static MUTEX: Mutex<u32> = Mutex::new("self-test mutex", 0);

    let enabled = cpu::interrupts_enabled();
    {
        let _guard = SPIN_LOCK.lock();
        if cpu::interrupts_enabled() {
            return Err(SelfTestError::Interrupts);
        }
        if SPIN_LOCK.holder.load(Ordering::Relaxed) != percpu::index() as u32 + 1 || spin_locks_held() != 1 {
            return Err(SelfTestError::Holder);
        }
        if SPIN_LOCK.try_lock().is_some() {
            return Err(SelfTestError::GivenTwice);
        }
    }
    if cpu::interrupts_enabled() != enabled {
        return Err(SelfTestError::Interrupts);
    }
    {
        let _irq = IrqGuard::new();
        if SPIN_LOCK.holder.load(Ordering::Relaxed) != FREE || spin_locks_held() != 0 {
            return Err(SelfTestError::Holder);
        }
    }

    let mut guard = MUTEX.lock();
    if MUTEX.holder.task() != Some(task::current().index()) {
        return Err(SelfTestError::Holder);
    }
    let other = task::spawn("self-test 4", || *MUTEX.lock() += 1).map_err(SelfTestError::Spawn)?;
    // It finds the mutex taken and gives the CPU back.
    task::yield_now();
    if *guard != 0 {
        return Err(SelfTestError::GivenTwice);
    }
    // Each time it is woken, and this task, which goes before it, has the mutex again
    // before it comes; until it has missed it a few times, and is the next to get it.
    // How many times that takes is not said: the end of its turn may come between the
    // two, and it has not missed it then.
    let deadline = Deadline::after_ms(JOIN_TIMEOUT_MS);
    loop {
        drop(guard);
        match MUTEX.try_lock() {
            Some(again) if *again == 0 => guard = again,
            _ => break,
        }
        if deadline.expired() {
            return Err(SelfTestError::PassedOver);
        }
        task::yield_now();
        {
            // As at the end of a shutdown, when the others never run again.
            let _irq = IrqGuard::new();
            drop(guard);
            guard = MUTEX.try_lock().ok_or(SelfTestError::HandedOver)?;
        }
        task::yield_now();
    }
    if !task::join(other, JOIN_TIMEOUT_MS) || *MUTEX.lock() != 1 {
        return Err(SelfTestError::Waiting);
    }
    Ok(())
}
