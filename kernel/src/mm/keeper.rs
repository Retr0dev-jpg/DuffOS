//! The memory keeper: a task of the kernel that makes room when memory runs out.
//!
//! Programs are refused memory long before there is none ([`super::user`]): the last part of it is
//! kept back for the kernel, which cannot say no to itself as easily. The keeper sees to it that
//! this part is there. It does three things, in this order:
//!
//! * It takes the pages away from large pieces that could not lose them in the place where they
//!   were given back ([`super::large`]).
//! * It fills the cushion for small requests ([`super::cushion`]).
//! * If the kernel has eaten half of what is kept back for it, a program has to go
//!   (`user/shortage.rs`), and then the next one, until there is enough again.
//!
//! The timer looks ten times a second whether there is something to do. And whoever wants
//! memory and finds none wakes the keeper and waits for it, if it can ([`Request`]).
//!
//! Before it comes to that, memory of programs is moved to the disk where there is a partition for it
//! ([`super::swap`]). Another task does that, because a disk may take long. It is always a little behind: the
//! kernel can take some megabytes in a moment, and to write as many takes much longer. So before a
//! program goes the keeper waits for what is on its way to the disk, and for what can go there
//! ([`wait_for_the_disk`]).
//!
//! # Nobody is waited for who may be waiting for the keeper
//!
//! A task that waits for memory has whatever locks it has. If the keeper wanted one of
//! them, both would wait until the first of them gives up, and that one stops the system. So the
//! keeper waits for no mutex, but for the one on the memory of a program that is to go, and for
//! that only a moment: if it does not get it, another program goes. It looks at the
//! programs without the list of them, which has a mutex. It wants no memory itself except for
//! the line in the log, and for that there is a part of the cushion that nobody else gets.
//!
//! The task that moves memory to the disk needs the disk, and whoever has that may be waiting for the keeper.
//! So the keeper waits for that task only as long as enough is left for the kernel to go on with, and no longer
//! than a moment once anybody waits for the keeper himself.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use duffos_kcore::memory;

use super::aside::SetAside;
use super::memmap::PAGE_SIZE;
use super::{cushion, large, phys, swap, user as programs};
use crate::arch::cpu::{self, IrqGuard};
use crate::klog::log_warn;
use crate::sync;
use crate::task::{self, Level, TaskError, TaskId};
use crate::time::{self, Deadline};
use crate::user::shortage;
use crate::user::swapping::{self, PassedBy};
use crate::util::Mib;

/// How long somebody who finds no memory waits for some, before it is taken for sure that
/// there is none.
const PATIENCE_MS: u64 = 5_000;
/// Time between two looks of the timer.
const LOOK_MS: u64 = 100;
/// The most programs that are ended before those who wait are told to look again.
const MOST_AT_ONCE: usize = 8;
/// How long that may take.
const ROUND_MS: u64 = 4_000;
/// How long the keeper waits for the memory of a program that somebody is working on.
const LOCK_MS: u64 = 500;
/// How long it waits for a program to be over that has given its memory already, before another
/// one goes: what it was loaded into and its stacks come back only then.
const OVER_MS: u64 = 300;

/// How long it waits until enough memory of programs is on the disk, before one of them goes. That is longer
/// than a driver waits for its disk: by then the disk has answered, or it is not used any more.
const DISK_MS: u64 = 12_000;
/// The same as soon as somebody waits for the keeper, whose own patience is [`PATIENCE_MS`].
const DISK_MS_FOR_OTHERS: u64 = 1_000;

/// The number of the keeper's task plus one; zero while there is none.
static KEEPER: AtomicUsize = AtomicUsize::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
/// How often somebody has asked for room.
static ASKED: AtomicU64 = AtomicU64::new(0);
/// How many of those have an answer.
static ANSWERED: AtomicU64 = AtomicU64::new(0);
/// How many programs were ended because memory ran out.
static ENDED: AtomicU32 = AtomicU32::new(0);

fn keeper() -> Option<TaskId> {
    KEEPER.load(Ordering::Acquire).checked_sub(1).map(TaskId::from_index)
}

/// Whether the calling task is the keeper.
pub fn is_running_here() -> bool {
    keeper() == Some(task::current())
}

/// A program is ended for that without the keeper: a page of it is on the disk, and there is no memory
/// for it.
pub fn note_ended() {
    ENDED.fetch_add(1, Ordering::Relaxed);
}

/// How many programs were ended because memory ran out.
pub fn programs_ended() -> u32 {
    ENDED.load(Ordering::Relaxed)
}

/// Starts the keeper. Returns below how many bytes that are left it ends a program.
pub fn start() -> Result<u64, TaskError> {
    let id = task::spawn_at("memory", Level::System, run)?;
    KEEPER.store(id.index() + 1, Ordering::Release);
    Ok(programs::kept_back() as u64 / 2 * PAGE_SIZE)
}

/// Stops the keeper. From now on nobody waits for memory. Returns `false` if it is still busy after
/// `timeout_ms`, and `None` if there is none.
pub fn stop(timeout_ms: u64) -> Option<bool> {
    let id = keeper()?;
    STOP.store(true, Ordering::Release);
    task::wake(id);
    let is_over = task::join(id, timeout_ms);
    KEEPER.store(0, Ordering::Release);
    Some(is_over)
}

fn run() {
    while !STOP.load(Ordering::Acquire) {
        // Whoever asks from here on is answered in the next round: what was looked at in
        // this one may have been different then.
        let asked = ASKED.load(Ordering::Acquire);
        make_enough_room();
        ANSWERED.store(asked, Ordering::Release);
        if ASKED.load(Ordering::Acquire) == asked {
            task::wait();
        }
    }
    // Nobody waits any longer for somebody who is not there.
    ANSWERED.store(u64::MAX, Ordering::Release);
}

/// How many pages the kernel can still have: the free ones, and those of the cushion.
pub(super) fn pages_left() -> usize {
    phys::frame_counts().0 + cushion::free_bytes() / PAGE_SIZE as usize
}

/// Whether the kernel has eaten so much of what is kept back for it that a program has to go,
/// or would have with `pages` more.
pub fn is_short_after(pages: usize) -> bool {
    memory::is_short(pages_left().saturating_sub(pages) as u64, programs::kept_back() as u64)
}

/// Sets `pages` pages aside for the calling task, which is about to take them in one piece. `None` if a program might
/// have to go for it, now or while the task has them.
pub fn set_aside(pages: usize) -> Option<SetAside> {
    let least = memory::least_beside_a_large_piece(programs::kept_back() as u64) as usize;
    // However much somebody wants: what there will not be nobody else has to leave free, not even for a moment.
    if pages_left() < pages.saturating_add(least) {
        return None;
    }
    let aside = SetAside::new(pages);
    aside.promise(least, pages_left).then_some(aside)
}

/// Called by the timer of the first processor, with the number of ticks since the start.
pub fn on_tick(now: u64) {
    /// The next tick that is for looking.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let Some(id) = keeper() else {
        return;
    };
    if now < NEXT.load(Ordering::Relaxed) {
        return;
    }
    NEXT.store(now + LOOK_MS.div_ceil(time::MS_PER_TICK), Ordering::Relaxed);
    if large::is_any_waiting() || cushion::is_low() || is_short_after(0) {
        task::wake_soon(id);
    }
}

/// One round of the keeper.
fn make_enough_room() {
    large::unmap_waiting();
    fill_the_cushion();
    if is_short_after(0) {
        end_programs();
        fill_the_cushion();
    }
}

/// Fills the cushion, with half of what is left at the most: the heap and the page tables want
/// something too.
fn fill_the_cushion() {
    if cushion::is_low() {
        cushion::fill(phys::frame_counts().0 / 2);
    }
}

/// Ends one program after the other until there is enough memory, or until there is none that
/// could go.
fn end_programs() {
    let round = Deadline::after_ms(ROUND_MS);
    let mut tried = [0u32; MOST_AT_ONCE];
    for count in 0..MOST_AT_ONCE {
        // What a program has that is over already is on its way.
        wait_while(shortage::is_any_ended);
        // Also after one has gone: with it have gone its places on the disk, where others have room now.
        wait_for_the_disk();
        if !is_short_after(0) || count != 0 && round.expired() {
            return;
        }
        let Some(program) = shortage::next_to_go(&tried[..count]) else {
            return;
        };
        tried[count] = program.id();
        let (left, has) = (pages_left() as u64 * PAGE_SIZE, program.bytes());
        // One that is ending already needs no second word.
        if program.end() {
            note_ended();
            program.tells(|| {
                log_warn!(
                    "Memory — {} are left; ending {} (program {}), which has {}",
                    Mib(left),
                    program.name(),
                    program.id(),
                    Mib(has)
                );
            });
        }
        program.take_memory(LOCK_MS);
        wait_while(|| !program.is_gone());
    }
}

/// Waits as long as there is a hope that memory of programs which goes to the disk is what is missing. To end one of
/// them takes all it has, and a shortage that is over after a few writes is no reason for that.
///
/// The hope is over if so little is left that nobody can wait, if nothing goes any more (there is no swap, its
/// disk is full or broken, or the programs have only what they need to go on), or if it
/// takes too long.
fn wait_for_the_disk() {
    let mut until = Deadline::after_ms(DISK_MS);
    let mut disk = swap::Waiting::new();
    let mut is_awaited = false;
    while is_short_after(0) && !STOP.load(Ordering::Acquire) {
        let (left, kept_back) = (pages_left(), programs::kept_back() as u64);
        if !is_awaited && ANSWERED.load(Ordering::Acquire) < ASKED.load(Ordering::Acquire) {
            is_awaited = true;
            until = Deadline::after_ms(DISK_MS_FOR_OTHERS);
        }
        // What programs exchange among their own pages is no memory for others, but the few that are being written
        // at this moment are free in a moment, whoever writes them.
        let is_enough_on_its_way = !memory::is_short((left + swap::on_their_way()) as u64, kept_back);
        let is_any_hope = disk.goes_on(DISK_MS) || is_enough_on_its_way;
        if !is_any_hope || !memory::can_wait(left as u64, kept_back) || until.expired() {
            return;
        }
        task::sleep_ms(time::MS_PER_TICK);
        large::unmap_waiting();
        fill_the_cushion();
    }
}

/// Waits a moment for what comes back without the keeper, as long as `more` says that there is
/// something, and as long as it is needed.
fn wait_while(more: impl Fn() -> bool) {
    let until = Deadline::after_ms(OVER_MS);
    while is_short_after(0) && more() && !until.expired() {
        task::sleep_ms(time::MS_PER_TICK);
        large::unmap_waiting();
    }
}

/// Whether the caller can wait for somebody who makes room. An interrupt handler cannot, nor whoever
/// holds a spin lock, nor the keeper.
pub(super) fn can_wait() -> bool {
    if !cpu::interrupts_enabled() || !task::can_wait() || is_running_here() {
        return false;
    }
    let _irq = IrqGuard::new();
    sync::spin_locks_held() == 0
}

/// A request for memory that could not be met at once.
pub(super) struct Request {
    is_small: bool,
    /// It is for a page that a program was given once ([`super::swap`]). Whoever wants it holds the
    /// memory of the program, and that may be the one that has to go: then nobody needs the page any
    /// more.
    is_for_a_program: bool,
    /// The tick at which the hope is over; none before the first wait.
    until: Option<u64>,
}

impl Request {
    /// A small one ([`cushion::MOST_BYTES`]) is one that whoever has made it cannot do without. A
    /// larger one is refused sooner: whoever has made it can live with that.
    pub(super) fn new(is_small: bool) -> Self {
        Self { is_small, is_for_a_program: false, until: None }
    }

    /// One for a page of the calling program that has to come back from the disk.
    pub(super) fn for_a_program() -> Self {
        Self { is_small: true, is_for_a_program: true, until: None }
    }

    /// There is no memory for the request: has the keeper make room, and waits for that. Returns
    /// whether it is worth looking again.
    pub(super) fn wait_for_room(&mut self) -> bool {
        let Some(keeper) = keeper() else {
            return false;
        };
        if !can_wait() {
            return false;
        }
        let now = time::ticks();
        let is_first = self.until.is_none();
        let until = *self.until.get_or_insert(now + PATIENCE_MS.div_ceil(time::MS_PER_TICK));
        // Something large does not fit in, even though there is memory: that is no reason for the
        // keeper to do anything.
        let is_worth_it = self.is_small || is_first && (large::is_any_waiting() || is_short_after(0));
        if !is_worth_it || now >= until {
            return false;
        }
        // The keeper may wait for the task that moves memory to the disk, and that one is not to wait for the
        // memory of this program.
        let _passed_by = if self.is_for_a_program { PassedBy::if_mine() } else { None };
        let ticket = ASKED.fetch_add(1, Ordering::AcqRel) + 1;
        task::wake(keeper);
        while ANSWERED.load(Ordering::Acquire) < ticket {
            if self.is_for_a_program && swapping::is_ending_here() {
                return false;
            }
            let now = time::ticks();
            if now >= until {
                break;
            }
            // The caller may be about to wait for something else, and the wake-up for that may
            // come just now. It is not used up here.
            task::hold(now + 1);
        }
        true
    }
}
