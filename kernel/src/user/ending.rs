//! The end of a program, whichever way it comes to it, and giving back what it
//! had. The top of [`super`] says how the parts go together.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use duffos_kcore::tasks::TaskSet;

use super::fault::{self, Exception, Fault};
use super::telling::About;
use super::thread::{self, JOIN_TIMEOUT_MS, Thread};
use super::{BY_TASK, Child, Ended, PROCESSES, Process, STOPPING, current_thread, disks, files, net, shortage, usb};
use crate::arch::cpu;
use crate::arch::interrupts::InterruptFrame;
use crate::audio;
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::mm::keeper;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::user::Lost;
use crate::task::{self, TaskId};
use crate::time;

/// How long the programs get to end when the system shuts down.
const STOP_TIMEOUT_MS: u64 = 5_000;

/// Some thread of a program that goes on is over, and its task is to be freed.
static THREADS_OVER: AtomicBool = AtomicBool::new(false);
/// How many programs have ended and have not given everything back yet.
static ENDED: AtomicUsize = AtomicUsize::new(0);

/// How a thread leaves its program.
#[derive(Clone, Copy)]
pub(super) enum Leaves {
    /// The program ends, this way.
    WithAll(Ended),
    /// It leaves alone, with this value, and the others go on.
    Alone(u32),
}

/// Ends the calling thread of a program. Called on its kernel
/// stack with nothing of the kernel's held: on the way out of a system call
/// or of an interrupt that came from ring 3. The last one to leave ends the program.
pub(super) fn finish(thread: Arc<Thread>, how: Leaves) -> ! {
    // SAFETY: the interrupt tables are in place, and no lock is held; an
    // interrupt that arrives from here on finds this task in the kernel and
    // returns to it.
    unsafe { cpu::enable_interrupts() };
    let process = &thread.process;
    let value = match how {
        Leaves::WithAll(ended) => {
            process.end(ended);
            0
        }
        Leaves::Alone(value) => {
            // Nobody is on its stack any more. (That of the first thread stays: what the
            // program was given at its start lies there. And of one that ends all goes at
            // once.)
            if !process.is_killed() {
                thread::give_stack_back(process, thread.number);
            }
            value
        }
    };
    let (left, ending) = {
        let mut threads = process.threads.lock();
        (threads.leave(thread.number, value), threads.ending())
    };
    // From here on the program can do without this thread, and the thread without the program,
    // unless it was the last one.
    let mut waited = left.waited;
    if left.is_last {
        // A program whose threads have all left one by one has done what it was to do.
        wind_up(process, ending.unwrap_or(Ended::Exited(0)));
        waited.insert(TaskId::KERNEL.index());
    } else if ending.is_none() {
        THREADS_OVER.store(true, Ordering::Release);
        waited.insert(TaskId::KERNEL.index());
    }
    let own = BY_TASK[task::current().index()].lock().take();
    drop(own);
    if left.is_last {
        process.watchers.wake_all_soon();
    }
    drop(thread);
    // The rest is up to the kernel's task, which is woken in the moment
    // this one is over, with those that have waited for the thread.
    task::exit_waking(waited)
}

/// The last thread of the program is leaving: gives back what belongs to others.
fn wind_up(process: &Process, ended: Ended) {
    // The programs it started go on without it; what they write is thrown
    // away from here on. If it did not end by itself, those whose writing
    // it was reading, or has sent somewhere, are ended too: it was the one to end them.
    // Nobody needs a panel any more that was to say what the user chooses for it.
    let children = core::mem::take(&mut *process.children.lock()).held;
    let is_read = |child: &&Child| child.process.is_read && !matches!(ended, Ended::Exited(_));
    let goes_too = |child: &&Child| (is_read(child) || child.process.picks_for.is_some()) && child.ended().is_none();
    for child in children.iter().filter(goes_too) {
        child.process.tells(About::Programs, || {
            log_info!(
                "Ending {} (program {}), because the program that started it {}",
                child.process.name,
                child.process.id,
                if is_read(&child) { "was ended" } else { "has ended" }
            );
        });
        child.kill();
    }
    drop(children);
    // What it had open on the network is closed, however it ended.
    let sockets = net::closed(process);
    if sockets > 0 {
        process.tells(About::Programs, || {
            log_info!(
                "Closed {} that {} (program {}) had open on the network",
                if sockets == 1 { String::from("the socket") } else { format!("the {sockets} sockets") },
                process.name,
                process.id
            );
        });
    }
    files::closed(process);
    let streams = audio::close_all(process, matches!(ended, Ended::Exited(_)));
    if streams > 0 {
        process.tells(About::Programs, || {
            log_info!(
                "Closed {} of sound that {} (program {}) had open",
                if streams == 1 { String::from("the stream") } else { format!("the {streams} streams") },
                process.name,
                process.id
            );
        });
    }
    // The parts of disks it could write to are free for others.
    disks::closed(process);
    usb::closed(process);
    // What it has written is all that it has said.
    if let Some(output) = &process.output {
        output.abandon();
    }
    ENDED.fetch_add(1, Ordering::Relaxed);
    *process.ended.lock() = Some(ended);
}

/// Whether there is a program that has ended and has not given everything back yet.
pub(super) fn is_any_ended() -> bool {
    ENDED.load(Ordering::Relaxed) != 0
}

/// Called on the way back from an interrupt into a program, and before a thread goes there
/// for the first time: ends the thread if somebody wants the program ended.
pub fn at_border() {
    let killed = BY_TASK[task::current().index()]
        .lock()
        .as_ref()
        .filter(|thread| thread.process.is_killed())
        .cloned();
    if let Some(thread) = killed {
        finish(thread, Leaves::WithAll(Ended::Killed));
    }
}

/// A page of the program is on the disk and does not come back. The program cannot go on without it,
/// and ends as soon as its threads come to the border of the kernel.
pub(super) fn lose(process: &Process, lost: Lost) {
    if process.is_killed() {
        return;
    }
    match lost {
        Lost::Unreadable => {
            if process.end(Ended::Faulted(Fault::LostMemory)) && !process.quiet {
                process.tells(About::Programs, || {
                    log_warn!("Ended {} (program {}) — {}", process.name, process.id, Fault::LostMemory);
                });
            }
        }
        Lost::NoRoom => {
            // Two of its threads can come here at the same time.
            if !process.for_memory.swap(true, Ordering::AcqRel) {
                keeper::note_ended();
                process.tells(About::Programs, || {
                    log_warn!(
                        "Memory — there is none left to bring a page of {} (program {}) back from the disk; ending it",
                        process.name,
                        process.id
                    );
                });
            }
        }
    }
    process.kill();
}

/// Called for a CPU exception that was raised in ring 3. If the program wanted a page that is on the
/// disk, it is brought back, and when this returns, the program does the same once more and finds it.
/// Anything else ends the program that raised it, and nothing else.
pub fn fault(frame: &InterruptFrame) {
    // The address a page fault was about; read before anything can fault
    // again.
    let address = cpu::read_cr2();
    let Some(thread) = current_thread() else {
        // Ring 3 without a program cannot be: the kernel itself is wrong.
        crate::panic::fatal_exception(frame);
    };
    #[cfg(feature = "crash-test")]
    super::gate_test::note_fault(thread.process.id, frame);
    // SAFETY: as in `finish`; the exception came from ring 3, so no lock of
    // the kernel is held.
    unsafe { cpu::enable_interrupts() };
    let process = &thread.process;
    if fault::is_missing_page(frame) && process.with_memory(|memory| Ok(memory.space.bring_back(address))) == Ok(true) {
        drop(thread);
        // The way back to ring 3 is not to be interrupted half way, and it goes over the border like
        // any other.
        cpu::disable_interrupts();
        at_border();
        return;
    }
    if process.is_killed() {
        finish(thread, Leaves::WithAll(Ended::Killed));
    }
    let (full, in_the_file, given_up) = process
        .with_memory(|memory| {
            Ok((memory.whose_stack_is_full(address), memory.in_the_file(frame.rip), memory.given_up.is_some()))
        })
        .unwrap_or_default();
    if given_up {
        // The page was the program's a moment ago. It is ending because others need its memory,
        // and has not done anything wrong.
        finish(thread, Leaves::WithAll(Ended::Killed));
    }
    let reason = Fault::Exception(Exception::new(frame, address, full, in_the_file));
    // Another thread can have ended the program in the meantime. Then that is how it ends.
    if process.end(Ended::Faulted(reason)) && !process.quiet {
        process.tells(About::Programs, || match thread.number {
            thread::FIRST => log_warn!("Ended {} (program {}) — {reason}", process.name, process.id),
            number => log_warn!("Ended {} (program {}, thread {number}) — {reason}", process.name, process.id),
        });
    }
    finish(thread, Leaves::WithAll(Ended::Faulted(reason)))
}

/// Cleans up after the programs that have ended: waits for their tasks to
/// be over and frees their memory. And after threads of programs that go on. For the
/// kernel's own task, which is woken whenever one of the two ends.
pub fn reap() {
    if THREADS_OVER.swap(false, Ordering::AcqRel) {
        let running: Vec<Arc<Process>> = PROCESSES.lock().clone();
        for process in &running {
            thread::free_tasks(process);
        }
    }
    loop {
        let ended = {
            let mut processes = PROCESSES.lock();
            let index = processes.iter().position(|process| process.ended().is_some());
            index.map(|index| processes.remove(index))
        };
        let Some(process) = ended else {
            return;
        };
        let how = process.ended().unwrap_or(Ended::Killed);
        let (tasks, threads) = {
            let threads = process.threads.lock();
            (threads.all_tasks(), threads.ever())
        };
        if !join_all(tasks) {
            log_fail!(
                "Stopping {} (program {}) — its task is still busy after {} seconds; its memory is not given back",
                process.name,
                process.id,
                JOIN_TIMEOUT_MS / 1000
            );
            // Nothing may free an address space that a task still uses.
            core::mem::forget(process);
            ENDED.fetch_sub(1, Ordering::Relaxed);
            continue;
        }
        // Its tasks are over, so nothing uses the address space any more: it
        // can go, with everything in it.
        let memory = process.memory.lock().take();
        let frames = memory.map_or(0, |memory| memory.given_up.unwrap_or(0) + memory.space.free());
        ENDED.fetch_sub(1, Ordering::Relaxed);
        if !process.quiet {
            let given_back = frames as u64 * PAGE_SIZE / 1024;
            let threads = if threads > 1 { format!(", {threads} threads") } else { String::new() };
            process.standing.tell_all_refusals(&process);
            process.tells(About::Programs, || match how {
                Ended::Exited(code) => log_ok!(
                    "Stopped {} (program {}{threads}; it ended with code {code}; {given_back} KiB given back)",
                    process.name,
                    process.id
                ),
                Ended::Faulted(_) => log_ok!(
                    "Stopped {} (program {}{threads}; the system ended it; {given_back} KiB given back)",
                    process.name,
                    process.id
                ),
                Ended::Killed => log_ok!(
                    "Stopped {} (program {}{threads}; it was ended from outside; {given_back} KiB given back)",
                    process.name,
                    process.id
                ),
            });
            // One with a window has a title, which the program manager knows.
            if process.window_id().is_none() {
                shortage::tell(&process, &process.name);
            }
        }
        process.reaped.store(true, Ordering::Release);
        process.watchers.wake_all_soon();
    }
}

/// Waits for all these tasks to be over and frees them. Returns `false` if one of them was not
/// in time.
fn join_all(tasks: TaskSet) -> bool {
    tasks.slots().filter(|&slot| !task::join(TaskId::from_index(slot), JOIN_TIMEOUT_MS)).count() == 0
}

/// Ends the program with the given number because the user wants it ended.
/// Returns `false` if there is no such program.
pub fn end_program(id: u32) -> bool {
    let process = PROCESSES.lock().iter().find(|process| process.id == id).cloned();
    let Some(process) = process else {
        return false;
    };
    if !process.is_killed() {
        log_info!("Ending {} (program {id}) at the request of the user", process.name);
        process.kill();
    }
    true
}

/// Part of a shutdown: ends all programs and cleans up after them. No more
/// programs are started afterwards. Returns how many had to be ended, and
/// how many of them did not end in time.
///
/// When none is left, no address space of a program may be left either:
/// [`address_spaces`] says how many there are.
pub fn stop_all() -> (usize, usize) {
    STOPPING.store(true, Ordering::Release);
    let running = running();
    (running, end_session())
}

/// How many programs run.
pub fn running() -> usize {
    PROCESSES.lock().len()
}

/// Ends all programs and cleans up after them. Whoever calls this has made sure that no more are
/// started; one that was about to be is ended with the others. Returns how many did not end in
/// time.
pub fn end_session() -> usize {
    let deadline = time::Deadline::after_ms(STOP_TIMEOUT_MS);
    loop {
        let running: Vec<Arc<Process>> = PROCESSES.lock().clone();
        running.iter().filter(|process| !process.is_killed()).for_each(|process| process.kill());
        drop(running);
        reap();
        let left = PROCESSES.lock().len();
        if left == 0 || deadline.expired() {
            return left;
        }
        task::sleep_ms(time::MS_PER_TICK);
    }
}
