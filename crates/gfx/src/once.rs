//! A value that is written once and only read afterwards.

use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicU8, Ordering};

const CELL_EMPTY: u8 = 0;
const CELL_WRITING: u8 = 1;
const CELL_READY: u8 = 2;

/// A value that is written once, by whoever comes first, and read-only
/// afterwards.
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

    /// Stores the value. Returns it back if the cell holds one already, or
    /// if somebody else is storing one at this moment.
    pub fn set(&self, value: T) -> Result<(), T> {
        if self
            .state
            .compare_exchange(
                CELL_EMPTY,
                CELL_WRITING,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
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
