//! Threads: several things that a program does at the same time.
//!
//! ```ignore
//! let sum = thread::spawn("adding up", move || numbers.iter().sum::<u64>())?;
//! // ... something else meanwhile ...
//! println!("{}", sum.join());
//! ```
//!
//! They run on all the processors there are, share the memory of the program and everything
//! it has, and get along with the means of [`crate::sync`]. A program has 32 of them at most,
//! the one it begins with among them, and there are so many for all programs together that
//! [`spawn`] can be refused: whoever wants to be fast does without the threads it does not
//! get.
//!
//! The program is over when its beginning comes back from `main`, whatever the others are
//! doing; and when any of them panics or does what it may not do. None can be ended from
//! outside: one that is to stop has to look whether it is.
//!
//! For work on something that comes from outside, and may be made to do harm, there is
//! [`Builder::spawn_alone`]: a thread whose panic is its own end and not that of the program.
//!
//! A window belongs to the thread that has opened it; the compiler sees to it. The others tell
//! that one what there is to show: through a [`channel`](crate::sync::channel) for instance, and
//! that something is there with `Window::poster`, because a thread that waits for what happens to
//! a window does not wait for a channel.
//!
//! The registers `fs` and `gs` are not the program's: the first one says for each thread where
//! it finds what [`current`] knows.

use alloc::boxed::Box;
use alloc::sync::Arc;
use core::arch::asm;
use core::fmt;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

pub use duffos_abi::thread::{LEAST_STACK_BYTES, MAX_STACK_BYTES, MAX_THREADS, USUAL_STACK_BYTES};
use duffos_abi::{Error, FOREVER, ThreadSpec, call, thread as contract};
pub use duffos_kcore::sched::Level;

use crate::sync::Mutex;
use crate::{sys, system};

/// The number of the thread that a program begins with.
pub(crate) const FIRST: u32 = 1;

/// Which thread this is, as [`current`] says it.
#[derive(Clone, Debug)]
pub struct Thread {
    number: u32,
    name: Option<Arc<str>>,
}

impl Thread {
    /// Its number, which no other thread of the program ever has. The one that the program
    /// begins with has the number 1.
    pub fn number(&self) -> u32 {
        self.number
    }

    /// The name it was given. The one that the program begins with has none.
    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or("")
    }

    /// Says how urgent it is, beside the other threads of all programs. Returns what it was.
    /// More than [`Level::Normal`] is for programs of the system, [`Error::NotAllowed`] for
    /// any other; and [`Error::NotFound`] if the thread is over.
    pub fn set_level(&self, level: Level) -> Result<Level, Error> {
        level_of(self.number, level)
    }
}

/// Changes the level of the thread with this number, zero for the one that makes the call.
pub(crate) fn level_of(number: u32, level: Level) -> Result<Level, Error> {
    let before = sys::ask_plain(call::THREAD_LEVEL, [number.into(), level as u64, 0, 0, 0, 0])?;
    Level::from_number(before).ok_or(Error::BadValue)
}

/// What a thread has for itself. FS points at it, so that each finds its own.
#[repr(C)]
struct Block {
    /// Where the block is: what is read through FS can only be read, not named.
    own: AtomicPtr<Block>,
    number: AtomicU32,
    name: Option<Arc<str>>,
    /// For a thread that ends alone.
    alone: Option<Alone>,
}

/// What a thread has that ends without the program when it panics.
struct Alone {
    /// So many bytes of the memory that the program may use are not for this thread.
    leaves: u64,
    /// It has panicked already.
    is_ending: AtomicBool,
    last_words: Box<dyn Fn() + Send + Sync>,
}

impl Block {
    const fn new(name: Option<Arc<str>>, alone: Option<Alone>) -> Self {
        Self {
            own: AtomicPtr::new(ptr::null_mut()),
            number: AtomicU32::new(FIRST),
            name,
            alone,
        }
    }
}

/// That of the thread the program begins with. It is put to use with the first [`spawn`]: until
/// then there is nobody else, and a program without threads does nothing for them.
static FIRST_BLOCK: Block = Block::new(None, None);
/// Whether FS points at a block, for every thread.
static HAS_BLOCKS: AtomicBool = AtomicBool::new(false);

/// Hands the block of the calling thread to `look`; `None` while there is only the first one.
fn with_block<T>(look: impl FnOnce(&Block) -> T) -> Option<T> {
    if !HAS_BLOCKS.load(Ordering::Acquire) {
        return None;
    }
    let own: *const Block;
    // SAFETY: FS points at a block, which begins with its own address. Nothing else is read.
    unsafe { asm!("mov {}, fs:[0]", out(reg) own, options(nostack, preserves_flags, readonly)) };
    // SAFETY: the block stays until its thread, which is this one, has come to its end.
    Some(look(unsafe { &*own }))
}

/// Which thread this is.
pub fn current() -> Thread {
    let of_block = |block: &Block| Thread {
        number: block.number.load(Ordering::Relaxed),
        name: block.name.clone(),
    };
    with_block(of_block).unwrap_or(Thread { number: FIRST, name: None })
}

/// The number of this thread. Asks nobody for memory, so whoever has none left can say it.
#[cfg(any(target_os = "none", all(feature = "float", target_env = "musl")))]
pub(crate) fn number() -> u32 {
    with_block(|block| block.number.load(Ordering::Relaxed)).unwrap_or(FIRST)
}

/// How many bytes of the memory that the program may use this thread leaves to the others;
/// nothing if it is not one that ends alone ([`Builder::spawn_alone`]). Whoever hands out
/// memory asks this, so nothing here asks for any.
pub fn leaves() -> Option<u64> {
    with_block(|block| block.alone.as_ref().map(|alone| alone.leaves)).flatten()
}

/// Ends this thread where it is, with its last words, if it is one that ends alone: what a
/// panic comes to. What the thread had stays where it is, and is lost. It comes back in every
/// other thread, and if this one is ending already: then its last words have gone wrong.
pub fn end_alone() {
    let ends = with_block(|block| match &block.alone {
        Some(alone) if !alone.is_ending.swap(true, Ordering::Relaxed) => {
            (alone.last_words)();
            true
        }
        _ => false,
    });
    if ends == Some(true) {
        exit()
    }
}

/// Leaves the thread for good.
fn exit() -> ! {
    loop {
        // The system takes the stack away, once nobody is on it any more.
        let _ = sys::ask_plain(call::THREAD_EXIT, [0; 6]);
    }
}

/// How many threads can run at the same time: the processors that the system uses. For
/// deciding how many pieces to cut some work into.
pub fn available() -> usize {
    system::processors().1.max(1)
}

/// What a thread leaves for whoever waits for it.
type Place<T> = Arc<Mutex<Option<T>>>;

/// What a thread is given to begin with.
struct Start {
    block: Block,
    work: Option<Box<dyn FnOnce() + Send>>,
}

/// Starts a thread that does `work`. The name is for people: it stands in what is said about
/// the thread when something goes wrong. [`Builder`] can say more about it.
///
/// [`Error::TooManyThreads`] if the program or the system has as many as it can, and
/// [`Error::NoMemory`] if there is none for its stack.
pub fn spawn<T: Send + 'static>(name: &str, work: impl FnOnce() -> T + Send + 'static) -> Result<JoinHandle<T>, Error> {
    Builder::new(name).spawn(work)
}

/// How a thread is to be.
#[derive(Clone, Copy, Debug)]
pub struct Builder<'a> {
    name: &'a str,
    stack_bytes: u64,
    level: Option<Level>,
}

impl<'a> Builder<'a> {
    /// One with this name, a stack of [`USUAL_STACK_BYTES`] and the level of the thread that
    /// starts it.
    pub const fn new(name: &'a str) -> Self {
        Self {
            name,
            stack_bytes: USUAL_STACK_BYTES,
            level: None,
        }
    }

    /// How large its stack is: [`LEAST_STACK_BYTES`] to [`MAX_STACK_BYTES`]. All of it counts as
    /// memory of the program as long as the thread is there.
    pub const fn stack_bytes(mut self, bytes: u64) -> Self {
        self.stack_bytes = bytes;
        self
    }

    /// How urgent it is, see [`Thread::set_level`].
    pub const fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }

    /// Starts it.
    pub fn spawn<T: Send + 'static>(self, work: impl FnOnce() -> T + Send + 'static) -> Result<JoinHandle<T>, Error> {
        let place = Place::default();
        let its_place = place.clone();
        let work = move || {
            let result = work();
            *its_place.lock() = Some(result);
        };
        let thread = self.start(Box::new(work), None)?;
        Ok(JoinHandle { thread, place, is_waited_for: false })
    }

    /// Starts a thread that ends without the program if it panics: for work on a file that
    /// is damaged, or made to do harm, with code that was written by others. A few bytes in it
    /// can ask for more memory than any computer has, and that is a panic.
    ///
    /// * Nobody waits for the thread. If it panics it calls `last_words`, which are to tell
    ///   the others: they may not ask for memory, wait for a lock or panic.
    /// * It gets no memory as soon as less than `leaves` bytes are left of what the program may
    ///   have. So there is something for the others at any moment.
    /// * What it had when it panicked is never given back. Whoever starts another thread
    ///   after that looks at [`crate::mem::info`] first.
    /// * It has to see to it that it holds no lock of [`crate::sync`] while it does what
    ///   can panic, asking for memory among it: a lock would stay taken for ever.
    ///
    /// Doing what a program may not do, or using up the stack, still ends the program.
    pub fn spawn_alone(
        self,
        leaves: usize,
        work: impl FnOnce() + Send + 'static,
        last_words: impl Fn() + Send + Sync + 'static,
    ) -> Result<(), Error> {
        let alone = Alone {
            leaves: leaves as u64,
            is_ending: AtomicBool::new(false),
            last_words: Box::new(last_words),
        };
        let thread = self.start(Box::new(work), Some(alone))?;
        let _ = sys::ask_plain(call::THREAD_DETACH, [thread.number.into(), 0, 0, 0, 0, 0]);
        Ok(())
    }

    fn start(self, work: Box<dyn FnOnce() + Send>, alone: Option<Alone>) -> Result<Thread, Error> {
        give_the_first_one_a_block()?;
        let name: Arc<str> = self.name.into();
        let start = Box::into_raw(Box::new(Start {
            block: Block::new(Some(name.clone()), alone),
            work: Some(work),
        }));
        // SAFETY: the box was just taken apart, and nobody else has the address.
        let block = unsafe { &raw mut (*start).block };
        // SAFETY: as above.
        unsafe { (*block).own.store(block, Ordering::Relaxed) };
        let spec = ThreadSpec {
            entry: run as extern "sysv64" fn(*mut Start, u64) -> ! as usize as u64,
            argument: start as u64,
            stack_bytes: self.stack_bytes,
            base: block as u64,
            name: name.as_ptr() as u64,
            name_len: name.len() as u32,
            level: self.level.map_or(0, |level| level as u32),
            flags: if self.level.is_some() { contract::WITH_LEVEL } else { 0 },
            reserved: 0,
        };
        // SAFETY: the kernel reads the record and the name, which are there until the call comes
        // back. The thread begins in `run` with what that one expects, on a stack of its own.
        let number = unsafe { sys::ask(call::THREAD_START, [(&raw const spec) as u64, size_of::<ThreadSpec>() as u64, 0, 0, 0, 0]) };
        match number {
            Ok(number) => Ok(Thread { number: number as u32, name: Some(name) }),
            Err(error) => {
                // SAFETY: there is no thread that it would be for.
                drop(unsafe { Box::from_raw(start) });
                Err(error)
            }
        }
    }
}

/// Before there is a second thread, the first one gets what each has for itself.
fn give_the_first_one_a_block() -> Result<(), Error> {
    if !HAS_BLOCKS.load(Ordering::Acquire) {
        // Only the first thread can be here: it has started no other one yet.
        let block = ptr::from_ref(&FIRST_BLOCK).cast_mut();
        FIRST_BLOCK.own.store(block, Ordering::Relaxed);
        sys::ask_plain(call::THREAD_BASE, [block as u64, 0, 0, 0, 0, 0])?;
        HAS_BLOCKS.store(true, Ordering::Release);
    }
    Ok(())
}

/// Where a thread begins, and where it ends.
extern "sysv64" fn run(start: *mut Start, number: u64) -> ! {
    // SAFETY: `spawn` has made it for this thread and does not touch it any more.
    let work = unsafe {
        (*start).block.number.store(number as u32, Ordering::Relaxed);
        (*start).work.take()
    };
    if let Some(work) = work {
        work();
    }
    // SAFETY: made by `Box::into_raw`. The block goes with it: nothing of the program runs in
    // this thread from here on that would ask who it is.
    drop(unsafe { Box::from_raw(start) });
    exit()
}

/// A thread that was started: whoever has this can wait for what it comes to. If it is
/// dropped the thread goes on, and nobody asks.
pub struct JoinHandle<T> {
    thread: Thread,
    place: Place<T>,
    is_waited_for: bool,
}

impl<T> JoinHandle<T> {
    /// Which thread it is.
    pub fn thread(&self) -> &Thread {
        &self.thread
    }

    /// Whether it has done its work, so that [`JoinHandle::join`] does not have to wait.
    pub fn is_finished(&self) -> bool {
        self.place.lock().is_some()
    }

    /// Waits until the thread is over, and hands out what its work has come to. A thread that
    /// waits for itself panics.
    pub fn join(mut self) -> T {
        // The system lets go of the thread with the answer. It refuses it only to a thread that
        // asks about itself: this is the only one that may ask about another one.
        self.is_waited_for = true;
        let _ = sys::ask_plain(call::THREAD_JOIN, [self.thread.number.into(), FOREVER, 0, 0, 0, 0]);
        let result = self.place.lock().take();
        result.expect("a thread cannot wait for itself")
    }
}

impl<T> Drop for JoinHandle<T> {
    fn drop(&mut self) {
        if !self.is_waited_for {
            let _ = sys::ask_plain(call::THREAD_DETACH, [self.thread.number.into(), 0, 0, 0, 0, 0]);
        }
    }
}

impl<T> fmt::Debug for JoinHandle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("JoinHandle").field(&self.thread).finish()
    }
}
