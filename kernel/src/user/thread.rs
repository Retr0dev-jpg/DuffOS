//! The threads of a program.
//!
//! Each is a task of its own, in the address space of its program. The kernel starts them,
//! says when one is over, and lets one wait until another one changes a number in the memory
//! they share ([`super::futex`]). Everything else, from locks to channels, a program
//! makes out of that by itself.
//!
//! Which threads there are, and what is left to be done about those that are over, stands in
//! the record of the program ([`Threads`](duffos_kcore::threads::Threads)). What a thread has
//! for itself is here: its number, and the words about its last error.
//!
//! # What several of them mean for the kernel
//!
//! They run on several processors at the same time, and any of them can take away the
//! memory that another one has named in a call, or change what is in it. So nothing that was
//! found out about an address holds for longer than the lock of the memory is held
//! ([`Process::with_memory`](super::Process::with_memory)): every copy looks again, and one that
//! fails is an error of the call, however often the address was good before. What the kernel
//! decides upon it copies first, and looks at the copy.

use alloc::string::String;
use alloc::sync::Arc;
use core::fmt::{self, Write};
use core::sync::atomic::Ordering;

use duffos_abi::{Error, ThreadSpec, thread as limits};
use duffos_kcore::sched::Level;
use duffos_kcore::stackplaces::MOST_STACK_BYTES;
use duffos_kcore::threads::{Answer, MOST_THREADS, Refused};

use super::access::{copy_in, text_in};
use super::{BY_TASK, Process, level};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::paging::{USER_BASE, USER_END};
use crate::mm::tlb::SpaceId;
use crate::sync::SpinLock;
use crate::task::{self, STACK_PAGES, TaskError, TaskId, UserEntry, UserTask};
use crate::time::{self, Deadline};
use crate::util::FixedString;

/// The number of the thread that a program is started with.
pub(super) const FIRST: u32 = 1;
/// The words that are kept about the last error of a thread.
pub(super) type Detail = FixedString<200>;
/// How long the task of a thread that is over may take to be over itself.
pub(super) const JOIN_TIMEOUT_MS: u64 = 5_000;
/// Frames that a thread costs the kernel: a stack, the vector registers, and some for the
/// tables and the records.
const KERNEL_FRAMES: usize = STACK_PAGES + 4;

// The numbers are those of the contract with the programs.
const _: () = assert!(MOST_THREADS == limits::MAX_THREADS && MOST_STACK_BYTES == limits::MAX_STACK_BYTES);

/// A thread of a program, as its task knows it.
pub(super) struct Thread {
    pub(super) number: u32,
    pub(super) process: Arc<Process>,
    /// The words that go with its last error, where the error has some: what is damaged on a
    /// volume, why a program could not be started.
    detail: SpinLock<Detail>,
}

impl Thread {
    /// Keeps the words that go with the error that the thread is about to be told of.
    pub(super) fn set_detail(&self, words: fmt::Arguments<'_>) {
        let mut detail = Detail::new();
        let _ = detail.write_fmt(words);
        *self.detail.lock() = detail;
    }

    /// The words that go with the last error the thread was told of.
    pub(super) fn detail(&self) -> Detail {
        *self.detail.lock()
    }
}

/// Until when a call waits.
pub(super) struct Until(Option<u64>);

impl Until {
    /// For so many milliseconds, or without a limit ([`duffos_abi::FOREVER`]).
    pub(super) fn after(milliseconds: u64) -> Self {
        Self(match milliseconds {
            duffos_abi::FOREVER => None,
            0 => Some(time::ticks()),
            // One more tick, because the current one has already begun.
            _ => Some(time::ticks().saturating_add(milliseconds.div_ceil(time::MS_PER_TICK) + 1)),
        })
    }

    /// Waits until the calling task is woken. Returns `false` if the time is up.
    pub(super) fn wait(&self) -> bool {
        let Some(end) = self.0 else {
            task::wait();
            return true;
        };
        let left = end.saturating_sub(time::ticks());
        if left > 0 {
            task::wait_timeout(left * time::MS_PER_TICK);
        }
        left > 0
    }
}

/// Makes the task of the thread `number`, which stands in the record of the program already.
pub(super) fn begin(
    process: &Arc<Process>,
    number: u32,
    name: &str,
    own_level: Level,
    space: SpaceId,
    entry: UserEntry,
    base: u64,
) -> Result<(), TaskError> {
    let thread = Arc::new(Thread {
        number,
        process: process.clone(),
        detail: SpinLock::new("program-error", Detail::new()),
    });
    let user = UserTask {
        space,
        entry,
        base,
        program: process.id,
        thread: number,
        spent: process.spent.clone(),
    };
    task::spawn_program(name, level::wanted(process, own_level), user, move || attach(thread))?;
    Ok(())
}

/// First thing the task of a thread does, still in the kernel: it makes itself known as that.
fn attach(thread: Arc<Thread>) {
    let slot = task::current().index();
    let (process, number) = (thread.process.clone(), thread.number);
    let previous = BY_TASK[slot].lock().replace(thread);
    // Freed, if it is the last hold, with the lock released.
    drop(previous);
    process.threads.lock().begin(number, slot);
    // The window of the program may have come to the front before there was a task to tell.
    level::follow(&process);
    // Whoever started the program writes its lines to the log first, so
    // that what the program says never comes before them.
    while !process.released.load(Ordering::SeqCst) {
        task::wait();
    }
}

/// Starts a thread as a record in the memory of the program says.
pub(super) fn start(thread: &Thread, spec: u64, spec_len: u64) -> Result<u64, Error> {
    let process = &thread.process;
    let mut bytes = [0; size_of::<ThreadSpec>()];
    if spec_len != bytes.len() as u64 {
        return Err(Error::BadArgument);
    }
    copy_in(process, spec, &mut bytes)?;
    let spec: ThreadSpec = duffos_abi::from_bytes(&bytes).ok_or(Error::BadArgument)?;
    let says_level = spec.flags & limits::WITH_LEVEL != 0;
    if spec.flags & !limits::WITH_LEVEL != 0 || spec.reserved != 0 || !says_level && spec.level != 0 {
        return Err(Error::BadArgument);
    }
    // Not what is there, which the thread finds out for itself. But the way out to ring 3 does
    // not take just any number.
    if !(USER_BASE..USER_END).contains(&spec.entry) {
        return Err(Error::BadAddress);
    }
    check_base(spec.base)?;
    let stack_bytes = match spec.stack_bytes {
        0 => limits::USUAL_STACK_BYTES,
        bytes if (limits::LEAST_STACK_BYTES..=limits::MAX_STACK_BYTES).contains(&bytes) => bytes.next_multiple_of(PAGE_SIZE),
        _ => return Err(Error::BadArgument),
    };
    let own_level = if says_level {
        level::allowed(process, level::named(spec.level.into())?)?
    } else {
        process.threads.lock().level(thread.number).unwrap_or(Level::Normal)
    };
    let name: String = text_in(process, spec.name, spec.name_len.into())?.chars().filter(|character| !character.is_control()).collect();
    let name = if name.is_empty() { &process.name } else { &name };
    // What the kernel needs for it does not count as memory of the program. It is not to
    // come out of what is kept back for everybody.
    if !crate::mm::user::leaves_enough(KERNEL_FRAMES) {
        return Err(Error::NoMemory);
    }
    let number = add(process, own_level)?;
    let begun = process
        .with_memory(|memory| Ok((memory.space.id(), memory.map_stack(number, stack_bytes)?)))
        .and_then(|(space, stack_top)| {
            // As if a function had been called: above the first word of the stack there would be
            // the address to return to. The memory is new, so that is zero.
            let entry = UserEntry {
                rip: spec.entry,
                rsp: stack_top - 8,
                argument: spec.argument,
                second: number.into(),
            };
            begin(process, number, name, own_level, space, entry, spec.base).map_err(|error| match error {
                TaskError::TooManyTasks { .. } => Error::TooManyThreads,
                TaskError::Stack(_) | TaskError::Registers => Error::NoMemory,
            })
        });
    if let Err(error) = begun {
        give_stack_back(process, number);
        let waited = process.threads.lock().withdraw(number);
        task::wake_all(waited);
        return Err(error);
    }
    Ok(number.into())
}

/// Enters a new thread into the record of the program. Returns its number.
fn add(process: &Process, own_level: Level) -> Result<u32, Error> {
    let deadline = Deadline::after_ms(JOIN_TIMEOUT_MS);
    loop {
        // Those that are over stand in the way until their tasks have been freed.
        free_tasks(process);
        let (added, is_one_going) = {
            let mut threads = process.threads.lock();
            (threads.add(own_level), threads.is_one_going())
        };
        match added {
            Ok(number) => return Ok(number),
            Err(Refused::Ending) => return Err(Error::Interrupted),
            // The program has waited for one of them, and may count on its place. Somebody else
            // is freeing that one, the task of the kernel for instance.
            Err(Refused::TooMany) if is_one_going && !deadline.expired() => task::sleep_ms(time::MS_PER_TICK),
            Err(Refused::TooMany) => return Err(Error::TooManyThreads),
        }
    }
}

/// Takes the stack of a thread away that does not run on it any more, or never did.
pub(super) fn give_stack_back(process: &Process, number: u32) {
    // Without memory the program is gone, and its stacks as well.
    let _ = process.with_memory(|memory| {
        memory.unmap_stack(number);
        Ok(())
    });
}

/// Frees the tasks of the threads that are over.
pub(super) fn free_tasks(process: &Process) {
    loop {
        let next = process.threads.lock().next_to_free();
        let Some((number, slot)) = next else {
            return;
        };
        let is_free = task::join(TaskId::from_index(slot), JOIN_TIMEOUT_MS);
        process.threads.lock().freed(number, is_free);
        if !is_free {
            // It is tried again with the next one, and at the end of the program.
            return;
        }
    }
}

/// The number of a thread that a program names. Zero stands for the calling one.
fn named(thread: &Thread, number: u64) -> Result<u32, Error> {
    match number {
        0 => Ok(thread.number),
        _ => u32::try_from(number).map_err(|_| Error::NotFound),
    }
}

/// Waits until a thread of the program is over, and answers the value it ended with.
pub(super) fn join(thread: &Thread, number: u64, milliseconds: u64) -> Result<u64, Error> {
    let process = &thread.process;
    let number = named(thread, number)?;
    if number == thread.number {
        // It would wait for itself.
        return Err(Error::BadArgument);
    }
    let until = Until::after(milliseconds);
    let me = task::current().index();
    let gives_up = loop {
        let answer = process.threads.lock().ask(number, me);
        match answer {
            Answer::Value(value) => {
                // Mostly it is this one. Whoever starts a thread after each that has ended
                // has as much room as at the beginning.
                free_tasks(process);
                return Ok(value.into());
            }
            Answer::Nothing => return Err(Error::NotFound),
            Answer::Later => {}
        }
        if process.is_killed() {
            break Error::Interrupted;
        }
        if !until.wait() {
            break Error::TimedOut;
        }
    };
    process.threads.lock().give_up(number, me);
    Err(gives_up)
}

/// Nobody is going to ask for the value of a thread.
pub(super) fn detach(thread: &Thread, number: u64) -> Result<u64, Error> {
    let number = named(thread, number)?;
    let waited = thread.process.threads.lock().let_go(number).ok_or(Error::NotFound)?;
    task::wake_all(waited);
    Ok(0)
}

/// Gives a thread another level. Answers the one before.
pub(super) fn set_level(thread: &Thread, number: u64, level: u64) -> Result<u64, Error> {
    let level = level::named(level)?;
    level::set_of_thread(&thread.process, named(thread, number)?, level).map(|before| before as u64)
}

/// The segment register FS points somewhere else from here on, for the calling thread.
pub(super) fn set_base(base: u64) -> Result<u64, Error> {
    check_base(base)?;
    task::set_base(base);
    Ok(0)
}

/// Whether FS may point to `base`: nowhere, or into the part of the program.
fn check_base(base: u64) -> Result<(), Error> {
    if base == 0 || (USER_BASE..USER_END).contains(&base) { Ok(()) } else { Err(Error::BadAddress) }
}
