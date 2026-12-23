//! The end of a program, whichever way it comes to it, and giving back what it
//! had. The top of [`super`] says how the parts go together.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

use super::fault::Fault;
use super::{BY_TASK, Ended, PROCESSES, Process, STOPPING, current, disks, net};
use crate::arch::cpu;
use crate::arch::interrupts::InterruptFrame;
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::mm::memmap::PAGE_SIZE;
use crate::task::{self, TaskId};
use crate::time;

/// How long the task of a program that has ended may take to be over.
const JOIN_TIMEOUT_MS: u64 = 5_000;
/// How long the programs get to end when the system shuts down.
const STOP_TIMEOUT_MS: u64 = 5_000;

/// Ends the program whose task is running. Called on the task's kernel
/// stack with nothing of the kernel's held: on the way out of a system call
/// or of an interrupt that came from ring 3.
pub(super) fn finish(process: Arc<Process>, ended: Ended) -> ! {
    // SAFETY: the interrupt tables are in place, and no lock is held; an
    // interrupt that arrives from here on finds this task in the kernel and
    // returns to it.
    unsafe { cpu::enable_interrupts() };
    // The programs it started go on without it; what they write is thrown
    // away from here on. If it did not end by itself, those whose writing
    // it was reading are ended too: it was the one to end them.
    let children = core::mem::take(&mut *process.children.lock());
    if !matches!(ended, Ended::Exited(_)) {
        for child in children.iter().filter(|child| child.process.output.is_some() && child.ended().is_none()) {
            log_info!(
                "Ending {} (program {}), because the program that started it was ended",
                child.process.name,
                child.process.id
            );
            child.kill();
        }
    }
    drop(children);
    // What it had open on the network is closed, however it ended.
    let sockets = net::closed(&process);
    if sockets > 0 {
        log_info!(
            "Closed {} that {} (program {}) had open on the network",
            if sockets == 1 { String::from("the socket") } else { format!("the {sockets} sockets") },
            process.name,
            process.id
        );
    }
    // The parts of disks it could write to are free for others.
    disks::closed(&process);
    *process.ended.lock() = Some(ended);
    let own = BY_TASK[task::current().index()].lock().take();
    drop(own);
    process.wake_watcher();
    drop(process);
    // The rest is up to the kernel's task, which is woken in the moment
    // this one is over.
    task::exit_waking(Some(TaskId::KERNEL))
}

/// Called on the way back from an interrupt into a program: ends the
/// program if somebody wants it ended.
pub fn at_border() {
    let killed = BY_TASK[task::current().index()]
        .lock()
        .as_ref()
        .filter(|process| process.is_killed())
        .cloned();
    if let Some(process) = killed {
        finish(process, Ended::Killed);
    }
}

/// Called for a CPU exception that was raised in ring 3: ends the program
/// that raised it, and nothing else.
pub fn fault(frame: &InterruptFrame) -> ! {
    // The address a page fault was about; read before anything can fault
    // again.
    let address = cpu::read_cr2();
    let Some(process) = current() else {
        // Ring 3 without a program cannot be: the kernel itself is wrong.
        crate::panic::fatal_exception(frame);
    };
    // SAFETY: as in `finish`; the exception came from ring 3, so no lock of
    // the kernel is held.
    unsafe { cpu::enable_interrupts() };
    let reason = Fault::new(frame, address);
    if !process.quiet {
        log_warn!("Ended {} (program {}) — {reason}", process.name, process.id);
    }
    finish(process, Ended::Faulted(reason))
}

/// Cleans up after the programs that have ended: waits for their tasks to
/// be over and frees their memory. For the kernel's own task, which is
/// woken whenever a program ends.
pub fn reap() {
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
        if process.task().is_some_and(|task| !task::join(task, JOIN_TIMEOUT_MS)) {
            log_fail!(
                "Stopping {} (program {}) — its task is still busy after {} seconds; its memory is not given back",
                process.name,
                process.id,
                JOIN_TIMEOUT_MS / 1000
            );
            // Nothing may free an address space that a task still uses.
            core::mem::forget(process);
            continue;
        }
        // The task is over, so nothing uses the address space any more: it
        // can go, with everything in it.
        let memory = process.memory.lock().take();
        let frames = memory.as_ref().map_or(0, |memory| memory.space.frames());
        drop(memory);
        if !process.quiet {
            let given_back = frames as u64 * PAGE_SIZE / 1024;
            match how {
                Ended::Exited(code) => log_ok!(
                    "Stopped {} (program {}; it ended with code {code}; {given_back} KiB given back)",
                    process.name,
                    process.id
                ),
                Ended::Faulted(_) => log_ok!(
                    "Stopped {} (program {}; the system ended it; {given_back} KiB given back)",
                    process.name,
                    process.id
                ),
                Ended::Killed => log_ok!(
                    "Stopped {} (program {}; it was ended from outside; {given_back} KiB given back)",
                    process.name,
                    process.id
                ),
            }
        }
        process.reaped.store(true, Ordering::Release);
        process.wake_watcher();
    }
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
    let running: Vec<Arc<Process>> = PROCESSES.lock().iter().cloned().collect();
    for process in &running {
        process.kill();
    }
    let deadline = time::Deadline::after_ms(STOP_TIMEOUT_MS);
    loop {
        reap();
        let left = PROCESSES.lock().len();
        if left == 0 || deadline.expired() {
            return (running.len(), left);
        }
        task::sleep_ms(time::MS_PER_TICK);
    }
}
