//! Synchronization primitives.
//!
//! DuffOS runs on a single CPU, so the only sources of concurrency are
//! interrupt handlers and preemptive task switches (which are triggered by an
//! interrupt). A [`SpinLock`] therefore simply masks interrupts while it is
//! held. Because nothing else can run in the meantime, finding the lock
//! already taken means the current code path tried to take it twice, which is
//! reported as a kernel panic instead of hanging forever.
//!
//! Work that takes long, above all disk access, is serialized by a [`Mutex`]
//! instead, which leaves interrupts enabled: a task that finds it taken lets
//! the other tasks run until it is free.

use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

use crate::arch::cpu::{self, IrqGuard};
use crate::task;
use crate::time::Deadline;

/// Number of [`SpinLock`]s that are held right now.
static SPIN_LOCKS_HELD: AtomicUsize = AtomicUsize::new(0);

/// Number of [`SpinLock`]s that are held right now. The scheduler uses it to
/// catch a task switch inside a critical section.
pub fn spin_locks_held() -> usize {
    SPIN_LOCKS_HELD.load(Ordering::Relaxed)
}

/// Interrupt-masking mutual exclusion lock for short critical sections.
///
/// Code holding the lock must not block or switch tasks.
pub struct SpinLock<T> {
    name: &'static str,
    locked: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: access to the inner value is serialized by `locked` with interrupts
// masked, so sharing the lock between contexts is sound for `Send` data.
unsafe impl<T: Send> Sync for SpinLock<T> {}
// SAFETY: the lock owns its value.
unsafe impl<T: Send> Send for SpinLock<T> {}

impl<T> SpinLock<T> {
    /// Creates an unlocked lock. `name` is used in deadlock reports.
    pub const fn new(name: &'static str, value: T) -> Self {
        Self {
            name,
            locked: AtomicBool::new(false),
            value: UnsafeCell::new(value),
        }
    }

    /// Acquires the lock, masking interrupts until the guard is dropped.
    ///
    /// # Panics
    ///
    /// Panics if the lock is already held, which on a single CPU can only
    /// mean a re-entrant acquisition.
    #[track_caller]
    pub fn lock(&self) -> SpinGuard<'_, T> {
        let irq = IrqGuard::new();
        if self.locked.swap(true, Ordering::Acquire) {
            panic!("deadlock: lock '{}' acquired while already held", self.name);
        }
        SPIN_LOCKS_HELD.fetch_add(1, Ordering::Relaxed);
        SpinGuard { lock: self, _irq: irq }
    }

    /// Acquires the lock if it is free.
    pub fn try_lock(&self) -> Option<SpinGuard<'_, T>> {
        let irq = IrqGuard::new();
        if self.locked.swap(true, Ordering::Acquire) {
            None
        } else {
            SPIN_LOCKS_HELD.fetch_add(1, Ordering::Relaxed);
            Some(SpinGuard { lock: self, _irq: irq })
        }
    }
}

/// Guard returned by [`SpinLock::lock`].
pub struct SpinGuard<'a, T> {
    lock: &'a SpinLock<T>,
    // Dropped after `Drop::drop` released the lock, restoring the interrupt
    // flag last.
    _irq: IrqGuard,
}

impl<T> Deref for SpinGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: the guard proves exclusive access.
        unsafe { &*self.lock.value.get() }
    }
}

impl<T> DerefMut for SpinGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: the guard proves exclusive access.
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T> Drop for SpinGuard<'_, T> {
    fn drop(&mut self) {
        SPIN_LOCKS_HELD.fetch_sub(1, Ordering::Relaxed);
        self.lock.locked.store(false, Ordering::Release);
    }
}

/// Mutual exclusion lock for long critical sections, such as disk access.
///
/// Interrupts stay enabled while the lock is held, so the timer keeps ticking
/// during slow operations. In exchange the lock must never be taken by an
/// interrupt handler, nor while a [`SpinLock`] is held.
pub struct Mutex<T> {
    name: &'static str,
    locked: AtomicBool,
    /// Number of the task that holds the lock, plus one; zero while nobody
    /// is known to hold it. Only used to recognize a task that waits for
    /// itself.
    owner: AtomicUsize,
    value: UnsafeCell<T>,
}

// SAFETY: `locked` gives one holder at a time access to the value.
unsafe impl<T: Send> Sync for Mutex<T> {}
// SAFETY: the lock owns its value.
unsafe impl<T: Send> Send for Mutex<T> {}

impl<T> Mutex<T> {
    /// Creates an unlocked lock. `name` is used in deadlock reports.
    pub const fn new(name: &'static str, value: T) -> Self {
        Self {
            name,
            locked: AtomicBool::new(false),
            owner: AtomicUsize::new(0),
            value: UnsafeCell::new(value),
        }
    }

    /// Acquires the lock, waiting for the current holder if there is one.
    ///
    /// # Panics
    ///
    /// Panics if the calling task holds the lock already, or if the lock is
    /// held and interrupts are masked: in both cases the holder could never
    /// run again to release it.
    #[track_caller]
    pub fn lock(&self) -> MutexGuard<'_, T> {
        loop {
            if let Some(guard) = self.try_lock() {
                return guard;
            }
            if self.owner.load(Ordering::Relaxed) == task::current().index() + 1 {
                panic!("deadlock: lock '{}' acquired by the task that already holds it", self.name);
            }
            if !cpu::interrupts_enabled() {
                panic!("deadlock: lock '{}' is held and interrupts are masked", self.name);
            }
            // Let the holder get on with its work.
            task::yield_now();
        }
    }

    /// Acquires the lock like [`Self::lock`], but gives up if the holder
    /// has not released it after `timeout_ms` milliseconds. For the shutdown
    /// sequence, which must get on even if a task hangs while holding a lock.
    pub fn lock_timeout(&self, timeout_ms: u64) -> Option<MutexGuard<'_, T>> {
        let deadline = Deadline::after_ms(timeout_ms);
        loop {
            if let Some(guard) = self.try_lock() {
                return Some(guard);
            }
            if deadline.expired() || !cpu::interrupts_enabled() {
                return None;
            }
            task::yield_now();
        }
    }

    /// Acquires the lock if it is free.
    pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> {
        // Counted before the lock is taken: a task that has the lock must
        // never be seen without it in the count (see `task::kill`).
        task::mutex_taken();
        if self
            .locked
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            task::mutex_released();
            return None;
        }
        self.owner.store(task::current().index() + 1, Ordering::Relaxed);
        Some(MutexGuard { lock: self })
    }
}

/// Guard returned by [`Mutex::lock`].
pub struct MutexGuard<'a, T> {
    lock: &'a Mutex<T>,
}

impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: the guard proves exclusive access.
        unsafe { &*self.lock.value.get() }
    }
}

impl<T> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: the guard proves exclusive access.
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        self.lock.owner.store(0, Ordering::Relaxed);
        self.lock.locked.store(false, Ordering::Release);
        task::mutex_released();
    }
}

const CELL_EMPTY: u8 = 0;
const CELL_WRITING: u8 = 1;
const CELL_READY: u8 = 2;

/// A value that is written once during boot and read-only afterwards.
pub struct InitCell<T> {
    state: AtomicU8,
    value: UnsafeCell<MaybeUninit<T>>,
}

// SAFETY: the value is written exactly once, guarded by `state`, and only
// shared references are handed out afterwards.
unsafe impl<T: Send + Sync> Sync for InitCell<T> {}

impl<T> InitCell<T> {
    /// Creates an empty cell.
    pub const fn new() -> Self {
        Self {
            state: AtomicU8::new(CELL_EMPTY),
            value: UnsafeCell::new(MaybeUninit::uninit()),
        }
    }

    /// Stores the value. Returns it back if the cell was already initialized.
    pub fn set(&self, value: T) -> Result<(), T> {
        if self
            .state
            .compare_exchange(CELL_EMPTY, CELL_WRITING, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(value);
        }
        // SAFETY: the state transition above gives this call exclusive access
        // and no reader sees the value before the state becomes READY.
        unsafe { (*self.value.get()).write(value) };
        self.state.store(CELL_READY, Ordering::Release);
        Ok(())
    }

    /// Returns the value if it has been set.
    pub fn get(&self) -> Option<&T> {
        if self.state.load(Ordering::Acquire) == CELL_READY {
            // SAFETY: READY means the value is initialized and never changes.
            Some(unsafe { (*self.value.get()).assume_init_ref() })
        } else {
            None
        }
    }
}

/// Storage for data structures that are handed to the CPU itself (descriptor
/// tables, interrupt stacks).
///
/// The contents are written while the kernel is still single-threaded with
/// interrupts masked, and afterwards only the hardware reads them. The cell
/// only gives out a raw pointer; every dereference documents why it is sound.
#[repr(transparent)]
pub struct HardwareCell<T>(UnsafeCell<T>);

// SAFETY: see the type documentation; all access goes through raw pointers
// whose users uphold the single-writer rule.
unsafe impl<T> Sync for HardwareCell<T> {}

impl<T> HardwareCell<T> {
    /// Wraps a value.
    pub const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    /// Raw pointer to the contents.
    pub const fn get(&self) -> *mut T {
        self.0.get()
    }
}
