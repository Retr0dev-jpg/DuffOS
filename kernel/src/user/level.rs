//! How urgent a program is.
//!
//! What follows from what the user and the program have said is decided by
//! [`Program`]; here is what was said, and which window is in front.

use core::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use duffos_abi::{Error, level as numbers};
use duffos_kcore::sched::Program;

use super::{BY_TASK, PROCESSES, Process};
use crate::task::{self, Level};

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

/// What was said about how urgent a program is: the two levels of a [`Program`], as
/// numbers.
pub struct ProgramLevel {
    by_user: AtomicU8,
    by_itself: AtomicU8,
}

/// The level with the number `number`, which was made from one.
fn from(number: u8) -> Level {
    Level::from_number(number.into()).unwrap_or(Level::Normal)
}

/// The level that a program names by its number.
pub(super) fn named(number: u64) -> Result<Level, Error> {
    Level::from_number(number).ok_or(Error::BadArgument)
}

impl ProgramLevel {
    /// What holds for a program that is started by `parent`, or by the system.
    pub(super) fn for_child_of(parent: Option<&Process>) -> Self {
        let said = Program::child_of(parent.map(|parent| parent.level.said()));
        Self {
            by_user: AtomicU8::new(said.by_user as u8),
            by_itself: AtomicU8::new(said.by_itself as u8),
        }
    }

    /// What was said up to now.
    pub(super) fn said(&self) -> Program {
        Program {
            by_user: from(self.by_user.load(Ordering::Relaxed)),
            by_itself: from(self.by_itself.load(Ordering::Relaxed)),
        }
    }
}

/// The level that the task of the program is to have by all that was said up to now.
pub(super) fn wanted(process: &Process) -> Level {
    let front = FRONT.load(Ordering::Relaxed);
    let is_in_front = process.window_id().is_some_and(|window| u64::from(window) == front);
    process.level.said().level(is_in_front, process.is_killed())
}

/// Gives the task of the program the level that it is to have. Called after each change
/// of it, and by the task itself when it is there.
pub(super) fn follow(process: &Process) {
    let Some(task) = process.task() else {
        return;
    };
    // As long as the place has this program, the task is its own. And of two that come
    // here at the same time, the second one sees what both have changed.
    let place = BY_TASK[task.index()].lock();
    if place.as_ref().is_some_and(|other| other.id == process.id) {
        task::set_level(task, wanted(process));
    }
}

/// The user works in the window `window` from here on, or in none. Called by the desktop.
pub fn set_front(window: Option<u32>) {
    let before = FRONT.swap(window.map_or(NONE, u64::from), Ordering::Relaxed);
    let of = |window: u64| {
        BY_TASK.iter().find_map(|place| {
            place.lock().as_ref().filter(|process| process.window_id().map(u64::from) == Some(window)).cloned()
        })
    };
    for window in [before, FRONT.load(Ordering::Relaxed)] {
        if let Some(process) = of(window) {
            follow(&process);
        }
    }
}

/// Whether the program with the number `program` has a low priority.
pub(super) fn is_low(program: u32) -> bool {
    PROCESSES.lock().iter().any(|process| process.id == program && process.level.said().is_low())
}

/// Gives the program with the number `program` another level. Returns the one before.
pub(super) fn set_of_program(program: u32, level: Level) -> Result<Level, Error> {
    let found = PROCESSES.lock().iter().find(|other| other.id == program && other.ended().is_none()).cloned();
    let process = found.ok_or(Error::NotFound)?;
    let before = process.level.by_user.swap(level as u8, Ordering::Relaxed);
    follow(&process);
    Ok(from(before))
}

/// Gives the thread of the program that asks for it another level. Returns the one before.
/// Only the programs of the system may go before others.
pub(super) fn set_of_thread(process: &Process, level: Level) -> Result<Level, Error> {
    if level > Level::Normal && !process.is_system() {
        return Err(Error::NotAllowed);
    }
    let before = process.level.by_itself.swap(level as u8, Ordering::Relaxed);
    follow(process);
    Ok(from(before))
}
