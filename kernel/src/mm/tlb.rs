//! Which processor has which address space loaded, and how all of them are
//! made to forget a page that was taken away.
//!
//! A processor remembers the translations it has looked up and does not notice
//! when an entry of a page table changes ([`super::paging`]). The one that
//! changes the entry can make itself forget with a single instruction. The
//! others have to be asked, and to have answered, before the frame that was
//! there goes back to the allocator. [`flush_kernel`] and [`flush_space`] do
//! both, and come back when nobody remembers the pages any more. For many
//! pages that is not more work than for one, so pages are taken away in
//! batches.
//!
//! # Who is asked
//!
//! For a page of the kernel, which is mapped alike in every address space:
//! every processor that runs. For a page of a program: those that have its
//! address space loaded, and no others. For each address space there is the
//! set of them. A processor puts itself into the set before it loads the
//! tables, and takes itself out after it has loaded others. Whoever takes a
//! page away changes the entry first and looks at the set afterwards. However
//! the two fall together, either the processor is in the set by then, or it
//! loads the tables after the change; and loading them makes it forget
//! whatever it knew.
//!
//! # How
//!
//! There is one request at a time. It is written down with a bit for each
//! processor that has to answer, and an interrupt tells them to look
//! ([`FLUSH_VECTOR`]). Each does what is asked and clears its bit.
//!
//! A processor that waits for something with interrupts masked does not take
//! that interrupt, and what it waits for may be the very lock that the one who
//! asks is holding. So whatever waits like that looks for a request itself in
//! every round ([`serve`]). Even so nobody asks with a spin lock held: all who
//! want the lock would wait for all processors. Builds for tests make sure of
//! it.
//!
//! At boot, before the others are started, the first processor asks itself, with
//! the interrupt ([`self_test`]). One that starts later is asked from the moment
//! on in which it says so ([`start_answering`]), and until it halts
//! ([`stop_answering`]).

use core::fmt;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering, fence};

use super::memmap::PAGE_SIZE;
use super::paging::{self, MAX_USER_SPACES, MapError};
use super::stacks;
use crate::arch::apic;
use crate::arch::cpu::{self, IrqGuard};
use crate::arch::interrupts::{self, FLUSH_VECTOR, InterruptFrame};
use crate::arch::percpu;
use crate::sync::{self, SpinLock};
use crate::time::{Deadline, Patience};

/// Most pages a processor is made to forget one by one. For more of them it is
/// cheaper to have it forget everything.
pub(super) const MAX_SINGLE_FLUSHES: usize = 32;

/// How long the answers to a request may take. A processor answers as soon as
/// it has interrupts enabled, or waits for something.
const PATIENCE_MS: u64 = 10_000;

/// An address space of a program, as the processors see it.
struct Space {
    /// Physical address of the top-level table; zero if there is none in this
    /// slot.
    root: AtomicU64,
    /// A number that no other address space has had since the start.
    serial: AtomicU64,
    /// The processors that have it loaded, a bit for each.
    on: AtomicU64,
}

static SPACES: [Space; MAX_USER_SPACES] = [const {
    Space {
        root: AtomicU64::new(0),
        serial: AtomicU64::new(0),
        on: AtomicU64::new(0),
    }
}; MAX_USER_SPACES];

/// Names an address space of a program: its slot in the table above. Good for
/// as long as the address space exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpaceId(usize);

impl SpaceId {
    /// The number to keep in a field that holds zero for "none".
    pub fn to_number(self) -> usize {
        self.0 + 1
    }

    /// The other way round.
    pub fn from_number(number: usize) -> Option<Self> {
        number.checked_sub(1).map(Self)
    }

    /// A number that no other address space has had since the start, or will have:
    /// the slots are used again.
    pub fn serial(self) -> u64 {
        SPACES[self.0].serial.load(Ordering::Relaxed)
    }
}

/// The address space whose top-level table is at `root` can be loaded from here
/// on. `slot` is its place among those of all programs, which was free.
pub(super) fn register(slot: usize, root: u64) -> SpaceId {
    static LAST: AtomicU64 = AtomicU64::new(0);
    SPACES[slot].serial.store(LAST.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Relaxed);
    SPACES[slot].root.store(root, Ordering::Release);
    SpaceId(slot)
}

/// Nobody loads the address space any more, and [`leave`] was called for it.
/// Returns its slot.
pub(super) fn release(space: SpaceId) -> usize {
    let on = SPACES[space.0].on.load(Ordering::Acquire);
    assert!(on == 0, "an address space goes away while processors have it loaded ({on:#x})");
    SPACES[space.0].root.store(0, Ordering::Release);
    space.0
}

/// Loads an address space on this processor, or the kernel's own tables for
/// `None`, unless they are loaded already. Interrupts must be masked.
///
/// # Safety
///
/// The address space must exist until another one has been loaded.
pub unsafe fn enter(space: Option<SpaceId>) {
    let cpu = percpu::this();
    let own = 1 << percpu::index();
    let wanted = space.map_or(0, SpaceId::to_number);
    let loaded = cpu.space.load(Ordering::Relaxed);
    if loaded == wanted {
        return;
    }
    let root = match space {
        Some(space) => {
            // Has to be seen before this processor reads the first entry: an
            // atomic change of memory is over before anything after it.
            SPACES[space.0].on.fetch_or(own, Ordering::SeqCst);
            SPACES[space.0].root.load(Ordering::Acquire)
        }
        None => paging::kernel_root(),
    };
    // SAFETY: the table is the kernel's own or that of an address space that
    // exists, as the caller has made sure. All of them map the kernel alike,
    // this stack included.
    unsafe { cpu::write_cr3(root) };
    cpu.space.store(wanted, Ordering::Relaxed);
    if let Some(before) = SpaceId::from_number(loaded) {
        SPACES[before.0].on.fetch_and(!own, Ordering::Release);
    }
}

/// Something a processor is asked to do.
#[derive(Clone, Copy)]
struct Work {
    /// The address space it is about; `None` for the part of the kernel, which
    /// all of them have.
    space: Option<SpaceId>,
    /// The first page to forget.
    start: u64,
    /// How many to forget; zero for the wish that the processor leaves the
    /// address space, by loading the kernel's own tables.
    pages: usize,
}

impl Work {
    /// Does it on this processor. Interrupts must be masked.
    fn carry_out(self) {
        let loaded = SpaceId::from_number(percpu::this().space.load(Ordering::Relaxed));
        if self.space.is_some() && self.space != loaded {
            // It has loaded other tables since, and so has forgotten.
            return;
        }
        if self.pages == 0 {
            // SAFETY: the kernel's own tables are always there.
            unsafe { enter(None) };
        } else if self.pages > MAX_SINGLE_FLUSHES {
            // Loading the same tables again makes it forget everything. With
            // interrupts masked no task switch comes between the two, which
            // would bring back tables that may not exist any more.
            // SAFETY: the address space stays the one it is.
            unsafe { cpu::write_cr3(cpu::read_cr3()) };
        } else {
            for index in 0..self.pages as u64 {
                cpu::invalidate_page(self.start + index * PAGE_SIZE);
            }
        }
    }
}

/// The request that is out. The processors it is meant for read it without a
/// lock, one word after the other: whoever wrote it holds [`ASKING`] and
/// changes nothing before all of them have answered.
struct Request {
    space: AtomicUsize,
    start: AtomicU64,
    pages: AtomicUsize,
    /// The processors that have not answered yet, a bit for each.
    waiting: AtomicU64,
}

static REQUEST: Request = Request {
    space: AtomicUsize::new(0),
    start: AtomicU64::new(0),
    pages: AtomicUsize::new(0),
    waiting: AtomicU64::new(0),
};

/// Held by the one whose request is out.
static ASKING: SpinLock<()> = SpinLock::new("tlb-request", ());

/// How many times pages were taken away and had to be forgotten, and how many
/// pages that were, for the log.
static BATCHES: AtomicU64 = AtomicU64::new(0);
static PAGES: AtomicU64 = AtomicU64::new(0);

/// Writes a request down for the processors in the set `asked` and tells them.
/// The caller holds [`ASKING`].
fn post(work: Work, asked: u64) {
    REQUEST.space.store(work.space.map_or(0, SpaceId::to_number), Ordering::Relaxed);
    REQUEST.start.store(work.start, Ordering::Relaxed);
    REQUEST.pages.store(work.pages, Ordering::Relaxed);
    // The bits make the rest valid.
    REQUEST.waiting.store(asked, Ordering::Release);
    for number in (0..percpu::MAX_CPUS).filter(|number| asked & 1 << number != 0) {
        apic::send(percpu::of(number).apic_id.load(Ordering::Relaxed), FLUSH_VECTOR);
    }
}

/// Answers the request that is out, if it is meant for this processor and has
/// not been answered. For the interrupt, and for whatever waits with
/// interrupts masked. Interrupts must be masked.
pub fn serve() {
    let own = 1 << percpu::index();
    if REQUEST.waiting.load(Ordering::Acquire) & own == 0 {
        return;
    }
    Work {
        space: SpaceId::from_number(REQUEST.space.load(Ordering::Relaxed)),
        start: REQUEST.start.load(Ordering::Relaxed),
        pages: REQUEST.pages.load(Ordering::Relaxed),
    }
    .carry_out();
    REQUEST.waiting.fetch_and(!own, Ordering::Release);
}

/// Has every processor do its part of `work` that `concerned` names. Comes
/// back when all have.
fn ask(work: Work, concerned: impl Fn() -> u64) {
    if cfg!(feature = "test-mirror") {
        let _irq = IrqGuard::new();
        assert!(sync::spin_locks_held() == 0, "a page is taken away while a spin lock is held");
    }
    // The task stays on this processor until it is done.
    let _irq = IrqGuard::new();
    // The entries that were changed have to be seen by all before the look at
    // who has them loaded. A processor may otherwise do the look first.
    fence(Ordering::SeqCst);
    let own = 1 << percpu::index();
    let set = concerned();
    if set & own != 0 {
        work.carry_out();
    }
    if set & !own == 0 {
        return;
    }
    let _asking = ASKING.lock();
    // One of them may have halted meanwhile, and would never answer. It does that
    // with this lock held ([`stop_answering`]).
    let others = concerned() & !own;
    if others != 0 {
        post(work, others);
        let mut patience = Patience::of_ms(PATIENCE_MS);
        while REQUEST.waiting.load(Ordering::Acquire) != 0 {
            assert!(
                !patience.is_over(),
                "processors {:#x} do not answer the request to forget pages",
                REQUEST.waiting.load(Ordering::Relaxed)
            );
            cpu::pause();
        }
    }
}

/// This processor starts to answer requests, and forgets what it may remember
/// from before that. Interrupts must be masked, and stay so for no longer than
/// they are elsewhere.
pub fn start_answering() {
    percpu::set_running(percpu::index(), true);
    // Pages that were taken away before are gone from the tables by now. Those
    // that are taken away from here on are asked for.
    // SAFETY: the same tables again.
    unsafe { cpu::write_cr3(cpu::read_cr3()) };
}

/// This processor is about to halt for good: it answers what was asked of it, and
/// is asked nothing any more. It has the kernel's own tables afterwards. Interrupts
/// must be masked.
pub fn stop_answering() {
    // SAFETY: the kernel's own tables are always there.
    unsafe { enter(None) };
    // Whoever has a request out holds the lock, and while this processor waits for
    // it, it answers.
    let _asking = ASKING.lock();
    percpu::set_running(percpu::index(), false);
}

/// Makes every processor forget how the `pages` pages of the kernel from
/// `start` on were mapped. Their entries have been changed before.
pub fn flush_kernel(start: u64, pages: usize) {
    count(pages);
    ask(Work { space: None, start, pages }, percpu::running_set);
}

/// Makes every processor forget how the `pages` pages of a program from `start`
/// on were mapped in the address space `space`. Their entries have been
/// changed before.
pub fn flush_space(space: SpaceId, start: u64, pages: usize) {
    count(pages);
    ask(Work { space: Some(space), start, pages }, || SPACES[space.0].on.load(Ordering::Acquire));
}

/// Makes every processor forget all it knows of the address space `space`, in which the entries of `pages` pages
/// have been changed that need not lie next to each other.
pub fn forget_space(space: SpaceId, pages: usize) {
    count(pages);
    ask(Work { space: Some(space), start: 0, pages: usize::MAX }, || SPACES[space.0].on.load(Ordering::Acquire));
}

/// Makes every processor that has the address space loaded load the kernel's
/// own tables instead, because it is about to be freed. That the program's
/// task is over does not mean that nobody has it: a task of the kernel keeps
/// the address space it finds.
///
/// No task may run with it any more, or the next switch to that one would load
/// it again.
pub fn leave(space: SpaceId) {
    ask(Work { space: Some(space), start: 0, pages: 0 }, || SPACES[space.0].on.load(Ordering::Acquire));
}

fn count(pages: usize) {
    BATCHES.fetch_add(1, Ordering::Relaxed);
    PAGES.fetch_add(pages as u64, Ordering::Relaxed);
}

/// How many times pages were taken away and forgotten since the start, and how
/// many pages that were.
pub fn statistics() -> (u64, u64) {
    (BATCHES.load(Ordering::Relaxed), PAGES.load(Ordering::Relaxed))
}

/// Why [`self_test`] failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelfTestError {
    /// There is no memory for the pages to try it with.
    NoPages(MapError),
    /// The interrupt did not arrive, or its handler did not answer.
    NoAnswer,
    /// The processor answered, but went on with what it remembered.
    NotForgotten,
}

impl fmt::Display for SelfTestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SelfTestError::NoPages(error) => write!(f, "no pages to try it with: {error}"),
            SelfTestError::NoAnswer => f.write_str("the interrupt was not answered within a second"),
            SelfTestError::NotForgotten => f.write_str("a changed page still leads to where it led before"),
        }
    }
}

/// Makes the interrupt known with which processors ask each other to forget.
pub fn init() {
    interrupts::register_handler(FLUSH_VECTOR, on_flush);
}

fn on_flush(_frame: &mut InterruptFrame) {
    serve();
}

/// Has this processor ask itself, the way it would ask another one: exchanges
/// what is behind two pages that it remembers, sends the interrupt, and looks
/// at them again. Interrupts must be enabled.
pub fn self_test() -> Result<(), SelfTestError> {
    /// Time the answer gets.
    const ANSWER_MS: u64 = 1_000;

    // Two pages that belong to nobody else.
    let pages = stacks::allocate(2).map_err(SelfTestError::NoPages)?;
    let (first, second) = (pages.bottom as *mut u64, (pages.bottom + PAGE_SIZE) as *mut u64);
    // SAFETY: both pages were just mapped, for this function alone, and stay
    // so until they are freed below; one is behind each address at any time.
    let look = || unsafe { (first.read_volatile(), second.read_volatile()) };
    // SAFETY: as above.
    unsafe {
        first.write_volatile(1);
        second.write_volatile(2);
    }
    let before = look();
    paging::exchange_pages(pages.bottom, pages.bottom + PAGE_SIZE);
    {
        let _asking = ASKING.lock();
        post(Work { space: None, start: pages.bottom, pages: 2 }, 1 << percpu::index());
    }
    // From here on the interrupt can arrive.
    let deadline = Deadline::after_ms(ANSWER_MS);
    while REQUEST.waiting.load(Ordering::Acquire) != 0 && !deadline.expired() {
        cpu::pause();
    }
    let answered = REQUEST.waiting.swap(0, Ordering::AcqRel) == 0;
    let after = look();
    pages.free();
    if !answered {
        return Err(SelfTestError::NoAnswer);
    }
    if (before, after) != ((1, 2), (2, 1)) {
        return Err(SelfTestError::NotForgotten);
    }
    Ok(())
}
