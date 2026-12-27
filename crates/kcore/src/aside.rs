//! What is set aside of the memory while somebody takes it.
//!
//! Whoever wants many pages for the kernel looks first whether there are as many. But to take them
//! takes a while, and two that look at the same moment both find what is there for one of them.
//! Together they would take what is kept back for the kernel, and a program would have to go for that,
//! though one of them could have been told that there is no memory. So what somebody is about to take
//! is written down here, and the next one who looks finds so much less.
//!
//! There are two steps. What a task asks for ([`Book::ask`]) the programs leave free from then on:
//! nobody is faster than somebody who waits until there is enough. And when it is there, it is
//! promised to the task ([`Book::promise`]). The look and the promise are one step, so of two wishes
//! that fit in one by one and not together, exactly one is granted. For whoever looks after that, a promise
//! counts like memory that is gone. What was only asked for does not count for him: two that wait
//! would refuse each other what one of them could have.
//!
//! With each page that the task takes, one less is set aside for it ([`Book::took`]). Otherwise the page
//! would count twice, as taken and as set aside, and others would be refused what is there.
//!
//! A task can ask for something while it has asked for something else already, as the one who reads a
//! file does for the memory that the file goes into. These are the same pages then, and as many are set
//! aside as the larger of the two wishes says.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// One more change of what is promised. They are counted in the upper half of [`Book::promised`]: whoever
/// has looked at the number and then at the memory has to know that nobody has come in between, and
/// the number can be the same again after two changes.
const ONE_CHANGE: u64 = 1 << 32;

/// The pages that are set aside for each of `TASKS` tasks, which go by their numbers.
pub struct Book<const TASKS: usize> {
    own: [Own; TASKS],
    /// What all of them have asked for.
    asked: AtomicU64,
    /// What is promised to all of them together, in the lower half.
    promised: AtomicU64,
}

/// What is set aside for one task.
struct Own {
    asked: AtomicU32,
    promised: AtomicU32,
}

/// What was set aside for a task before it asked for something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Before {
    asked: u32,
    promised: u32,
}

/// So many pages as they are written down. There is no computer with more of them.
fn number(pages: usize) -> u32 {
    u32::try_from(pages).unwrap_or(u32::MAX)
}

impl<const TASKS: usize> Default for Book<TASKS> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const TASKS: usize> Book<TASKS> {
    pub const fn new() -> Self {
        Self {
            own: [const { Own { asked: AtomicU32::new(0), promised: AtomicU32::new(0) } }; TASKS],
            asked: AtomicU64::new(0),
            promised: AtomicU64::new(0),
        }
    }

    /// How many pages the programs have to leave free.
    pub fn asked(&self) -> usize {
        self.asked.load(Ordering::Acquire) as usize
    }

    /// How many of them are as good as taken.
    pub fn promised(&self) -> usize {
        self.promised.load(Ordering::Acquire) as u32 as usize
    }

    /// `task` wants `pages` pages, which others leave to it from now on. What this returns goes back to
    /// [`Book::give_up`], whatever becomes of the wish.
    pub fn ask(&self, task: usize, pages: usize) -> Before {
        let own = &self.own[task];
        let before =
            Before { asked: own.asked.fetch_max(number(pages), Ordering::AcqRel), promised: own.promised.load(Ordering::Acquire) };
        self.asked.fetch_add(number(pages).saturating_sub(before.asked).into(), Ordering::AcqRel);
        before
    }

    /// Promises `pages` pages to `task`, if `kept` are left then: of the ones that `free` counts, without those
    /// that are promised to others. Returns whether they are.
    pub fn promise(&self, task: usize, pages: usize, kept: usize, free: impl Fn() -> usize) -> bool {
        let own = &self.own[task].promised;
        let mut promised = self.promised.load(Ordering::Acquire);
        loop {
            let has = own.load(Ordering::Acquire);
            let more = number(pages).saturating_sub(has);
            if more == 0 {
                return true;
            }
            // The memory after the promises: what somebody takes in between counts twice then. The other
            // way round it would not count at all.
            let others = (promised as u32).saturating_sub(has) as usize;
            if free() < others.saturating_add(pages).saturating_add(kept) {
                // Whoever took his pages between the two looks was counted twice, and that must not be the
                // reason for a no. So it is one only if nothing that is promised has changed meanwhile.
                match self.promised.load(Ordering::Acquire) {
                    now if now == promised => return false,
                    now => promised = now,
                }
                continue;
            }
            let with_it = promised.wrapping_add(ONE_CHANGE).wrapping_add(more.into());
            match self.promised.compare_exchange_weak(promised, with_it, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => {
                    own.fetch_add(more, Ordering::AcqRel);
                    return true;
                }
                Err(now) => promised = now,
            }
        }
    }

    /// `task` has taken `pages` pages. If it has asked for none, that changes nothing.
    pub fn took(&self, task: usize, pages: usize) {
        let pages = number(pages);
        let less = |number: &AtomicU32| {
            let before = number.update(Ordering::AcqRel, Ordering::Acquire, |before| before.saturating_sub(pages));
            before.min(pages)
        };
        let own = &self.own[task];
        self.asked.fetch_sub(less(&own.asked).into(), Ordering::AcqRel);
        self.withdraw(less(&own.promised));
    }

    /// The task has what it wanted, or does not want it any more. What is set aside for it is not more than
    /// it was `before`.
    pub fn give_up(&self, task: usize, before: Before) {
        let own = &self.own[task];
        let asked = own.asked.fetch_min(before.asked, Ordering::AcqRel);
        self.asked.fetch_sub(asked.saturating_sub(before.asked).into(), Ordering::AcqRel);
        let promised = own.promised.fetch_min(before.promised, Ordering::AcqRel);
        self.withdraw(promised.saturating_sub(before.promised));
    }

    /// So many pages less are promised.
    fn withdraw(&self, pages: u32) {
        if pages != 0 {
            // One change more, and in the lower half, where there are at least as many, so many less.
            self.promised.fetch_add(ONE_CHANGE - u64::from(pages), Ordering::AcqRel);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::thread;

    use super::*;

    /// What a computer has, of which nobody takes anything while the test looks.
    fn has(free: usize) -> impl Fn() -> usize {
        move || free
    }

    #[test]
    fn of_two_that_fit_in_one_by_one_and_not_together_exactly_one_is_granted() {
        let book = Book::<4>::new();
        let first = book.ask(0, 40);
        let second = book.ask(1, 40);
        assert_eq!((book.asked(), book.promised()), (80, 0));
        // Both have asked, and that alone is no reason to refuse one of them.
        assert!(book.promise(0, 40, 10, has(60)));
        assert!(!book.promise(1, 40, 10, has(60)));
        // It is granted as soon as the other one does not want it any more.
        book.give_up(0, first);
        assert!(book.promise(1, 40, 10, has(60)));
        book.give_up(1, second);
        assert_eq!((book.asked(), book.promised()), (0, 0));
    }

    #[test]
    fn what_is_kept_stays_to_the_last_page() {
        let book = Book::<1>::new();
        let before = book.ask(0, 50);
        assert!(!book.promise(0, 50, 10, has(59)));
        assert!(book.promise(0, 50, 10, has(60)));
        book.give_up(0, before);
        // More than there can be is refused, and nothing runs over.
        let before = book.ask(0, usize::MAX);
        assert!(!book.promise(0, usize::MAX, usize::MAX, has(usize::MAX - 1)));
        book.give_up(0, before);
        assert_eq!((book.asked(), book.promised()), (0, 0));
    }

    #[test]
    fn a_page_that_was_taken_does_not_count_twice() {
        let book = Book::<2>::new();
        let before = book.ask(0, 40);
        assert!(book.promise(0, 40, 10, has(100)));
        for taken in 0..=40 {
            assert_eq!((book.asked(), book.promised()), (40 - taken, 40 - taken));
            // All the time there are exactly 50 for somebody else.
            let other = book.ask(1, 51);
            assert!(!book.promise(1, 51, 10, has(100 - taken)));
            assert!(book.promise(1, 50, 10, has(100 - taken)));
            book.give_up(1, other);
            book.took(0, 1);
        }
        // Whoever takes more than he has asked for takes that from nobody.
        book.took(0, 5);
        assert_eq!((book.asked(), book.promised()), (0, 0));
        book.give_up(0, before);
        assert_eq!((book.asked(), book.promised()), (0, 0));
    }

    #[test]
    fn what_somebody_takes_during_the_look_is_no_reason_to_refuse() {
        let book = Book::<2>::new();
        let first = book.ask(0, 40);
        assert!(book.promise(0, 40, 10, has(100)));
        let second = book.ask(1, 50);
        // 100 are free, 40 of them promised. Those are taken after the promises were looked at and before the memory
        // was: 60 are free now, and all of them are there for the second one.
        let has_looked = Cell::new(false);
        let free = || {
            if !has_looked.replace(true) {
                book.took(0, 40);
            }
            60
        };
        assert!(book.promise(1, 50, 10, free));
        book.give_up(0, first);
        book.give_up(1, second);
        assert_eq!((book.asked(), book.promised()), (0, 0));
    }

    #[test]
    fn a_wish_inside_another_one_means_the_same_pages() {
        let book = Book::<2>::new();
        let outer = book.ask(0, 40);
        assert!(book.promise(0, 40, 10, has(50)));
        // What is promised already is there, whatever is free now.
        let inner = book.ask(0, 30);
        assert!(book.promise(0, 30, 10, has(0)));
        book.took(0, 30);
        book.give_up(0, inner);
        assert_eq!((book.asked(), book.promised()), (10, 10));
        // A larger one gets what is missing, or nothing.
        let inner = book.ask(0, 25);
        assert_eq!(book.asked(), 25);
        assert!(!book.promise(0, 25, 10, has(34)));
        assert!(book.promise(0, 25, 10, has(35)));
        assert_eq!((book.asked(), book.promised()), (25, 25));
        book.took(0, 5);
        book.give_up(0, inner);
        assert_eq!((book.asked(), book.promised()), (10, 10));
        book.give_up(0, outer);
        assert_eq!((book.asked(), book.promised()), (0, 0));
    }

    #[test]
    fn what_a_task_leaves_behind_in_the_middle_is_free_again() {
        let book = Book::<2>::new();
        let before = book.ask(1, 40);
        assert!(book.promise(1, 40, 0, has(40)));
        book.took(1, 15);
        // The program has ended, and with it the wish.
        book.give_up(1, before);
        assert_eq!((book.asked(), book.promised()), (0, 0));
    }

    #[test]
    fn however_many_take_at_the_same_time_what_is_kept_is_never_touched() {
        const TASKS: usize = 6;
        const KEPT: usize = 100;
        const ALL: usize = 1000;
        static BOOK: Book<TASKS> = Book::new();
        static FREE: AtomicU32 = AtomicU32::new(ALL as u32);
        let free = || FREE.load(Ordering::SeqCst) as usize;
        let work = move |task: usize| {
            let (mut granted, mut refused) = (0, 0);
            for round in 0..20_000 {
                let pages = 1 + (round * 7 + task * 131) % 400;
                let before = BOOK.ask(task, pages);
                if BOOK.promise(task, pages, KEPT, free) {
                    // Some get only a part of it, because their program ends.
                    let taken = if round % 5 == 0 { pages / 2 } else { pages };
                    for _ in 0..taken {
                        assert!(FREE.fetch_sub(1, Ordering::SeqCst) as usize > KEPT);
                        BOOK.took(task, 1);
                    }
                    FREE.fetch_add(taken as u32, Ordering::SeqCst);
                    granted += 1;
                } else {
                    refused += 1;
                }
                BOOK.give_up(task, before);
            }
            (granted, refused)
        };
        let tasks = [0, 1, 2, 3, 4, 5].map(|task| thread::spawn(move || work(task)));
        let (granted, refused) = tasks.map(|task| task.join().unwrap()).iter().fold((0, 0), |all, one| (all.0 + one.0, all.1 + one.1));
        assert_eq!(granted + refused, 20_000 * TASKS);
        assert!(granted != 0);
        assert_eq!((BOOK.asked(), BOOK.promised(), free()), (0, 0, ALL));
    }
}
