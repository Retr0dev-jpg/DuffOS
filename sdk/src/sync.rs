//! What the threads of a program get along with: a lock around a value, waiting until
//! something is so, a value that is made once, and channels.
//!
//! All of it stands on numbers in the memory of the program. As long as nobody has to wait for
//! anybody the system is not asked: a lock that is free is taken with one instruction, and a
//! program with a single thread never makes a call for any of this. Whoever finds that it has
//! to wait does so in the system, and takes no time of the processor meanwhile.
//!
//! ```ignore
//! let (jobs, to_do) = channel::<Job>();
//! for _ in 0..thread::available() {
//!     let to_do = to_do.clone();
//!     let _ = thread::spawn("worker", move || to_do.iter().for_each(work_on))?;
//! }
//! jobs.send(job);
//! ```
//!
//! A thread that panics takes its whole program with it, so nobody finds a lock that was left
//! by one that did not come to its end. Only one that ends alone
//! ([`Builder::spawn_alone`](crate::thread::Builder::spawn_alone)) can leave one behind, taken for
//! good: it has to see to it that it does nothing with a lock held that can panic.

use alloc::collections::VecDeque;
use alloc::sync::Arc;
use core::cell::UnsafeCell;
use core::fmt;
use core::hint::spin_loop;
use core::marker::PhantomData;
use core::mem::MaybeUninit;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicU32, Ordering};

use duffos_abi::FOREVER;

use system::{now_ms, wait, wake};

/// Waiting at a number, and waking who waits there, as the system does it.
#[cfg(any(target_os = "none", all(feature = "float", target_env = "musl")))]
mod system {
    use core::sync::atomic::AtomicU32;

    use duffos_abi::call;

    use crate::sys;
    pub use crate::time::uptime_ms as now_ms;

    /// Waits until somebody calls [`wake`] for this number, if it is still the `expected`
    /// one. It can come back for other reasons as well: whoever waits looks again.
    pub fn wait(number: &AtomicU32, expected: u32, milliseconds: u64) {
        // The kernel reads the number and changes nothing.
        let _ = sys::ask_plain(call::FUTEX_WAIT, [number.as_ptr() as u64, expected.into(), milliseconds, 0, 0, 0]);
    }

    /// Wakes those who wait at this number, `most` of them.
    pub fn wake(number: &AtomicU32, most: u32) {
        let _ = sys::ask_plain(call::FUTEX_WAKE, [number.as_ptr() as u64, most.into(), 0, 0, 0, 0]);
    }
}

/// The same on the computer that programs are built on, where their logic is tested.
#[cfg(not(any(target_os = "none", all(feature = "float", target_env = "musl"))))]
mod system {
    extern crate std;

    use core::sync::atomic::{AtomicU32, Ordering};
    use core::time::Duration;
    use std::sync::{Condvar, LazyLock, Mutex, PoisonError};
    use std::time::Instant;

    /// One place for all numbers. Whoever is woken for another one looks again, and waits on.
    static PLACE: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);

    pub fn now_ms() -> u64 {
        START.elapsed().as_millis() as u64
    }

    pub fn wait(number: &AtomicU32, expected: u32, milliseconds: u64) {
        let place = PLACE.0.lock().unwrap_or_else(PoisonError::into_inner);
        if number.load(Ordering::SeqCst) == expected {
            // Nothing is lost by coming back early, and so long is long enough.
            let time = Duration::from_millis(milliseconds.min(1000));
            let _ = PLACE.1.wait_timeout(place, time);
        }
    }

    pub fn wake(_: &AtomicU32, _: u32) {
        let _place = PLACE.0.lock().unwrap_or_else(PoisonError::into_inner);
        PLACE.1.notify_all();
    }
}

/// Nobody has the lock.
const FREE: u32 = 0;
/// Somebody has it.
const TAKEN: u32 = 1;
/// Somebody has it, and somebody may wait for it in the system.
const WAITED_FOR: u32 = 2;

/// How often a thread looks whether a lock has become free before it waits in the system.
/// Most are held for a few instructions, and going there costs hundreds.
const LOOKS: u32 = 100;

/// A value that one thread at a time can get at.
pub struct Mutex<T: ?Sized> {
    state: AtomicU32,
    value: UnsafeCell<T>,
}

// SAFETY: the value is reached through a guard only, and there is one guard at a time. So it is
// handed from thread to thread, which is what `Send` allows, and never seen by two.
unsafe impl<T: ?Sized + Send> Sync for Mutex<T> {}

impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self {
            state: AtomicU32::new(FREE),
            value: UnsafeCell::new(value),
        }
    }

    /// The value, when nobody needs the lock any more.
    pub fn into_inner(self) -> T {
        self.value.into_inner()
    }
}

impl<T: ?Sized> Mutex<T> {
    /// Waits until nobody else has the value, and hands it out until the guard is dropped.
    /// A thread that has the guard already waits for itself, and for good.
    pub fn lock(&self) -> MutexGuard<'_, T> {
        match self.try_lock() {
            Some(guard) => guard,
            None => {
                self.lock_late();
                MutexGuard::new(self)
            }
        }
    }

    /// The value, if nobody has it at this moment.
    pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> {
        let taken = self.state.compare_exchange(FREE, TAKEN, Ordering::Acquire, Ordering::Relaxed);
        taken.is_ok().then(|| MutexGuard::new(self))
    }

    /// The value, for whoever has the lock for itself anyway.
    pub fn get_mut(&mut self) -> &mut T {
        self.value.get_mut()
    }

    /// Takes the lock after it was found taken.
    #[cold]
    fn lock_late(&self) {
        let mut state = self.look();
        if state == FREE {
            match self.state.compare_exchange(FREE, TAKEN, Ordering::Acquire, Ordering::Relaxed) {
                Ok(_) => return,
                Err(other) => state = other,
            }
        }
        loop {
            // Whoever has waited takes it as one that others may wait for: it does not know
            // whether it was the only one. That costs one call too many at the end.
            if state != WAITED_FOR && self.state.swap(WAITED_FOR, Ordering::Acquire) == FREE {
                return;
            }
            wait(&self.state, WAITED_FOR, FOREVER);
            state = self.look();
        }
    }

    /// Looks for a moment whether the lock becomes free, unless others wait for it already.
    fn look(&self) -> u32 {
        let mut state = self.state.load(Ordering::Relaxed);
        for _ in 0..LOOKS {
            if state != TAKEN {
                break;
            }
            spin_loop();
            state = self.state.load(Ordering::Relaxed);
        }
        state
    }
}

impl<T: Default> Default for Mutex<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T: ?Sized> fmt::Debug for Mutex<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let is_taken = self.state.load(Ordering::Relaxed) != FREE;
        f.debug_struct("Mutex").field("is_taken", &is_taken).finish_non_exhaustive()
    }
}

/// The right to use the value of a [`Mutex`]. The lock is free again when it is dropped.
#[must_use = "the lock is free again as soon as the guard is dropped"]
pub struct MutexGuard<'a, T: ?Sized> {
    lock: &'a Mutex<T>,
    /// Two threads may look at the guard at the same time only if they may look at the value.
    value: PhantomData<&'a mut T>,
}

impl<'a, T: ?Sized> MutexGuard<'a, T> {
    /// Only for whoever has just taken the lock.
    fn new(lock: &'a Mutex<T>) -> Self {
        Self { lock, value: PhantomData }
    }
}

impl<T: ?Sized> Deref for MutexGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: whoever has the guard has the lock, so nobody else has the value.
        unsafe { &*self.lock.value.get() }
    }
}

impl<T: ?Sized> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: as above, and the guard is borrowed for as long as the value is.
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T: ?Sized> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        if self.lock.state.swap(FREE, Ordering::Release) == WAITED_FOR {
            wake(&self.lock.state, 1);
        }
    }
}

/// Where threads wait until something about the value of a [`Mutex`] has changed.
///
/// Whoever changes the value does so with the lock held, and says so here afterwards. Whoever
/// waits can be woken for nothing, and somebody else may have been quicker: it looks again,
/// as [`Condvar::wait_while`] does by itself.
#[derive(Debug, Default)]
pub struct Condvar {
    /// Counts up with each call. Whoever waits does so at this number.
    calls: AtomicU32,
    /// How many wait, or are about to.
    waiting: AtomicU32,
}

impl Condvar {
    pub const fn new() -> Self {
        Self {
            calls: AtomicU32::new(0),
            waiting: AtomicU32::new(0),
        }
    }

    /// Gives the lock back, waits to be woken, and takes the lock again.
    pub fn wait<'a, T: ?Sized>(&self, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
        self.wait_for(guard, FOREVER)
    }

    /// The same, for so many milliseconds at most.
    pub fn wait_for<'a, T: ?Sized>(&self, guard: MutexGuard<'a, T>, milliseconds: u64) -> MutexGuard<'a, T> {
        let lock = guard.lock;
        // Both with the lock held. Whoever changes the value after this thread has looked at it
        // takes the lock after it was given back below, and so finds the first number changed;
        // and what it does to the second one is not missed by the system.
        self.waiting.fetch_add(1, Ordering::Relaxed);
        let seen = self.calls.load(Ordering::Relaxed);
        drop(guard);
        wait(&self.calls, seen, milliseconds);
        let guard = lock.lock();
        self.waiting.fetch_sub(1, Ordering::Relaxed);
        guard
    }

    /// Waits for as long as `goes_on` says so of the value.
    pub fn wait_while<'a, T: ?Sized>(&self, guard: MutexGuard<'a, T>, goes_on: impl FnMut(&mut T) -> bool) -> MutexGuard<'a, T> {
        self.wait_while_for(guard, FOREVER, goes_on).0
    }

    /// The same, for so many milliseconds at most. The second part of the answer is `false`
    /// if they are over and `goes_on` still says so.
    pub fn wait_while_for<'a, T: ?Sized>(
        &self,
        mut guard: MutexGuard<'a, T>,
        milliseconds: u64,
        mut goes_on: impl FnMut(&mut T) -> bool,
    ) -> (MutexGuard<'a, T>, bool) {
        // Asked for when it is needed: mostly nobody has to wait.
        let mut end = None;
        while goes_on(&mut guard) {
            let left = match milliseconds {
                FOREVER => FOREVER,
                _ => {
                    let now = now_ms();
                    end.get_or_insert(now.saturating_add(milliseconds)).saturating_sub(now)
                }
            };
            if left == 0 {
                return (guard, false);
            }
            guard = self.wait_for(guard, left);
        }
        (guard, true)
    }

    /// Wakes one thread that waits, if there is one.
    pub fn notify_one(&self) {
        self.notify(1);
    }

    /// Wakes all threads that wait.
    pub fn notify_all(&self) {
        self.notify(u32::MAX);
    }

    fn notify(&self, most: u32) {
        if self.waiting.load(Ordering::Relaxed) > 0 {
            self.calls.fetch_add(1, Ordering::Relaxed);
            wake(&self.calls, most);
        }
    }
}

/// There is no value yet.
const EMPTY: u32 = 0;
/// Somebody makes it.
const BEING_MADE: u32 = 1;
/// Somebody makes it, and somebody may wait for it in the system.
const EXPECTED: u32 = 2;
/// It is there and does not change any more.
const THERE: u32 = 3;

/// A value that is made once, by whoever needs it first, and only looked at from then on. For
/// what a program keeps in a `static` and can only make while it runs.
///
/// ```ignore
/// static WORDS: Once<Vec<String>> = Once::new();
/// let words = WORDS.get_or_init(read_words);
/// ```
pub struct Once<T> {
    state: AtomicU32,
    value: UnsafeCell<MaybeUninit<T>>,
}

// SAFETY: one thread writes the value, before the state says that it is there. Then all of them
// may look at it, which is what `Sync` allows, and another one may drop it, as `Send` does.
unsafe impl<T: Send + Sync> Sync for Once<T> {}

impl<T> Once<T> {
    pub const fn new() -> Self {
        Self {
            state: AtomicU32::new(EMPTY),
            value: UnsafeCell::new(MaybeUninit::uninit()),
        }
    }

    /// The value, if it has been made.
    pub fn get(&self) -> Option<&T> {
        // SAFETY: when the state says so the value has been written, and nobody changes it.
        (self.state.load(Ordering::Acquire) == THERE).then(|| unsafe { (*self.value.get()).assume_init_ref() })
    }

    /// The value. The first thread that asks makes it, and the others wait for that. What
    /// makes it must not ask for it.
    pub fn get_or_init(&self, make: impl FnOnce() -> T) -> &T {
        loop {
            if let Some(value) = self.get() {
                return value;
            }
            match self.state.compare_exchange(EMPTY, BEING_MADE, Ordering::Acquire, Ordering::Relaxed) {
                Ok(_) => break,
                Err(THERE) => {}
                Err(state) => {
                    if state == EXPECTED
                        || self.state.compare_exchange(BEING_MADE, EXPECTED, Ordering::Relaxed, Ordering::Relaxed).is_ok()
                    {
                        wait(&self.state, EXPECTED, FOREVER);
                    }
                }
            }
        }
        let value = make();
        // SAFETY: this is the only thread that has found the state empty, and nobody looks at the
        // value before the state says that it is there.
        let value = unsafe { (*self.value.get()).write(value) };
        if self.state.swap(THERE, Ordering::Release) == EXPECTED {
            wake(&self.state, u32::MAX);
        }
        value
    }
}

impl<T> Default for Once<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Drop for Once<T> {
    fn drop(&mut self) {
        if *self.state.get_mut() == THERE {
            // SAFETY: the value was written, and nobody has it any more.
            unsafe { self.value.get_mut().assume_init_drop() };
        }
    }
}

/// A channel: what is sent at one end comes out at the other, in the same order. There is as
/// much room in it as in the memory of the program.
pub fn channel<T>() -> (Sender<T>, Receiver<T>) {
    bounded(usize::MAX)
}

/// A channel with room for so many values, one at least. Whoever sends another one waits until
/// one was taken out: for when values can come faster than they are worked on.
pub fn bounded<T>(places: usize) -> (Sender<T>, Receiver<T>) {
    let shared = Arc::new(Shared {
        queue: Mutex::new(Queue {
            values: VecDeque::new(),
            senders: 1,
            receivers: 1,
        }),
        places: places.max(1),
        came: Condvar::new(),
        went: Condvar::new(),
    });
    (Sender(shared.clone()), Receiver(shared))
}

struct Shared<T> {
    queue: Mutex<Queue<T>>,
    places: usize,
    /// A value came, or nobody is going to send one any more.
    came: Condvar,
    /// A value was taken out, or nobody is going to take one any more.
    went: Condvar,
}

struct Queue<T> {
    values: VecDeque<T>,
    senders: usize,
    receivers: usize,
}

/// The end of a [`channel`] that values go in at. Any number of threads can have one.
pub struct Sender<T>(Arc<Shared<T>>);

impl<T> Sender<T> {
    /// Puts a value into the channel. It comes back if nobody is going to take it out: the last
    /// [`Receiver`] is gone.
    pub fn send(&self, value: T) -> Result<(), T> {
        let shared = &*self.0;
        let is_full = |queue: &mut Queue<T>| queue.receivers > 0 && queue.values.len() >= shared.places;
        let mut queue = shared.went.wait_while(shared.queue.lock(), is_full);
        if queue.receivers == 0 {
            return Err(value);
        }
        queue.values.push_back(value);
        drop(queue);
        shared.came.notify_one();
        Ok(())
    }
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        self.0.queue.lock().senders += 1;
        Self(self.0.clone())
    }
}

impl<T> Drop for Sender<T> {
    fn drop(&mut self) {
        let mut queue = self.0.queue.lock();
        queue.senders -= 1;
        let was_last = queue.senders == 0;
        drop(queue);
        if was_last {
            self.0.came.notify_all();
        }
    }
}

/// Why there was no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoValue {
    /// None came in the time there was.
    Yet,
    /// None is going to come: the channel is empty, and the last [`Sender`] is gone.
    Ever,
}

/// The end of a [`channel`] that values come out at. Several threads can have one; each value
/// goes to one of them.
pub struct Receiver<T>(Arc<Shared<T>>);

impl<T> Receiver<T> {
    /// Waits for a value. `None` says that none is going to come any more: the channel is
    /// empty, and the last [`Sender`] is gone.
    pub fn recv(&self) -> Option<T> {
        self.recv_for(FOREVER).ok()
    }

    /// Waits for a value, for so many milliseconds at most. With 0 it only looks.
    pub fn recv_for(&self, milliseconds: u64) -> Result<T, NoValue> {
        let shared = &*self.0;
        let is_empty = |queue: &mut Queue<T>| queue.senders > 0 && queue.values.is_empty();
        let (mut queue, in_time) = shared.came.wait_while_for(shared.queue.lock(), milliseconds, is_empty);
        let value = queue.values.pop_front();
        drop(queue);
        match value {
            Some(value) => {
                shared.went.notify_one();
                Ok(value)
            }
            None => Err(if in_time { NoValue::Ever } else { NoValue::Yet }),
        }
    }

    /// The values as they come, until none is going to come any more.
    pub fn iter(&self) -> impl Iterator<Item = T> + '_ {
        core::iter::from_fn(|| self.recv())
    }
}

impl<T> Clone for Receiver<T> {
    fn clone(&self) -> Self {
        self.0.queue.lock().receivers += 1;
        Self(self.0.clone())
    }
}

impl<T> Drop for Receiver<T> {
    fn drop(&mut self) {
        let mut queue = self.0.queue.lock();
        queue.receivers -= 1;
        let was_last = queue.receivers == 0;
        // What nobody is going to get. Dropped when the lock is free again: it can be anything,
        // the end of another channel or of this one among it.
        let left = if was_last { core::mem::take(&mut queue.values) } else { VecDeque::new() };
        drop(queue);
        drop(left);
        if was_last {
            self.0.went.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use alloc::string::{String, ToString};
    use alloc::vec::Vec;
    use core::cell::Cell;
    use core::sync::atomic::AtomicUsize;
    use std::thread;

    use super::*;

    const THREADS: usize = 8;

    #[test]
    fn nobody_adds_while_another_one_does() {
        const TIMES: usize = 100_000;
        let sum = Mutex::new(0);
        thread::scope(|scope| {
            for _ in 0..THREADS {
                scope.spawn(|| (0..TIMES).for_each(|_| *sum.lock() += 1));
            }
        });
        assert_eq!(sum.into_inner(), THREADS * TIMES);
    }

    #[test]
    fn a_lock_that_is_taken_is_not_taken_twice() {
        let mut lock = Mutex::new(String::from("one"));
        let guard = lock.lock();
        assert!(lock.try_lock().is_none());
        assert_eq!(std::format!("{lock:?}"), "Mutex { is_taken: true, .. }");
        drop(guard);
        lock.try_lock().unwrap().push_str(" two");
        lock.get_mut().push_str(" three");
        assert_eq!(*lock.lock(), "one two three");
        // Nobody waited, so nobody would have had to be woken.
        assert_eq!(lock.state.into_inner(), FREE);
    }

    #[test]
    fn everybody_who_waits_is_woken_when_it_is_so() {
        let (day, changed) = (Mutex::new(0), Condvar::new());
        thread::scope(|scope| {
            let waiting: Vec<_> = (1..=THREADS)
                .map(|number| {
                    let (day, changed) = (&day, &changed);
                    scope.spawn(move || *changed.wait_while(day.lock(), |day| *day < number))
                })
                .collect();
            for _ in 0..THREADS {
                *day.lock() += 1;
                changed.notify_all();
            }
            for (number, waited) in (1..).zip(waiting) {
                assert!(waited.join().unwrap() >= number);
            }
        });
        assert_eq!(changed.waiting.into_inner(), 0);
    }

    #[test]
    fn waiting_ends_when_the_time_is_up() {
        let (nothing, changed) = (Mutex::new(false), Condvar::new());
        let start = now_ms();
        let (guard, in_time) = changed.wait_while_for(nothing.lock(), 30, |happened| !*happened);
        assert!(!in_time && !*guard);
        assert!(now_ms() - start >= 30);
        // Without anybody who waits a call costs nothing, and says nothing.
        changed.notify_all();
        assert_eq!(changed.calls.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_value_is_made_once() {
        let (made, once) = (AtomicUsize::new(0), Once::new());
        assert_eq!(once.get(), None);
        thread::scope(|scope| {
            for _ in 0..THREADS {
                scope.spawn(|| {
                    let value = once.get_or_init(|| {
                        thread::sleep(core::time::Duration::from_millis(20));
                        made.fetch_add(1, Ordering::Relaxed);
                        "seven".to_string()
                    });
                    assert_eq!(value, "seven");
                });
            }
        });
        assert_eq!(made.into_inner(), 1);
        assert_eq!(once.get().map(String::as_str), Some("seven"));
    }

    /// Counts how many of them were dropped.
    struct Counted<'a>(&'a Cell<u32>);

    impl Drop for Counted<'_> {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[test]
    fn what_is_kept_is_dropped_once() {
        let dropped = Cell::new(0);
        drop(Once::<Counted>::new());
        let once = Once::new();
        once.get_or_init(|| Counted(&dropped));
        assert_eq!(dropped.get(), 0);
        drop(once);
        assert_eq!(dropped.get(), 1);

        let (sender, receiver) = channel();
        assert!(sender.send(Counted(&dropped)).is_ok());
        assert!(sender.send(Counted(&dropped)).is_ok());
        drop(receiver.recv());
        assert_eq!(dropped.get(), 2);
        drop(receiver);
        assert_eq!(dropped.get(), 3);
        assert!(sender.send(Counted(&dropped)).is_err());
        assert_eq!(dropped.get(), 4);
    }

    #[test]
    fn values_come_in_the_order_they_were_sent_in() {
        // With room for all of them, and with so little that the sender has to wait.
        for (sender, receiver) in [channel(), bounded(3), bounded(0)] {
            thread::scope(|scope| {
                scope.spawn(move || (0..10_000).for_each(|number| sender.send(number).unwrap()));
                assert!(receiver.iter().eq(0..10_000));
            });
            assert_eq!(receiver.recv_for(0), Err(NoValue::Ever));
        }
    }

    #[test]
    fn a_question_goes_one_way_and_its_answer_the_other() {
        let (questions, asked) = bounded::<(usize, Sender<usize>)>(2);
        thread::scope(|scope| {
            for _ in 0..THREADS {
                let asked = asked.clone();
                scope.spawn(move || asked.iter().for_each(|(number, answers)| answers.send(number * number).unwrap()));
            }
            drop(asked);
            for own in 0..THREADS {
                let questions = questions.clone();
                scope.spawn(move || {
                    let (answers, answered) = channel();
                    for number in own * 1000..own * 1000 + 500 {
                        questions.send((number, answers.clone())).unwrap_or_else(|_| panic!("nobody answers"));
                        assert_eq!(answered.recv(), Some(number * number));
                    }
                });
            }
            drop(questions);
        });
    }

    #[test]
    fn a_channel_says_when_nothing_is_going_to_come() {
        let (sender, receiver) = channel();
        assert_eq!(receiver.recv_for(0), Err(NoValue::Yet));
        assert_eq!(receiver.recv_for(20), Err(NoValue::Yet));
        let second = sender.clone();
        sender.send(1).unwrap();
        drop(sender);
        assert_eq!(receiver.recv_for(0), Ok(1));
        assert_eq!(receiver.recv_for(0), Err(NoValue::Yet));
        thread::scope(|scope| {
            let waits = scope.spawn(|| receiver.recv());
            drop(second);
            assert_eq!(waits.join().unwrap(), None);
        });
    }

    #[test]
    fn whoever_waits_for_room_hears_that_nobody_takes_anything_out() {
        let (sender, receiver) = bounded(1);
        sender.send(1).unwrap();
        thread::scope(|scope| {
            let waits = scope.spawn(|| sender.send(2));
            thread::sleep(core::time::Duration::from_millis(10));
            drop(receiver);
            assert_eq!(waits.join().unwrap(), Err(2));
        });
    }
}
