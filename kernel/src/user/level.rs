//! How urgent a program is, and each of its threads.
//!
//! What follows from what the user and the program have said is decided by
//! [`Program`]; here is what was said, and which window is in front. What the user says
//! holds for all threads of the program, and what a thread says for itself alone.

use core::sync::atomic::{AtomicU64, Ordering};

use duffos_abi::{Error, level as numbers, task as flag};
use duffos_kcore::sched::Program;

use super::{BY_TASK, PROCESSES, Process, Thread};
use crate::task::{self, Level, TaskId};

// The numbers are those of the contract with the programs.
const _: () = assert!(
    Level::Background as u64 == numbers::BACKGROUND
        && Level::Normal as u64 == numbers::NORMAL
        && Level::Front as u64 == numbers::FRONT
        && Level::System as u64 == numbers::SYSTEM
        && Level::Urgent as u64 == numbers::URGENT
);

/// What [`FRONT`] says if there is no window in front.
const NONE: u64 = u64::MAX;

/// The number of the window that has the focus.
static FRONT: AtomicU64 = AtomicU64::new(NONE);

/// The level with the number `number`, which was made from one.
fn from(number: u8) -> Level {
    Level::from_number(number.into()).unwrap_or(Level::Normal)
}

/// The level that a program names by its number.
pub(super) fn named(number: u64) -> Result<Level, Error> {
    Level::from_number(number).ok_or(Error::BadArgument)
}

/// The level, if a thread of the program may choose it: only the programs of the system may
/// go before others.
pub(super) fn allowed(process: &Process, level: Level) -> Result<Level, Error> {
    if level <= Level::Normal || process.is_system() { Ok(level) } else { Err(Error::NotAllowed) }
}

/// What was said about a thread of the program that has said `own` of itself.
fn said(process: &Process, own: Level) -> Program {
    Program { by_user: from(process.level.load(Ordering::Relaxed)), by_itself: own }
}

/// How urgent a program is, as far as the user is concerned, that is started by the thread
/// `parent`, or by the system.
pub(super) fn for_child_of(parent: Option<&Thread>) -> Level {
    let parent = parent.map(|parent| {
        let own = parent.process.threads.lock().level(parent.number).unwrap_or(Level::Normal);
        said(&parent.process, own)
    });
    Program::child_of(parent).by_user
}

/// The level that the task of a thread is to have that has said `own` of itself, by all that
/// was said up to now.
pub(super) fn wanted(process: &Process, own: Level) -> Level {
    said(process, own).level(is_in_front(process), process.is_killed())
}

/// Whether the user works in one of the windows of the program.
pub(super) fn is_in_front(process: &Process) -> bool {
    process.windows.has(FRONT.load(Ordering::Relaxed))
}

/// Gives the tasks of the program the levels that they are to have. Called after each change
/// of them, and by each task itself when it is there.
pub(super) fn follow(process: &Process) {
    // As long as nobody else has the lock, none of these tasks is freed and its slot given to
    // another one. And of two that come here at the same time, the second one sees what
    // both have changed.
    let threads = process.threads.lock();
    for (slot, own) in threads.running() {
        task::set_level(TaskId::from_index(slot), wanted(process, own));
    }
}

/// The user works in the window `window` from here on, or in none. Called by the desktop.
pub fn set_front(window: Option<u32>) {
    let before = FRONT.swap(window.map_or(NONE, u64::from), Ordering::Relaxed);
    let of = |window: u64| {
        BY_TASK.iter().find_map(|place| {
            let thread = place.lock().clone();
            thread.map(|thread| thread.process.clone()).filter(|process| process.windows.has(window))
        })
    };
    for window in [before, FRONT.load(Ordering::Relaxed)] {
        if let Some(process) = of(window) {
            follow(&process);
        }
    }
}

/// What the flags say about the priority of the program with the number `program`: whether it
/// has a low one, which is so if none of its threads has another, and whether each of them has
/// said so of itself. Nothing is said about one whose threads are all over by now.
pub(super) fn flags(program: u32) -> u32 {
    let found = PROCESSES.lock().iter().find(|process| process.id == program).cloned();
    let Some(process) = found else {
        return 0;
    };
    let threads = process.threads.lock();
    if threads.levels().next().is_none() {
        return 0;
    }
    let is_so_of_all = |of_one: fn(Program) -> bool| threads.levels().all(|own| of_one(said(&process, own)));
    [(flag::LOW_PRIORITY, is_so_of_all(Program::is_low)), (flag::LOWERED_ITSELF, is_so_of_all(Program::has_lowered_itself))]
        .iter()
        .filter(|(_, is_so)| *is_so)
        .fold(0, |flags, (flag, _)| flags | flag)
}

/// Gives the program with the number `program` another level. Returns the one before.
pub(super) fn set_of_program(program: u32, level: Level) -> Result<Level, Error> {
    let found = PROCESSES.lock().iter().find(|other| other.id == program && other.ended().is_none()).cloned();
    let process = found.ok_or(Error::NotFound)?;
    let before = process.level.swap(level as u8, Ordering::Relaxed);
    follow(&process);
    Ok(from(before))
}

/// Gives the thread `number` of the program another level. Returns the one before.
pub(super) fn set_of_thread(process: &Process, number: u32, level: Level) -> Result<Level, Error> {
    let level = allowed(process, level)?;
    let before = process.threads.lock().set_level(number, level).ok_or(Error::NotFound)?;
    follow(process);
    Ok(before)
}
