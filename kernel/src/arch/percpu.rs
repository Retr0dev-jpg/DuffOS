//! What each processor has of its own.
//!
//! Which task runs is a question with one answer for each processor, and so
//! are a few others. The answers stand in a record for each ([`CPUS`]), which
//! its processor reads and writes without a lock.
//!
//! # Which processor is this?
//!
//! The task register says it: every processor has loaded a task state segment
//! of its own, and the place of its descriptor in the table is the number of
//! the processor ([`gdt`]). That costs one instruction that reads a register,
//! and it needs no register set aside for the kernel, which every way in from
//! ring 3 would have to put in place.
//!
//! The answer is only good for as long as the task that asks stays on the
//! processor. A task that can be interrupted can be moved, and goes on
//! elsewhere with the number of the one it has left. So whoever asks has
//! interrupts masked. Builds for tests make sure of it wherever somebody wants
//! the record of the processor ([`this`]).
//!
//! The processor that starts the system has the number 0. Before it has loaded
//! its tables the task register holds what the firmware put there. That is 0 or
//! some other number, but the same each time it is asked, and there is nobody it
//! could be mistaken for. The others are started long after that ([`super::smp`]),
//! and the first thing each of them does is to load its own.

use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use duffos_kcore::idle;

use super::cpu;
use super::gdt;
#[cfg(feature = "test-mirror")]
use crate::sync::Held;

/// Most processors there can be: a set of them fits into one word.
pub const MAX_CPUS: usize = 64;

/// What a processor is doing, as the others see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum State {
    /// There is no processor with this number, or it does not work.
    Absent,
    /// It is halted, or was never started, and can be started.
    Parked,
    /// It was told to start and has not been heard of yet.
    Starting,
    /// It has everything it needs and compares its time-stamp counter with that
    /// of the first one.
    Arrived,
    /// It found out that it cannot do what the first one can, and has halted.
    Unlike,
    /// It found out that it needs guards that the first one does not, and has halted.
    Unguarded,
    /// It runs tasks, or is about to: nobody gives it up any more.
    Running,
    /// It was told to stop, and will as soon as it is through with its task.
    Parking,
}

/// The record of one processor. Two of them never share a line of the caches:
/// what one processor writes all the time would keep its neighbour waiting.
/// Processors fetch lines in pairs, hence 128 bytes and not 64.
#[repr(align(128))]
pub struct PerCpu {
    /// A [`State`].
    state: AtomicU8,
    /// Slot of the task that runs.
    pub current: AtomicUsize,
    /// Slot of the task that runs when no other can, plus one; zero until
    /// there is one.
    pub idle: AtomicUsize,
    /// The time-stamp counter at the last task switch.
    pub switched_at: AtomicU64,
    /// Another task should get this processor as soon as the interrupt that
    /// noticed it has been handled.
    pub reschedule: AtomicBool,
    /// The address space of a program that is loaded, as the number of a
    /// [`SpaceId`](crate::mm::tlb::SpaceId); zero for the kernel's own tables.
    pub space: AtomicUsize,
    /// Where FS points for the program that runs, or was the last one that did. For the
    /// task switch alone.
    pub base: AtomicU64,
    /// Where the vector registers of the program that runs are saved when it
    /// leaves; zero if the task that runs is not a program. This and the two
    /// that follow are for [`super::fpu`] alone.
    pub registers_of_running: AtomicU64,
    /// Where those are saved that are in the registers now, or were the last
    /// ones there; zero if they are nobody's.
    pub registers_loaded: AtomicU64,
    /// Somebody who is not a program uses the registers.
    pub registers_lent: AtomicBool,
    /// What it has to forget when it goes on with another task or halts, a bit for each
    /// thing, and which program has run here last. For [`super::speculation`] alone.
    pub forget: AtomicU8,
    pub program: AtomicU64,
    /// Which of the ways to rest that are offered it can use, a bit for each. This and the
    /// four that follow are for [`super::idle`] alone.
    pub rests: AtomicU8,
    /// Since when it rests, by the time-stamp counter of the first processor, and how deep, as
    /// the firmware counts that. Zero while it works.
    pub rests_since: AtomicU64,
    pub rests_in: AtomicU8,
    /// How long the next rest is expected to be, in microseconds.
    pub forecast_us: AtomicU32,
    /// How long it has rested so deep, in steps of the counter. Not for each way to rest: the
    /// firmware can offer other ones, and then there is another one in the same place.
    pub rested: [AtomicU64; idle::DEPTHS],
    /// Its timer does not tick while it rests. For [`crate::time`] alone.
    pub timer_rests: AtomicBool,
    /// What the interrupt controllers call this processor.
    pub apic_id: AtomicU32,
    /// How far its time-stamp counter is ahead of that of processor 0. For
    /// [`crate::time::stamp`] alone.
    pub counter_ahead: AtomicI64,
    /// Number of spin locks that are held here.
    pub spin_locks: AtomicUsize,
    /// Test builds only: which ones they are, by the numbers of their names.
    #[cfg(feature = "test-mirror")]
    pub held: Held,
}

impl PerCpu {
    const fn new() -> Self {
        Self {
            state: AtomicU8::new(State::Absent as u8),
            current: AtomicUsize::new(0),
            idle: AtomicUsize::new(0),
            switched_at: AtomicU64::new(0),
            reschedule: AtomicBool::new(false),
            space: AtomicUsize::new(0),
            base: AtomicU64::new(0),
            registers_of_running: AtomicU64::new(0),
            registers_loaded: AtomicU64::new(0),
            registers_lent: AtomicBool::new(false),
            forget: AtomicU8::new(0),
            program: AtomicU64::new(0),
            rests: AtomicU8::new(0),
            rests_since: AtomicU64::new(0),
            rests_in: AtomicU8::new(0),
            forecast_us: AtomicU32::new(0),
            rested: [const { AtomicU64::new(0) }; idle::DEPTHS],
            timer_rests: AtomicBool::new(false),
            apic_id: AtomicU32::new(0),
            counter_ahead: AtomicI64::new(0),
            spin_locks: AtomicUsize::new(0),
            #[cfg(feature = "test-mirror")]
            held: Held::new(),
        }
    }

    /// What the processor is doing.
    pub fn state(&self) -> State {
        const ALL: [State; 8] = [
            State::Absent,
            State::Parked,
            State::Starting,
            State::Arrived,
            State::Unlike,
            State::Unguarded,
            State::Running,
            State::Parking,
        ];
        ALL[self.state.load(Ordering::SeqCst) as usize]
    }

    /// Says what it is doing from here on.
    pub fn set_state(&self, state: State) {
        self.state.store(state as u8, Ordering::SeqCst);
    }

    /// Says that it does `to` from here on, if it did `from` up to now. For the
    /// moment at which two processors decide about the state of one of them.
    pub fn change_state(&self, from: State, to: State) -> bool {
        self.state.compare_exchange(from as u8, to as u8, Ordering::SeqCst, Ordering::SeqCst).is_ok()
    }
}

static CPUS: [PerCpu; MAX_CPUS] = [const { PerCpu::new() }; MAX_CPUS];

/// The processors that run, one bit for each.
static RUNNING: AtomicU64 = AtomicU64::new(1);

/// The processors that run, one bit for each.
pub fn running_set() -> u64 {
    RUNNING.load(Ordering::SeqCst)
}

/// How many processors run.
pub fn running_count() -> usize {
    running_set().count_ones() as usize
}

/// The numbers and the records of the processors that run.
pub fn running() -> impl Iterator<Item = (usize, &'static PerCpu)> {
    each(running_set())
}

/// The numbers and the records of the processors in `set`, one bit for each.
pub fn each(mut set: u64) -> impl Iterator<Item = (usize, &'static PerCpu)> {
    core::iter::from_fn(move || {
        let number = (set != 0).then(|| set.trailing_zeros() as usize)?;
        set &= set - 1;
        Some((number, of(number)))
    })
}

/// The processor with the number `index` belongs to those that run, or does not
/// any more. For [`super::smp`] alone, which knows what goes with it.
pub fn set_running(index: usize, runs: bool) {
    if runs {
        RUNNING.fetch_or(1 << index, Ordering::SeqCst);
    } else {
        RUNNING.fetch_and(!(1 << index), Ordering::SeqCst);
    }
}

/// The number of this processor. Interrupts must be masked, or the answer may
/// be wrong by the time it is used.
#[inline]
pub fn index() -> usize {
    let selector: u32;
    // SAFETY: `str` only reads the task register.
    unsafe { asm!("str {:e}", out(reg) selector, options(nomem, nostack, preserves_flags)) };
    gdt::cpu_of_task_register(selector)
}

/// The record of the processor with the number `index`.
#[inline]
pub fn of(index: usize) -> &'static PerCpu {
    &CPUS[index]
}

/// The record of this processor. Interrupts must be masked, as for [`index`].
#[inline]
#[track_caller]
pub fn this() -> &'static PerCpu {
    if cfg!(feature = "test-mirror") {
        assert!(!cpu::interrupts_enabled(), "a processor was asked for its record with interrupts on");
    }
    of(index())
}
