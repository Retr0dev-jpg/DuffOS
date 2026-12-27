//! Test builds only: keeps every processor busy with what several of them can get
//! into each other's way with.
//!
//! A few tasks do the same things over and over, all at the same time: they start
//! tasks and wait for their end, take pages and give them back, take memory from the
//! heap, and count behind a mutex and a spin lock. Each has another level every now and
//! then, so that they wait for each other and lend their levels in every way. What each of them writes down it
//! looks for again a moment later, when it has perhaps gone on on another processor.
//! If something else is there, the kernel has a mistake, and stops with a panic that
//! says what it was.
//!
//! Meanwhile the timers of the processors but the first one go over from coming once to
//! ticking again and again, and those processors can be halted and started again.

use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use duffos_abi::Error;

use crate::arch::{percpu, smp};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::stacks;
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, Level};
use crate::time::{self, Deadline};

/// Most tasks at work, each of which starts one more now and then. The table of the
/// scheduler has to have room for the rest of the system as well.
const MOST_WORKERS: usize = 6;
/// Pages that a worker takes at once.
const PAGES: usize = 2;
/// Most bytes it takes from the heap at once.
const MOST_BYTES: usize = 16 * 1024;
/// How long a task may take that has next to nothing to do.
const PATIENCE_MS: u64 = 60_000;
/// How long the processors stay halted.
const HALTED_MS: u64 = 100;

/// Two numbers that are the same whenever nobody holds the lock.
struct Pair(u64, u64);

/// What all workers share.
struct Work {
    counted: Mutex<Pair>,
    counted_quickly: SpinLock<Pair>,
    /// What the two should have come to.
    rounds: AtomicU64,
    /// How many workers have everything that they ever have at the same time.
    ready: AtomicUsize,
    enough: AtomicBool,
}

/// Works for so many seconds, and halts the other processors and starts them again
/// `restarts` times in between. Returns how often a worker has done everything.
pub fn run(seconds: u64, restarts: u64) -> Result<u64, Error> {
    let work = Arc::new(Work {
        counted: Mutex::new("stress mutex", Pair(0, 0)),
        counted_quickly: SpinLock::new("stress spin lock", Pair(0, 0)),
        rounds: AtomicU64::new(0),
        ready: AtomicUsize::new(0),
        enough: AtomicBool::new(false),
    });
    let processors = percpu::running_count();
    let count = (processors + 1).min(MOST_WORKERS);
    let mut workers = Vec::new();
    let mut refused = None;
    for number in 0..count {
        let work = work.clone();
        match task::spawn("stress", move || worker(&work, number as u64, count)) {
            Ok(task) => workers.push(task),
            Err(error) => {
                refused = Some(error);
                break;
            }
        }
    }
    if refused.is_none() {
        let step_ms = seconds * 1000 / (restarts + 1);
        let_them_work(step_ms);
        for _ in 0..restarts {
            let (halted, late) = smp::park_others();
            assert!(late.is_empty() && halted == processors - 1, "of {processors} processors {halted} halted");
            task::sleep_ms(HALTED_MS);
            let outcomes = smp::start_all().expect("the processors have been started before");
            for outcome in &outcomes {
                assert!(outcome.result.is_ok(), "processor {} did not start again", outcome.cpu);
            }
            assert!(percpu::running_count() == processors, "not all processors run again");
            let_them_work(step_ms);
        }
    }
    work.enough.store(true, Ordering::Relaxed);
    for task in workers {
        assert!(task::join(task, PATIENCE_MS), "a task of the stress test does not end");
    }
    if refused.is_some() {
        return Err(Error::Busy);
    }
    let rounds = work.rounds.load(Ordering::Relaxed);
    let Pair(first, second) = *work.counted.lock();
    let quick = work.counted_quickly.lock();
    // The task that a worker starts counts as well.
    assert!(
        [first, second, quick.0, quick.1].iter().all(|&number| number == 2 * rounds),
        "{rounds} rounds were counted as {first}, {second}, {} and {}",
        quick.0,
        quick.1
    );
    Ok(rounds)
}

/// Waits while the workers work, and has the timers change from one way to the other
/// meanwhile. By the time-stamp counter, because the timer counts less than there is
/// where an emulator does not get as many processors as it has: the ticks that come
/// too late are one.
fn let_them_work(milliseconds: u64) {
    let deadline = Deadline::after_ms(milliseconds);
    while !deadline.expired() {
        task::sleep_ms(10);
        smp::on_each(time::test_hooks::change_timer);
    }
}

/// Numbers that look like chance, and are the same in every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % limit
    }
}

fn worker(work: &Arc<Work>, number: u64, count: usize) {
    let mut dice = Dice(number);
    let mut round = 0;
    while round == 0 || !work.enough.load(Ordering::Relaxed) {
        round += 1;
        if dice.below(4) == 0 {
            task::set_level(task::current(), Level::ALL[dice.below(Level::ALL.len() as u64) as usize]);
        }
        task::check_books();
        let mark = number << 32 | round;
        // Pages: whoever had them before must not reach them any more, and this
        // must not reach the ones that somebody else has now.
        let pages = stacks::allocate(PAGES).expect("the stress test gets no pages");
        let words = |page: usize| (pages.bottom + page as u64 * PAGE_SIZE) as *mut u64;
        for page in 0..PAGES {
            // SAFETY: the page was mapped for this worker alone, which gives it back
            // below.
            unsafe { words(page).write_volatile(mark + page as u64) };
        }
        let bytes = vec![mark as u8; 1 + dice.below(MOST_BYTES as u64) as usize];
        let child = {
            let work = work.clone();
            task::spawn("stress child", move || {
                count_one(&work, false);
                if round == 1 {
                    // The most that is ever needed at once is needed at the start.
                    // So whoever looks before and after can tell what got lost.
                    work.ready.fetch_add(1, Ordering::Relaxed);
                    let deadline = Deadline::after_ms(PATIENCE_MS);
                    while work.ready.load(Ordering::Relaxed) < count {
                        assert!(!deadline.expired(), "not all tasks of the stress test have begun");
                        task::sleep_ms(1);
                    }
                }
            })
        };
        count_one(work, dice.below(8) == 0);
        match dice.below(4) {
            0 => task::yield_now(),
            1 => task::wait_timeout(1),
            _ => {}
        }
        match child {
            Ok(child) => assert!(task::join(child, PATIENCE_MS), "a task that a worker has started does not end"),
            // There is no room for it. It would have counted.
            Err(_) => count_one(work, false),
        }
        for page in 0..PAGES {
            // SAFETY: as above.
            let found = unsafe { words(page).read_volatile() };
            assert!(found == mark + page as u64, "a page holds {found:#x} and not {:#x}", mark + page as u64);
        }
        assert!(bytes.iter().all(|&byte| byte == mark as u8), "memory of the heap has changed");
        pages.free();
        work.rounds.fetch_add(1, Ordering::Relaxed);
    }
}

/// Counts one behind each of the locks. With `slowly` the task lets others run while
/// it holds the mutex.
fn count_one(work: &Work, slowly: bool) {
    {
        let mut pair = work.counted.lock();
        pair.0 += 1;
        if slowly {
            task::yield_now();
        }
        pair.1 += 1;
        assert!(pair.0 == pair.1, "somebody else was behind the mutex");
    }
    let mut pair = work.counted_quickly.lock();
    pair.0 += 1;
    pair.1 += 1;
    assert!(pair.0 == pair.1, "somebody else was behind the spin lock");
}
