//! The record of a program: what it owns, how it came to its end, and what it
//! has written.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use duffos_abi::Error;
use duffos_abi::layout::STACK_BYTES;
use duffos_exe::Places;
use duffos_kcore::futex::Waiters;
use duffos_kcore::stackplaces::StackPlaces;
use duffos_kcore::tasks::TaskSet;
use duffos_kcore::threads::{MOST_THREADS, Threads};

use super::fault::{Fault, InFile};
use super::files::Handles;
use super::library::{self, Library, LibraryName};
use super::picking::Picking;
use super::telling::Account;
use super::thread::{Detail, FIRST, Thread};
use super::windows::Windows;
use super::{current_thread, ending, level, reap};
use crate::mm::cushion;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::user::{Access, AddressSpace};
use crate::rights::standing::Standing;
use crate::sync::{Mutex, MutexGuard, SpinLock, WaitList};
use crate::task::{self, TaskId};
use crate::time;

/// What a program has written and nobody has read yet is kept up to this
/// size; a program that writes more waits for its reader.
pub(super) const OUTPUT_BYTES: usize = 16 * 1024;
/// How long a wait inside the kernel goes on before it looks again whether
/// it is still wanted.
pub(super) const WAIT_STEP_MS: u64 = 20;
/// How far below the stack of the first thread an address may lie for the program to have
/// run into it by using more stack than there is.
const STACK_EDGE: u64 = 0x10_0000;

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
    /// The threads that wait for room.
    pub(super) writers: WaitList,
    /// Nobody is going to read any more, or the program is over: what is written is thrown away.
    pub(super) abandoned: AtomicBool,
}

impl Pipe {
    /// Nothing more goes in. Either whoever has read it does not any more, or the program is over whose output
    /// it is. Others can have been given that as theirs and write on; its reader would never come to the end.
    pub(super) fn abandon(&self) {
        self.abandoned.store(true, Ordering::Release);
        // If somebody waits for room in the pipe, he need not.
        self.writers.wake_all_soon();
    }

    /// Whether whoever writes would not have to wait.
    pub(super) fn has_room(&self) -> bool {
        self.abandoned.load(Ordering::Acquire) || self.data.lock().len() < OUTPUT_BYTES
    }
}

/// The memory of a program: its address space, the list of what it has
/// asked for while it ran, and the stacks of its threads.
pub(super) struct Memory {
    pub space: AddressSpace,
    /// Where its image is, if that is another place at each start.
    moved_to: Option<Range<u64>>,
    /// The lowest address of the stack of the first thread. The stacks of the others are
    /// below it, and below those ends the region for memory on request.
    first_stack: u64,
    stacks: StackPlaces,
    /// Next address in the region for memory on request that was never
    /// handed out.
    next: u64,
    /// Blocks that were handed out: address and pages.
    blocks: Vec<(u64, usize)>,
    /// Blocks that came back, in the order of their addresses, with
    /// neighbours joined.
    free: Vec<(u64, usize)>,
    /// The libraries that the program has opened.
    libraries: Vec<Library>,
    /// The pages of the pipes that it has made and that are still there. They are the kernel's, and
    /// count as the program's.
    pipes: Arc<AtomicUsize>,
    /// How many pages were taken from the program because the memory of the computer ran out. It
    /// is ending, and gets none any more. `None` as long as that has not happened.
    pub(super) given_up: Option<usize>,
}

impl Memory {
    /// The memory of a program that was just loaded, with its parts at `places`, and its image
    /// at `moved_to` if it was free to be anywhere.
    pub(super) fn new(space: AddressSpace, places: Places, moved_to: Option<Range<u64>>) -> Self {
        let first_stack = places.stack_top - STACK_BYTES;
        Self {
            space,
            moved_to,
            first_stack,
            stacks: StackPlaces::new(first_stack),
            next: places.heap,
            blocks: Vec::new(),
            free: Vec::new(),
            libraries: Vec::new(),
            pipes: Arc::default(),
            given_up: None,
        }
    }

    /// How many pages `bytes` are, if the program may have as many more.
    fn pages_for(&self, bytes: u64) -> Result<usize, Error> {
        let pages = usize::try_from(bytes.div_ceil(PAGE_SIZE)).map_err(|_| Error::NoMemory)?;
        if self.given_up.is_some() {
            return Err(Error::NoMemory);
        }
        if pages <= self.space.limit_pages().saturating_sub(self.used_pages()) { Ok(pages) } else { Err(Error::NoMemory) }
    }

    /// How many pages the program has of those that it may have.
    pub(super) fn used_pages(&self) -> usize {
        self.space.pages() + self.pipes.load(Ordering::Relaxed)
    }

    /// Counts a pipe of so many pages that the program makes, if it may have as much more. Whoever
    /// clears the pipe away takes them off the number that this returns.
    pub(super) fn count_pipe(&mut self, pages: usize) -> Result<Arc<AtomicUsize>, Error> {
        self.pages_for(pages as u64 * PAGE_SIZE)?;
        self.pipes.fetch_add(pages, Ordering::Relaxed);
        Ok(self.pipes.clone())
    }

    /// Makes a stack of `bytes`, whole pages, for the thread `thread`. Returns the first address
    /// above it.
    pub(super) fn map_stack(&mut self, thread: u32, bytes: u64) -> Result<u64, Error> {
        let pages = self.pages_for(bytes)?;
        let stack = self.stacks.take(thread, bytes).ok_or(Error::NoMemory)?;
        if self.space.map_range(stack.start, pages, Access::DATA).is_err() {
            self.stacks.give_back(thread);
            return Err(Error::NoMemory);
        }
        Ok(stack.end)
    }

    /// Takes the stack away that [`Self::map_stack`] made for the thread `thread`, if it did.
    pub(super) fn unmap_stack(&mut self, thread: u32) {
        if let Some(stack) = self.stacks.give_back(thread) {
            self.space.unmap_range(stack.start, ((stack.end - stack.start) / PAGE_SIZE) as usize);
        }
    }

    /// The thread whose stack is full, if somebody has wanted something at `address` where the
    /// program has no memory.
    pub(super) fn whose_stack_is_full(&self, address: u64) -> Option<u32> {
        if (self.first_stack - STACK_EDGE..self.first_stack).contains(&address) {
            return Some(FIRST);
        }
        self.stacks.who_is_full(address)
    }

    /// Which address `address` is in the file of the program or of one of its libraries, if it is in
    /// an image that is at another place at each start.
    pub(super) fn in_the_file(&self, address: u64) -> Option<InFile> {
        let of = |image: &Range<u64>, library| image.contains(&address).then(|| InFile { address: address - image.start, library });
        let of_library = |library: &Library| of(library.image(), Some(library.name()));
        self.moved_to.as_ref().and_then(|image| of(image, None)).or_else(|| self.libraries.iter().find_map(of_library))
    }

    /// The library of this name, if the program has opened it.
    pub(super) fn library(&self, name: LibraryName) -> Option<&Library> {
        self.libraries.iter().find(|library| library.name() == name)
    }

    /// Puts a library into the memory of the program, where `load` says, which gets a place that is free.
    /// If it fails, nothing of it stays.
    pub(super) fn add_library(
        &mut self,
        bytes: u64,
        load: impl FnOnce(&mut AddressSpace, Range<u64>) -> Result<Library, Error>,
    ) -> Result<&Library, Error> {
        if self.given_up.is_some() {
            return Err(Error::NoMemory);
        }
        if self.libraries.len() >= library::MOST {
            return Err(Error::TooManyOpen);
        }
        self.libraries.try_reserve(1).map_err(|_| Error::NoMemory)?;
        let is_free = |range: &Range<u64>| {
            self.libraries.iter().map(Library::image).all(|other| other.end <= range.start || range.end <= other.start)
        };
        let place = library::place(bytes, is_free);
        let library = load(&mut self.space, place)?;
        self.libraries.push(library);
        self.libraries.last().ok_or(Error::NoMemory)
    }

    /// Hands out `bytes` of new memory, filled with zeros.
    pub(super) fn map(&mut self, bytes: u64) -> Result<u64, Error> {
        if bytes == 0 {
            return Err(Error::BadArgument);
        }
        let pages = self.pages_for(bytes)?;
        self.blocks.try_reserve(1).map_err(|_| Error::NoMemory)?;
        // Room for all blocks to come back, this one as well: when they do, it is too late to say
        // that there is no memory for the list.
        self.free.try_reserve(self.blocks.len() + 1).map_err(|_| Error::NoMemory)?;
        // A block that came back and is large enough, or new addresses.
        let reused = self.free.iter().position(|&(_, size)| size >= pages);
        let address = match reused {
            Some(index) => self.free[index].0,
            None => self.next,
        };
        let end = address + pages as u64 * PAGE_SIZE;
        if end > self.first_stack - StackPlaces::ALL_BYTES {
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

    /// The program is ending, and its memory is needed: takes all the blocks away that it has
    /// asked for. What it was loaded into and its stacks stay until its threads are over.
    pub(super) fn give_up(&mut self) {
        let before = self.space.own_frames();
        for (address, pages) in core::mem::take(&mut self.blocks) {
            self.space.unmap_range(address, pages);
        }
        *self.given_up.get_or_insert(0) += before - self.space.own_frames();
    }
}

/// The programs that a program has started and not let go of yet.
#[derive(Default)]
pub(super) struct Children {
    pub(super) held: Vec<Child>,
    /// How many more its threads are about to start.
    pub(super) starting: usize,
}

/// A program that runs, or one that has ended and is still remembered by
/// whoever started it.
pub struct Process {
    /// The number of the program. No other program had it since boot.
    pub(super) id: u32,
    /// The path of its file, as it is shown.
    pub(super) file: String,
    /// The name the program gives itself, or that of its file.
    pub(super) name: String,
    /// The id the program gives itself, which names its branch of the
    /// registry; empty if it gives none.
    pub(super) registry_id: String,
    /// It is one of the system's own programs, and does what the user wants: nothing holds it
    /// ([`Standing::is_free`]).
    pub(super) system: bool,
    /// What it may do otherwise, and whose answer that is.
    pub(super) standing: Arc<Standing>,
    /// The number of the administrator who has allowed it to change what is not the user's
    /// alone, plus one; zero as long as nobody has. It holds until the program ends.
    pub(super) allowed_by: AtomicU32,
    /// It shows the panel in which the user chooses a file for this other program.
    pub(super) picks_for: Option<Picking>,
    /// Its start and its end are not written to the log.
    pub(super) quiet: bool,
    /// How much was written there about it, and about the others that it is counted with.
    pub(super) account: Arc<Account>,
    /// It draws the background of the screen.
    pub(super) backdrop: bool,
    /// Its threads, and how it ends once one of them has done something that ends it. Taken
    /// before the lock of the scheduler, never the other way round.
    pub(super) threads: SpinLock<Threads<Ended>>,
    /// Its threads that wait until others change a number in its memory.
    pub(super) waiters: SpinLock<Waiters<MOST_THREADS>>,
    /// How long those of its threads have had a processor whose tasks have been freed.
    pub(super) spent: Arc<AtomicU64>,
    /// It shares no code with others, and neither do the libraries that it opens.
    pub(super) is_alone: bool,
    /// `None` once the memory has been freed.
    pub(super) memory: Mutex<Option<Memory>>,
    /// How many of its pages would come back if the program ended, for whoever cannot wait for the
    /// lock ([`Self::pages_to_come_back`]). Written with the lock held.
    pub(super) pages: AtomicUsize,
    /// How many of its pages are on the disk, for the same reason.
    pub(super) away: AtomicUsize,
    /// How many pages are counted for it, those on the disk included, for the same reason.
    pub(super) counted: AtomicUsize,
    /// Whoever has the lock waits for the task that moves pages to the disk, which passes the program by
    /// as long as this is set. Written with the lock held.
    pub(super) is_waiting_for_room: AtomicBool,
    /// How urgent it is, as the user has said, or whoever has started it: a
    /// [`Level`](task::Level). What each thread has said stands with the threads.
    pub(super) level: AtomicU8,
    /// Somebody wants the program ended.
    pub(super) kill: AtomicBool,
    /// That was the system, because the memory of the computer ran out.
    pub(super) for_memory: AtomicBool,
    pub(super) ended: SpinLock<Option<Ended>>,
    /// The program is over and everything it had has been freed.
    pub(super) reaped: AtomicBool,
    /// Whoever started the program has finished doing so: the lines about
    /// the start are in the log, and the window knows its program. The
    /// program's own code does not run before that.
    pub(super) released: AtomicBool,
    /// What it writes, if somebody reads it.
    pub(super) output: Option<Pipe>,
    /// What it writes goes to the one that started it, or where that one has said: it is part of what
    /// that one does.
    pub(super) is_read: bool,
    /// The environment that it was started with: variables, each ended by a zero byte.
    pub(super) environment: Option<Arc<Vec<u8>>>,
    /// The tasks that wait for the program's output or end.
    pub(super) watchers: WaitList,
    /// The programs it has started and not let go of yet.
    pub(super) children: Mutex<Children>,
    /// What it has open, by the numbers it knows it by.
    pub(super) handles: Mutex<Handles>,
    /// Its current folder, a normalized absolute path: where the paths it
    /// passes are read from that do not begin at the root.
    pub(super) folder: Mutex<String>,
    /// Whose turn it is to have the kernel keep something long; see
    /// [`Process::turn_at_long_data`].
    pub(super) long_data: Mutex<()>,
    /// Its windows, if it has any.
    pub(super) windows: Windows,
    /// How many disks there had been when it last asked which there are, or when it
    /// began: it cannot mean one that has come since by the number of a disk.
    pub(super) disks_known: AtomicU64,
}

// Nobody asks whether there is memory for it, so it has to be one of the small things for which
// there always is. In front of it lie the two counts of its [`Arc`].
const _: () = assert!(size_of::<Process>() + 2 * size_of::<usize>() <= cushion::MOST_BYTES);

impl Process {
    /// The number of the program.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The memory the program has, in bytes: what it was loaded into and what it has asked for since,
    /// also what of it is on the disk. What it has together with others is counted for one of them
    /// only. Zero once it has been given back.
    ///
    /// Whoever asks may have the list of the programs in his hands, for which the desktop is waiting.
    /// So nobody waits here for the disk that a page of the program comes from: then it is what it was
    /// a moment ago.
    pub fn memory_bytes(&self) -> u64 {
        if let Some(memory) = self.memory.try_lock() {
            match memory.as_ref() {
                Some(memory) => self.note_memory(memory),
                None => return 0,
            }
        }
        self.counted.load(Ordering::Relaxed) as u64 * PAGE_SIZE
    }

    /// Writes down how much memory the program has, for those who do not wait for the lock.
    pub(super) fn note_memory(&self, memory: &Memory) {
        self.pages.store(memory.space.frames_to_come_back(), Ordering::Relaxed);
        self.away.store(memory.space.pages_on_the_disk(), Ordering::Relaxed);
        let pipes = memory.pipes.load(Ordering::Relaxed);
        self.counted.store(memory.space.counted_pages() + pipes, Ordering::Relaxed);
    }

    /// The program has been told which disks there are, of the first `known` that there were
    /// since the start. Another thread of it may have been told of more by now.
    pub(super) fn note_disks(&self, known: u64) {
        self.disks_known.fetch_max(known, Ordering::Relaxed);
    }

    /// Whether it may do what only the programs of the system may.
    pub fn is_system(&self) -> bool {
        self.system
    }

    /// What stands behind it when it wants something.
    pub fn standing(&self) -> &Standing {
        &self.standing
    }

    /// The administrator who has said that the program may change what is not the user's
    /// alone, if one has ([`crate::rights::elevate`]). Whether he is still one is not known here.
    pub fn allowed_by(&self) -> Option<u16> {
        self.allowed_by.load(Ordering::Acquire).checked_sub(1).map(|number| number as u16)
    }

    /// From now on the program may, because the administrator with this number says so.
    pub fn allow(&self, administrator: u16) {
        self.allowed_by.store(u32::from(administrator) + 1, Ordering::Release);
    }

    /// The program needs that no more, and gives it back.
    pub fn allow_no_more(&self) {
        self.allowed_by.store(0, Ordering::Release);
    }

    /// The path of its file, as it is shown.
    pub fn file(&self) -> &str {
        &self.file
    }

    /// The name the program gives itself, or that of its file.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The number of its main window, if it has one.
    pub fn window_id(&self) -> Option<u32> {
        self.windows.main().map(|window| window.id())
    }

    /// Whether the program is over and everything it had has been freed.
    pub fn is_gone(&self) -> bool {
        self.reaped.load(Ordering::Acquire)
    }

    /// The id that names the program's own branch of the registry. It is
    /// the program's own word: whether it is really its own [`Standing::has_own_id`]
    /// says.
    pub fn registry_id(&self) -> &str {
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

    /// The tasks of its threads, but for those that are over.
    fn tasks(&self) -> TaskSet {
        self.threads.lock().running().fold(TaskSet::EMPTY, |set, (slot, _)| set.with(slot))
    }

    /// How the program came to its end, if it has.
    pub fn ended(&self) -> Option<Ended> {
        *self.ended.lock()
    }

    /// The thread of the program that is running, if it is one of this one.
    fn calling(&self) -> Option<Arc<Thread>> {
        current_thread().filter(|thread| thread.process.id == self.id)
    }

    /// Keeps the words that go with the error that the calling thread of the program is about to
    /// be told of. Each has its own: what one of them is told is not what another one asked.
    pub fn set_detail(&self, words: fmt::Arguments<'_>) {
        if let Some(thread) = self.calling() {
            thread.set_detail(words);
        }
    }

    /// The words that go with the last error the calling thread was told of.
    pub(super) fn detail(&self) -> Detail {
        self.calling().map_or(Detail::new(), |thread| thread.detail())
    }

    /// Whether somebody wants the program ended.
    pub fn is_killed(&self) -> bool {
        self.kill.load(Ordering::Acquire)
    }

    /// Waits until no other thread of the program has the kernel keep something long for it: what
    /// goes into a file, or the file of a program that is started. That is many megabytes. If
    /// each thread could ask for as much at the same time, one program would get all the memory
    /// of the computer that way.
    ///
    /// The turn lasts as long as the answer is kept. It comes before every other lock, and is
    /// refused to a program that has been ended meanwhile.
    pub(super) fn turn_at_long_data(&self) -> Result<MutexGuard<'_, ()>, Error> {
        let turn = self.long_data.lock();
        if self.is_killed() { Err(Error::Interrupted) } else { Ok(turn) }
    }

    /// Wakes all threads of the program.
    pub(super) fn wake(&self) {
        task::wake_all(self.tasks());
    }

    /// Asks for the program to be ended. Each of its threads ends at its next step across
    /// the border to the kernel, and the program with the last of them.
    pub fn kill(&self) {
        self.kill.store(true, Ordering::SeqCst);
        // They are not to wait in line for that.
        level::follow(self);
        let tasks = self.tasks();
        // Those that wait inside a system call have to look, and those that compute on another
        // processor need not do so until the next tick.
        task::wake_all(tasks);
        task::interrupt(tasks);
    }

    /// One of its threads has done something that ends the program. Returns whether that is
    /// how it ends: something else can have been faster.
    pub(super) fn end(&self, ended: Ended) -> bool {
        let (is_first, is_alone) = {
            let mut threads = self.threads.lock();
            (threads.end(ended), threads.is_alone())
        };
        if is_first && !is_alone {
            self.kill();
        }
        is_first
    }

    /// Runs `f` with the memory of the program. If `f` wanted a page that is on the disk and does not come
    /// back, that is the end of the program.
    pub(super) fn with_memory<R>(&self, f: impl FnOnce(&mut Memory) -> Result<R, Error>) -> Result<R, Error> {
        let mut guard = self.memory.lock();
        let memory = guard.as_mut().ok_or(Error::BadAddress)?;
        let result = f(memory);
        self.note_memory(memory);
        let lost = memory.space.take_lost();
        drop(guard);
        match lost {
            Some(lost) => {
                ending::lose(self, lost);
                Err(Error::Interrupted)
            }
            None => result,
        }
    }

    /// How many pages would come back if the program ended now, for the memory keeper, which waits for
    /// nobody. That becomes another number without the program, when somebody else starts or
    /// ends who has the same code. So it is counted anew, unless somebody is working on the memory:
    /// then it is what it was the last time.
    pub(super) fn pages_to_come_back(&self) -> usize {
        if let Some(memory) = self.memory.try_lock() {
            match memory.as_ref() {
                Some(memory) => self.note_memory(memory),
                None => {
                    self.pages.store(0, Ordering::Relaxed);
                    self.away.store(0, Ordering::Relaxed);
                }
            }
        }
        self.pages.load(Ordering::Relaxed)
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
        let read = wait_for(&self.watchers, timeout_ms, stop, || {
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
                // There is room again, if the program waits for it. Neither side makes
                // room for the other: with a change of the tasks after each line, both
                // would do little else.
                pipe.writers.wake_all_soon();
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
        wait_for(&self.watchers, timeout_ms, stop, || self.ended())
    }

    /// Waits until the program has ended and everything it had has been
    /// freed, for `timeout_ms` at most.
    pub(super) fn wait_gone(&self, timeout_ms: u64, stop: &dyn Fn() -> bool) -> Result<Ended, Error> {
        wait_for(&self.watchers, timeout_ms, stop, || self.is_gone().then(|| self.ended()).flatten())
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
            pipe.abandon();
        }
    }
}

/// Waits until `ready` has something to return, for `timeout_ms` at most
/// ([`duffos_abi::FOREVER`]: without a limit), or until `stop` says that
/// the wait is no longer wanted. The calling task is one of those in `list`
/// meanwhile, who are woken when it may be so.
pub(super) fn wait_for<T>(
    list: &WaitList,
    timeout_ms: u64,
    stop: &dyn Fn() -> bool,
    mut ready: impl FnMut() -> Option<T>,
) -> Result<T, Error> {
    let started = time::ticks();
    let ticks = timeout_ms.div_ceil(time::MS_PER_TICK);
    let result = loop {
        list.enter();
        // The kernel's own task is the one that cleans up after programs;
        // while it waits for one itself, nobody else would.
        if task::current() == TaskId::KERNEL {
            reap();
        }
        if let Some(result) = ready() {
            break Ok(result);
        }
        if stop() {
            break Err(Error::Interrupted);
        }
        let waited = time::ticks().saturating_sub(started);
        if timeout_ms != duffos_abi::FOREVER && waited >= ticks {
            break Err(Error::TimedOut);
        }
        let left = if timeout_ms == duffos_abi::FOREVER { u64::MAX } else { time::ms_of(ticks - waited) };
        task::wait_timeout(left.min(WAIT_STEP_MS));
    };
    list.leave();
    result
}
