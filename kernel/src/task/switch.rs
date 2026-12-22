//! The task switch: how the CPU goes from one task to another, how a new
//! task begins, and how one that is a program leaves the kernel.

use core::arch::global_asm;
use core::sync::atomic::Ordering;

use super::{RESCHEDULE, SCHEDULER, exit};
use crate::arch::cpu::{self, IrqGuard};
use crate::arch::gdt;
use crate::sync;

// The task switch. System V calling convention: the first argument (RDI) is
// where to store the stack pointer of the task that is leaving, the second
// (RSI) is the stack pointer of the task that takes over. Everything a task
// needs to continue is on its stack: the registers the callee must preserve,
// and the return address of the call that switched away from it.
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
    fn duffos_switch_context(save_rsp: *mut u64, load_rsp: u64);
}

// The way out of the kernel for a task that is a program. System V calling
// convention: the address of the first instruction (RDI), the stack pointer
// (RSI) and the value for the program's first argument register (RDX). The
// frame is the one an interrupt from ring 3 would have left, so `iretq`
// "returns" to a place the CPU has never been: ring 3, with interrupts on.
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
        push 0x202
        push {user_code}
        push rdi
        mov rdi, rdx
        xor eax, eax
        xor ebx, ebx
        xor ecx, ecx
        xor edx, edx
        xor esi, esi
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
    user_data = const gdt::USER_DATA_SELECTOR,
    user_code = const gdt::USER_CODE_SELECTOR,
);

unsafe extern "sysv64" {
    /// See the assembly above.
    fn duffos_enter_user(rip: u64, rsp: u64, argument: u64) -> !;
}

/// What a task switch needs to know.
pub(super) struct Switch {
    /// Where to save the stack pointer of the task that leaves.
    pub(super) save: *mut u64,
    /// The stack pointer of the task that takes over,
    pub(super) load: u64,
    /// its top-level page table (zero: whichever is loaded),
    pub(super) root: u64,
    /// and the top of its kernel stack (zero for the boot task, which is
    /// never a program).
    pub(super) kernel_stack: u64,
}

/// Gives the CPU to the next task that can run, if there is one. The caller
/// has already recorded in the current task's state whether it can go on.
pub(super) fn reschedule() {
    let _irq = IrqGuard::new();
    RESCHEDULE.store(false, Ordering::Relaxed);
    let switch = SCHEDULER.lock().choose();
    let Some(Switch { save, load, root, kernel_stack }) = switch else {
        return;
    };
    // A lock that masks interrupts is never held across a switch: the next
    // task would find it taken with nobody running who could release it.
    assert!(
        sync::spin_locks_held() == 0,
        "task switch while a spin lock is held"
    );
    // SAFETY: `save` points into the boxed task that is running right now,
    // which stays allocated at least until it has been switched away from
    // (`join` only frees tasks that have finished, and a finished task has
    // been switched away from for good). `load` is the stack pointer that an
    // earlier switch saved, or the frame `spawn` prepared. Interrupts are
    // masked, so nothing can run between the lock being released and the
    // switch.
    //
    // The address space changes first, if the next task is a program and
    // its own is not loaded already. Every top-level table maps the kernel
    // alike, this stack included, so the code goes on undisturbed; `root` is
    // that of a program that is alive (its address space is freed only after
    // its task has been joined). A task without one goes on with the table
    // that is loaded, which cannot go away under it: whoever frees it puts
    // the kernel's own in its place first (`paging::leave_user_root`).
    unsafe {
        if root != 0 && cpu::read_cr3() & CR3_ADDRESS != root {
            cpu::write_cr3(root);
        }
        // An interrupt that arrives while the next task is in ring 3 must
        // land on that task's kernel stack.
        gdt::set_kernel_stack(kernel_stack);
        duffos_switch_context(save, load);
    }
    // Some other task switched back to this one; `_irq` restores the
    // interrupt state this task had when it gave up the CPU.
}

/// Bits of CR3 that hold the address of the top-level page table.
const CR3_ADDRESS: u64 = 0x000F_FFFF_FFFF_F000;

/// First code of every new task: runs its entry function, then ends it. A
/// task that is a program leaves for ring 3 instead of ending.
pub(super) extern "sysv64" fn task_start() -> ! {
    // The switch that got here was made with interrupts masked.
    let (entry, user) = SCHEDULER
        .lock()
        .current_task()
        .map_or((None, None), |task| (task.entry.take(), task.user));
    // SAFETY: the interrupt tables were set up long before the first task
    // was created, and no lock is held here.
    unsafe { cpu::enable_interrupts() };
    if let Some(entry) = entry {
        entry();
    }
    if let Some(user) = user {
        // SAFETY: the task was created with the address space of a program,
        // which the switch to it has loaded; the loader has put code at
        // `rip` and a stack at `rsp`, both in the program's own part. If
        // they are wrong after all, the program faults in ring 3 and is
        // ended like any other that does. Nothing on this stack is needed
        // again: the next entry into the kernel starts at its top.
        unsafe { duffos_enter_user(user.rip, user.rsp, user.argument) }
    }
    exit()
}
