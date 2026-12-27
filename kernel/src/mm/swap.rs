//! Memory of programs that is moved to the disk (swap), so that more of them run than fit into memory.
//!
//! What can go is data that a program has for itself and has not used for a while. It goes to a
//! partition of its own (`duffos_fs::swap`), and comes back when the program wants it. What is done to
//! the tables of a program on the way is in `user/moving.rs`; here is the partition, which places on it
//! are free, and the task that moves pages out before anybody has to wait for that.
//!
//! # Encrypted, always
//!
//! What a program has in memory was never meant for a disk: passwords, a letter that nobody has saved. So
//! nothing gets there that somebody could read. The key is made of random numbers when the system
//! starts, is kept nowhere but in the cipher, and is gone when the computer is switched off, and what is on
//! the partition is noise from then on. There is no way without that.
//!
//! # Who moves what
//!
//! * The task `swap`: when less than a half more is free than programs have to leave free, it goes round over
//!   the programs until twice as much is ([`Marks`]). The timer looks ten times a second.
//!   The program in which the user works is only asked when the others have nothing that could go.
//!   As long as that goes on programs leave a little more free than otherwise: the kernel waits for
//!   nobody when it wants something large.
//! * Whoever wants memory for a program and finds none: pages of that program itself, whose lock
//!   it has. If there are none that could go, it waits for the task, as long as that gets anywhere
//!   ([`Waiting`]).
//! * Whoever wants many frames at once, for a window or for the file of a program, waits for the task
//!   as well. The others leave them free until he has them ([`super::aside`]), and make do with exchanging
//!   pages of their own.
//! * Whoever wants a page that is on the disk brings it back, with those that were moved together with
//!   it. It needs a frame for that. If there is no free place on the disk to exchange it for one of the
//!   program's pages, nothing could go on. So some places are only given to those who are about to make
//!   others free ([`Wish::Exchange`]).
//!
//! # Who waits for whom
//!
//! Whoever moves a page has the memory of its program (`program-memory`), and then takes the
//! partition (`swap`), and with that the disk. Nobody goes the other way: a driver of a disk wants no
//! memory of a program. Which places are free has a lock of its own that is held for a
//! moment (`swap-slots`), so whoever gives memory back does not wait for a disk.
//!
//! The task waits for the memory of a program for a moment only, and then goes to the next: somebody
//! may have it who waits for the task. And the kernel never waits for the task: a disk that takes long, or
//! does not answer any more, must not be what the last bit of memory depends on. The memory keeper
//! ([`super::keeper`]) does before it ends a program, as long as that is not yet at stake.
//!
//! # If the disk fails
//!
//! What could not be written is still in memory, and stays there. Nothing more is moved out then, since
//! a disk that has lost one page will lose others. What is out there comes back as long as it can be
//! read. If it cannot, the program that it belongs to ends, and nobody else, and the place on the disk
//! is used by nobody any more.

use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use duffos_crypt::{Encrypted, UNIT, UNITS_AT_ONCE};
use duffos_fs::block::{BlockError, Partition};
use duffos_kcore::swap::{LOST, Marks, Patience, SlotMap};

use super::memmap::PAGE_SIZE;
use super::{aside, keeper, phys, user as programs};
use crate::drivers::disk::{DiskRef, InUse};
use crate::klog::log_warn;
use crate::random;
use crate::room;
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, Level, TaskError, TaskId};
use crate::time;
use crate::user::swapping::{self, PassedBy};

/// The most pages that go or come in one request.
pub(super) const MOST_AT_ONCE: usize = UNITS_AT_ONCE;
const _: () = assert!(UNIT == PAGE_SIZE as usize);

/// Places that only [`Wish::Exchange`] gets.
const KEPT_SLOTS: u64 = 256;
/// Time between two looks of the timer.
const LOOK_MS: u64 = 100;
/// Time until the next look if no program had anything that could go.
const REST_MS: u64 = 1_000;
/// How long somebody who wants memory waits for the task without a single page going out for it. A disk that has
/// stopped to save power takes seconds until it answers, and that is no reason to refuse memory for which there is
/// room on it. So this is longer than a driver waits for its disk. If nothing could go, the task says so at once.
const PATIENCE_MS: u64 = 12_000;
/// How many rounds over the programs may go by without a page that could go. In the first the marks of
/// the pages that were used are taken away.
const ROUNDS: usize = 2;

/// The partition.
struct Device {
    /// The first page is the header of the partition, which is not encrypted and not part of this.
    pages: Encrypted<Partition<DiskRef>>,
    _in_use: InUse,
}

static DEVICE: Mutex<Option<Device>> = Mutex::new("swap", None);
static SLOTS: SpinLock<Option<SlotMap<Vec<u64>>>> = SpinLock::new("swap-slots", None);
/// Pages can be moved out.
static IS_ON: AtomicBool = AtomicBool::new(false);
/// How many pages there is room for; zero without swap.
static ROOM: AtomicU64 = AtomicU64::new(0);
/// The registry said at the start that there is to be none.
static IS_OFF: AtomicBool = AtomicBool::new(false);
/// How many pages went out and came back since the start.
static MOVED_OUT: AtomicU64 = AtomicU64::new(0);
static MOVED_IN: AtomicU64 = AtomicU64::new(0);
/// How many of those that went out were moved by the task, for others than the program they belong to.
static MOVED_FOR_OTHERS: AtomicU64 = AtomicU64::new(0);
/// How many pages are being written at this moment. Their frames are free as soon as the disk has them.
static ON_THEIR_WAY: AtomicUsize = AtomicUsize::new(0);
/// How many places the disk does not give back what was there from. Nobody gets them any more.
static GIVEN_UP: AtomicU64 = AtomicU64::new(0);
/// How often the task has found no page that could go.
static FRUITLESS: AtomicU64 = AtomicU64::new(0);

/// The number of the task plus one; zero while there is none.
static TASK: AtomicUsize = AtomicUsize::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
/// The tick from which on the timer looks again.
static NEXT_LOOK: AtomicU64 = AtomicU64::new(0);
/// The task has found nothing that could go, and rests until this tick.
static RESTS_UNTIL: AtomicU64 = AtomicU64::new(0);

/// Why there is no swap although there is a partition for it.
#[derive(Clone, Copy, Debug)]
pub enum StartError {
    /// Nothing that nobody can guess has been collected yet, so there cannot be a key.
    NoKey,
    /// There is no memory to keep the books about it.
    NoMemory,
    /// The partition cannot be used.
    Device(BlockError),
    /// The task that moves pages cannot run.
    Task(TaskError),
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartError::NoKey => f.write_str("there are not enough random numbers yet to make a key of"),
            StartError::NoMemory => f.write_str("there is not enough memory to keep the books about it"),
            StartError::Device(error) => error.fmt(f),
            StartError::Task(error) => error.fmt(f),
        }
    }
}

/// Keeps in mind that there is to be none: whoever has turned it off has to be able to turn it on again.
pub fn leave_off() {
    IS_OFF.store(true, Ordering::Relaxed);
}

/// Begins to use `partition`, behind whose header there is room for `pages` pages. `in_use` keeps others away
/// from it.
pub fn start(partition: Partition<DiskRef>, pages: u64, in_use: InUse) -> Result<(), StartError> {
    if !random::wait_until_ready(0, &|| false) {
        return Err(StartError::NoKey);
    }
    let words = usize::try_from(SlotMap::<Vec<u64>>::words_for(pages)).map_err(|_| StartError::NoMemory)?;
    let mut map = room::list(words).map_err(|_| StartError::NoMemory)?;
    map.resize(words, 0);
    let mut key = [0; 64];
    random::fill(&mut key);
    let bytes = PAGE_SIZE..(pages + 1) * PAGE_SIZE;
    let opened = Encrypted::open(partition, &key, bytes);
    forget(&mut key);
    let pages_on_disk = opened.map_err(StartError::Device)?;
    let map = SlotMap::new(map, pages);
    ROOM.store(map.slots(), Ordering::Release);
    *SLOTS.lock() = Some(map);
    *DEVICE.lock() = Some(Device { pages: pages_on_disk, _in_use: in_use });
    let id = task::spawn_at("swap", Level::System, run).map_err(|error| {
        ROOM.store(0, Ordering::Release);
        *SLOTS.lock() = None;
        *DEVICE.lock() = None;
        StartError::Task(error)
    })?;
    TASK.store(id.index() + 1, Ordering::Release);
    IS_ON.store(true, Ordering::Release);
    Ok(())
}

/// Wipes a key from memory. The compiler must not leave that out because nobody reads it any more.
fn forget(key: &mut [u8; 64]) {
    for byte in key {
        // SAFETY: a byte that is borrowed.
        unsafe { (byte as *mut u8).write_volatile(0) };
    }
}

/// How the end of it went.
pub enum Stopped {
    /// There was none.
    None,
    /// Somebody is still busy with the partition.
    Busy,
    /// It is over.
    Over(State),
}

/// Ends the task and lets go of the partition. No program runs any more. What one that did not end may
/// have there does not come back.
pub fn stop(timeout_ms: u64) -> Stopped {
    let Some(id) = swapper() else {
        return Stopped::None;
    };
    IS_ON.store(false, Ordering::Release);
    STOP.store(true, Ordering::Release);
    task::wake(id);
    let is_over = task::join(id, timeout_ms);
    TASK.store(0, Ordering::Release);
    let state = state();
    match DEVICE.lock_timeout(timeout_ms) {
        // With it go the cipher and the memory in which pages were encrypted, both wiped.
        Some(mut device) if is_over => drop(device.take()),
        _ => return Stopped::Busy,
    }
    ROOM.store(0, Ordering::Release);
    Stopped::Over(state)
}

/// How things stand, in bytes.
#[derive(Clone, Copy, Default)]
pub struct State {
    /// Nobody has looked for a partition, because the registry says that there is to be no swap.
    pub is_off: bool,
    /// All that there is room for; zero without swap.
    pub bytes: u64,
    pub free: u64,
    /// What went out and came back since the start.
    pub moved_out: u64,
    pub moved_in: u64,
    /// How many pages of programs are there.
    pub pages: u64,
}

pub fn state() -> State {
    let bytes = |pages: u64| pages * PAGE_SIZE;
    let (all, free) = SLOTS.lock().as_ref().map_or((0, 0), |slots| (slots.slots(), slots.free_slots()));
    State {
        is_off: IS_OFF.load(Ordering::Relaxed),
        bytes: bytes(ROOM.load(Ordering::Acquire)),
        free: bytes(free),
        moved_out: bytes(MOVED_OUT.load(Ordering::Relaxed)),
        moved_in: bytes(MOVED_IN.load(Ordering::Relaxed)),
        pages: (all - free).saturating_sub(GIVEN_UP.load(Ordering::Relaxed)),
    }
}

// --- The pages on the disk -------------------------------------------------

/// What places on the disk are wanted for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// There is to be more memory.
    Room,
    /// So many pages are about to come back, and to make as many places free.
    Exchange,
}

/// Whether pages can be moved out at all.
pub(super) fn is_on() -> bool {
    IS_ON.load(Ordering::Acquire)
}

/// Whether pages could be moved out if there were room for them on the disk. Whoever gives back places there makes
/// room in memory, too.
pub fn is_full() -> bool {
    is_on() && !has_slots(Wish::Room)
}

/// How many pages are being written at this moment.
pub(super) fn on_their_way() -> usize {
    ON_THEIR_WAY.load(Ordering::Acquire)
}

/// So many pages are on their way to the disk, as long as this is there.
pub(super) struct Leaving(usize);

impl Leaving {
    pub(super) fn new(pages: usize) -> Self {
        ON_THEIR_WAY.fetch_add(pages, Ordering::AcqRel);
        Self(pages)
    }
}

impl Drop for Leaving {
    fn drop(&mut self) {
        ON_THEIR_WAY.fetch_sub(self.0, Ordering::AcqRel);
    }
}

/// How many places are free for that.
fn slots_for(wish: Wish, slots: &SlotMap<Vec<u64>>) -> u64 {
    let kept = if wish == Wish::Room { KEPT_SLOTS.min(slots.slots() / 2) } else { 0 };
    slots.free_slots().saturating_sub(kept)
}

/// Whether pages can be moved out for that at this moment.
pub(super) fn has_slots(wish: Wish) -> bool {
    is_on() && SLOTS.lock().as_ref().is_some_and(|slots| slots_for(wish, slots) != 0)
}

/// Takes places for `wanted` pages that lie next to each other: the number of the first, and how many
/// there are.
pub(super) fn take_slots(wanted: usize, wish: Wish) -> Option<(u64, usize)> {
    let mut slots = SLOTS.lock();
    let slots = slots.as_mut()?;
    let most = usize::try_from(slots_for(wish, slots)).unwrap_or(usize::MAX);
    slots.take_run(wanted.min(most))
}

/// Gives a place back. What is there is worth nothing any more. If it is [`LOST`], there is none to
/// give back.
pub(super) fn free_slot(slot: u64) {
    if slot == LOST {
        return;
    }
    let is_free = SLOTS.lock().as_mut().is_some_and(|slots| slots.free(slot));
    debug_assert!(is_free, "slot {slot} was free already");
}

/// The disk does not give back what is in a place. It is not used again: the next page would be lost as well.
pub(super) fn give_up_slot() {
    GIVEN_UP.fetch_add(1, Ordering::Relaxed);
}

/// Writes the pages in `frames` to the places from `slot` on. Returns whether they had nothing but zeros:
/// then nothing was written. If it fails, no other page is moved out any more.
///
/// # Safety
///
/// Nobody may write to the frames meanwhile, and they must not be freed.
pub(super) unsafe fn write(slot: u64, frames: &[u64]) -> Result<bool, BlockError> {
    // SAFETY, for both: guaranteed by the caller. All memory is identity mapped, and a frame is as large as
    // the array and lies where one can be.
    let is_empty = |&frame: &u64| unsafe { &*(frame as *const [u64; PAGE_SIZE as usize / 8]) }.iter().all(|&word| word == 0);
    // Memory that a program has asked for and not used yet.
    if frames.iter().all(is_empty) {
        MOVED_OUT.fetch_add(frames.len() as u64, Ordering::Relaxed);
        return Ok(true);
    }
    let mut device = DEVICE.lock();
    let written = match device.as_mut() {
        Some(device) => device.pages.write_units(slot, frames.len(), |index, unit| {
            // SAFETY: as above.
            unit.copy_from_slice(unsafe { &*(frames[index] as *const [u8; UNIT]) });
        }),
        None => Err(BlockError::DeviceError),
    };
    drop(device);
    match written {
        Ok(()) => {
            MOVED_OUT.fetch_add(frames.len() as u64, Ordering::Relaxed);
            Ok(false)
        }
        Err(error) => {
            if IS_ON.swap(false, Ordering::AcqRel) {
                log_warn!("Swap — a part of the memory of a program could not be written: {error}; nothing more is moved there");
            }
            Err(error)
        }
    }
}

/// Reads the pages in the places from `slot` on into `frames`. What is [`LOST`] cannot be read.
///
/// # Safety
///
/// The frames must belong to the caller, who has given them to nobody yet.
pub(super) unsafe fn read(slot: u64, frames: &[u64]) -> Result<(), BlockError> {
    let mut device = DEVICE.lock();
    let device = device.as_mut().ok_or(BlockError::DeviceError)?;
    device.pages.read_units(slot, frames.len(), |index, unit| {
        // SAFETY: guaranteed by the caller; all memory is identity mapped.
        unsafe { *(frames[index] as *mut [u8; UNIT]) = *unit };
    })
}

/// `pages` pages have come back to the program that they belong to.
pub(super) fn count_in(pages: usize) {
    MOVED_IN.fetch_add(pages as u64, Ordering::Relaxed);
}

// --- The task ---------------------------------------------------------------

fn swapper() -> Option<TaskId> {
    TASK.load(Ordering::Acquire).checked_sub(1).map(TaskId::from_index)
}

fn marks() -> Marks {
    Marks::new(programs::reserved_frames(), programs::kept_back())
}

/// Whether so little is free that a program which starts may have to wait for the task.
pub fn is_tight() -> bool {
    is_on() && phys::frame_counts().0 < marks().high.saturating_mul(2)
}

/// Until how many frames are free the task goes on.
fn enough() -> usize {
    marks().high.saturating_add(aside::asked())
}

/// How many frames programs leave free as long as other pages can go for the ones they want, those that are
/// set aside not counted. `None` without swap.
pub(super) fn spare() -> Option<usize> {
    is_on().then(|| marks().spare)
}

/// Called by the timer of the first processor, with the number of ticks since the start.
pub fn on_tick(now: u64) {
    if now < NEXT_LOOK.load(Ordering::Relaxed) || !is_on() {
        return;
    }
    let Some(id) = swapper() else {
        return;
    };
    NEXT_LOOK.store(now + LOOK_MS.div_ceil(time::MS_PER_TICK), Ordering::Relaxed);
    if phys::frame_counts().0 < marks().low {
        task::wake_soon(id);
    }
}

fn run() {
    // The number of the program whose turn it is.
    let mut turn = 0;
    while !STOP.load(Ordering::Acquire) {
        if is_on() && phys::frame_counts().0 < enough() {
            let until = if move_out(&mut turn) {
                0
            } else {
                FRUITLESS.fetch_add(1, Ordering::AcqRel);
                time::ticks() + REST_MS.div_ceil(time::MS_PER_TICK)
            };
            RESTS_UNTIL.store(until, Ordering::Release);
            NEXT_LOOK.fetch_max(until, Ordering::Relaxed);
        }
        task::wait();
    }
}

/// Whether the task has found nothing a moment ago that could go: whoever has another way out does not
/// wait for it.
pub(super) fn is_resting() -> bool {
    time::ticks() < RESTS_UNTIL.load(Ordering::Acquire)
}

/// Goes round over the programs, beginning with the one with the number `turn` or the next one, until
/// enough memory is free. Returns `false` if there was nothing that could go. That is not said of a
/// program whose memory somebody has not let go of.
fn move_out(turn: &mut u32) -> bool {
    let mut may_go_on = false;
    let mut rounds = 0;
    let mut has_moved = false;
    while rounds < 2 * ROUNDS && has_slots(Wish::Room) {
        // The program in which the user works is the last one that has to give something.
        let Some(program) = swapping::from(*turn, rounds >= ROUNDS) else {
            // Behind the last one, or there is none.
            *turn = 0;
            rounds = if has_moved { 0 } else { rounds + 1 };
            has_moved = false;
            continue;
        };
        *turn = program.id();
        // Its memory is let go of after each request to the disk, for those of its threads that wait for it.
        loop {
            let Some(swept) = program.move_out() else {
                may_go_on = true;
                break;
            };
            if swept.moved != 0 {
                MOVED_FOR_OTHERS.fetch_add(swept.moved as u64, Ordering::AcqRel);
                has_moved = true;
                may_go_on = true;
            }
            if STOP.load(Ordering::Acquire) || !is_on() || phys::frame_counts().0 >= enough() {
                return may_go_on;
            }
            if swept.is_round {
                break;
            }
        }
        *turn += 1;
    }
    may_go_on
}

/// Somebody who wants memory for a program, and waits for the task to make room.
pub(super) struct Waiting(Patience);

impl Waiting {
    pub(super) fn new() -> Self {
        Self(Patience::default())
    }

    /// Waits a moment. Returns whether it is worth looking for memory again: not if nothing has gone
    /// for a while, if the caller cannot wait, or if his program is to end.
    pub(super) fn wait_for_room(&mut self) -> bool {
        if !keeper::can_wait() || swapping::is_ending_here() {
            return false;
        }
        let _passed_by = PassedBy::if_mine();
        if !self.goes_on(PATIENCE_MS) {
            return false;
        }
        // The caller may be about to wait for something else, and the wake-up for that may come
        // just now. It is not used up here.
        task::hold(time::ticks() + 1);
        true
    }

    /// Has the task go on, and returns whether that is of any use: not if nothing has gone for so long, or
    /// if the task has found nothing that could go. Does not wait itself.
    pub(super) fn goes_on(&mut self, longest_ms: u64) -> bool {
        let Some(id) = swapper().filter(|&id| is_on() && id != task::current()) else {
            return false;
        };
        let (moved, fruitless) = (MOVED_FOR_OTHERS.load(Ordering::Acquire), FRUITLESS.load(Ordering::Acquire));
        let lasts = self.0.lasts(time::ticks(), longest_ms.div_ceil(time::MS_PER_TICK), moved, fruitless);
        if lasts {
            task::wake(id);
        }
        lasts
    }
}
