//! What runs, as the Task Manager is told of it, and what it may do about
//! it: end a program, and bring a window to the front.
//!
//! The Task Manager is a program like the others. What it shows it asks
//! for here, in one call that tells of every program and every task of the
//! kernel; these calls are for the programs of the system only. The threads of a
//! program are told of as one.

use alloc::vec::Vec;

use duffos_abi::{Error, TaskList, TaskRecord, task as flag};
use duffos_gfx::icons::Icon;

use super::access::copy_out;
use super::{Process, level};
use crate::apps;
use crate::arch::percpu;
use crate::gui::desktop::{self, Command};
use crate::task::{self, Activity, MAX_TASKS, Snapshot, TaskId, TaskInfo};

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

/// What the flags say about a task that does this.
fn doing(activity: Activity) -> u32 {
    match activity {
        Activity::Running => flag::RUNNING,
        Activity::Waiting => 0,
        Activity::Ended => flag::ENDED,
    }
}

/// What the scheduler says about a task of the kernel.
fn task_of_kernel(info: &TaskInfo) -> TaskRecord {
    let mut record = TaskRecord::empty();
    record.slot = info.id.index() as u32;
    record.icon = Icon::Computer.number() as u32;
    record.set_name(info.name.as_str());
    record.cpu_time = share(info.cpu_time);
    record.flags = doing(info.activity);
    record
}

/// What the scheduler says about the program with the number `program`: all its threads
/// together, in the place of the first one there is. `None` if it has none, because it has
/// not begun yet or is over.
fn program_as_tasks(now: &Snapshot, program: u32, name: &str, icon: Icon) -> Option<TaskRecord> {
    let threads = || {
        now.tasks.iter().flatten().filter_map(|info| Some((info, info.thread?))).filter(|(_, thread)| thread.program == program)
    };
    let (first, thread) = threads().min_by_key(|(_, thread)| thread.number)?;
    let mut record = TaskRecord::empty();
    record.program = program;
    record.slot = first.id.index() as u32;
    record.icon = icon.number() as u32;
    record.set_name(name);
    // Those that are gone have had their share as well.
    record.cpu_time = share(threads().fold(thread.spent_before, |sum, (info, _)| sum.wrapping_add(info.cpu_time)));
    record.flags = if threads().any(|(info, _)| info.activity == Activity::Running) {
        doing(Activity::Running)
    } else {
        doing(first.activity)
    };
    if level::is_low(program) {
        record.flags |= flag::LOW_PRIORITY;
    }
    Some(record)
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
    // The programs first: whatever starts in between has no program here that it belongs to,
    // and is left out. The other way round a program could be told of without its tasks.
    let with_window = apps::programs();
    let without = super::programs();
    let now = task::snapshot();
    let mut records = Vec::new();
    records
        .try_reserve_exact(with_window.len() + without.len() + MAX_TASKS + 1)
        .map_err(|_| Error::NoMemory)?;
    for program in &with_window {
        // One that was started this moment has no task yet.
        let Some(mut record) = program_as_tasks(&now, program.program, &program.title, program.icon) else {
            continue;
        };
        record.window = program.window;
        record.memory_bytes = program.memory_bytes;
        record.unanswered_ms = u32::try_from(program.unanswered_ms).unwrap_or(u32::MAX);
        if program.ending {
            record.flags |= flag::ENDING;
        }
        if program.unsaved {
            record.flags |= flag::UNSAVED;
        }
        records.push(record);
    }
    for program in &without {
        let Some(mut record) = program_as_tasks(&now, program.id, &program.name, Icon::Terminal) else {
            continue;
        };
        record.memory_bytes = program.memory_bytes;
        if program.ending {
            record.flags |= flag::ENDING;
        }
        records.push(record);
    }
    for info in now.tasks.iter().flatten().filter(|info| info.thread.is_none()) {
        records.push(task_of_kernel(info));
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
