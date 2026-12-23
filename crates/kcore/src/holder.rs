//! Who holds a mutex, who waits for it, and who gets it next.
//!
//! What a mutex guards can take long, a request to a disk for example, and the task
//! that does it may sleep meanwhile. So whoever finds it taken looks at it for a
//! moment, in case that it is nearly done, and then rests until it is told that the
//! mutex is free. It does not keep a processor busy, and does not get into the way of
//! the one it waits for.
//!
//! A mutex that is free goes to the first who comes. That is mostly somebody who is
//! running, such as the task that has just released it and wants it again, and not
//! one that has to wake up first. A task that has missed it a few times so says that
//! it wants to be the next, and then the mutex is handed to it and is never free in
//! between.
//!
//! How a task rests and is told is up to the kernel ([`Tasks`]).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// How often a task finds the mutex taken before it wants to be the next.
const PATIENCE: u32 = 3;
/// Most tasks there can be, by their numbers: a set of them fits into one word.
pub const MAX_TASKS: usize = u64::BITS as usize;
/// What the field for the holder says while nobody holds the mutex. Otherwise it
/// has the number of the task plus one.
const FREE: u32 = 0;

/// What the tasks that share a mutex can do.
pub trait Tasks {
    /// Looks at the mutex for a moment, for as long as `is_taken` says so. Not
    /// worth it where the holder cannot be running meanwhile.
    fn look(&self, is_taken: &dyn Fn() -> bool);
    /// Has the calling task rest until [`Self::tell`] is called for it, or for a
    /// short while. If that has happened since it last rested, it does not begin.
    fn rest(&self);
    /// Tells the task with the number `task` to look again.
    fn tell(&self, task: usize);
}

/// The holder of a mutex, and the tasks that wait.
pub struct Holder {
    /// The number of the task that holds it, plus one; or [`FREE`].
    holder: AtomicU32,
    /// The tasks to be told when the mutex is free, a bit for each.
    resting: AtomicU64,
    /// Those that want to be the next. Whoever takes a bit out decides what becomes
    /// of that task: the one that releases the mutex hands it over, or the task itself
    /// waits no longer.
    wanting: AtomicU64,
}

/// What the field for the holder says when the task with the number `task` is it.
fn mark(task: usize) -> u32 {
    task as u32 + 1
}

/// The bit of a task that waits.
fn bit(task: usize) -> u64 {
    1 << task
}

impl Holder {
    /// Nobody.
    pub const fn new() -> Self {
        Self {
            holder: AtomicU32::new(FREE),
            resting: AtomicU64::new(0),
            wanting: AtomicU64::new(0),
        }
    }

    /// The number of the task that holds the mutex; `None` if it is free.
    pub fn task(&self) -> Option<usize> {
        self.holder.load(Ordering::Relaxed).checked_sub(1).map(|task| task as usize)
    }

    /// Gives the mutex to `task` if it is free.
    pub fn take(&self, task: usize) -> bool {
        self.holder.compare_exchange(FREE, mark(task), Ordering::Acquire, Ordering::Relaxed).is_ok()
    }

    /// Lets `task`, which is the one that runs and does not hold the mutex, wait until
    /// it does, or until `is_enough` says that it has waited for long enough. Returns
    /// whether it holds it.
    pub fn wait(&self, task: usize, tasks: &impl Tasks, is_enough: impl Fn() -> bool) -> bool {
        debug_assert!(task < MAX_TASKS);
        let mut tries = 0;
        loop {
            // The holder may be at work this very moment, on another processor.
            tasks.look(&|| self.holder.load(Ordering::Relaxed) != FREE);
            match self.holder.compare_exchange(FREE, mark(task), Ordering::Acquire, Ordering::Acquire) {
                Ok(_) => {
                    self.leave(task, tries);
                    return true;
                }
                Err(holder) if holder == mark(task) => {
                    // It was handed over, and whoever did that has taken the bit out.
                    self.leave(task, 0);
                    return true;
                }
                Err(_) => {}
            }
            if is_enough() {
                if !self.leave(task, tries) {
                    return false;
                }
                while self.holder.load(Ordering::Acquire) != mark(task) {
                    core::hint::spin_loop();
                }
                return true;
            }
            tries += 1;
            // First this, then the look. The one who releases the mutex does it the
            // other way round, and all four are seen in one order by everybody: at
            // least one of the two notices the other.
            self.resting.fetch_or(bit(task), Ordering::SeqCst);
            // Said once and no more: whoever has taken the bit out meanwhile is about to
            // hand the mutex over. A second one would stay behind, and the task would
            // get the mutex another time, when it does not wait for it.
            if tries == PATIENCE {
                self.wanting.fetch_or(bit(task), Ordering::SeqCst);
            }
            if self.holder.load(Ordering::SeqCst) != FREE {
                tasks.rest();
            }
        }
    }

    /// `task` waits no longer. Returns whether the mutex is about to be handed to it,
    /// after `tries` tries as in [`Self::wait`]: then it has to take it.
    fn leave(&self, task: usize, tries: u32) -> bool {
        self.resting.fetch_and(!bit(task), Ordering::Relaxed);
        tries >= PATIENCE && self.wanting.fetch_and(!bit(task), Ordering::AcqRel) & bit(task) == 0
    }

    /// Takes the mutex away from the task that holds it, which is done with it: hands
    /// it to one that wants to be the next, or tells all that rest that it is free.
    ///
    /// Without `hands_over` it is free in any case. That is for a moment after which
    /// those who wait may never run again: whoever got it then would keep it for good.
    pub fn release(&self, hands_over: bool, tasks: &impl Tasks) {
        if let Some(next) = hands_over.then(|| self.take_next()).flatten() {
            self.holder.store(mark(next), Ordering::Release);
            tasks.tell(next);
            return;
        }
        self.holder.store(FREE, Ordering::SeqCst);
        if self.resting.load(Ordering::SeqCst) == 0 {
            return;
        }
        let mut set = self.resting.swap(0, Ordering::SeqCst);
        while set != 0 {
            tasks.tell(set.trailing_zeros() as usize);
            set &= set - 1;
        }
    }

    /// The task that the mutex has to be handed to, if there is one. Whoever holds it
    /// still does. The search begins behind that one's place in line, so that all get
    /// their turn.
    fn take_next(&self) -> Option<usize> {
        let own = self.holder.load(Ordering::Relaxed) % MAX_TASKS as u32;
        loop {
            let set = self.wanting.load(Ordering::Acquire);
            if set == 0 {
                return None;
            }
            let task = ((set.rotate_right(own).trailing_zeros() + own) % MAX_TASKS as u32) as usize;
            if self.wanting.fetch_and(!bit(task), Ordering::AcqRel) & bit(task) != 0 {
                return Some(task);
            }
        }
    }
}

impl Default for Holder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell, UnsafeCell};
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Condvar, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    /// Tasks of which one runs: what happens while it rests is up to the test, which
    /// is told how often it has rested. Notes who is told.
    struct Alone<F: Fn(u32)> {
        meanwhile: F,
        rests: Cell<u32>,
        told: RefCell<Vec<usize>>,
    }

    impl<F: Fn(u32)> Alone<F> {
        fn new(meanwhile: F) -> Self {
            Self {
                meanwhile,
                rests: Cell::new(0),
                told: RefCell::default(),
            }
        }
    }

    impl<F: Fn(u32)> Tasks for Alone<F> {
        fn look(&self, _is_taken: &dyn Fn() -> bool) {}

        fn rest(&self) {
            self.rests.set(self.rests.get() + 1);
            assert!(self.rests.get() < 100, "the task waits for good");
            (self.meanwhile)(self.rests.get());
        }

        fn tell(&self, task: usize) {
            self.told.borrow_mut().push(task);
        }
    }

    /// For those who only release.
    fn nobody_rests() -> Alone<fn(u32)> {
        Alone::new(|_| panic!("somebody rests who does not wait"))
    }

    #[test]
    fn one_task_at_a_time_holds_it() {
        let holder = Holder::new();
        assert_eq!(holder.task(), None);
        assert!(holder.take(5));
        assert_eq!(holder.task(), Some(5));
        assert!(!holder.take(5));
        assert!(!holder.take(6));
        let tasks = nobody_rests();
        holder.release(true, &tasks);
        assert_eq!(holder.task(), None);
        assert!(tasks.told.borrow().is_empty());
        assert!(holder.take(6));
    }

    #[test]
    fn whoever_waits_is_told_and_takes_it() {
        let holder = Holder::new();
        assert!(holder.take(1));
        let releaser = nobody_rests();
        let waiter = Alone::new(|_| holder.release(true, &releaser));
        assert!(holder.wait(63, &waiter, || false));
        assert_eq!(holder.task(), Some(63));
        assert_eq!(waiter.rests.get(), 1);
        assert_eq!(*releaser.told.borrow(), [63]);
    }

    #[test]
    fn whoever_has_missed_it_a_few_times_is_the_next() {
        let holder = Holder::new();
        assert!(holder.take(1));
        // The one that has it lets go of it and takes it again at once, each time.
        let releaser = nobody_rests();
        let waiter = Alone::new(|_| {
            holder.release(true, &releaser);
            holder.take(1);
        });
        assert!(holder.wait(4, &waiter, || false));
        assert_eq!(holder.task(), Some(4));
        assert_eq!(waiter.rests.get(), PATIENCE);
        // Nobody wants it any more.
        holder.release(true, &releaser);
        assert_eq!(holder.task(), None);
    }

    #[test]
    fn those_who_want_it_get_it_one_after_the_other() {
        let holder = Holder::new();
        holder.wanting.store(bit(0) | bit(7) | bit(30) | bit(63), Ordering::Relaxed);
        assert!(holder.take(20));
        let tasks = nobody_rests();
        let mut order = Vec::new();
        for _ in 0..4 {
            holder.release(true, &tasks);
            order.extend(holder.task());
        }
        assert_eq!(order, [30, 63, 0, 7]);
        assert_eq!(*tasks.told.borrow(), order);
        holder.release(true, &tasks);
        assert_eq!(holder.task(), None);
    }

    #[test]
    fn nobody_gets_it_who_may_never_run_again() {
        let holder = Holder::new();
        assert!(holder.take(1));
        let releaser = nobody_rests();
        let waiter = Alone::new(|rests| {
            if rests == PATIENCE + 1 {
                // The other one wants to be the next by now.
                assert_ne!(holder.wanting.load(Ordering::Relaxed), 0);
                holder.release(false, &releaser);
                assert_eq!(holder.task(), None);
            }
        });
        assert!(holder.wait(4, &waiter, || false));
        assert_eq!(holder.task(), Some(4));
        assert_eq!(*releaser.told.borrow(), [4]);
        assert_eq!(holder.wanting.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn whoever_gives_up_does_not_get_it_later() {
        let holder = Holder::new();
        assert!(holder.take(1));
        let waiter = Alone::new(|_| {});
        assert!(!holder.wait(4, &waiter, || waiter.rests.get() == PATIENCE + 2));
        assert_eq!(holder.task(), Some(1));
        let releaser = nobody_rests();
        holder.release(true, &releaser);
        assert_eq!(holder.task(), None);
        assert!(releaser.told.borrow().is_empty());
    }

    #[test]
    fn whoever_gives_up_too_late_has_it() {
        let holder = Holder::new();
        assert!(holder.take(1));
        let releaser = nobody_rests();
        let waiter = Alone::new(|_| {});
        // Released between the last try and the end of the patience.
        let is_enough = || {
            let enough = waiter.rests.get() == PATIENCE;
            if enough {
                holder.release(true, &releaser);
            }
            enough
        };
        assert!(holder.wait(4, &waiter, is_enough));
        assert_eq!(holder.task(), Some(4));
    }

    #[test]
    fn whoever_got_it_does_not_want_it_any_more() {
        // Handed over while the one that waits is awake and has just missed it,
        // some tries after it said that it wants to be the next.
        for late in PATIENCE..PATIENCE + 3 {
            let holder = Holder::new();
            assert!(holder.take(1));
            let releaser = nobody_rests();
            let waiter = Alone::new(|_| {});
            let is_enough = || {
                if waiter.rests.get() == late {
                    holder.release(true, &releaser);
                }
                false
            };
            assert!(holder.wait(4, &waiter, is_enough));
            assert_eq!(holder.task(), Some(4));
            // Or it would get it once more when it lets go of it.
            holder.release(true, &releaser);
            assert_eq!(holder.task(), None);
            assert_eq!(*releaser.told.borrow(), [4]);
        }
    }

    #[test]
    fn whoever_is_about_to_get_it_does_not_give_up() {
        let holder = Holder::new();
        assert!(holder.take(1));
        let waiter = Alone::new(|_| {});
        thread::scope(|scope| {
            let is_enough = || {
                if waiter.rests.get() == PATIENCE {
                    // Somebody is chosen, and has it only a moment later.
                    assert_eq!(holder.take_next(), Some(4));
                    let holder = &holder;
                    scope.spawn(move || {
                        thread::sleep(Duration::from_millis(20));
                        holder.holder.store(mark(4), Ordering::Release);
                    });
                }
                waiter.rests.get() > PATIENCE
            };
            assert!(holder.wait(4, &waiter, is_enough));
        });
        assert_eq!(holder.task(), Some(4));
        assert_eq!(holder.wanting.load(Ordering::Relaxed), 0);
    }

    /// Threads as tasks, each with a flag that it waits for.
    struct Threads(Vec<(Mutex<bool>, Condvar)>);

    struct Thread<'a> {
        number: usize,
        all: &'a Threads,
    }

    impl Tasks for Thread<'_> {
        fn look(&self, is_taken: &dyn Fn() -> bool) {
            for _ in 0..64 {
                if !is_taken() {
                    return;
                }
                core::hint::spin_loop();
            }
        }

        fn rest(&self) {
            // Much longer than the kernel does it: if somebody is not told, the test
            // takes so long that it fails.
            let (told, bell) = &self.all.0[self.number];
            let told = told.lock().unwrap();
            let (mut told, _) = bell.wait_timeout_while(told, Duration::from_secs(5), |told| !*told).unwrap();
            *told = false;
        }

        fn tell(&self, task: usize) {
            let (told, bell) = &self.all.0[task];
            *told.lock().unwrap() = true;
            bell.notify_one();
        }
    }

    struct Guarded(UnsafeCell<(u64, u64)>);

    // SAFETY: only whoever holds the mutex of the test comes to what is inside.
    unsafe impl Sync for Guarded {}

    #[test]
    fn many_threads_and_none_is_forgotten() {
        const THREADS: usize = 6;
        const ROUNDS: u64 = 20_000;
        let holder = Holder::new();
        let threads = Threads((0..THREADS).map(|_| Default::default()).collect());
        let pair = Guarded(UnsafeCell::new((0, 0)));
        let pair = &pair;
        let counted = AtomicU64::new(0);
        let given_up = AtomicUsize::new(0);
        let began = Instant::now();
        thread::scope(|scope| {
            for number in 0..THREADS {
                let (holder, threads, counted, given_up) = (&holder, &threads, &counted, &given_up);
                scope.spawn(move || {
                    let own = Thread { number, all: threads };
                    for round in 0..ROUNDS {
                        // Some give up sooner or later.
                        let looks = Cell::new(round % 16);
                        let is_enough = || {
                            looks.set(looks.get().saturating_sub(1));
                            number >= THREADS / 2 && looks.get() == 0
                        };
                        if !holder.take(number) && !holder.wait(number, &own, is_enough) {
                            given_up.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                        assert_eq!(holder.task(), Some(number));
                        // SAFETY: this thread holds the mutex.
                        let pair = unsafe { &mut *pair.0.get() };
                        pair.0 += 1;
                        if round % 64 == 0 {
                            thread::yield_now();
                        }
                        pair.1 += 1;
                        assert_eq!(pair.0, pair.1);
                        counted.fetch_add(1, Ordering::Relaxed);
                        holder.release(round % 5 != 0, &own);
                    }
                });
            }
        });
        assert!(began.elapsed() < Duration::from_secs(60), "somebody was not told");
        assert_eq!(holder.task(), None);
        assert_eq!(holder.wanting.load(Ordering::Relaxed), 0);
        assert_eq!(holder.resting.load(Ordering::Relaxed), 0);
        let counted = counted.load(Ordering::Relaxed);
        assert_eq!(counted + given_up.load(Ordering::Relaxed) as u64, THREADS as u64 * ROUNDS);
        // SAFETY: all threads are over.
        assert_eq!(unsafe { *pair.0.get() }, (counted, counted));
    }
}
