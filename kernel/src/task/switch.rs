//! The task switch: how the CPU goes from one task to another, how a new
//! task begins, and how one that is a program leaves the kernel.

use core::arch::global_asm;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use super::{SCHEDULER, TASK_SLOTS, UserTask, exit};
use crate::arch::cpu::{self, IrqGuard};
use crate::arch::fpu::{self, Area, Registers};
use crate::arch::gate;
use crate::arch::gdt;
use crate::arch::interrupts::InterruptFrame;
use crate::arch::percpu::{self, PerCpu};
use crate::arch::speculation;
use crate::mm::tlb::{self, SpaceId};
use crate::sync;
use crate::time::Patience;

/// How long the stack of a task may still be in use after the task was found
/// ready to run. It takes the processor that leaves it a few instructions.
const PATIENCE_MS: u64 = 10_000;
/// The flags with which a program begins: interrupts are on, and one bit is always set.
const INTERRUPTS_ON: u64 = 0x202;
/// The register that says where the segment register FS points.
const MSR_FS_BASE: u32 = 0xC000_0100;

/// What the switch itself reads and writes of a task, without the lock of the
/// scheduler: that one is not held across a switch. So it stands apart from
/// the rest of the task, in a table with the same slots.
pub(super) struct Context {
    /// The stack pointer the task was switched away with.
    rsp: AtomicU64,
    /// A processor is on the stack of the task. The one that switches to the
    /// task sets it, and the switch away from it clears it as soon as it has
    /// left the stack, when the stack pointer above is good again. Until then
    /// nobody may run the task, whatever its state says, or free its stack.
    on_cpu: AtomicBool,
    /// Top of the kernel stack; zero for the boot task, which is never a
    /// program.
    kernel_stack: AtomicU64,
    /// The address space of a program, as the number of its [`SpaceId`]; zero
    /// for a task that goes on with whichever is loaded.
    space: AtomicUsize,
    /// Where FS points for the thread of a program.
    base: AtomicU64,
    /// The vector registers of a program.
    registers: Registers,
}

pub(super) static CONTEXTS: [Context; TASK_SLOTS] = [const { Context::new() }; TASK_SLOTS];

impl Context {
    const fn new() -> Self {
        Self {
            rsp: AtomicU64::new(0),
            on_cpu: AtomicBool::new(false),
            kernel_stack: AtomicU64::new(0),
            space: AtomicUsize::new(0),
            base: AtomicU64::new(0),
            registers: Registers::new(),
        }
    }

    /// The slot gets a new task, which has not run yet. With the lock of the
    /// scheduler held, and before the task is in its table.
    pub(super) fn prepare(&self, rsp: u64, kernel_stack: u64, user: Option<&UserTask>, registers: Option<&Area>) {
        self.rsp.store(rsp, Ordering::Relaxed);
        self.kernel_stack.store(kernel_stack, Ordering::Relaxed);
        self.space.store(user.map_or(0, |user| user.space.to_number()), Ordering::Relaxed);
        self.base.store(user.map_or(0, |user| user.base), Ordering::Relaxed);
        self.registers.prepare(registers);
    }

    /// The code that runs becomes the task of this slot, on the stack it has.
    pub(super) fn adopt(&self) {
        self.on_cpu.store(true, Ordering::Relaxed);
    }

    /// Whether a processor is on the stack of the task.
    pub(super) fn is_on_cpu(&self) -> bool {
        self.on_cpu.load(Ordering::Acquire)
    }
}

// The task switch. System V calling convention: the first argument (RDI) is
// where to store the stack pointer of the task that is leaving, the second
// (RSI) is the stack pointer of the task that takes over, the third (RDX) is
// where it says that a processor is on the stack of the task that is leaving.
// Everything the kernel's side of a task needs to continue is on its stack: the
// registers the callee must preserve, and the return address of the call that
// switched away from it. That the old stack is free is said after the last use
// of it: a processor makes its writes seen by the others in the order they are
// in.
global_asm!(
    r#"
    .text
    .p2align 4
    .global duffos_switch_context
    duffos_switch_context:
        push rbp
        push rbx
        push r12
        push r13
        push r14
        push r15
        mov [rdi], rsp
        mov rsp, rsi
        mov byte ptr [rdx], 0
        pop r15
        pop r14
        pop r13
        pop r12
        pop rbx
        pop rbp
        ret
    "#
);

unsafe extern "sysv64" {
    /// See the assembly above.
    fn duffos_switch_context(save_rsp: *mut u64, load_rsp: u64, on_cpu: *mut bool);
}

// The way out of the kernel for a task that is a program. System V calling
// convention: the address of the first instruction (RDI), the stack pointer
// (RSI) and the values for the first two argument registers of the program (RDX
// and RCX). The frame is the one an interrupt from ring 3 would have left, so
// `iretq` "returns" to a place the CPU has never been: ring 3, with interrupts on.
// Every register the program could read is set, so that nothing of the
// kernel's leaks out.
global_asm!(
    r#"
    .text
    .p2align 4
    .global duffos_enter_user
    duffos_enter_user:
        push {user_data}
        push rsi
        push {flags}
        push {user_code}
        push rdi
        mov rdi, rdx
        mov rsi, rcx
        xor eax, eax
        xor ebx, ebx
        xor ecx, ecx
        xor edx, edx
        xor ebp, ebp
        xor r8d, r8d
        xor r9d, r9d
        xor r10d, r10d
        xor r11d, r11d
        xor r12d, r12d
        xor r13d, r13d
        xor r14d, r14d
        xor r15d, r15d
        iretq
    "#,
    flags = const INTERRUPTS_ON,
    user_data = const gdt::USER_DATA_SELECTOR,
    user_code = const gdt::USER_CODE_SELECTOR,
);

unsafe extern "sysv64" {
    /// See the assembly above.
    fn duffos_enter_user(rip: u64, rsp: u64, argument: u64, second: u64) -> !;
}

/// What the scheduler has decided.
pub(super) struct Switch {
    /// The slot of the task that leaves.
    pub(super) previous: usize,
    /// That of the one that takes over.
    pub(super) next: usize,
}

/// Carries out what the scheduler has decided, if that is another task. The
/// caller has masked interrupts before it asked, and has let go of the lock.
pub(super) fn switch_to(switch: Option<Switch>) {
    let Some(Switch { previous, next }) = switch else {
        return;
    };
    // A lock that masks interrupts is never held across a switch: the next
    // task would find it taken with nobody running who could release it.
    assert!(
        sync::spin_locks_held() == 0,
        "task switch while a spin lock is held"
    );
    let (previous, next) = (&CONTEXTS[previous], &CONTEXTS[next]);
    // Another processor may have decided to leave the next task a moment ago,
    // and still be on its stack. It has decided before this one, with the
    // same lock held, so whom it waits for itself is one of an earlier
    // decision still, and no circle can come of it.
    if next.is_on_cpu() {
        wait_until_left(next);
    }
    next.on_cpu.store(true, Ordering::Relaxed);
    // While this processor is still on the stack of the previous task, which
    // nobody else can take over until its registers are where they belong.
    let cpu = percpu::this();
    fpu::switch(cpu, &previous.registers, &next.registers);
    let space = SpaceId::from_number(next.space.load(Ordering::Relaxed));
    // SAFETY: the stack pointer of the next task is the one that an earlier
    // switch saved, or that of the frame that was prepared for a new one;
    // nobody has been on that stack since, as was just made sure of, and it
    // is freed only after the task has finished and has left it. That the
    // stack of this task is free is said only once it has been left.
    // Interrupts are masked, so nothing else can run here between the
    // decision and the switch.
    //
    // The address space changes first, if the next task is a program and
    // its own is not loaded already. Every top-level table maps the kernel
    // alike, this stack included, so the code goes on undisturbed; `space` is
    // that of a program that is alive (its address space is freed only after
    // its task has been joined). A task without one goes on with the table
    // that is loaded, which cannot go away under it: whoever frees it has the
    // kernel's own put in its place first (`tlb::leave`).
    unsafe {
        if space.is_some() {
            tlb::enter(space);
        }
        if space.is_some() {
            load_base(cpu, next.base.load(Ordering::Relaxed));
        }
        speculation::switch(cpu, space.map(SpaceId::serial));
        // An interrupt that arrives while the next task is in ring 3 must
        // land on that task's kernel stack.
        gdt::set_kernel_stack(next.kernel_stack.load(Ordering::Relaxed));
        duffos_switch_context(previous.rsp.as_ptr(), next.rsp.load(Ordering::Relaxed), previous.on_cpu.as_ptr());
    }
    // Some other task switched back to this one, maybe on another processor.
}

/// Makes FS point to `base` for the thread that runs next, or runs, in ring 3. Interrupts must
/// be masked, and `base` is zero or an address in the part of a program.
///
/// A thread can load a selector into FS itself, which makes it point to zero behind the
/// kernel's back. So whatever the last one had is only good for this one if it was zero:
/// what goes on between two programs is nothing that one of them could rely on. Programs
/// without threads never have another one, and for them nothing is done here.
fn load_base(cpu: &PerCpu, base: u64) {
    if base != 0 || cpu.base.load(Ordering::Relaxed) != 0 {
        cpu.base.store(base, Ordering::Relaxed);
        // SAFETY: every processor that runs 64-bit code has this register, and takes any
        // address of the part of a program for it. The kernel does not use FS.
        unsafe { cpu::wrmsr(MSR_FS_BASE, base) };
    }
}

/// FS points to `base` for the calling thread of a program from here on: zero or an address in
/// the part of the program.
pub fn set_base(base: u64) {
    let _irq = IrqGuard::new();
    let cpu = percpu::this();
    CONTEXTS[cpu.current.load(Ordering::Relaxed)].base.store(base, Ordering::Relaxed);
    load_base(cpu, base);
}

/// Waits until the processor that is on the stack of a task has left it.
#[cold]
fn wait_until_left(context: &Context) {
    let mut patience = Patience::of_ms(PATIENCE_MS);
    while context.is_on_cpu() {
        assert!(!patience.is_over(), "a processor does not leave the stack of a task that is not its own any more");
        // That one may be waiting for this one in turn.
        tlb::serve();
        cpu::pause();
    }
}

/// First code of every new task: runs its entry function, then ends it. A
/// task that is a program leaves for ring 3 instead of ending.
pub(super) extern "sysv64" fn task_start() -> ! {
    // The switch that got here was made with interrupts masked.
    let (entry, user) = SCHEDULER
        .lock()
        .current_task(percpu::this())
        .map_or((None, None), |task| (task.entry.take(), task.user.as_ref().map(|user| user.entry)));
    // SAFETY: the interrupt tables were set up long before the first task
    // was created, and no lock is held here.
    unsafe { cpu::enable_interrupts() };
    if let Some(entry) = entry {
        entry();
    }
    if let Some(user) = user {
        // The border between the kernel and the program is crossed here as well: if the
        // program is to end, this thread runs nothing of it.
        cpu::disable_interrupts();
        crate::user::at_border();
        // SAFETY: the task was created with the address space of a program,
        // which the switch to it has loaded; the loader has put code at
        // `rip` and a stack at `rsp`, both in the program's own part. If
        // they are wrong after all, the program faults in ring 3 and is
        // ended like any other that does. Nothing on this stack is needed
        // again: the next entry into the kernel starts at its top.
        unsafe { enter_user(user.rip, user.rsp, user.argument, user.second) }
    }
    exit()
}

/// Leaves for ring 3, on the way that the kernel takes: the first instruction of the program
/// is at `rip`, its stack pointer is `rsp`, and the two others are its first two arguments.
///
/// # Safety
///
/// Interrupts must be masked, the address space of the program must be loaded, both addresses
/// must lie in its part, and nothing on this stack may be needed again.
pub unsafe fn enter_user(rip: u64, rsp: u64, argument: u64, second: u64) -> ! {
    // SAFETY, for both: guaranteed by the caller.
    if !gate::is_used() {
        unsafe { duffos_enter_user(rip, rsp, argument, second) }
    }
    // As above: with interrupts on, and with nothing of the kernel's in any register.
    let frame = InterruptFrame {
        rip,
        rsp,
        rdi: argument,
        rsi: second,
        rflags: INTERRUPTS_ON,
        cs: gdt::USER_CODE_SELECTOR as u64,
        ss: gdt::USER_DATA_SELECTOR as u64,
        ..InterruptFrame::default()
    };
    unsafe { gate::leave(&frame) }
}
