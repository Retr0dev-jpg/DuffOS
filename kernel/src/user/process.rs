//! The record of a program: what it owns, how it came to its end, and what it
//! has written.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use duffos_abi::Error;
use duffos_abi::layout::{HEAP_BASE, STACK_BYTES, STACK_TOP};

use super::fault::Fault;
use super::level::{self, ProgramLevel};
use super::reap;
use crate::gui::window::Window;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::user::{Access, AddressSpace};
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, TaskId};
use crate::time;
use crate::util::FixedString;

/// The longest words that are kept about the last error of a program.
const DETAIL_BYTES: usize = 200;
/// What a program has written and nobody has read yet is kept up to this
/// size; a program that writes more waits for its reader.
pub(super) const OUTPUT_BYTES: usize = 16 * 1024;
/// How long a wait inside the kernel goes on before it looks again whether
/// it is still wanted.
pub(super) const WAIT_STEP_MS: u64 = 20;

/// How a program came to its end.
#[derive(Clone, Copy, Debug)]
pub enum Ended {
    /// It ended by itself, with this code.
    Exited(i32),
    /// The system ended it because of what it did.
    Faulted(Fault),
    /// It was ended from outside.
    Killed,
}

impl fmt::Display for Ended {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ended::Exited(code) => write!(f, "it ended with code {code}"),
            Ended::Faulted(_) => f.write_str("the system ended it"),
            Ended::Killed => f.write_str("it was ended from outside"),
        }
    }
}

/// What a program has written, until somebody reads it.
pub(super) struct Pipe {
    /// Room for [`OUTPUT_BYTES`] is set aside when the pipe is made, so
    /// that nothing is allocated while the lock is held.
    pub(super) data: SpinLock<VecDeque<u8>>,
    /// Nobody is going to read any more: what is written is thrown away.
    pub(super) abandoned: AtomicBool,
}

/// The memory of a program: its address space and the list of what it has
/// asked for while it ran.
pub(super) struct Memory {
    pub space: AddressSpace,
    /// Next address in the region for memory on request that was never
    /// handed out.
    next: u64,
    /// Blocks that were handed out: address and pages.
    blocks: Vec<(u64, usize)>,
    /// Blocks that came back, in the order of their addresses, with
    /// neighbours joined.
    free: Vec<(u64, usize)>,
}

impl Memory {
    pub(super) fn new(space: AddressSpace) -> Self {
        Self {
            space,
            next: HEAP_BASE,
            blocks: Vec::new(),
            free: Vec::new(),
        }
    }

    /// End of the region for memory on request: it stops a good way below
    /// the stack, whose own guard page lies in between.
    const HEAP_END: u64 = STACK_TOP - STACK_BYTES - 0x1000_0000;

    /// Hands out `bytes` of new memory, filled with zeros.
    pub(super) fn map(&mut self, bytes: u64) -> Result<u64, Error> {
        if bytes == 0 {
            return Err(Error::BadArgument);
        }
        let pages = bytes.div_ceil(PAGE_SIZE);
        if pages > (self.space.limit_pages() - self.space.pages().min(self.space.limit_pages())) as u64 {
            return Err(Error::NoMemory);
        }
        let pages = pages as usize;
        self.blocks.try_reserve(1).map_err(|_| Error::NoMemory)?;
        self.free.try_reserve(1).map_err(|_| Error::NoMemory)?;
        // A block that came back and is large enough, or new addresses.
        let reused = self.free.iter().position(|&(_, size)| size >= pages);
        let address = match reused {
            Some(index) => self.free[index].0,
            None => self.next,
        };
        let end = address + pages as u64 * PAGE_SIZE;
        if end > Self::HEAP_END {
            return Err(Error::NoMemory);
        }
        self.space.map_range(address, pages, Access::DATA).map_err(|_| Error::NoMemory)?;
        match reused {
            Some(index) if self.free[index].1 == pages => {
                self.free.remove(index);
            }
            Some(index) => self.free[index] = (end, self.free[index].1 - pages),
            None => self.next = end,
        }
        self.blocks.push((address, pages));
        Ok(address)
    }

    /// Takes back a block that [`Self::map`] handed out.
    pub(super) fn unmap(&mut self, address: u64, bytes: u64) -> Result<(), Error> {
        let pages = bytes.div_ceil(PAGE_SIZE) as usize;
        let index = self
            .blocks
            .iter()
            .position(|&block| block == (address, pages))
            .ok_or(Error::BadArgument)?;
        self.blocks.swap_remove(index);
        self.space.unmap_range(address, pages);
        // Back into the list, in its place, joined with its neighbours.
        let at = self.free.partition_point(|&(start, _)| start < address);
        self.free.insert(at, (address, pages));
        if at + 1 < self.free.len() && address + pages as u64 * PAGE_SIZE == self.free[at + 1].0 {
            self.free[at].1 += self.free[at + 1].1;
            self.free.remove(at + 1);
        }
        if at > 0 && self.free[at - 1].0 + self.free[at - 1].1 as u64 * PAGE_SIZE == address {
            self.free[at - 1].1 += self.free[at].1;
            self.free.remove(at);
        }
        Ok(())
    }
}

/// A program that runs, or one that has ended and is still remembered by
/// whoever started it.
pub struct Process {
    /// The number of the program. No other program had it since boot.
    pub(super) id: u32,
    /// The path of its file.
    pub(super) file: String,
    /// The name the program gives itself, or that of its file.
    pub(super) name: String,
    /// The id the program gives itself, which names its branch of the
    /// registry; empty if it gives none.
    pub(super) registry_id: String,
    /// It was started from the folder of the system's own programs.
    pub(super) system: bool,
    /// Its start and its end are not written to the log.
    pub(super) quiet: bool,
    /// Slot of its task in the scheduler's table, plus one; zero until the
    /// task runs.
    pub(super) task: AtomicUsize,
    /// `None` once the memory has been freed.
    pub(super) memory: Mutex<Option<Memory>>,
    /// How urgent it is.
    pub(super) level: ProgramLevel,
    /// Somebody wants the program ended.
    pub(super) kill: AtomicBool,
    pub(super) ended: SpinLock<Option<Ended>>,
    /// The program is over and everything it had has been freed.
    pub(super) reaped: AtomicBool,
    /// Whoever started the program has finished doing so: the lines about
    /// the start are in the log, and the window knows its program. The
    /// program's own code does not run before that.
    pub(super) released: AtomicBool,
    /// What it writes, if somebody reads it.
    pub(super) output: Option<Pipe>,
    /// Slot of the task that waits for the program's output or end, plus
    /// one.
    pub(super) watcher: AtomicUsize,
    /// Slot of the task that started the program and has not let go of it,
    /// plus one.
    pub(super) owner: AtomicUsize,
    /// The programs it has started and not let go of yet.
    pub(super) children: Mutex<Vec<Child>>,
    /// The words that go with its last error, where the error has some:
    /// what is damaged on a volume, why a program could not be started.
    pub(super) detail: SpinLock<FixedString<DETAIL_BYTES>>,
    /// Its current folder, a normalized absolute path: where the paths it
    /// passes are read from that do not begin at the root.
    pub(super) folder: Mutex<String>,
    /// Its window, if its note asked for one.
    pub(super) window: Option<Arc<Window>>,
}

impl Process {
    /// The number of the program.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The memory the program has, in bytes: what it was loaded into and
    /// what it has asked for since. Zero once it has been given back.
    pub fn memory_bytes(&self) -> u64 {
        self.memory.lock().as_ref().map_or(0, |memory| memory.space.frames() as u64 * PAGE_SIZE)
    }

    pub fn is_system(&self) -> bool {
        self.system
    }

    /// The path of its file.
    pub fn file(&self) -> &str {
        &self.file
    }

    /// The name the program gives itself, or that of its file.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The window of the program, if it has one.
    pub(super) fn window(&self) -> Option<&Arc<Window>> {
        self.window.as_ref()
    }

    /// The number of its window, if it has one.
    pub fn window_id(&self) -> Option<u32> {
        self.window.as_ref().map(|window| window.id())
    }

    /// Whether the program is over and everything it had has been freed.
    pub fn is_gone(&self) -> bool {
        self.reaped.load(Ordering::Acquire)
    }

    /// The id that names the program's own branch of the registry. It is
    /// the program's own word: nothing checks that no other program uses
    /// the same.
    pub(super) fn registry_id(&self) -> &str {
        &self.registry_id
    }

    /// The current folder of the program.
    pub(super) fn folder(&self) -> String {
        self.folder.lock().clone()
    }

    /// Makes another folder the current one. The caller has made sure that
    /// it is there.
    pub(super) fn set_folder(&self, folder: String) {
        *self.folder.lock() = folder;
    }

    /// The task of the program, once it runs. Asked for in the one order that everybody
    /// sees, for the start of a program counts on that (`start_image`).
    pub fn task(&self) -> Option<TaskId> {
        self.task.load(Ordering::SeqCst).checked_sub(1).map(TaskId::from_index)
    }

    /// How the program came to its end, if it has.
    pub fn ended(&self) -> Option<Ended> {
        *self.ended.lock()
    }

    /// Keeps the words that go with the error the program is about to be
    /// told of.
    pub(super) fn set_detail(&self, words: fmt::Arguments<'_>) {
        let mut detail = FixedString::new();
        let _ = detail.write_fmt(words);
        *self.detail.lock() = detail;
    }

    /// The words that go with the last error the program was told of.
    pub(super) fn detail(&self) -> FixedString<DETAIL_BYTES> {
        *self.detail.lock()
    }

    /// Whether somebody wants the program ended.
    pub fn is_killed(&self) -> bool {
        self.kill.load(Ordering::Acquire)
    }

    pub(super) fn wake(&self) {
        if let Some(task) = self.task() {
            task::wake(task);
        }
    }

    /// Wakes the program because there is room again for what it writes. Neither side
    /// makes room for the other: with a change of the tasks after each line, both would do
    /// little else.
    fn wake_writer(&self) {
        if let Some(task) = self.task() {
            task::wake_soon(task);
        }
    }

    pub(super) fn wake_watcher(&self) {
        if let Some(slot) = self.watcher.load(Ordering::Acquire).checked_sub(1) {
            task::wake_soon(TaskId::from_index(slot));
        }
    }

    /// Asks for the program to be ended. It ends at its next step across
    /// the border to the kernel.
    pub fn kill(&self) {
        self.kill.store(true, Ordering::Release);
        // It is not to wait in line for that.
        level::follow(self);
        // If it waits inside a system call, it has to look.
        self.wake();
    }

    /// Runs `f` with the memory of the program.
    pub(super) fn with_memory<R>(&self, f: impl FnOnce(&mut Memory) -> Result<R, Error>) -> Result<R, Error> {
        match self.memory.lock().as_mut() {
            Some(memory) => f(memory),
            None => Err(Error::BadAddress),
        }
    }

    /// Reads what the program has written, waiting up to `timeout_ms` for
    /// something to come. `Ok(0)` if nothing came in time;
    /// [`Error::Ended`] once the program is over and everything was read;
    /// [`Error::Interrupted`] as soon as `stop` says so.
    pub(super) fn read_output(&self, buffer: &mut [u8], timeout_ms: u64, stop: &dyn Fn() -> bool) -> Result<usize, Error> {
        let Some(pipe) = &self.output else {
            return Err(Error::Ended);
        };
        if buffer.is_empty() {
            return Ok(0);
        }
        let read = wait_for(self, timeout_ms, stop, || {
            // Asked before the pipe is looked at: what the program wrote
            // before it ended is in the pipe by then.
            let over = self.ended().is_some();
            let count = {
                let mut data = pipe.data.lock();
                let count = data.len().min(buffer.len());
                for (target, byte) in buffer.iter_mut().zip(data.drain(..count)) {
                    *target = byte;
                }
                count
            };
            if count > 0 {
                // There is room again, if the program waits for it.
                self.wake_writer();
                Some(Ok(count))
            } else if over {
                Some(Err(Error::Ended))
            } else {
                None
            }
        });
        match read {
            Ok(result) => result,
            Err(Error::TimedOut) => Ok(0),
            Err(error) => Err(error),
        }
    }

    /// Waits until the program has ended, for `timeout_ms` at most.
    pub(super) fn wait_ended(&self, timeout_ms: u64, stop: &dyn Fn() -> bool) -> Result<Ended, Error> {
        wait_for(self, timeout_ms, stop, || self.ended())
    }

    /// Waits until the program has ended and everything it had has been
    /// freed, for `timeout_ms` at most.
    pub(super) fn wait_gone(&self, timeout_ms: u64, stop: &dyn Fn() -> bool) -> Result<Ended, Error> {
        wait_for(self, timeout_ms, stop, || self.is_gone().then(|| self.ended()).flatten())
    }
}

/// The hold that whoever started a program has on it: the way to read what
/// it writes, to wait for it and to end it. Letting go of it does not end
/// the program; what the program writes from then on is thrown away.
pub struct Child {
    pub(super) process: Arc<Process>,
}

impl Child {
    /// The number of the program.
    pub fn id(&self) -> u32 {
        self.process.id
    }

    /// How the program ended, if it has.
    pub fn ended(&self) -> Option<Ended> {
        self.process.ended()
    }

    /// Asks for the program to be ended.
    pub fn kill(&self) {
        self.process.kill();
    }

    /// Reads what the program has written, waiting up to `timeout_ms` for
    /// something to come. `Ok(0)` if nothing came in time;
    /// [`Error::Ended`] once the program is over and everything was read;
    /// [`Error::Interrupted`] as soon as `stop` says so.
    pub fn read_output(&self, buffer: &mut [u8], timeout_ms: u64, stop: &dyn Fn() -> bool) -> Result<usize, Error> {
        self.process.read_output(buffer, timeout_ms, stop)
    }

    /// The record of the program itself.
    pub(super) fn process(&self) -> Arc<Process> {
        self.process.clone()
    }

    /// Waits until the program has ended and everything it had has been
    /// freed, for `timeout_ms` at most.
    pub fn wait_freed(&self, timeout_ms: u64, stop: &dyn Fn() -> bool) -> Result<Ended, Error> {
        self.process.wait_gone(timeout_ms, stop)
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        if let Some(pipe) = &self.process.output {
            pipe.abandoned.store(true, Ordering::Release);
            // If the program waits for room in the pipe, it need not.
            self.process.wake_writer();
        }
        self.process.watcher.store(0, Ordering::Release);
        self.process.owner.store(0, Ordering::Release);
    }
}

/// Waits until `ready` has something to return, for `timeout_ms` at most
/// ([`duffos_abi::FOREVER`]: without a limit), or until `stop` says that
/// the wait is no longer wanted. The calling task becomes the one that
/// `process` wakes when it writes or ends.
fn wait_for<T>(
    process: &Process,
    timeout_ms: u64,
    stop: &dyn Fn() -> bool,
    mut ready: impl FnMut() -> Option<T>,
) -> Result<T, Error> {
    let started = time::ticks();
    let ticks = timeout_ms.div_ceil(time::MS_PER_TICK);
    process.watcher.store(task::current().index() + 1, Ordering::Release);
    loop {
        // The kernel's own task is the one that cleans up after programs;
        // while it waits for one itself, nobody else would.
        if task::current() == TaskId::KERNEL {
            reap();
        }
        if let Some(result) = ready() {
            return Ok(result);
        }
        if stop() {
            return Err(Error::Interrupted);
        }
        let waited = time::ticks().saturating_sub(started);
        if timeout_ms != duffos_abi::FOREVER && waited >= ticks {
            return Err(Error::TimedOut);
        }
        let left = if timeout_ms == duffos_abi::FOREVER { u64::MAX } else { (ticks - waited) * time::MS_PER_TICK };
        task::wait_timeout(left.min(WAIT_STEP_MS));
    }
}
