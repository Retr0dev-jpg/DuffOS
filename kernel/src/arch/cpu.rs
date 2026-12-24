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

use core::arch::{asm, global_asm};
use core::marker::PhantomData;

use duffos_kcore::fpu::Answer;
/// Goes between the check of a number that a program has chosen and its first
/// use as a place in memory; see there.
pub use duffos_kcore::speculation::barrier as speculation_barrier;

/// RFLAGS interrupt-enable bit.
pub(super) const RFLAGS_IF: u64 = 1 << 9;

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

/// Writes everything that is only in the caches of this processor to memory. That
/// takes long, up to a few thousandths of a second.
pub fn write_back_caches() {
    // SAFETY: what is in memory afterwards is what every processor saw before.
    unsafe { asm!("wbinvd", options(nostack, preserves_flags)) }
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
/// If meanwhile a task was made ready that goes before the one that runs, that one makes
/// room for it as soon as the guard is dropped, as it would if an interrupt had made it
/// ready in the moment after that.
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
            crate::task::make_room();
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

impl From<CpuidResult> for Answer {
    fn from(result: CpuidResult) -> Self {
        let CpuidResult { eax, ebx, ecx, edx } = result;
        Answer { eax, ebx, ecx, edx }
    }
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

// Reading and writing a model-specific register that may not be there. System V
// calling convention: the number of the register (RDI) and what is to be written
// (RSI). What comes back is an `MsrAnswer`: the value in RAX, and in RDX whether
// the processor has done it. If it refuses, it raises a general protection fault
// at the one instruction, and `way_on_after` sends it to the last part.
global_asm!(
    r#"
    .text
    .p2align 4
    .global duffos_try_rdmsr
    duffos_try_rdmsr:
        mov ecx, edi
    .global duffos_rdmsr_that_may_fail
    duffos_rdmsr_that_may_fail:
        rdmsr
        shl rdx, 32
        or rax, rdx
        mov edx, 1
        ret

    .p2align 4
    .global duffos_try_wrmsr
    duffos_try_wrmsr:
        mov ecx, edi
        mov rax, rsi
        mov rdx, rsi
        shr rdx, 32
    .global duffos_wrmsr_that_may_fail
    duffos_wrmsr_that_may_fail:
        wrmsr
        mov edx, 1
        ret

    .global duffos_msr_refused
    duffos_msr_refused:
        xor eax, eax
        xor edx, edx
        ret
    "#
);

/// What the two functions below return.
#[repr(C)]
struct MsrAnswer {
    value: u64,
    /// Zero if the processor has refused.
    done: u64,
}

unsafe extern "sysv64" {
    // See the assembly above.
    fn duffos_try_rdmsr(msr: u32) -> MsrAnswer;
    fn duffos_try_wrmsr(msr: u32, value: u64) -> MsrAnswer;
    // Of these only the addresses are used.
    static duffos_rdmsr_that_may_fail: u8;
    static duffos_wrmsr_that_may_fail: u8;
    static duffos_msr_refused: u8;
}

/// Reads a model-specific register that may not be there: some are announced by
/// nothing, and a virtual machine may announce one and refuse it all the same.
/// The handlers of exceptions must be installed.
pub fn try_rdmsr(msr: u32) -> Option<u64> {
    // SAFETY: reading a register has no side effects, and where there is none the
    // exception is taken care of (`way_on_after`).
    let answer = unsafe { duffos_try_rdmsr(msr) };
    (answer.done != 0).then_some(answer.value)
}

/// Writes a model-specific register that may not be there, or may not take the
/// value. Returns whether it was written. The handlers of exceptions must be
/// installed.
///
/// # Safety
///
/// If the register exists and takes the value, that must be right for the kernel.
/// Many of them change how the CPU executes code.
pub unsafe fn try_wrmsr(msr: u32, value: u64) -> bool {
    // SAFETY: guaranteed by the caller; and as above.
    unsafe { duffos_try_wrmsr(msr, value) }.done != 0
}

/// Where the kernel goes on after a general protection fault at `address`, if the
/// instruction there is one of the two that may fail.
pub fn way_on_after(address: u64) -> Option<u64> {
    let may_fail = [&raw const duffos_rdmsr_that_may_fail, &raw const duffos_wrmsr_that_may_fail];
    may_fail.iter().any(|&place| place as u64 == address).then_some(&raw const duffos_msr_refused as u64)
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

/// CR4: a program cannot ask where the kernel has its tables (`sgdt`, `sidt`,
/// `sldt`, `str`, `smsw`).
const CR4_UMIP: u64 = 1 << 11;
/// CR4: programs may change where FS and GS point without asking the kernel.
const CR4_FSGSBASE: u64 = 1 << 16;
/// CR4: the kernel never runs code from pages a program can reach.
const CR4_SMEP: u64 = 1 << 20;
/// CR4: the kernel never reads or writes pages a program can reach.
const CR4_SMAP: u64 = 1 << 21;

/// The register with the switches of 64-bit mode.
pub const EFER: u32 = 0xC000_0080;
/// EFER: there is the instruction `syscall`.
const EFER_SYSCALL: u64 = 1 << 0;
/// The segment that the instruction `sysenter` goes to. There is no such instruction while
/// it is zero.
const SYSENTER_SEGMENT: u32 = 0x174;

/// What [`protect_from_programs`] switched on.
#[derive(Clone, Copy, Debug)]
pub struct ProgramProtection {
    /// Supervisor mode execution prevention.
    pub smep: bool,
    /// Supervisor mode access prevention.
    pub smap: bool,
    /// User mode instruction prevention.
    pub umip: bool,
}

/// Prepares the CPU for code that is not the kernel's: where the CPU can do
/// it, the kernel is kept from running or touching anything in the memory of a
/// program by mistake. The kernel reaches the memory of a program through its
/// own map of physical memory, never through the program's addresses, so this
/// costs nothing. And a program is kept from asking the CPU where the tables of
/// the kernel are, which would help it to find what it is not to know, and from
/// changing where FS and GS point, which it has to tell the kernel, so that each
/// thread gets back what it had. Nor is there any way into the kernel but interrupts: the
/// two instructions that are others lead to where the firmware has said, if it has used them,
/// in ring 0, and with the page tables and the stack of the program.
pub fn protect_from_programs() -> ProgramProtection {
    let features = if cpuid(0, 0).eax >= 7 { cpuid(7, 0) } else { CpuidResult::default() };
    let protection = ProgramProtection {
        smep: features.ebx & 1 << 7 != 0,
        smap: features.ebx & 1 << 20 != 0,
        umip: features.ecx & 1 << 2 != 0,
    };
    let mut cr4 = read_cr4() & !CR4_FSGSBASE;
    if protection.smep {
        cr4 |= CR4_SMEP;
    }
    if protection.smap {
        cr4 |= CR4_SMAP;
    }
    if protection.umip {
        cr4 |= CR4_UMIP;
    }
    // SAFETY: the three bits of CR4 are only set where CPUID reports the
    // feature, and no kernel mapping carries the user bit, so the first two
    // cannot make a kernel access fail. The third is about programs alone, and so is
    // the one that is cleared: the kernel does not use the instructions it allows.
    unsafe { write_cr4(cr4) };
    // SAFETY: every processor that runs 64-bit code has the first register, and the kernel does
    // not use the instruction. Not every one needs to have the second.
    unsafe {
        wrmsr(EFER, rdmsr(EFER) & !EFER_SYSCALL);
        try_wrmsr(SYSENTER_SEGMENT, 0);
    }
    protection
}
