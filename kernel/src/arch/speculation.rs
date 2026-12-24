//! The guards against processors that guess, switched on in the processor.
//!
//! What can go wrong and which processor needs what is told, and decided, in
//! [`duffos_kcore::speculation`]. Here a processor is asked what it is, and is
//! told what to do ([`apply`]). That is for each processor alone: each asks for
//! itself, when it starts and again if it starts anew, because the registers for
//! it are its own. (A computer can have two kinds of cores.)
//!
//! These of the guards are not a matter of a register that is set once:
//!
//! * where a program must not have the kernel in its tables, where IBRS has to be set on
//!   every way in, and where the buffers have to be emptied before a program goes on, the
//!   kernel takes another way in and out ([`super::gate`]). Whether it does is decided on the
//!   first processor, before anything runs that could be guarded against ([`join`]); each
//!   processor says for itself which of the three it is;
//! * before another program runs, the processor forgets what it has learned from
//!   the one before ([`switch`], from the task switch);
//! * the buffers are emptied before a processor halts, too ([`before_halt`]): the other thread of
//!   its core gets its part of them then;
//! * the kernel waits after it has checked a number of a program and before it
//!   uses it as a place in memory
//!   ([`speculation_barrier`](super::cpu::speculation_barrier));
//! * the kernel is built without tables of jumps (`.cargo/config.toml`). The
//!   compiler makes one of a `match` with many cases, and looks up in it where to
//!   go on, after a check that a processor may guess about: a table for each
//!   place where a program says what it wants. What the kernel has of `core` is
//!   compiled already and keeps its own, three where texts are put together: two of
//!   them choose by two bits that are cut out of a number, the third by a character
//!   of a text that is written with `{:?}`. Only test builds do that with a text of
//!   a program.
//!
//! What is not done: nothing helps against returns of the kernel where a program can teach
//! the processor where they lead. The log says so where it is open. And a processor that has
//! nothing to do halts with IBRS on, which slows down a program that runs on the other
//! thread of its core meanwhile, if there is one.

use core::arch::asm;
use core::sync::atomic::Ordering;

use duffos_kcore::speculation::{self, Branch, Cpu, Lfence, Measures, Remedy};

use super::cpu::{self, IrqGuard};
use super::gate::{self, GuardedBranches};
use super::gdt::KERNEL_DATA_SELECTOR;
use super::percpu::{self, PerCpu};
use super::smp;
use crate::mm::paging::MapError;

/// What a processor does with branches, a bit for each.
///
/// No emulator has this register. Test builds can take another one in its place that every
/// processor has and that this kernel does not use (`swapgs` would), to see that it holds what
/// it should at every moment.
pub(super) const SPEC_CTRL: u32 = if cfg!(feature = "stand-in-guards") { 0xC000_0102 } else { 0x48 };
/// In the kernel it does not use what it has learned in programs.
const IBRS: u64 = 1 << 0;
/// The threads of a core learn apart from each other.
const STIBP: u64 = 1 << 1;
/// In the kernel it does not guess by the branches a program has taken.
const BHI_DIS_S: u64 = 1 << 10;

/// Something it is to do now.
const PRED_CMD: u32 = 0x49;
/// Forget everything about branches.
const IBPB: u64 = 1 << 0;

/// What it does not need.
const ARCH_CAPABILITIES: u32 = 0x10A;

/// AMD: how it works inside.
const DE_CFG: u32 = 0xC001_1029;
/// `lfence` waits.
const LFENCE_WAITS: u64 = 1 << 1;

/// Extensions; the kernel's own bits in it are set with the page tables.
const EFER: u32 = 0xC000_0080;
/// AMD: automatic IBRS.
const AUTOMATIC_IBRS: u64 = 1 << 21;

/// Bits of `PerCpu::forget`: what [`switch`] has to do, and [`before_halt`].
const FORGET_BRANCHES: u8 = 1 << 0;
const FORGET_RETURNS: u8 = 1 << 1;
const FORGET_BUFFERS: u8 = 1 << 2;

fn detect() -> Cpu {
    let mut cpu = Cpu::of(|leaf, part| cpu::cpuid(leaf, part).into(), || cpu::try_rdmsr(ARCH_CAPABILITIES));
    if cfg!(feature = "stand-in-guards") {
        cpu.bits.ibrs = true;
        cpu.bits.ibpb = true;
        cpu.bits.stibp = true;
        cpu.bits.threads = true;
        cpu.bits.empties_buffers = true;
    }
    cpu
}

/// Decides which way into the kernel all processors take, by what this one needs, which is the
/// first, and has it take that way. There must be no program yet, and no other processor.
/// After a failure there must never be one.
pub fn choose_way() -> Result<(), MapError> {
    let needs = speculation::measures(&detect());
    if needs.on_every_way() { gate::init(needs.split_tables) } else { Ok(()) }
}

/// Tells a processor that has just started what to do, and returns whether it gets what it
/// needs. One that needs something on every way in that the first one did not need does not.
pub fn join() -> bool {
    let needs = apply();
    (gate::is_used() || !needs.on_every_way()) && (gate::splits_tables() || !needs.split_tables)
}

/// Sets bits of a register, unless they are set, and returns whether they are.
///
/// # Safety
///
/// The bits must be such that the kernel can live with them.
unsafe fn set(msr: u32, bits: u64) -> bool {
    let read = || cpu::try_rdmsr(msr);
    let Some(value) = read() else {
        return false;
    };
    // SAFETY: the other bits stay what they are; and guaranteed by the caller.
    value & bits == bits
        || unsafe { cpu::try_wrmsr(msr, value | bits) } && read().is_some_and(|value| value & bits == bits)
}

/// Tells this processor to do what it needs, and returns what is in force. Something
/// it offers and then refuses, as virtual machines do, counts as missing. (While the
/// first processor is the only one, it only finds out what there is to keep the threads
/// of its core apart: see [`others_have_started`].)
///
/// For each processor when it starts, before it runs a program, and again after a
/// sleep that has taken the power from it.
pub fn apply() -> Measures {
    let _irq = IrqGuard::new();
    let mut now = speculation::measures(&detect());
    // SAFETY, for all of them: these bits only keep the processor from guessing in
    // certain ways. None changes what a program or the kernel does.
    unsafe {
        if now.lfence == Lfence::WaitsIfTold && !set(DE_CFG, LFENCE_WAITS) {
            now.lfence = Lfence::Uncertain;
        }
        if now.branch == Branch::AutomaticIbrs && !set(EFER, AUTOMATIC_IBRS)
            || matches!(now.branch, Branch::IbrsOnce | Branch::Ibrs) && !set(SPEC_CTRL, IBRS)
        {
            now.branch = Branch::Missing;
        }
        if now.history == Remedy::Offered && !set(SPEC_CTRL, BHI_DIS_S) {
            now.history = Remedy::Missing;
        }
        // With one processor there is no other thread to keep it from, and it would
        // only cost time.
        let alone = percpu::index() == 0 && percpu::running_count() == 1;
        if now.stibp == Remedy::Offered && !alone && !set(SPEC_CTRL, STIBP) {
            now.stibp = Remedy::Missing;
        }
        now.ibpb = now.ibpb && cpu::try_wrmsr(PRED_CMD, IBPB);
    }
    let mut forget = 0;
    if now.ibpb {
        forget |= FORGET_BRANCHES;
    }
    if now.fill_returns {
        forget |= FORGET_RETURNS;
    }
    if now.buffers == Remedy::Offered {
        forget |= FORGET_BUFFERS;
    }
    percpu::this().forget.store(forget, Ordering::Relaxed);
    if gate::is_used() {
        let mut branches = GuardedBranches::default();
        if now.branch == Branch::Ibrs {
            // SAFETY: the register was written a moment ago.
            branches.in_kernel = unsafe { cpu::rdmsr(SPEC_CTRL) };
            branches.in_programs = branches.in_kernel & !IBRS;
        }
        gate::guard(branches, now.buffers == Remedy::Offered);
    }
    now
}

/// The others run now. Has every processor keep the threads of its core apart, if it
/// needs that and offers it, and returns what became of it on this one.
pub fn others_have_started() -> Remedy {
    let needs = speculation::measures(&detect()).stibp;
    if needs != Remedy::Offered {
        return needs;
    }
    smp::on_each(|| {
        apply();
    });
    let _irq = IrqGuard::new();
    apply().stibp
}

/// The processor `cpu`, which is this one, is about to go on with another task, whose
/// stack it is not on yet. Interrupts are masked.
///
/// `program` is the number of the address space the task runs in, if it has one; no
/// other has had it since the start. If another one ran here last, whatever tasks of
/// the kernel came in between, the processor forgets what it has learned from it: it
/// would guess for the one by what the other one has done, and either could find out
/// about the other.
///
/// The buffer for returns is filled whichever task it is. The next one returns from
/// functions that were not called since, and the processor would guess where to by the
/// calls of the last one, back to those of its program.
#[inline]
pub fn switch(cpu: &PerCpu, program: Option<u64>) {
    let forget = cpu.forget.load(Ordering::Relaxed);
    if let Some(program) = program
        && cpu.program.load(Ordering::Relaxed) != program
    {
        cpu.program.store(program, Ordering::Relaxed);
        if forget & FORGET_BRANCHES != 0 {
            // SAFETY: `apply` has seen that this processor takes it. It only forgets.
            unsafe { cpu::wrmsr(PRED_CMD, IBPB) };
        }
    }
    if forget & FORGET_RETURNS != 0 {
        fill_returns();
    }
}

/// The processor `cpu`, which is this one, is about to halt until an interrupt comes. Interrupts
/// are masked, and nothing that anybody must not know may be read before the halt.
#[inline]
pub fn before_halt(cpu: &PerCpu) {
    static SEGMENT: u16 = KERNEL_DATA_SELECTOR;
    if cpu.forget.load(Ordering::Relaxed) & FORGET_BUFFERS != 0 {
        // SAFETY: the instruction looks at a segment and says in a flag whether it can be written
        // to. That it empties the buffers comes with it, if the segment is named by memory.
        unsafe { asm!("verw word ptr [{}]", in(reg) &SEGMENT, options(nostack)) };
    }
}

/// Fills the buffer from which the processor guesses where a function returns to:
/// 32 calls, as many as most of them have room for, none of which returns. Behind
/// each is a loop that leads nowhere, for a processor that goes there on a guess.
fn fill_returns() {
    // SAFETY: the stack pointer ends where it began. Each round pushes two addresses,
    // which nobody reads, and takes them off again.
    unsafe {
        asm!(
            "mov {rounds:e}, 16",
            "2:",
            "call 4f",
            "3:",
            "pause",
            "lfence",
            "jmp 3b",
            "4:",
            "call 6f",
            "5:",
            "pause",
            "lfence",
            "jmp 5b",
            "6:",
            "add rsp, 16",
            "dec {rounds:e}",
            "jnz 2b",
            // Not before the last round is over for certain.
            "lfence",
            rounds = out(reg) _,
        );
    }
}
