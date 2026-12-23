//! What runs, as the Task Manager is told of it, and what it may do about
//! it: end a program, and bring a window to the front.
//!
//! The Task Manager is a program like the others. What it shows it asks
//! for here, in one call that tells of every program and every task of the
//! kernel; these calls are for the programs of the system only.

use alloc::vec::Vec;

use duffos_abi::{Error, TaskList, TaskRecord, task as flag};
use duffos_gfx::icons::Icon;

use super::access::copy_out;
use super::{Process, level};
use crate::apps;
use crate::arch::percpu;
use crate::gui::desktop::{self, Command};
use crate::task::{self, Activity, MAX_TASKS, Snapshot, TaskId};

pub(super) fn system_only(process: &Process) -> Result<(), Error> {
    if process.is_system() { Ok(()) } else { Err(Error::NotAllowed) }
}

/// The time that a task has had a processor, as a program is told it: as a part of
/// what all processors together have. So what all tasks have had in a while comes
/// to that while, however many processors there are, and a task that keeps one of
/// four busy has had a quarter of it.
fn share(cpu_time: u64) -> u64 {
    cpu_time / percpu::running_count() as u64
}

/// What the scheduler says about a task, as a record that has no program
/// in it yet.
fn record(now: &Snapshot, task: TaskId, name: &str, icon: Icon) -> TaskRecord {
    let mut record = TaskRecord::empty();
    record.slot = task.index() as u32;
    record.icon = icon.number() as u32;
    record.set_name(name);
    match now.tasks.get(task.index()).copied().flatten() {
        Some(info) => {
            record.cpu_time = share(info.cpu_time);
            record.flags = match info.activity {
                Activity::Running => flag::RUNNING,
                Activity::Waiting => 0,
                Activity::Ended => flag::ENDED,
            };
        }
        // Started a moment ago: the scheduler's list was read before.
        None => record.flags = flag::RUNNING,
    }
    record
}

/// The tasks that run when no other can, one for each processor, as one record: how
/// long the computer has had nothing to do.
fn idle(now: &Snapshot) -> TaskRecord {
    let mut record = TaskRecord::empty();
    // The first place that no other task can have.
    record.slot = MAX_TASKS as u32;
    record.icon = Icon::Computer.number() as u32;
    record.set_name("idle");
    record.cpu_time = share(now.idle_time);
    record.flags = flag::RUNNING | flag::IDLE;
    record
}

/// Everything that runs: the programs with a window in the order they were
/// started in, those without one, and the tasks of the kernel.
pub(super) fn list(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    system_only(process)?;
    let now = task::snapshot();
    let with_window = apps::programs();
    let without = super::programs();
    let mut records = Vec::new();
    records
        .try_reserve_exact(with_window.len() + without.len() + MAX_TASKS + 1)
        .map_err(|_| Error::NoMemory)?;
    for program in &with_window {
        // One that was started this moment has no task yet.
        let Some(task) = program.task else {
            continue;
        };
        let mut record = record(&now, task, &program.title, program.icon);
        record.program = program.program;
        record.window = program.window;
        record.memory_bytes = program.memory_bytes;
        record.unanswered_ms = u32::try_from(program.unanswered_ms).unwrap_or(u32::MAX);
        if program.ending {
            record.flags |= flag::ENDING;
        }
        if program.unsaved {
            record.flags |= flag::UNSAVED;
        }
        if level::is_low(program.program) {
            record.flags |= flag::LOW_PRIORITY;
        }
        records.push(record);
    }
    for program in &without {
        let Some(task) = program.task else {
            continue;
        };
        let mut record = record(&now, task, &program.name, Icon::Terminal);
        record.program = program.id;
        record.memory_bytes = program.memory_bytes;
        if program.ending {
            record.flags |= flag::ENDING;
        }
        if level::is_low(program.id) {
            record.flags |= flag::LOW_PRIORITY;
        }
        records.push(record);
    }
    let of_a_program = |task: TaskId| {
        with_window.iter().any(|program| program.task == Some(task)) || without.iter().any(|program| program.task == Some(task))
    };
    for info in now.tasks.iter().flatten().filter(|info| !of_a_program(info.id)) {
        records.push(record(&now, info.id, info.name.as_str(), Icon::Computer));
        if info.id == TaskId::KERNEL {
            records.push(idle(&now));
        }
    }

    let header = TaskList {
        now: now.now,
        // The one record for the idle tasks is counted like a task.
        max_tasks: MAX_TASKS as u32 + 1,
        count: records.len() as u32,
    };
    let needed = size_of::<TaskList>() + records.len() * size_of::<TaskRecord>();
    if needed as u64 <= buffer_len {
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(needed).map_err(|_| Error::NoMemory)?;
        bytes.extend_from_slice(duffos_abi::bytes_of(&header));
        for record in &records {
            bytes.extend_from_slice(duffos_abi::bytes_of(record));
        }
        copy_out(process, buffer, &bytes)?;
    }
    Ok(needed as u64)
}

/// Ends a program because the user wants it ended.
pub(super) fn end(process: &Process, program: u64) -> Result<u64, Error> {
    system_only(process)?;
    let program = u32::try_from(program).map_err(|_| Error::NotFound)?;
    // A program with a window is the program manager's to end: it is told
    // first, where it still listens.
    let ended = match apps::window_of(program) {
        Some(window) => apps::end_program(window),
        None => super::end_program(program),
    };
    if ended { Ok(0) } else { Err(Error::NotFound) }
}

/// The picture that stands for a program with a window, as the note of its
/// file names or describes it.
pub(super) fn icon(process: &Process, program: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    system_only(process)?;
    let program = u32::try_from(program).map_err(|_| Error::NotFound)?;
    let text = apps::icon_of(program).ok_or(Error::NotFound)?;
    if text.len() as u64 <= buffer_len {
        copy_out(process, buffer, text.as_bytes())?;
    }
    Ok(text.len() as u64)
}

/// Brings a window to the front. A program of the system may bring any
/// window; every other program only its own, for something the user has to
/// see now, such as an alarm that rings.
pub(super) fn raise(process: &Process, window: u64) -> Result<u64, Error> {
    let window = u32::try_from(window).map_err(|_| Error::NotFound)?;
    if process.window().is_none_or(|own| own.id() != window) {
        system_only(process)?;
    }
    if !apps::has_window(window) {
        return Err(Error::NotFound);
    }
    desktop::post(Command::Raise(window));
    Ok(0)
}
