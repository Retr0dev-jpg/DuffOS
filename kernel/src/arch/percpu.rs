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
//! DuffOS runs on one processor so far, which has the number 0. Before it has
//! loaded its tables the task register holds what the firmware put there. That
//! is 0 or some other number, but the same each time it is asked, and there is
//! nobody it could be mistaken for.

use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use super::cpu;
use super::gdt;
#[cfg(feature = "test-mirror")]
use crate::sync::Held;

/// Most processors there can be: a set of them fits into one word.
pub const MAX_CPUS: usize = 64;

/// The record of one processor. Two of them never share a line of the caches:
/// what one processor writes all the time would keep its neighbour waiting.
/// Processors fetch lines in pairs, hence 128 bytes and not 64.
#[repr(align(128))]
pub struct PerCpu {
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
    /// Where the vector registers of the program that runs are saved when it
    /// leaves; zero if the task that runs is not a program. This and the two
    /// that follow are for [`super::fpu`] alone.
    pub registers_of_running: AtomicU64,
    /// Where those are saved that are in the registers now, or were the last
    /// ones there; zero if they are nobody's.
    pub registers_loaded: AtomicU64,
    /// Somebody who is not a program uses the registers.
    pub registers_lent: AtomicBool,
    /// What the interrupt controllers call this processor.
    pub apic_id: AtomicU32,
    /// Number of spin locks that are held here.
    pub spin_locks: AtomicUsize,
    /// Test builds only: which ones they are, by the numbers of their names.
    #[cfg(feature = "test-mirror")]
    pub held: Held,
}

impl PerCpu {
    const fn new() -> Self {
        Self {
            current: AtomicUsize::new(0),
            idle: AtomicUsize::new(0),
            switched_at: AtomicU64::new(0),
            reschedule: AtomicBool::new(false),
            space: AtomicUsize::new(0),
            registers_of_running: AtomicU64::new(0),
            registers_loaded: AtomicU64::new(0),
            registers_lent: AtomicBool::new(false),
            apic_id: AtomicU32::new(0),
            spin_locks: AtomicUsize::new(0),
            #[cfg(feature = "test-mirror")]
            held: Held::new(),
        }
    }
}

static CPUS: [PerCpu; MAX_CPUS] = [const { PerCpu::new() }; MAX_CPUS];

/// The processors that run, one bit for each.
static RUNNING: AtomicU64 = AtomicU64::new(1);

/// The processors that run, one bit for each.
pub fn running_set() -> u64 {
    RUNNING.load(Ordering::Acquire)
}

/// The records of the processors that run.
pub fn running() -> impl Iterator<Item = &'static PerCpu> {
    let set = running_set();
    (0..MAX_CPUS).filter(move |cpu| set & 1 << cpu != 0).map(of)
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
