//! CPU control: interrupt flag, control registers, MSRs, CPUID, TSC.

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

/// Disables maskable interrupts.
#[inline]
pub fn disable_interrupts() {
    // SAFETY: masking interrupts cannot violate memory safety.
    unsafe { asm!("cli", options(nomem, nostack)) }
}

/// Enables maskable interrupts.
///
/// # Safety
///
/// A valid IDT must be loaded and the caller must not be inside a critical
/// section that relies on interrupts being masked.
#[inline]
pub unsafe fn enable_interrupts() {
    // SAFETY: guaranteed by the caller.
    unsafe { asm!("sti", options(nomem, nostack)) }
}

/// Halts the CPU until the next interrupt.
#[inline]
pub fn halt() {
    // SAFETY: `hlt` only pauses execution.
    unsafe { asm!("hlt", options(nomem, nostack, preserves_flags)) }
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
             options(nomem, nostack, preserves_flags))
    }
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
    unsafe { asm!("mov cr0, {}", in(reg) value, options(nomem, nostack, preserves_flags)) }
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

/// Writes CR3, switching the active address space and flushing the TLB.
///
/// # Safety
///
/// `value` must point to a valid top-level page table that maps all code and
/// data the kernel is currently using.
#[inline]
pub unsafe fn write_cr3(value: u64) {
    // SAFETY: guaranteed by the caller.
    unsafe { asm!("mov cr3, {}", in(reg) value, options(nomem, nostack, preserves_flags)) }
}

/// Reads CR4.
#[inline]
pub fn read_cr4() -> u64 {
    let value: u64;
    // SAFETY: reading a control register in ring 0 has no side effects.
    unsafe { asm!("mov {}, cr4", out(reg) value, options(nomem, nostack, preserves_flags)) }
    value
}

