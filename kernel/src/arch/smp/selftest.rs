//! The self-test of the processors, run once at boot when they have been started.

use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicU64, Ordering};

use super::on_each;
use crate::arch::cpu::IrqGuard;
use crate::arch::percpu;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::paging::{self, MapError};
use crate::mm::{stacks, tlb};
use crate::sync::SpinLock;
use crate::task::{self, TaskError};

/// How often each processor adds one.
const ADDITIONS: u64 = 1_000;
/// Most processors that do it at the same time: there has to be room for a task for
/// each.
const AT_ONCE: usize = 16;
/// How long a task may take.
const TASK_TIMEOUT_MS: u64 = 10_000;

/// Why [`self_test`] failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelfTestError {
    Spawn(TaskError),
    /// The task for this processor did not come to its end.
    NoTurn(usize),
    /// Tasks ran on processors that they were not for.
    WrongPlace,
    /// This is what the additions of all came to.
    LostAdditions(u64),
    /// There is no memory for the pages to try it with.
    NoPages(MapError),
    /// These processors, a bit for each, found something else in a page than what
    /// was there.
    WrongPage(u64),
}

impl fmt::Display for SelfTestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SelfTestError::Spawn(error) => write!(f, "cannot create a task: {error}"),
            SelfTestError::NoTurn(cpu) => write!(f, "a task for processor {cpu} did not run there"),
            SelfTestError::WrongPlace => f.write_str("a task ran on a processor that it was not for"),
            SelfTestError::LostAdditions(sum) => write!(f, "additions behind a lock got lost: they came to {sum}"),
            SelfTestError::NoPages(error) => write!(f, "no pages to try it with: {error}"),
            SelfTestError::WrongPage(set) => write!(f, "processors {set:#x} found a page that had been exchanged"),
        }
    }
}

/// Proves that every processor runs tasks, that a lock keeps them apart, and that
/// they forget a page which has changed. Returns how often each has added one.
pub fn self_test() -> Result<u64, SelfTestError> {
    additions()?;
    exchanged_pages()?;
    Ok(ADDITIONS)
}

/// A task on each processor, all of them after the same lock.
fn additions() -> Result<(), SelfTestError> {
    static SUM: SpinLock<u64> = SpinLock::new("self-test sum", 0);
    static WRONG_PLACES: AtomicU64 = AtomicU64::new(0);

    let processors: Vec<usize> = percpu::running().map(|(number, _)| number).collect();
    *SUM.lock() = 0;
    for some in processors.chunks(AT_ONCE) {
        let mut tasks = Vec::new();
        for &number in some {
            let task = task::spawn_on(number, "self-test 6", move || {
                for _ in 0..ADDITIONS {
                    *SUM.lock() += 1;
                }
                let _irq = IrqGuard::new();
                if percpu::index() != number {
                    WRONG_PLACES.fetch_add(1, Ordering::Relaxed);
                }
            });
            tasks.push((number, task.map_err(SelfTestError::Spawn)?));
        }
        for (number, task) in tasks {
            if !task::join(task, TASK_TIMEOUT_MS) {
                return Err(SelfTestError::NoTurn(number));
            }
        }
    }
    if WRONG_PLACES.load(Ordering::Relaxed) != 0 {
        return Err(SelfTestError::WrongPlace);
    }
    let sum = *SUM.lock();
    if sum != processors.len() as u64 * ADDITIONS {
        return Err(SelfTestError::LostAdditions(sum));
    }
    Ok(())
}

/// Two pages that every processor has looked at change places, and each looks
/// again.
fn exchanged_pages() -> Result<(), SelfTestError> {
    /// The address of the first page.
    static AT: AtomicU64 = AtomicU64::new(0);
    /// What the two are to hold.
    static FIRST: AtomicU64 = AtomicU64::new(0);
    static SECOND: AtomicU64 = AtomicU64::new(0);
    /// The processors that found something else.
    static WRONG: AtomicU64 = AtomicU64::new(0);

    fn look() {
        let first = AT.load(Ordering::Relaxed);
        // SAFETY: `on_each` calls this below, while both pages are mapped and
        // nobody writes to them.
        let found = unsafe { ((first as *const u64).read_volatile(), ((first + PAGE_SIZE) as *const u64).read_volatile()) };
        if found != (FIRST.load(Ordering::Relaxed), SECOND.load(Ordering::Relaxed)) {
            WRONG.fetch_or(1 << percpu::index(), Ordering::Relaxed);
        }
    }

    let pages = stacks::allocate(2).map_err(SelfTestError::NoPages)?;
    let second = pages.bottom + PAGE_SIZE;
    // SAFETY: both pages were just mapped, for this function alone.
    unsafe {
        (pages.bottom as *mut u64).write_volatile(1);
        (second as *mut u64).write_volatile(2);
    }
    AT.store(pages.bottom, Ordering::Relaxed);
    FIRST.store(1, Ordering::Relaxed);
    SECOND.store(2, Ordering::Relaxed);
    // Now each of them remembers where the two are.
    on_each(look);
    paging::exchange_pages(pages.bottom, second);
    tlb::flush_kernel(pages.bottom, 2);
    FIRST.store(2, Ordering::Relaxed);
    SECOND.store(1, Ordering::Relaxed);
    on_each(look);
    pages.free();
    match WRONG.load(Ordering::Relaxed) {
        0 => Ok(()),
        set => Err(SelfTestError::WrongPage(set)),
    }
}
