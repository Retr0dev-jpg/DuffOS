//! User space: the programs that are not part of the kernel.
//!
//! A program is an executable file ([`loader`]) that runs in ring 3, in an
//! address space of its own ([`crate::mm::user`]). It is started with one thread
//! and can start more ([`thread`]). To the scheduler each thread is a
//! task like the others; what this module adds is the [`Process`]: the
//! record of what the program owns, how it came to its end, and what it has
//! written.
//!
//! # How a program ends
//!
//! By itself, with a code. Or because it did something a program may not
//! do: the CPU raises an exception in ring 3, and [`fault`] ends the program
//! with a line in the log that says what it was. Or because somebody wants
//! it ended ([`Child::kill`]): that only sets a mark. The program is ended
//! the next time it stands at the border between its own code and the
//! kernel: on the way back from a system call, or from an interrupt that
//! arrived while it ran ([`at_border`]), which the timer makes sure happens
//! a hundred times a second. A program that waits inside a system call is
//! woken, finds the mark and leaves the call.
//!
//! With several threads the first one that does something that ends the program
//! says how it ends, and sets the mark for the others. Each of them leaves at the
//! border; the last one is the one that ends the program.
//!
//! In all cases the program's own tasks are the ones that end it, each at a
//! moment when it holds nothing of the kernel's. No thread is ever taken
//! off the scheduler from outside, so the question whether it holds a lock
//! never comes up.
//!
//! # Who cleans up
//!
//! The kernel's own task ([`reap`]): it waits until the program's tasks are
//! over, then frees the address space with every frame in it. What the
//! program had is back in full, whatever the program was doing.
//!
//! # Where what is
//!
//! The record of a program is in `process.rs`, how one is started in
//! `start.rs`, and how it ends and is cleaned up after in `ending.rs`. What it has
//! together with others that were started from the same file is in `shared.rs`, and the code that programs
//! share in files of its own in `library.rs`. Its threads
//! are in `thread.rs`, how they wait for each other in `futex.rs`, and its windows
//! in `windows.rs`. What it has open is in `files.rs`, what it hands to another program through a pipe in
//! `pipe.rs`, and how it waits for several things at a time in `poll.rs`. What of its memory may go to the disk is looked for in `swapping.rs`.
//! What a program asks for while it runs is in [`syscall`]. Here is what they
//! share: which programs there are, and whether any can be started.

mod access;
mod bluetooth;
#[cfg(feature = "crash-test")]
mod stress_test;
#[cfg(feature = "crash-test")]
mod crash_test;
#[cfg(feature = "crash-test")]
pub mod gate_test;
mod disks;
mod ending;
mod fault;
pub mod files;
mod futex;
mod level;
mod library;
pub mod loader;
mod net;
mod picking;
mod pipe;
mod poll;
mod process;
mod rescue;
mod selftest;
pub mod shared;
pub mod shortage;
mod sound;
mod start;
pub mod swapping;
pub mod syscall;
mod tasks;
pub mod telling;
mod thread;
mod usb;
mod windows;

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use duffos_kcore::fpu::Support;
use duffos_kcore::speculation::Measures;

use crate::arch::{cpu, fpu, gdt, speculation};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::paging::{self, MapError};
use crate::mm::phys;
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, MAX_TASKS};

pub use access::Named;
pub use ending::{at_border, end_program, end_session, fault, reap, running, stop_all};
pub use fault::Fault;
pub use level::set_front;
pub use process::{Child, Ended, Process};
pub use selftest::self_test;
#[cfg(feature = "crash-test")]
pub use selftest::test_program;
pub use pipe::counts as pipes;
pub use start::{StartError, start_placed, started};
use start::start;
use thread::Thread;

/// Programs that can run at the same time.
pub const MAX_PROGRAMS: usize = 16;
/// The most memory a single program may have, whatever the machine has.
const MAX_PROGRAM_BYTES: u64 = 1024 * 1024 * 1024;
/// The same where memory of programs can be moved to the disk.
const MAX_PROGRAM_BYTES_WITH_SWAP: u64 = 4 * 1024 * 1024 * 1024;

/// The programs that run or have ended and are not cleaned up after yet.
static PROCESSES: Mutex<Vec<Arc<Process>>> = Mutex::new("programs-outside", Vec::new());
/// For each slot of the scheduler's table: the thread of a program whose task it holds.
/// Every way back into a program asks, so each has a lock of its own: a
/// processor only asks for the task it runs, and need not wait for the others.
static BY_TASK: [SpinLock<Option<Arc<Thread>>>; MAX_TASKS] =
    [const { SpinLock::new("thread-of-task", None) }; MAX_TASKS];
/// Programs can be started.
static OPEN: AtomicBool = AtomicBool::new(false);
/// The system is shutting down: no program is started any more.
static STOPPING: AtomicBool = AtomicBool::new(false);
/// The most pages a program may have.
static LIMIT_PAGES: AtomicUsize = AtomicUsize::new(0);

/// What [`init`] set up, for the boot log.
pub struct UserSpace {
    /// The most memory a program may have, in bytes.
    pub program_limit: u64,
    /// What stays out of the reach of programs, in bytes.
    pub reserved: u64,
    /// Levels of the page tables.
    pub levels: u8,
    /// What the CPU keeps the kernel from doing by mistake.
    pub protection: cpu::ProgramProtection,
    /// What keeps a program from finding out things by how the CPU guesses, on
    /// the first processor.
    pub measures: Measures,
    /// The registers for floating-point numbers and vectors.
    pub registers: Support,
}

/// Why user space cannot start.
#[derive(Clone, Copy, Debug)]
pub enum InitError {
    /// The CPU does not make the segments of the programs usable.
    Segments,
    /// The address space has no room for the part of the programs.
    Layout(MapError),
    /// The processor needs guards on every way in that cannot be set up.
    Guards(MapError),
}

impl fmt::Display for InitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InitError::Segments => f.write_str("the CPU does not accept the segments of the programs"),
            InitError::Layout(error) => {
                write!(f, "the part of the address space that is meant for programs is not free ({error})")
            }
            InitError::Guards(error) => {
                write!(f, "this processor needs guards on every way into the kernel, which cannot be set up ({error})")
            }
        }
    }
}

/// Prepares the system for programs. Must be called once, after the
/// scheduler has started.
pub fn init() -> Result<UserSpace, InitError> {
    if !gdt::user_segments_usable() {
        return Err(InitError::Segments);
    }
    let layout = paging::user_layout().map_err(InitError::Layout)?;
    let protection = cpu::protect_from_programs();
    speculation::choose_way().map_err(InitError::Guards)?;
    let measures = speculation::apply();
    let registers = fpu::init();
    let reserved = crate::mm::user::init();
    let (_, tracked) = phys::frame_counts();
    let limit_pages = (tracked / 4).min((MAX_PROGRAM_BYTES / PAGE_SIZE) as usize);
    LIMIT_PAGES.store(limit_pages, Ordering::Release);
    OPEN.store(true, Ordering::Release);
    Ok(UserSpace {
        program_limit: limit_pages as u64 * PAGE_SIZE,
        reserved: reserved as u64 * PAGE_SIZE,
        levels: layout.levels,
        protection,
        measures,
        registers,
    })
}

/// From now on there is room for `room` pages of programs on the disk ([`crate::mm::swap`]): programs
/// that are started from here on may have more. Returns how much, in bytes.
pub fn allow_more(room: u64) -> u64 {
    let (_, tracked) = phys::frame_counts();
    let pages = (tracked as u64).saturating_add(room) / 4;
    let limit = pages.min(MAX_PROGRAM_BYTES_WITH_SWAP / PAGE_SIZE);
    LIMIT_PAGES.store(limit as usize, Ordering::Release);
    limit * PAGE_SIZE
}

/// Takes user space out of service after its self-test has failed: nothing
/// is started that could not be contained.
pub fn close() {
    OPEN.store(false, Ordering::Release);
}

/// Whether programs can be started.
pub fn is_available() -> bool {
    OPEN.load(Ordering::Acquire)
}

/// The size in bytes of the copy of the Command Prompt that the kernel
/// carries for when the file of that program cannot be read; zero if this
/// kernel was built without one.
pub fn carried_copy_bytes() -> usize {
    rescue::size()
}

/// The thread of a program whose task is running, if it is one.
fn current_thread() -> Option<Arc<Thread>> {
    BY_TASK[task::current().index()].lock().clone()
}

/// What the Task Manager shows of a program.
pub struct ProgramInfo {
    pub id: u32,
    pub name: String,
    /// Somebody wants it ended and it has not ended yet.
    pub ending: bool,
    /// The memory it has, in bytes.
    pub memory_bytes: u64,
}

/// The programs without a window that run, in the order they were started
/// in. Those with a window are the program manager's to tell about.
pub fn programs() -> Vec<ProgramInfo> {
    let processes: Vec<Arc<Process>> = PROCESSES.lock().iter().filter(|process| !process.quiet).cloned().collect();
    processes
        .iter()
        .filter(|process| process.ended().is_none() && process.windows.main().is_none())
        .map(|process| ProgramInfo {
            id: process.id,
            name: process.name.clone(),
            ending: process.is_killed(),
            memory_bytes: process.memory_bytes(),
        })
        .collect()
}

/// Number of address spaces of programs that exist right now.
pub fn address_spaces() -> usize {
    paging::user_space_count()
}
