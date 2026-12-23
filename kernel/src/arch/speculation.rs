//! The guards against processors that guess, switched on in the processor.
//!
//! What can go wrong and which processor needs what is told, and decided, in
//! [`duffos_kcore::speculation`]. Here a processor is asked what it is, and is
//! told what to do ([`apply`]). That is for each processor alone: each asks for
//! itself, when it starts and again if it starts anew, because the registers for
//! it are its own. (A computer can have two kinds of cores.)
//!
//! Three of the guards are not a matter of a register that is set once:
//!
//! * before another program runs, the processor forgets what it has learned from
//!   the one before ([`switch`], from the task switch);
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
//! What is not done yet: the kernel is in the tables of every program, nothing
//! empties the buffers on the way to a program, and where IBRS has to be set on
//! every way in, it is not. All three belong to the way in and out of the kernel.
//! Nor is anything done about the returns of the kernel where a program can teach
//! the processor where they lead. The log names what the processor would need of
//! them.

use core::arch::asm;
use core::sync::atomic::Ordering;

use duffos_kcore::speculation::{self, Branch, Cpu, Lfence, Measures, Remedy};

use super::cpu::{self, IrqGuard};
use super::percpu::{self, PerCpu};
use super::smp;

/// What a processor does with branches, a bit for each.
const SPEC_CTRL: u32 = 0x48;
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

/// Bits of `PerCpu::forget`: what [`switch`] has to do.
const FORGET_BRANCHES: u8 = 1 << 0;
const FORGET_RETURNS: u8 = 1 << 1;

fn detect() -> Cpu {
    Cpu::of(|leaf, part| cpu::cpuid(leaf, part).into(), || cpu::try_rdmsr(ARCH_CAPABILITIES))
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
            || now.branch == Branch::IbrsOnce && !set(SPEC_CTRL, IBRS)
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
    percpu::this().forget.store(forget, Ordering::Relaxed);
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
