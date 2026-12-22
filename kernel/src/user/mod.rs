//! User space: the programs that are not part of the kernel.
//!
//! A program is an executable file ([`loader`]) that runs in ring 3, in an
//! address space of its own ([`crate::mm::user`]). To the scheduler it is a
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
//! In all three cases the program's own task is the one that ends it, at a
//! moment when it holds nothing of the kernel's. No program is ever taken
//! off the scheduler from outside, so the question whether it holds a lock
//! never comes up.
//!
//! # Who cleans up
//!
//! The kernel's own task ([`reap`]): it waits until the program's task is
//! over, then frees the address space with every frame in it. What the
//! program had is back in full, whatever the program was doing.

mod access;
#[cfg(feature = "crash-test")]
mod crash_test;
pub mod loader;
mod net;
mod rescue;
mod tasks;
mod selftest;
pub mod syscall;

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use duffos_abi::Error;
use duffos_abi::layout::{HEAP_BASE, STACK_BYTES, STACK_TOP};
use duffos_exe::ExeError;
use duffos_fs::FsError;

use crate::apps::{self, Place, WindowError};
use crate::arch::interrupts::{self, InterruptFrame, vector};
use crate::arch::{cpu, gdt};
use crate::gui::window::Window;
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::paging::{self, MapError, USER_BASE, USER_END};
use crate::mm::phys;
use crate::mm::user::{Access, AddressSpace, UserMapError};
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, MAX_TASKS, TaskError, TaskId};
use crate::time;
use crate::util::FixedString;

pub use selftest::self_test;
#[cfg(feature = "crash-test")]
pub use selftest::test_program;

/// The longest words that are kept about the last error of a program.
const DETAIL_BYTES: usize = 200;

/// Programs that can run at the same time.
pub const MAX_PROGRAMS: usize = 16;
/// What a program has written and nobody has read yet is kept up to this
/// size; a program that writes more waits for its reader.
const OUTPUT_BYTES: usize = 16 * 1024;
/// The most memory a single program may have, whatever the machine has.
const MAX_PROGRAM_BYTES: u64 = 1024 * 1024 * 1024;
/// How long a wait inside the kernel goes on before it looks again whether
/// it is still wanted.
const WAIT_STEP_MS: u64 = 20;
/// How long the task of a program that has ended may take to be over.
const JOIN_TIMEOUT_MS: u64 = 5_000;
/// How long the programs get to end when the system shuts down.
const STOP_TIMEOUT_MS: u64 = 5_000;
/// The folder of the programs that belong to the system.
const SYSTEM_PROGRAMS: [&str; 2] = ["System", "Apps"];

/// What the log says about how a program came to be ended by the system.
pub type Reason = FixedString<160>;

/// How a program came to its end.
#[derive(Clone, Copy, Debug)]
pub enum Ended {
    /// It ended by itself, with this code.
    Exited(i32),
    /// The system ended it because of what it did.
    Faulted(Reason),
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
struct Pipe {
    /// Room for [`OUTPUT_BYTES`] is set aside when the pipe is made, so
    /// that nothing is allocated while the lock is held.
    data: SpinLock<VecDeque<u8>>,
    /// Nobody is going to read any more: what is written is thrown away.
    abandoned: AtomicBool,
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
    fn new(space: AddressSpace) -> Self {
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
    fn map(&mut self, bytes: u64) -> Result<u64, Error> {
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
    fn unmap(&mut self, address: u64, bytes: u64) -> Result<(), Error> {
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
    id: u32,
    /// The name the program gives itself, or that of its file.
    name: String,
    /// The id the program gives itself, which names its branch of the
    /// registry; empty if it gives none.
    registry_id: String,
    /// It was started from the folder of the system's own programs.
    system: bool,
    /// Its start and its end are not written to the log.
    quiet: bool,
    /// Slot of its task in the scheduler's table, plus one; zero until the
    /// task runs.
    task: AtomicUsize,
    /// `None` once the memory has been freed.
    memory: Mutex<Option<Memory>>,
    /// Somebody wants the program ended.
    kill: AtomicBool,
    ended: SpinLock<Option<Ended>>,
    /// The program is over and everything it had has been freed.
    reaped: AtomicBool,
    /// Whoever started the program has finished doing so: the lines about
    /// the start are in the log, and the window knows its program. The
    /// program's own code does not run before that.
    released: AtomicBool,
    /// What it writes, if somebody reads it.
    output: Option<Pipe>,
    /// Slot of the task that waits for the program's output or end, plus
    /// one.
    watcher: AtomicUsize,
    /// Slot of the task that started the program and has not let go of it,
    /// plus one.
    owner: AtomicUsize,
    /// The programs it has started and not let go of yet.
    children: Mutex<Vec<Child>>,
    /// The words that go with its last error, where the error has some:
    /// what is damaged on a volume, why a program could not be started.
    detail: SpinLock<FixedString<DETAIL_BYTES>>,
    /// Its current folder, a normalized absolute path: where the paths it
    /// passes are read from that do not begin at the root.
    folder: Mutex<String>,
    /// Its window, if its note asked for one.
    window: Option<Arc<Window>>,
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

    /// The window of the program, if it has one.
    pub(super) fn window(&self) -> Option<&Arc<Window>> {
        self.window.as_ref()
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

    /// The task of the program, once it runs.
    pub fn task(&self) -> Option<TaskId> {
        self.task.load(Ordering::Acquire).checked_sub(1).map(TaskId::from_index)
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

    fn wake(&self) {
        if let Some(task) = self.task() {
            task::wake(task);
        }
    }

    fn wake_watcher(&self) {
        if let Some(slot) = self.watcher.load(Ordering::Acquire).checked_sub(1) {
            task::wake(TaskId::from_index(slot));
        }
    }

    /// Asks for the program to be ended. It ends at its next step across
    /// the border to the kernel.
    pub fn kill(&self) {
        self.kill.store(true, Ordering::Release);
        // If it waits inside a system call, it has to look.
        self.wake();
    }

    /// Runs `f` with the memory of the program.
    fn with_memory<R>(&self, f: impl FnOnce(&mut Memory) -> Result<R, Error>) -> Result<R, Error> {
        match self.memory.lock().as_mut() {
            Some(memory) => f(memory),
            None => Err(Error::BadAddress),
        }
    }

    /// Reads what the program has written, waiting up to `timeout_ms` for
    /// something to come. `Ok(0)` if nothing came in time;
    /// [`Error::Ended`] once the program is over and everything was read;
    /// [`Error::Interrupted`] as soon as `stop` says so.
    fn read_output(&self, buffer: &mut [u8], timeout_ms: u64, stop: &dyn Fn() -> bool) -> Result<usize, Error> {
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
                self.wake();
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
    fn wait_ended(&self, timeout_ms: u64, stop: &dyn Fn() -> bool) -> Result<Ended, Error> {
        wait_for(self, timeout_ms, stop, || self.ended())
    }

    /// Waits until the program has ended and everything it had has been
    /// freed, for `timeout_ms` at most.
    fn wait_gone(&self, timeout_ms: u64, stop: &dyn Fn() -> bool) -> Result<Ended, Error> {
        wait_for(self, timeout_ms, stop, || self.is_gone().then(|| self.ended()).flatten())
    }
}

/// The hold that whoever started a program has on it: the way to read what
/// it writes, to wait for it and to end it. Letting go of it does not end
/// the program; what the program writes from then on is thrown away.
pub struct Child {
    process: Arc<Process>,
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
    fn process(&self) -> Arc<Process> {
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
            self.process.wake();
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

/// Why a program could not be started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartError {
    /// The file cannot be read.
    File(FsError),
    /// The path names a folder.
    Folder,
    /// The file is empty.
    Empty,
    /// The file is larger than an executable can be.
    TooLarge,
    /// The file is not an executable for DuffOS, or not for this version.
    NotAProgram(ExeError),
    /// There is no memory for it.
    Memory(UserMapError),
    /// There is no task for it.
    Task(TaskError),
    /// [`MAX_PROGRAMS`] programs run already.
    TooManyPrograms,
    /// What is passed to the program is too long.
    ArgumentsTooLong,
    /// The system is shutting down.
    ShuttingDown,
    /// User space did not start on this machine.
    Unavailable,
    /// Its note asks for a window of a size that is none.
    BadWindow,
    /// It could not be given the window its note asks for.
    Window(WindowError),
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartError::File(error) => write!(f, "{error}"),
            StartError::Folder => f.write_str("it is a folder"),
            StartError::Empty => f.write_str("it is not a DuffOS program: the file is empty"),
            StartError::TooLarge => write!(
                f,
                "it is not a DuffOS program: the file is larger than {} MiB",
                loader::MAX_FILE_BYTES >> 20
            ),
            // It is a DuffOS program, and one for another DuffOS than this.
            StartError::NotAProgram(error @ ExeError::WrongContract { .. }) => write!(f, "{error}"),
            StartError::NotAProgram(error) => write!(f, "it is not a DuffOS program: {error}"),
            StartError::Memory(error) => write!(f, "{error}"),
            StartError::Task(error) => write!(f, "{error}"),
            StartError::TooManyPrograms => write!(f, "{MAX_PROGRAMS} programs are running already; end one first"),
            StartError::ArgumentsTooLong => f.write_str("what is passed to it is too long"),
            StartError::ShuttingDown => f.write_str("the system is shutting down"),
            StartError::Unavailable => f.write_str("this system cannot run programs (see the log of its start)"),
            StartError::BadWindow => f.write_str("it is not a DuffOS program: its note asks for a window of no size"),
            StartError::Window(error) => write!(f, "{error}"),
        }
    }
}

impl StartError {
    /// The error as a system call reports it.
    pub fn to_abi(self) -> Error {
        match self {
            StartError::File(error) => syscall::file_error(error).0,
            StartError::Folder
            | StartError::Empty
            | StartError::TooLarge
            | StartError::NotAProgram(_)
            | StartError::BadWindow => Error::NotAProgram,
            StartError::Window(WindowError::NoMemory) => Error::NoMemory,
            StartError::Window(WindowError::ShuttingDown | WindowError::NotTheDesktop) => Error::NotAllowed,
            StartError::Window(_) => Error::TooManyWindows,
            StartError::Memory(_) => Error::NoMemory,
            StartError::Task(_) | StartError::TooManyPrograms => Error::TooManyPrograms,
            StartError::ArgumentsTooLong => Error::BadArgument,
            StartError::ShuttingDown | StartError::Unavailable => Error::NotAllowed,
        }
    }

    /// Whether the file is the trouble, and not the state of the system.
    fn is_about_the_file(self) -> bool {
        matches!(
            self,
            StartError::File(_)
                | StartError::Folder
                | StartError::Empty
                | StartError::TooLarge
                | StartError::NotAProgram(_)
                | StartError::BadWindow
        )
    }
}

/// The programs that run or have ended and are not cleaned up after yet.
static PROCESSES: Mutex<Vec<Arc<Process>>> = Mutex::new("programs-outside", Vec::new());
/// For each slot of the scheduler's table: the program whose task it holds.
static BY_TASK: SpinLock<[Option<Arc<Process>>; MAX_TASKS]> = SpinLock::new("program-of-task", [const { None }; MAX_TASKS]);
/// The number of the next program.
static NEXT_ID: AtomicU32 = AtomicU32::new(1);
/// Counts the programs that were started since boot, the ones of the
/// self-test not included.
static STARTED: AtomicUsize = AtomicUsize::new(0);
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
}

/// Why user space cannot start.
#[derive(Clone, Copy, Debug)]
pub enum InitError {
    /// The CPU does not make the segments of the programs usable.
    Segments,
    /// The address space has no room for the part of the programs.
    Layout(MapError),
}

impl fmt::Display for InitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InitError::Segments => f.write_str("the CPU does not accept the segments of the programs"),
            InitError::Layout(error) => {
                write!(f, "the part of the address space that is meant for programs is not free ({error})")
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
    })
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

/// Whether a normalized absolute path lies in the folder of the programs
/// that belong to the system.
fn is_system_path(path: &str) -> bool {
    let mut components = duffos_fs::path::components(path);
    SYSTEM_PROGRAMS
        .iter()
        .all(|folder| components.next().is_some_and(|name| name.eq_ignore_ascii_case(folder)))
        && components.next().is_some()
}

/// Starts the program in the file at `path`, a normalized absolute path.
/// `arguments` are texts, each ended by a zero byte. With `capture`, what
/// the program writes is kept for the caller to read. `folder`, a
/// normalized absolute path as well, is the folder the program starts in.
pub fn start(path: &str, arguments: &[u8], capture: bool, folder: &str) -> Result<Child, StartError> {
    let options = Options {
        capture,
        quiet: false,
        place: Place::default(),
    };
    let result = start_file(path, arguments, folder, options);
    match &result {
        Ok(_) => {}
        // The window of a program that has one at most was brought to the
        // front: nothing failed.
        Err(StartError::Window(WindowError::AlreadyOpen(_))) => {}
        // A file that is no program is no failure of the system.
        Err(error) if error.is_about_the_file() => log_warn!("Starting {path} — {error}"),
        Err(error) => log_fail!("Starting {path} — {error}"),
    }
    result
}

/// Starts the program in the file at `path` for the program manager, which
/// says where its window is to be and writes to the log itself if the
/// program does not start. Nobody holds the program: it runs until it ends
/// by itself or is ended. Returns the number of its window, if it has one.
pub fn start_placed(path: &str, arguments: &[u8], place: Place) -> Result<Option<u32>, StartError> {
    let options = Options {
        capture: false,
        quiet: false,
        place,
    };
    let child = start_file(path, arguments, duffos_fs::path::ROOT, options)?;
    Ok(child.process.window.as_ref().map(|window| window.id()))
}

/// Starts the program in the file at `path`. If the file is the trouble
/// (it cannot be read, or what is in it is no program) and the kernel
/// carries a copy of that program, the copy is started in its place.
fn start_file(path: &str, arguments: &[u8], folder: &str, options: Options) -> Result<Child, StartError> {
    let from_file = loader::read(path).and_then(|file| start_image(&file, path, arguments, folder, options));
    match (from_file, rescue::copy_of(path)) {
        (Err(error), Some(copy)) if error.is_about_the_file() => {
            log_warn!("Starting {path} — {error}; the copy of it that the kernel carries is started in its place");
            start_image(copy, path, arguments, folder, options)
        }
        (result, _) => result,
    }
}

/// How a program is started.
#[derive(Clone, Copy)]
struct Options {
    /// Keep what the program writes.
    capture: bool,
    /// Do not write its start and its end to the log.
    quiet: bool,
    /// Where its window is to be, if it has one.
    place: Place,
}

/// The first of the arguments a program is started with, if it has any.
fn first_argument(arguments: &[u8]) -> Option<&str> {
    let first = arguments.split(|&byte| byte == 0).next()?;
    core::str::from_utf8(first).ok().filter(|first| !first.is_empty())
}

/// Starts the program whose executable is in `file`.
fn start_image(file: &[u8], path: &str, arguments: &[u8], folder: &str, options: Options) -> Result<Child, StartError> {
    if STOPPING.load(Ordering::Acquire) {
        return Err(StartError::ShuttingDown);
    }
    if !OPEN.load(Ordering::Acquire) {
        return Err(StartError::Unavailable);
    }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let system = is_system_path(path);
    let loaded = loader::load(file, path, arguments, id, system, LIMIT_PAGES.load(Ordering::Acquire))?;
    // A program with a window gets it before it runs, so that what the user
    // does to the window in the meantime waits for the program.
    let window = match loaded.window {
        // The background of the screen, for the one program of the system
        // that draws the icons of the desktop.
        Some(spec) if spec.desktop => {
            Some(apps::open_backdrop(apps::Identity::new(path, &loaded.about)).map_err(StartError::Window)?)
        }
        Some(spec) => Some(
            apps::open_window(apps::Identity::new(path, &loaded.about), spec.size, spec.min_size, options.place)
                .map_err(StartError::Window)?,
        ),
        None => None,
    };
    let started = start_loaded(loaded, id, path, folder, options, window.clone());
    match (&started, &window) {
        (Ok(child), Some(window)) => apps::adopt(window, child.process(), first_argument(arguments)),
        (Err(_), Some(window)) => apps::forget(window),
        _ => {}
    }
    if let Ok(child) = &started {
        // Everything about the start has been said: the program may run.
        child.process.released.store(true, Ordering::Release);
    }
    started
}

/// Makes the record and the task of a program whose executable was loaded.
fn start_loaded(
    loaded: loader::Loaded,
    id: u32,
    path: &str,
    folder: &str,
    options: Options,
    window: Option<Arc<Window>>,
) -> Result<Child, StartError> {
    let system = is_system_path(path);
    let output = if options.capture {
        let mut data = VecDeque::new();
        data.try_reserve_exact(OUTPUT_BYTES)
            .map_err(|_| StartError::Memory(UserMapError::OutOfMemory))?;
        Some(Pipe {
            data: SpinLock::new("program-output", data),
            abandoned: AtomicBool::new(false),
        })
    } else {
        None
    };
    let root = loaded.space.root();
    let (image_pages, parts) = (loaded.space.pages(), loaded.parts);
    let process = Arc::new(Process {
        id,
        name: loaded.about.name,
        registry_id: loaded.about.id,
        system,
        quiet: options.quiet,
        task: AtomicUsize::new(0),
        memory: Mutex::new("program-memory", Some(Memory::new(loaded.space))),
        kill: AtomicBool::new(false),
        ended: SpinLock::new("program-end", None),
        reaped: AtomicBool::new(false),
        released: AtomicBool::new(false),
        output,
        watcher: AtomicUsize::new(0),
        owner: AtomicUsize::new(task::current().index() + 1),
        children: Mutex::new("program-children", Vec::new()),
        detail: SpinLock::new("program-error", FixedString::new()),
        folder: Mutex::new("program-folder", String::from(folder)),
        window,
    });

    {
        let mut processes = PROCESSES.lock();
        if processes.len() >= MAX_PROGRAMS {
            return Err(StartError::TooManyPrograms);
        }
        processes.push(process.clone());
    }
    let spawned = {
        let process = process.clone();
        task::spawn_program(&process.name.clone(), root, loaded.entry, move || attach(process))
    };
    if let Err(error) = spawned {
        PROCESSES.lock().retain(|other| other.id != id);
        return Err(StartError::Task(error));
    }
    if !options.quiet {
        STARTED.fetch_add(1, Ordering::Relaxed);
        log_ok!(
            "Started {} (program {id}, {path}{}; {} KiB in {parts} {} and a stack of {} KiB)",
            process.name,
            if system { ", a program of the system" } else { "" },
            (image_pages as u64 * PAGE_SIZE - STACK_BYTES) / 1024,
            if parts == 1 { "part" } else { "parts" },
            STACK_BYTES / 1024
        );
    }
    Ok(Child { process })
}

/// First thing the task of a program does, still in the kernel: it makes
/// itself known as the task of that program.
fn attach(process: Arc<Process>) {
    let slot = task::current().index();
    process.task.store(slot + 1, Ordering::Release);
    let previous = BY_TASK.lock()[slot].replace(process.clone());
    // Freed, if it is the last hold, with the lock released.
    drop(previous);
    // Whoever started the program writes its lines to the log first, so
    // that what the program says never comes before them. That takes a
    // moment at most.
    while !process.released.load(Ordering::Acquire) {
        task::yield_now();
    }
}

/// The program whose task is running, if it is one.
pub(super) fn current() -> Option<Arc<Process>> {
    BY_TASK.lock()[task::current().index()].clone()
}

/// Ends the program whose task is running. Called on the task's kernel
/// stack with nothing of the kernel's held: on the way out of a system call
/// or of an interrupt that came from ring 3.
fn finish(process: Arc<Process>, ended: Ended) -> ! {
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
    *process.ended.lock() = Some(ended);
    let own = BY_TASK.lock()[task::current().index()].take();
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
    let killed = BY_TASK.lock()[task::current().index()]
        .as_ref()
        .filter(|process| process.is_killed())
        .cloned();
    if let Some(process) = killed {
        finish(process, Ended::Killed);
    }
}

/// Describes what a program did that raised a CPU exception.
fn describe_fault(frame: &InterruptFrame, address: u64) -> Reason {
    let mut reason = Reason::new();
    let rip = frame.rip;
    match frame.vector {
        vector::PAGE_FAULT => {
            // Error code: bit 0 the page was there, bit 1 a write, bit 4
            // the fetch of an instruction.
            let present = frame.error_code & 1 != 0;
            let action = if frame.error_code & 1 << 4 != 0 {
                "run code at"
            } else if frame.error_code & 1 << 1 != 0 {
                "write to"
            } else {
                "read from"
            };
            let stack_bottom = STACK_TOP - STACK_BYTES;
            let place = if address < PAGE_SIZE {
                "which is a null pointer"
            } else if !(USER_BASE..USER_END).contains(&address) {
                "which is memory of the kernel"
            } else if (stack_bottom - 0x10_0000..stack_bottom).contains(&address) {
                "which lies below its stack: the stack is full"
            } else if !present {
                "which is memory it does not have"
            } else if frame.error_code & 1 << 4 != 0 {
                "which holds no code"
            } else {
                "which it may only read"
            };
            let _ = write!(reason, "it tried to {action} {address:#x}, {place} (page fault at instruction {rip:#x})");
        }
        0 => {
            let _ = write!(reason, "it divided by zero, or the result of a division did not fit (instruction at {rip:#x})");
        }
        6 => {
            let _ = write!(
                reason,
                "it ran an instruction that does not exist or that programs may not use (invalid opcode at {rip:#x})"
            );
        }
        7 | 16 | 19 => {
            let _ = write!(
                reason,
                "it used a floating-point or vector instruction, which programs may not (instruction at {rip:#x})"
            );
        }
        13 => {
            let _ = write!(
                reason,
                "it used an instruction or a part of the machine that is the kernel's alone (general protection fault at instruction {rip:#x})"
            );
        }
        other => {
            let _ = write!(reason, "{} at instruction {rip:#x}", interrupts::exception_name(other));
        }
    }
    reason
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
    let reason = describe_fault(frame, address);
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

/// What the Task Manager shows of a program.
pub struct ProgramInfo {
    pub id: u32,
    pub name: String,
    pub task: Option<TaskId>,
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
        .filter(|process| process.ended().is_none() && process.window.is_none())
        .map(|process| ProgramInfo {
            id: process.id,
            name: process.name.clone(),
            task: process.task(),
            ending: process.is_killed(),
            memory_bytes: process.memory_bytes(),
        })
        .collect()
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

/// Number of address spaces of programs that exist right now.
pub fn address_spaces() -> usize {
    paging::user_space_count()
}

/// Number of programs that were started since boot.
pub fn started() -> usize {
    STARTED.load(Ordering::Relaxed)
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

