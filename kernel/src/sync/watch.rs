//! Builds for tests only: watches the order in which locks are taken.
//!
//! What the order is and what goes against it is worked out in
//! [`duffos_kcore::lockorder`]. Here is what it needs to know from the running
//! system: which locks are held at the moment. A spin lock is held by a
//! processor and a mutex by a task, so there is a set for each of either, and
//! only the processor or the task itself writes to it.
//!
//! An interrupt handler that takes a spin lock takes it, for this purpose,
//! with the mutexes of the task held that it has interrupted. That is as it
//! should be: that task does not let go of them before the handler is done.
//!
//! Locks are taken many thousand times in a second, and nearly always the way
//! they were before. So each lock remembers with which others it was found to
//! be right, and only what is new is looked up in the common table.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use duffos_kcore::lockorder::{LockOrder, MAX_NAMES, Mistake, Set};

use super::{HardwareCell, RULES};
use crate::arch::cpu::{self, IrqGuard};
use crate::arch::percpu::{self, PerCpu};
use crate::task::TASK_SLOTS;

/// Words of a set.
const WORDS: usize = MAX_NAMES / 64;

/// Locks that are held, by the numbers of their names. Atomic only because
/// other processors could look: the one who writes is always the same, so a
/// change need not be one step for them.
pub struct Held([AtomicU64; WORDS]);

impl Held {
    pub const fn new() -> Self {
        Self([const { AtomicU64::new(0) }; WORDS])
    }

    fn get(&self) -> Set {
        as_set(&self.0)
    }

    fn insert(&self, number: usize) {
        let word = &self.0[number / 64];
        word.store(word.load(Ordering::Relaxed) | 1 << (number % 64), Ordering::Relaxed);
    }

    fn remove(&self, number: usize) {
        let word = &self.0[number / 64];
        word.store(word.load(Ordering::Relaxed) & !(1 << (number % 64)), Ordering::Relaxed);
    }
}

fn as_set(words: &[AtomicU64; WORDS]) -> Set {
    words.iter().rev().fold(0, |set, word| set << 64 | word.load(Ordering::Relaxed) as Set)
}

/// The mutexes that each task holds. The spin locks of a processor are in its
/// record.
static BY_TASK: [Held; TASK_SLOTS] = [const { Held::new() }; TASK_SLOTS];

/// What is known about the order. Not behind a [`super::SpinLock`], which
/// would have to be watched itself.
static ORDER: HardwareCell<LockOrder> = HardwareCell::new(LockOrder::new());
/// Somebody works with [`ORDER`].
static BUSY: AtomicBool = AtomicBool::new(false);
/// Nobody looks at the order any more.
static STOPPED: AtomicBool = AtomicBool::new(false);

fn has_stopped() -> bool {
    STOPPED.load(Ordering::Relaxed)
}

fn with_order<R>(f: impl FnOnce(&mut LockOrder) -> R) -> R {
    let _irq = IrqGuard::new();
    while BUSY.swap(true, Ordering::Acquire) {
        cpu::pause();
    }
    // SAFETY: `BUSY` lets one processor in at a time, and with interrupts
    // masked nothing else runs on that one before it is done.
    let result = f(unsafe { &mut *ORDER.get() });
    BUSY.store(false, Ordering::Release);
    result
}

/// Stops the system because of a mistake, at the place of whoever makes it.
#[track_caller]
fn stop_unless_right<T>(result: Result<T, Mistake>) -> T {
    match result {
        Ok(value) => value,
        Err(mistake) => panic!("{mistake}"),
    }
}

/// What a lock remembers of its place in the order.
pub struct Watch {
    /// The number of its name plus one; zero until it is taken for the first
    /// time.
    number: AtomicU8,
    /// The locks that may be held when it is taken, as far as that has come
    /// up. A set like that of those which are held, but everybody adds to it.
    right_with: [AtomicU64; WORDS],
}

impl Watch {
    pub const fn new() -> Self {
        Self {
            number: AtomicU8::new(0),
            right_with: [const { AtomicU64::new(0) }; WORDS],
        }
    }

    /// The number of its name.
    #[track_caller]
    fn number(&self, name: &'static str) -> usize {
        match self.number.load(Ordering::Relaxed) {
            0 => {
                let number = stop_unless_right(with_order(|order| order.number(name)));
                self.number.store(number as u8 + 1, Ordering::Relaxed);
                number
            }
            known => known as usize - 1,
        }
    }

    /// Stops the system if whoever holds the locks in `held` may not take this
    /// one.
    #[track_caller]
    fn wanted(&self, name: &'static str, held: Set) {
        if held & !as_set(&self.right_with) == 0 {
            return;
        }
        let number = self.number(name);
        stop_unless_right(with_order(|order| order.take(held, number)));
        for (index, word) in self.right_with.iter().enumerate() {
            word.fetch_or((held >> (64 * index)) as u64, Ordering::Relaxed);
        }
    }

    /// The spin lock is about to be waited for on the processor `cpu`, or was
    /// free and has just been taken.
    #[track_caller]
    pub fn spin_lock_wanted(&self, name: &'static str, cpu: &PerCpu) {
        if has_stopped() {
            return;
        }
        let mutexes = &BY_TASK[cpu.current.load(Ordering::Relaxed)];
        self.wanted(name, cpu.held.get() | mutexes.get());
    }

    /// The spin lock is held on the processor `cpu` from here on.
    #[track_caller]
    pub fn spin_lock_taken(&self, name: &'static str, cpu: &PerCpu) {
        if has_stopped() {
            return;
        }
        cpu.held.insert(self.number(name));
    }

    /// The spin lock is not held on the processor `cpu` any more.
    pub fn spin_lock_released(&self, cpu: &PerCpu) {
        if has_stopped() {
            return;
        }
        cpu.held.remove(self.number.load(Ordering::Relaxed) as usize - 1);
    }

    /// The mutex is about to be waited for by the running task, or was free and
    /// has just been taken.
    #[track_caller]
    pub fn mutex_wanted(&self, name: &'static str) {
        if has_stopped() {
            return;
        }
        let _irq = IrqGuard::new();
        let cpu = percpu::this();
        let spin_locks = cpu.held.get();
        if spin_locks != 0 {
            let held = with_order(|order| order.names_in(spin_locks).next()).unwrap_or_default();
            panic!("lock order: the mutex '{name}' is acquired while the spin lock '{held}' is held");
        }
        self.wanted(name, BY_TASK[cpu.current.load(Ordering::Relaxed)].get());
    }

    /// The mutex is held by the running task from here on.
    #[track_caller]
    pub fn mutex_taken(&self, name: &'static str) {
        if has_stopped() {
            return;
        }
        let number = self.number(name);
        let _irq = IrqGuard::new();
        BY_TASK[percpu::this().current.load(Ordering::Relaxed)].insert(number);
    }

    /// The mutex is not held by the running task any more.
    pub fn mutex_released(&self) {
        if has_stopped() {
            return;
        }
        let _irq = IrqGuard::new();
        BY_TASK[percpu::this().current.load(Ordering::Relaxed)].remove(self.number.load(Ordering::Relaxed) as usize - 1);
    }
}

/// Makes the rules known, so that whoever goes against one is noticed even if
/// nobody has kept to it before.
pub fn start_watch() {
    for rule in RULES {
        stop_unless_right(with_order(|order| order.rule(rule)));
    }
}

/// Ends the watch, for the path of a panic. The one who panics may hold any lock and
/// be in the middle of anything, this watch among it, and takes what it needs in
/// whatever order.
pub fn stop_watch() {
    STOPPED.store(true, Ordering::Relaxed);
}

/// How many locks there are by name, and for how many pairs of them the order
/// is known; `None` in a build that does not watch it.
pub fn watched() -> Option<(usize, u32)> {
    Some(with_order(|order| order.known()))
}

/// Stops the system if the running task, which is about to end, holds a mutex:
/// nobody could ever release it.
pub fn check_nothing_held() {
    let _irq = IrqGuard::new();
    let held = BY_TASK[percpu::this().current.load(Ordering::Relaxed)].get();
    if held != 0 {
        let name = with_order(|order| order.names_in(held).next()).unwrap_or_default();
        panic!("a task ends while it holds the lock '{name}'");
    }
}
