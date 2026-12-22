//! CPU control: interrupt flag, control registers, MSRs, CPUID, TSC.
//!
//! # What the compiler is told about these instructions
//!
//! `options(nomem)` promises the compiler that an instruction has nothing to
//! do with memory, and the compiler takes that as leave to move reads and
//! writes of memory from one side of it to the other, or to drop a write
//! that another one after it replaces. That is right for an instruction that
//! only reads a register. It is wrong for everything that decides who may
//! touch memory or how addresses are translated: with interrupts masked a
//! write has to stay between `cli` and `sti`, and an entry of a page table
//! has to be in memory before the load of CR3 or the write of a register
//! that makes the CPU look at it. So the instructions that change something
//! are written without `nomem`, which makes each of them a barrier for the
//! compiler, and only the ones that read keep it. No run of the system shows
//! a mistake here, so a test of the build tool reads this file
//! (`xtask/tests/barriers.rs`).

use core::arch::asm;
use core::marker::PhantomData;

/// RFLAGS interrupt-enable bit.
const RFLAGS_IF: u64 = 1 << 9;

/// Reads the RFLAGS register.
#[inline]
pub fn rflags() -> u64 {
    let flags: u64;
    // SAFETY: pushing and popping RFLAGS has no side effects.
    unsafe { asm!("pushfq", "pop {}", out(reg) flags, options(nomem, preserves_flags)) }
    flags
}

/// Returns whether maskable interrupts are currently enabled.
#[inline]
pub fn interrupts_enabled() -> bool {
    rflags() & RFLAGS_IF != 0
}

/// Disables maskable interrupts. What comes after it in the source is done
/// with interrupts masked.
#[inline]
pub fn disable_interrupts() {
    // SAFETY: masking interrupts cannot violate memory safety.
    unsafe { asm!("cli", options(nostack)) }
}

/// Enables maskable interrupts. What comes before it in the source, the
/// release of a lock for example, is done while they are still masked.
///
/// # Safety
///
/// A valid IDT must be loaded and the caller must not be inside a critical
/// section that relies on interrupts being masked.
#[inline]
pub unsafe fn enable_interrupts() {
    // SAFETY: guaranteed by the caller.
    unsafe { asm!("sti", options(nostack)) }
}

/// Enables interrupts and halts the CPU until one arrives, in one step.
///
/// For a caller that has masked interrupts, has looked for something to do
/// and has found nothing. The CPU takes no interrupt between `sti` and the
/// instruction after it, so one that has been pending since the look ends
/// the halt. With `sti` and `hlt` apart it could slip in between the two,
/// and the CPU would halt although there is something to do.
///
/// Interrupts are enabled on return.
///
/// # Safety
///
/// The same as for [`enable_interrupts`].
#[inline]
pub unsafe fn wait_for_interrupt() {
    // SAFETY: guaranteed by the caller; `hlt` only pauses execution.
    unsafe { asm!("sti", "hlt", options(nostack)) }
}

/// Halts the CPU until the next interrupt that is not masked.
#[inline]
fn halt() {
    // SAFETY: `hlt` only pauses execution. The handler of the interrupt that
    // ends it may change memory, hence no `nomem`.
    unsafe { asm!("hlt", options(nostack, preserves_flags)) }
}

/// Hint to the CPU that the caller is in a busy-wait loop.
#[inline]
pub fn pause() {
    core::hint::spin_loop();
}

/// Stops the CPU forever with interrupts masked.
pub fn halt_forever() -> ! {
    loop {
        disable_interrupts();
        halt();
    }
}

/// Resets the CPU by making it fail three times in a row to deliver an
/// exception. The last resort for restarting a machine that offers nothing
/// better.
pub fn triple_fault() -> ! {
    /// The value for the interrupt table register that describes a table
    /// without entries.
    #[repr(C, packed)]
    struct EmptyTable {
        limit: u16,
        base: u64,
    }
    let empty = EmptyTable { limit: 0, base: 0 };
    // SAFETY: nothing is meant to run after this. Without an interrupt table
    // the breakpoint exception cannot be delivered, neither can the faults
    // that follow from that, and the CPU shuts down, which the chipset
    // answers with a reset. Should the machine stay up anyway, the CPU halts.
    unsafe {
        asm!(
            "lidt [{table}]",
            "int3",
            "2:",
            "cli",
            "hlt",
            "jmp 2b",
            table = in(reg) &empty,
            options(noreturn)
        )
    }
}

/// Masks interrupts for its lifetime and restores the previous state on drop.
///
/// The guard must be dropped on the task that created it, in reverse order of
/// creation.
pub struct IrqGuard {
    was_enabled: bool,
    _not_send: PhantomData<*mut ()>,
}

impl IrqGuard {
    /// Masks interrupts, remembering whether they were enabled.
    #[inline]
    pub fn new() -> Self {
        let was_enabled = interrupts_enabled();
        disable_interrupts();
        Self {
            was_enabled,
            _not_send: PhantomData,
        }
    }
}

impl Drop for IrqGuard {
    #[inline]
    fn drop(&mut self) {
        if self.was_enabled {
            // SAFETY: interrupts were enabled when the guard was created, so
            // the IDT is valid and the creator expects them to be on again.
            unsafe { enable_interrupts() }
        }
    }
}

/// Reads the time-stamp counter.
#[inline]
pub fn rdtsc() -> u64 {
    let (low, high): (u32, u32);
    // SAFETY: `rdtsc` has no side effects; CR4.TSD is never set by DuffOS.
    unsafe { asm!("rdtsc", out("eax") low, out("edx") high, options(nomem, nostack, preserves_flags)) }
    (high as u64) << 32 | low as u64
}

/// Result of a CPUID query.
#[derive(Clone, Copy, Debug, Default)]
pub struct CpuidResult {
    pub eax: u32,
    pub ebx: u32,
    pub ecx: u32,
    pub edx: u32,
}

/// Executes CPUID for the given leaf and sub-leaf.
pub fn cpuid(leaf: u32, subleaf: u32) -> CpuidResult {
    let (eax, ebx, ecx, edx): (u32, u32, u32, u32);
    // SAFETY: CPUID is available on every x86_64 CPU and only writes the four
    // result registers. RBX is reserved by the compiler, so it is saved and
    // restored around the instruction.
    unsafe {
        asm!(
            "mov {tmp:r}, rbx",
            "cpuid",
            "xchg {tmp:r}, rbx",
            tmp = out(reg) ebx,
            inout("eax") leaf => eax,
            inout("ecx") subleaf => ecx,
            out("edx") edx,
            options(nomem, nostack, preserves_flags)
        );
    }
    CpuidResult { eax, ebx, ecx, edx }
}

/// Reads a model-specific register.
///
/// # Safety
///
/// The MSR must exist on this CPU, otherwise a general protection fault is
/// raised.
#[inline]
pub unsafe fn rdmsr(msr: u32) -> u64 {
    let (low, high): (u32, u32);
    // SAFETY: guaranteed by the caller.
    unsafe { asm!("rdmsr", in("ecx") msr, out("eax") low, out("edx") high, options(nomem, nostack, preserves_flags)) }
    (high as u64) << 32 | low as u64
}

/// Writes a model-specific register.
///
/// # Safety
///
/// The MSR must exist and `value` must be valid for it. Many MSRs change how
/// the CPU executes code.
#[inline]
pub unsafe fn wrmsr(msr: u32, value: u64) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        asm!("wrmsr", in("ecx") msr, in("eax") value as u32, in("edx") (value >> 32) as u32,
             options(nostack, preserves_flags))
    }
}

/// Has everything written to memory so far be there for the other processors
/// before the next instruction. An ordinary write to a device does that by
/// itself; the write of a model-specific register that sends an interrupt does
/// not, and the one who gets the interrupt would not find what it is about.
#[inline]
pub fn fence_before_msr() {
    // SAFETY: the two instructions only wait. They are about memory, hence no
    // `nomem`.
    unsafe { asm!("mfence", "lfence", options(nostack, preserves_flags)) }
}

/// Reads CR0.
#[inline]
pub fn read_cr0() -> u64 {
    let value: u64;
    // SAFETY: reading a control register in ring 0 has no side effects.
    unsafe { asm!("mov {}, cr0", out(reg) value, options(nomem, nostack, preserves_flags)) }
    value
}

/// Writes CR0.
///
/// # Safety
///
/// Changing CR0 changes paging and protection behaviour of the CPU.
#[inline]
pub unsafe fn write_cr0(value: u64) {
    // SAFETY: guaranteed by the caller.
    unsafe { asm!("mov cr0, {}", in(reg) value, options(nostack, preserves_flags)) }
}

/// Reads CR2 (the faulting address of the last page fault).
#[inline]
pub fn read_cr2() -> u64 {
    let value: u64;
    // SAFETY: reading a control register in ring 0 has no side effects.
    unsafe { asm!("mov {}, cr2", out(reg) value, options(nomem, nostack, preserves_flags)) }
    value
}

/// Reads CR3 (the physical address of the active top-level page table).
#[inline]
pub fn read_cr3() -> u64 {
    let value: u64;
    // SAFETY: reading a control register in ring 0 has no side effects.
    unsafe { asm!("mov {}, cr3", out(reg) value, options(nomem, nostack, preserves_flags)) }
    value
}

/// Writes CR3, switching the active address space and flushing the TLB. Every
/// entry of a page table that was written before is in memory by then.
///
/// # Safety
///
/// `value` must point to a valid top-level page table that maps all code and
/// data the kernel is currently using.
#[inline]
pub unsafe fn write_cr3(value: u64) {
    // SAFETY: guaranteed by the caller.
    unsafe { asm!("mov cr3, {}", in(reg) value, options(nostack, preserves_flags)) }
}

/// Reads CR4.
#[inline]
pub fn read_cr4() -> u64 {
    let value: u64;
    // SAFETY: reading a control register in ring 0 has no side effects.
    unsafe { asm!("mov {}, cr4", out(reg) value, options(nomem, nostack, preserves_flags)) }
    value
}


/// Writes CR4.
///
/// # Safety
///
/// CR4 switches features of the CPU on and off; the caller must only set
/// bits that CPUID reports as supported and that the kernel is ready for.
#[inline]
pub unsafe fn write_cr4(value: u64) {
    // SAFETY: guaranteed by the caller.
    unsafe { asm!("mov cr4, {}", in(reg) value, options(nostack, preserves_flags)) }
}

/// Makes the CPU forget what it remembers about how one page is mapped. The
/// entry of the page has to be changed before, not after.
#[inline]
pub fn invalidate_page(address: u64) {
    // SAFETY: `invlpg` only drops a cached translation; the next access
    // reads the page tables again.
    unsafe { asm!("invlpg [{}]", in(reg) address, options(nostack, preserves_flags)) }
}

/// CR0: the CPU has a floating-point unit of its own to watch over.
const CR0_MONITOR_COPROCESSOR: u64 = 1 << 1;
/// CR0: the next floating-point or vector instruction raises an exception.
const CR0_TASK_SWITCHED: u64 = 1 << 3;
/// CR4: the kernel never runs code from pages a program can reach.
const CR4_SMEP: u64 = 1 << 20;
/// CR4: the kernel never reads or writes pages a program can reach.
const CR4_SMAP: u64 = 1 << 21;

/// What [`protect_from_programs`] switched on.
#[derive(Clone, Copy, Debug)]
pub struct ProgramProtection {
    /// Supervisor mode execution prevention.
    pub smep: bool,
    /// Supervisor mode access prevention.
    pub smap: bool,
}

/// Prepares the CPU for code that is not the kernel's.
///
/// Floating-point and vector instructions are made to trap. Neither the
/// kernel nor the programs use them, and no task switch saves their
/// registers: a program that used them anyway would spoil the registers of
/// another one, so it is ended at its first such instruction.
///
/// Where the CPU can do it, the kernel is also kept from running or touching
/// anything in the memory of a program by mistake. The kernel reaches the
/// memory of a program through its own map of physical memory, never through
/// the program's addresses, so this costs nothing.
pub fn protect_from_programs() -> ProgramProtection {
    let features = if cpuid(0, 0).eax >= 7 { cpuid(7, 0).ebx } else { 0 };
    let protection = ProgramProtection {
        smep: features & 1 << 7 != 0,
        smap: features & 1 << 20 != 0,
    };
    let mut cr4 = read_cr4();
    if protection.smep {
        cr4 |= CR4_SMEP;
    }
    if protection.smap {
        cr4 |= CR4_SMAP;
    }
    // SAFETY: the two bits of CR4 are only set where CPUID reports the
    // feature, and no kernel mapping carries the user bit, so neither can
    // make a kernel access fail. The kernel is built without floating-point
    // and vector instructions, so making them trap changes nothing for it.
    unsafe {
        write_cr4(cr4);
        write_cr0(read_cr0() | CR0_MONITOR_COPROCESSOR | CR0_TASK_SWITCHED);
    }
    protection
}

/// Lets floating-point and vector instructions through again. For the last
/// moments of a shutdown, when the firmware is asked to turn the machine off
/// or to reset it: firmware code is free to use those instructions.
pub fn allow_vector_instructions() {
    // SAFETY: no program runs any more when this is called, so there are no
    // registers left that could be spoiled.
    unsafe { asm!("clts", options(nostack, preserves_flags)) }
}
