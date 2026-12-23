//! The threads of one program: which there are, who waits for the end of one, and what is
//! still to be seen to when it has come.
//!
//! A thread has a number, which no other one of its program ever has. It is over when it
//! says so, with a value for whoever asks for it. Two things are left then: the value,
//! until somebody has it or has said that nobody wants it, and the task that it was, until
//! that one has been waited for and freed. The thread stays in the table until both are
//! gone, so it counts among the most that there can be for as long as that takes.
//!
//! The program ends when the first of its threads does something that ends it, or somebody
//! from outside. How it ends is what that one says, whatever the others do meanwhile. It is
//! over when the last thread is.

use crate::sched::Level;
use crate::speculation;
use crate::tasks::TaskSet;

/// Most threads a program can have.
pub const MOST_THREADS: usize = 32;

/// Why there is no new thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// There are as many as there can be.
    TooMany,
    /// The program is ending.
    Ending,
}

/// What comes of the question for the value of a thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// It is over, with this value. Nobody gets it again.
    Value(u32),
    /// It is not over. Whoever asks is woken when it is, and asks again.
    Later,
    /// There is no such thread, or none whose value is there for somebody.
    Nothing,
}

/// What comes of the end of a thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Left {
    /// The tasks that have waited for it.
    pub waited: TaskSet,
    /// It was the last one: the program is over.
    pub is_last: bool,
}

/// The task that a thread is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Task {
    /// It has not begun yet.
    None,
    /// The one in this slot.
    In(usize),
    /// The one in this slot, and somebody has begun to wait until it can be freed.
    Awaited(usize),
    /// It has been freed.
    Freed,
}

#[derive(Clone, Copy, Debug)]
struct Thread {
    number: u32,
    task: Task,
    /// How urgent it is, as it has said itself.
    level: Level,
    /// It is over.
    is_over: bool,
    /// What it came to, if it is over.
    value: u32,
    /// Somebody may still ask for the value.
    is_wanted: bool,
    waiting: TaskSet,
}

/// The threads of a program that ends as an `End` says.
pub struct Threads<End> {
    list: [Option<Thread>; MOST_THREADS],
    /// The number of the newest one.
    newest: u32,
    /// How many are not over.
    running: usize,
    ending: Option<End>,
}

impl<End: Copy> Threads<End> {
    /// A program with one thread, which has the number 1.
    pub fn new(level: Level) -> Self {
        let mut threads = Self { list: [None; MOST_THREADS], newest: 0, running: 0, ending: None };
        let _ = threads.add(level);
        threads
    }

    /// There is a new thread, which is to begin soon. Returns its number.
    pub fn add(&mut self, level: Level) -> Result<u32, Refused> {
        if self.ending.is_some() {
            return Err(Refused::Ending);
        }
        let free = self.list.iter_mut().find(|place| place.is_none()).ok_or(Refused::TooMany)?;
        // A number is given out once, and one day there are none left.
        self.newest = self.newest.checked_add(1).ok_or(Refused::TooMany)?;
        self.running += 1;
        *free = Some(Thread {
            number: self.newest,
            task: Task::None,
            level,
            is_over: false,
            value: 0,
            is_wanted: true,
            waiting: TaskSet::EMPTY,
        });
        Ok(self.newest)
    }

    /// The thread, which was added a moment ago, cannot begin after all. Returns the tasks that
    /// wait for it already.
    pub fn withdraw(&mut self, number: u32) -> TaskSet {
        let thread = self.place(number).and_then(|place| self.list[place].take());
        self.running -= usize::from(thread.is_some());
        thread.map_or(TaskSet::EMPTY, |thread| thread.waiting)
    }

    /// The thread has begun, as the task in the slot `slot`.
    pub fn begin(&mut self, number: u32, slot: usize) {
        if let Some(thread) = self.thread(number) {
            thread.task = Task::In(slot);
        }
    }

    /// How many the program has had, all in all.
    pub fn ever(&self) -> u32 {
        self.newest
    }

    /// The tasks of those that have begun and are not over, and the level that each has
    /// chosen.
    pub fn running(&self) -> impl Iterator<Item = (usize, Level)> {
        self.list.iter().flatten().filter(|thread| !thread.is_over).filter_map(|thread| match thread.task {
            Task::In(slot) => Some((slot, thread.level)),
            _ => None,
        })
    }

    /// The level that a thread has chosen which is not over.
    pub fn level(&self, number: u32) -> Option<Level> {
        self.list[self.place(number)?].filter(|thread| !thread.is_over).map(|thread| thread.level)
    }

    /// A thread that is not over chooses another level. Returns the one before; `None` if
    /// there is no such thread.
    pub fn set_level(&mut self, number: u32, level: Level) -> Option<Level> {
        let thread = self.thread(number).filter(|thread| !thread.is_over)?;
        Some(core::mem::replace(&mut thread.level, level))
    }

    /// The levels of those that are not over.
    pub fn levels(&self) -> impl Iterator<Item = Level> {
        self.list.iter().flatten().filter(|thread| !thread.is_over).map(|thread| thread.level)
    }

    // --- The end ------------------------------------------------------------------------

    /// The program is to end as `end` says, unless it is ending already. Returns whether it
    /// was not.
    pub fn end(&mut self, end: End) -> bool {
        let is_first = self.ending.is_none();
        self.ending.get_or_insert(end);
        is_first
    }

    /// How the program ends, if it does.
    pub fn ending(&self) -> Option<End> {
        self.ending
    }

    /// Whether the thread is the only one that is not over.
    pub fn is_alone(&self) -> bool {
        self.running == 1
    }

    /// The thread is over with `value`: its task has a few steps left, none of which has to
    /// do with the program.
    pub fn leave(&mut self, number: u32, value: u32) -> Left {
        let Some(thread) = self.thread(number).filter(|thread| !thread.is_over) else {
            return Left { waited: TaskSet::EMPTY, is_last: false };
        };
        thread.is_over = true;
        thread.value = value;
        let waited = core::mem::take(&mut thread.waiting);
        self.running -= 1;
        Left { waited, is_last: self.running == 0 }
    }

    // --- What is left of one that is over -----------------------------------------------

    /// The task in the slot `asks` wants to know what the thread came to.
    pub fn ask(&mut self, number: u32, asks: usize) -> Answer {
        let Some(place) = self.place(number) else {
            return Answer::Nothing;
        };
        let Some(thread) = self.list[place].as_mut().filter(|thread| thread.is_wanted) else {
            return Answer::Nothing;
        };
        if !thread.is_over {
            thread.waiting.insert(asks);
            return Answer::Later;
        }
        thread.is_wanted = false;
        let value = thread.value;
        self.forget_if_done(place);
        Answer::Value(value)
    }

    /// The task in the slot `asks` does not wait for the end of the thread any more.
    pub fn give_up(&mut self, number: u32, asks: usize) {
        if let Some(thread) = self.thread(number) {
            thread.waiting.remove(asks);
        }
    }

    /// Nobody is going to ask for the value of the thread. Those who wait for it are to be
    /// woken, and find out. `None` if there is no such thread, or this has been said.
    pub fn let_go(&mut self, number: u32) -> Option<TaskSet> {
        let place = self.place(number)?;
        let thread = self.list[place].as_mut().filter(|thread| thread.is_wanted)?;
        thread.is_wanted = false;
        let waited = core::mem::take(&mut thread.waiting);
        self.forget_if_done(place);
        Some(waited)
    }

    /// The number and the slot of a task that is over and has not been freed. Whoever asks
    /// waits until it can be, and says then what came of that ([`Self::freed`]).
    ///
    /// There is none any more when the last thread is over: they are all freed together then,
    /// with the memory of the program ([`Self::all_tasks`]).
    pub fn next_to_free(&mut self) -> Option<(u32, usize)> {
        if self.running == 0 {
            return None;
        }
        self.list.iter_mut().flatten().filter(|thread| thread.is_over).find_map(|thread| match thread.task {
            Task::In(slot) => {
                thread.task = Task::Awaited(slot);
                Some((thread.number, slot))
            }
            _ => None,
        })
    }

    /// The task of the thread has been freed, or could not be: then somebody else tries it
    /// later.
    pub fn freed(&mut self, number: u32, is_free: bool) {
        let Some(place) = self.place(number) else {
            return;
        };
        if let Some(thread) = &mut self.list[place]
            && let Task::Awaited(slot) = thread.task
        {
            thread.task = if is_free { Task::Freed } else { Task::In(slot) };
        }
        self.forget_if_done(place);
    }

    /// Whether a place in the table is about to become free: one thread is over, nobody wants its
    /// value, and all that is left is its task, which somebody frees at this moment.
    pub fn is_one_going(&self) -> bool {
        self.list.iter().flatten().any(|thread| thread.is_over && !thread.is_wanted)
    }

    /// The slots of all tasks that have not been freed.
    pub fn all_tasks(&self) -> TaskSet {
        self.list.iter().flatten().fold(TaskSet::EMPTY, |set, thread| match thread.task {
            Task::In(slot) | Task::Awaited(slot) => set.with(slot),
            Task::None | Task::Freed => set,
        })
    }

    /// The place of a thread in the table. A program chooses the number, so the processor
    /// has to wait for the answer before anything is done with the place.
    fn place(&self, number: u32) -> Option<usize> {
        let place = self.list.iter().position(|thread| thread.is_some_and(|thread| thread.number == number));
        speculation::barrier();
        place
    }

    fn thread(&mut self, number: u32) -> Option<&mut Thread> {
        let place = self.place(number)?;
        self.list[place].as_mut()
    }

    /// Takes the thread out of the table if nothing of it is left.
    fn forget_if_done(&mut self, place: usize) {
        let is_done = |thread: &Thread| thread.is_over && !thread.is_wanted && thread.task == Task::Freed;
        if self.list[place].as_ref().is_some_and(is_done) {
            self.list[place] = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that ends with a number, and has a thread in the slot 10.
    fn program() -> Threads<i32> {
        let mut threads = Threads::new(Level::Normal);
        threads.begin(1, 10);
        threads
    }

    fn slots(threads: &Threads<i32>) -> Vec<usize> {
        threads.running().map(|(slot, _)| slot).collect()
    }

    #[test]
    fn a_program_begins_with_one_thread_and_is_over_with_the_last() {
        let mut threads = program();
        assert!(threads.is_alone());
        assert_eq!(threads.add(Level::Normal), Ok(2));
        assert!(!threads.is_alone());
        // It counts before it has begun.
        assert_eq!(slots(&threads), [10]);
        assert_eq!(threads.leave(1, 7), Left { waited: TaskSet::EMPTY, is_last: false });
        threads.begin(2, 11);
        assert_eq!(slots(&threads), [11]);
        assert_eq!(threads.leave(2, 8), Left { waited: TaskSet::EMPTY, is_last: true });
        // A thread is over once.
        assert_eq!(threads.leave(2, 9), Left { waited: TaskSet::EMPTY, is_last: false });
        assert_eq!(threads.ever(), 2);
        assert_eq!(threads.all_tasks().slots().collect::<Vec<_>>(), [10, 11]);
        // Whoever cleans up after the program sees to them.
        assert_eq!(threads.next_to_free(), None);
    }

    #[test]
    fn the_value_of_a_thread_is_there_for_one() {
        let mut threads = program();
        threads.add(Level::Normal).unwrap();
        threads.begin(2, 11);
        assert_eq!(threads.ask(2, 10), Answer::Later);
        assert_eq!(threads.ask(2, 12), Answer::Later);
        threads.give_up(2, 12);
        assert_eq!(threads.leave(2, 5).waited, TaskSet::EMPTY.with(10));
        assert_eq!(threads.ask(2, 10), Answer::Value(5));
        assert_eq!(threads.ask(2, 10), Answer::Nothing);
        assert_eq!(threads.ask(3, 10), Answer::Nothing);
        assert_eq!(threads.ask(0, 10), Answer::Nothing);
        assert_eq!(threads.let_go(2), None);
    }

    #[test]
    fn nobody_waits_for_one_that_was_let_go_of() {
        let mut threads = program();
        threads.add(Level::Normal).unwrap();
        threads.begin(2, 11);
        assert_eq!(threads.ask(2, 10), Answer::Later);
        assert_eq!(threads.let_go(2), Some(TaskSet::EMPTY.with(10)));
        assert_eq!(threads.let_go(2), None);
        assert_eq!(threads.ask(2, 10), Answer::Nothing);
        assert_eq!(threads.leave(2, 5).waited, TaskSet::EMPTY);
    }

    #[test]
    fn a_place_is_free_when_value_and_task_are_gone() {
        let mut threads = program();
        for number in 2..=MOST_THREADS as u32 {
            assert_eq!(threads.add(Level::Normal), Ok(number));
            threads.begin(number, 10 + number as usize);
        }
        assert_eq!(threads.add(Level::Normal), Err(Refused::TooMany));
        // First the value, then the task.
        threads.leave(5, 1);
        assert!(!threads.is_one_going());
        assert_eq!(threads.ask(5, 10), Answer::Value(1));
        assert_eq!(threads.add(Level::Normal), Err(Refused::TooMany));
        assert!(threads.is_one_going());
        assert_eq!(threads.next_to_free(), Some((5, 15)));
        assert_eq!(threads.next_to_free(), None);
        assert_eq!(threads.add(Level::Normal), Err(Refused::TooMany));
        threads.freed(5, true);
        assert!(!threads.is_one_going());
        assert_eq!(threads.add(Level::Normal), Ok(33));
        // The other way round, and not at the first try.
        threads.leave(6, 2);
        assert_eq!(threads.next_to_free(), Some((6, 16)));
        threads.freed(6, false);
        assert!(threads.all_tasks().contains(16));
        assert_eq!(threads.next_to_free(), Some((6, 16)));
        threads.freed(6, true);
        assert!(!threads.all_tasks().contains(16));
        assert_eq!(threads.add(Level::Normal), Err(Refused::TooMany));
        assert_eq!(threads.let_go(6), Some(TaskSet::EMPTY));
        assert_eq!(threads.add(Level::Normal), Ok(34));
        // One that could not begin leaves nothing behind.
        assert_eq!(threads.ask(34, 10), Answer::Later);
        assert_eq!(threads.withdraw(34), TaskSet::EMPTY.with(10));
        assert_eq!(threads.withdraw(34), TaskSet::EMPTY);
        assert_eq!(threads.add(Level::Normal), Ok(35));
    }

    #[test]
    fn no_number_is_given_out_twice() {
        let mut threads = program();
        threads.newest = u32::MAX - 1;
        assert_eq!(threads.add(Level::Normal), Ok(u32::MAX));
        assert_eq!(threads.add(Level::Normal), Err(Refused::TooMany));
        threads.withdraw(u32::MAX);
        assert_eq!(threads.add(Level::Normal), Err(Refused::TooMany));
    }

    #[test]
    fn the_first_one_says_how_the_program_ends() {
        let mut threads = program();
        threads.add(Level::Normal).unwrap();
        assert_eq!(threads.ending(), None);
        assert!(threads.end(3));
        assert!(!threads.end(4));
        assert_eq!(threads.ending(), Some(3));
        assert_eq!(threads.add(Level::Normal), Err(Refused::Ending));
        assert!(!threads.leave(1, 0).is_last);
        assert!(threads.leave(2, 0).is_last);
    }

    #[test]
    fn every_thread_has_a_level_of_its_own() {
        let mut threads = program();
        threads.add(Level::Background).unwrap();
        threads.begin(2, 11);
        assert_eq!(threads.set_level(1, Level::System), Some(Level::Normal));
        assert_eq!(threads.level(1), Some(Level::System));
        assert_eq!(threads.running().collect::<Vec<_>>(), [(10, Level::System), (11, Level::Background)]);
        assert_eq!(threads.set_level(3, Level::Normal), None);
        threads.leave(2, 0);
        assert_eq!(threads.level(2), None);
        assert_eq!(threads.set_level(2, Level::Normal), None);
        assert_eq!(threads.levels().collect::<Vec<_>>(), [Level::System]);
    }
}
