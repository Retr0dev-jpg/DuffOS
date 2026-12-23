//! The registers for floating-point numbers and vectors.
//!
//! They belong to the programs. The kernel is built without the instructions
//! that use them, so they are still those of the program when it is in the
//! kernel, and nothing has to be put away on the way in and out. Only when the
//! processor goes on with another task are they saved, and loaded before the
//! next program runs ([`switch`]). A thread begins with a clean set, so none
//! sees what another one has calculated.
//!
//! They are saved each time a program leaves the processor, and not first when
//! somebody else wants them. The processor can be told to report the first use
//! of them (CR0.TS), and systems used to wait for that. But a processor that
//! guesses what comes next gives a program the numbers of another one before it
//! reports anything, and they can be made visible (CVE-2018-3665). What is left
//! out is loading what is in the registers still, when a program comes back to
//! a processor where no other one has run.
//!
//! Firmware uses the registers as it likes, and so may a part of the kernel one
//! day that calculates much. [`lend`] is the only way to it: it puts away what
//! is in them and brings it back.

use core::arch::asm;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use duffos_kcore::fpu::{Answer, Clean, ROOM, Support};

use super::cpu::{self, IrqGuard};
use super::percpu::{self, PerCpu};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::phys;
use crate::sync::InitCell;

/// CR0: `wait` reports what other x87 instructions do, see `CR0_TASK_SWITCHED`.
const CR0_MONITOR_COPROCESSOR: u64 = 1 << 1;
/// CR0: there is no unit for these registers, and each of the instructions is
/// reported.
const CR0_EMULATION: u64 = 1 << 2;
/// CR0: the next of the instructions is reported.
const CR0_TASK_SWITCHED: u64 = 1 << 3;
/// CR0: a mistake in an x87 calculation is reported as an exception, and not
/// with an interrupt, as it was on the first PCs.
const CR0_NUMERIC_ERROR: u64 = 1 << 5;
/// CR4: the kernel saves the SSE registers.
const CR4_OSFXSR: u64 = 1 << 9;
/// CR4: the kernel handles the exception for a mistake in an SSE calculation.
const CR4_OSXMMEXCPT: u64 = 1 << 10;
/// CR4: the kernel saves the registers with `xsave`.
const CR4_OSXSAVE: u64 = 1 << 18;

const _: () = assert!(ROOM == PAGE_SIZE as usize);

/// What the processors have. Set once by [`init`].
static SUPPORT: InitCell<Support> = InitCell::new();

/// The registers of a thread that has not calculated anything yet.
static CLEAN: Clean = Clean::new();

/// Where the registers of one thread are while they are not in a processor: a
/// frame of memory.
pub struct Area {
    frame: u64,
}

impl Area {
    /// A clean set of registers. `None` if there is no memory for it.
    pub fn new() -> Option<Self> {
        let frame = phys::alloc_zeroed_frame()?;
        let clean = CLEAN.bytes();
        // SAFETY: the frame was just allocated, so nothing else references it.
        // It is identity mapped like all RAM, and longer than what is copied.
        unsafe { core::ptr::copy_nonoverlapping(clean.as_ptr(), frame as *mut u8, clean.len()) };
        Some(Self { frame })
    }
}

impl Drop for Area {
    fn drop(&mut self) {
        // The thread is over, so no processor saves its registers any more. One
        // of them may still have them, but nobody asks for those again.
        phys::free_frames(self.frame, 1);
    }
}

/// What [`switch`] has to know of a task: where its registers are.
pub struct Registers {
    /// Address of the [`Area`]; zero for a task that is not a program.
    area: AtomicU64,
    /// The processor they were loaded into last, plus one; zero before the
    /// first time.
    loaded_in: AtomicUsize,
}

impl Registers {
    pub const fn new() -> Self {
        Self {
            area: AtomicU64::new(0),
            loaded_in: AtomicUsize::new(0),
        }
    }

    /// The registers are those of a new task now, which has not run yet. The
    /// area must stay until the task is over.
    pub fn prepare(&self, area: Option<&Area>) {
        self.area.store(area.map_or(0, |area| area.frame), Ordering::Relaxed);
        self.loaded_in.store(0, Ordering::Relaxed);
    }
}

fn detect() -> Support {
    Support::of(|leaf, part| {
        let answer = cpu::cpuid(leaf, part);
        Answer {
            eax: answer.eax,
            ebx: answer.ebx,
            ecx: answer.ecx,
            edx: answer.edx,
        }
    })
}

/// Finds out what the processor has and lets programs use it. Must be called
/// before the first program is created.
pub fn init() -> Support {
    let support = *SUPPORT.get().unwrap_or(&detect());
    // A second call finds the same, and nothing to store.
    let _ = SUPPORT.set(support);
    init_this_cpu(support);
    support
}

/// Lets programs use the registers on this processor, which is a further one.
/// Returns whether it can be used: it must have what the first one has, or a
/// program that goes on here would find instructions missing, or its registers.
pub fn join_this_cpu() -> bool {
    let Some(&support) = SUPPORT.get() else {
        // There are no programs on this computer.
        return true;
    };
    let alike = detect() == support;
    if alike {
        init_this_cpu(support);
    }
    alike
}

/// Lets programs use the registers on this processor.
fn init_this_cpu(support: Support) {
    let _irq = IrqGuard::new();
    let mut cr4 = cpu::read_cr4() | CR4_OSFXSR | CR4_OSXMMEXCPT;
    if support.has_xsave() {
        cr4 |= CR4_OSXSAVE;
    }
    let cr0 = cpu::read_cr0() | CR0_MONITOR_COPROCESSOR | CR0_NUMERIC_ERROR;
    // SAFETY: every 64-bit processor has SSE, and `xsave` is switched on only
    // where CPUID reports it. The kernel uses none of the instructions, and
    // saves the registers of those who do from here on. Interrupts are masked,
    // so nothing on this processor changes the two registers in between. The
    // parts in XCR0 are ones that the processor has, in a combination that it
    // takes. The clean set may be loaded at any time: no program has run yet
    // whose registers would be lost.
    unsafe {
        cpu::write_cr4(cr4);
        cpu::write_cr0(cr0 & !(CR0_EMULATION | CR0_TASK_SWITCHED));
        if support.has_xsave() {
            choose_parts(support.parts);
        }
        load(support, CLEAN.bytes().as_ptr() as u64);
    }
    // A processor that is started again has nothing left of what it had.
    percpu::this().registers_loaded.store(0, Ordering::Relaxed);
}

/// Writes XCR0, which says which parts of the registers are in use.
///
/// # Safety
///
/// The processor must have `xsave`, switched on in CR4, and all of the parts.
unsafe fn choose_parts(parts: u64) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        asm!("xsetbv", in("ecx") 0, in("eax") parts as u32, in("edx") (parts >> 32) as u32,
             options(nostack, preserves_flags));
    }
}

/// Puts the registers away at the address `area`.
///
/// # Safety
///
/// `area` must be the address of an [`Area`], and interrupts must be masked.
unsafe fn save(support: Support, area: u64) {
    // All parts that are in use: the processor leaves out the others by itself.
    const ALL: u32 = u32::MAX;
    // SAFETY: guaranteed by the caller; `support` says that the processor has
    // the instruction, and that what it writes fits into an area.
    unsafe {
        if support.xsaveopt {
            asm!("xsaveopt64 [{}]", in(reg) area, in("eax") ALL, in("edx") ALL, options(nostack, preserves_flags));
        } else if support.has_xsave() {
            asm!("xsave64 [{}]", in(reg) area, in("eax") ALL, in("edx") ALL, options(nostack, preserves_flags));
        } else {
            asm!("fxsave64 [{}]", in(reg) area, options(nostack, preserves_flags));
        }
    }
}

/// Fills the registers with what is at the address `area`.
///
/// # Safety
///
/// `area` must be the address of an [`Area`] or that of [`CLEAN`]. What was in
/// the registers must be saved, or not be needed any more.
unsafe fn load(support: Support, area: u64) {
    const ALL: u32 = u32::MAX;
    // SAFETY: guaranteed by the caller. What is in an area was written there by
    // `save` or is the clean set, and the processor takes back both.
    unsafe {
        if support.leaves_x87_address {
            // Sets the address of the last x87 instruction to zero.
            asm!("fninit", options(nostack, preserves_flags));
        }
        if support.has_xsave() {
            asm!("xrstor64 [{}]", in(reg) area, in("eax") ALL, in("edx") ALL, options(nostack, preserves_flags));
        } else {
            asm!("fxrstor64 [{}]", in(reg) area, options(nostack, preserves_flags));
        }
    }
}

/// The processor `cpu`, which is this one, goes from one task to another: puts
/// away the registers of the one that leaves, and fills them with those of the
/// next one, if they are programs. Interrupts are masked.
///
/// The next task must not be on another processor any more. What that one had in
/// its registers has been saved by then.
pub fn switch(cpu: &PerCpu, previous: &Registers, next: &Registers) {
    let Some(&support) = SUPPORT.get() else {
        // There are no programs yet.
        return;
    };
    let area = previous.area.load(Ordering::Relaxed);
    if area != 0 {
        // SAFETY: the area is there until the task is over, and it is about to
        // leave this processor. Interrupts are masked.
        unsafe { save(support, area) };
    }
    let area = next.area.load(Ordering::Relaxed);
    cpu.registers_of_running.store(area, Ordering::Relaxed);
    if area == 0 {
        // What is in the registers stays there for the case that the same
        // program comes back.
        return;
    }
    let here = percpu::index() + 1;
    // Both have to say so: another program may have been here meanwhile, and
    // this one may have been elsewhere and have calculated on.
    if cpu.registers_loaded.load(Ordering::Relaxed) == area && next.loaded_in.load(Ordering::Relaxed) == here {
        return;
    }
    // SAFETY: the area is there until the task is over. What was in the
    // registers was saved when its program left this processor.
    unsafe { load(support, area) };
    cpu.registers_loaded.store(area, Ordering::Relaxed);
    next.loaded_in.store(here, Ordering::Relaxed);
}

/// Lets `f` use the registers, which are clean when it begins, and brings back
/// what was in them. The only way for firmware and for the kernel itself to use
/// them.
///
/// Interrupts are masked meanwhile: a task switch would take what `f` has in the
/// registers for the numbers of a program. So `f` must not take long, and must
/// not wait for anything.
pub fn lend<R>(f: impl FnOnce() -> R) -> R {
    let _irq = IrqGuard::new();
    let Some(&support) = SUPPORT.get() else {
        // Nobody has anything in them yet, and they are as the firmware has
        // left them.
        return f();
    };
    let cpu = percpu::this();
    assert!(
        !cpu.registers_lent.swap(true, Ordering::Relaxed),
        "the vector registers are lent already"
    );
    // The program whose task this is, if it is one: it is in the kernel for a
    // moment, and its numbers are in the registers.
    let area = cpu.registers_of_running.load(Ordering::Relaxed);
    let clean = CLEAN.bytes().as_ptr() as u64;
    // SAFETY: the area of the task that runs is there as long as it does.
    // Interrupts are masked.
    unsafe {
        if area != 0 {
            save(support, area);
        }
        load(support, clean);
    }
    let result = f();
    // SAFETY: what `f` has left in the registers is nobody's. The area is as
    // above, and the numbers of any other program were saved when it left.
    unsafe { load(support, if area == 0 { clean } else { area }) };
    cpu.registers_loaded.store(area, Ordering::Relaxed);
    cpu.registers_lent.store(false, Ordering::Relaxed);
    result
}

/// Leaves other numbers in every register that every processor has, as
/// firmware might. Only to be called through [`lend`], to prove that it does
/// what it says.
pub fn spoil() {
    /// Every exception is masked, results are cut off instead of rounded, and
    /// small numbers become zero.
    static MXCSR: u32 = 0xFF80;
    /// The same for x87, with less exact results.
    static CONTROL: u16 = 0x0C7F;
    // SAFETY: the registers were lent, so nobody else has anything in them.
    // The instructions read the two numbers above, and write nothing.
    unsafe {
        asm!(
            "pcmpeqd xmm0, xmm0",
            "movdqa xmm1, xmm0",
            "movdqa xmm2, xmm0",
            "movdqa xmm3, xmm0",
            "movdqa xmm4, xmm0",
            "movdqa xmm5, xmm0",
            "movdqa xmm6, xmm0",
            "movdqa xmm7, xmm0",
            "movdqa xmm8, xmm0",
            "movdqa xmm9, xmm0",
            "movdqa xmm10, xmm0",
            "movdqa xmm11, xmm0",
            "movdqa xmm12, xmm0",
            "movdqa xmm13, xmm0",
            "movdqa xmm14, xmm0",
            "movdqa xmm15, xmm0",
            "ldmxcsr [{mxcsr}]",
            "fninit",
            "fldpi",
            "fldpi",
            "fldcw [{control}]",
            mxcsr = in(reg) &raw const MXCSR,
            control = in(reg) &raw const CONTROL,
            options(nostack, preserves_flags)
        );
    }
}
