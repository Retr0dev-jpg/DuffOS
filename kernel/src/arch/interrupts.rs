//! Interrupt Descriptor Table, low-level entry stubs and dispatch.
//!
//! All 256 vectors share one path. A tiny assembly stub per vector pushes the
//! vector number (and a zero in place of the error code for vectors where the
//! CPU does not push one), then jumps to common code that saves every general
//! purpose register and calls [`interrupt_dispatch`] with a pointer to the
//! saved state. That saved state is what the panic screen prints after a
//! fatal exception.
//!
//! A program reaches the kernel the same way: a system call is the software
//! interrupt [`SYSCALL_VECTOR`], the one gate that code in ring 3 may use.
//! The CPU changes to the kernel stack of the running task before it pushes
//! anything, so the stub finds itself on a sound stack whatever the program
//! did to its own.
//!
//! That is the short way. Where a processor needs more than that whenever a program
//! runs or stops running, the kernel takes the careful one ([`super::gate`]) instead.
//! It has stubs and a table of interrupts of its own, and which table a processor has
//! loaded decides which way it takes. From [`interrupt_dispatch`] on they are the same.

use core::arch::{asm, global_asm};
use core::mem::size_of;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::cpu;
use super::gate;
use super::gdt::{self, DescriptorTablePointer, KERNEL_CODE_SELECTOR};
use crate::irq;
use crate::sync::HardwareCell;

/// First of the 16 vectors that the interrupt controllers of the old PC would
/// use. They are masked, but may still raise a false interrupt.
pub const IRQ_BASE_VECTOR: u8 = 0x20;
/// Vector of the local APIC timer.
pub const TIMER_VECTOR: u8 = 0x40;
/// Vector of the local APIC error interrupt.
pub const APIC_ERROR_VECTOR: u8 = 0x41;
/// Vector with which one processor tells another that there is a task for it.
/// The vectors from 0x42 to 0x45 are for what processors tell each other, and
/// those of [`irq::VECTORS`] are for devices.
pub const RESCHEDULE_VECTOR: u8 = 0x42;
/// Vector with which one processor asks others to forget changed pages.
pub const FLUSH_VECTOR: u8 = 0x43;
/// Vector with which one processor tells another to halt.
pub const PARK_VECTOR: u8 = 0x44;
/// Vector with which one processor has others call a function.
pub const CALL_VECTOR: u8 = 0x45;
/// Vector the local APIC uses for spurious interrupts.
pub const SPURIOUS_VECTOR: u8 = 0xFF;
/// Vector of the system calls: the only one a program may raise itself.
pub const SYSCALL_VECTOR: u8 = duffos_abi::SYSCALL_VECTOR;

/// Vector numbers of the CPU exceptions the kernel treats specially.
pub mod vector {
    pub const NMI: u64 = 2;
    pub const BREAKPOINT: u64 = 3;
    pub const DOUBLE_FAULT: u64 = 8;
    pub const GENERAL_PROTECTION: u64 = 13;
    pub const PAGE_FAULT: u64 = 14;
    pub const MACHINE_CHECK: u64 = 18;
}

/// CPU state saved by the interrupt entry code, lowest address first.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct InterruptFrame {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rbx: u64,
    pub rax: u64,
    /// Interrupt vector number, pushed by the stub.
    pub vector: u64,
    /// Error code pushed by the CPU, or zero.
    pub error_code: u64,
    // Pushed by the CPU:
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

/// The stub of a vector, as a macro for the assembler, which goes on at `way`. Each stub is
/// padded to 16 bytes, so the one for vector N is 16 * N bytes behind the first. Vectors 8,
/// 10-14, 17, 21, 29 and 30 are the exceptions for which the CPU pushes an error code itself.
macro_rules! duffos_isr_stub {
    () => {
        r#"
    .altmacro
    .macro duffos_isr_stub vector, way
        .p2align 4
        .if (\vector == 8) || ((\vector >= 10) && (\vector <= 14)) || (\vector == 17) || (\vector == 21) || (\vector == 29) || (\vector == 30)
        .else
        push 0
        .endif
        push \vector
        jmp \way
    .endm
"#
    };
}
pub(super) use duffos_isr_stub;

global_asm!(
    duffos_isr_stub!(),
    r#"
    .text
    .p2align 4
    .global duffos_isr_stubs
    duffos_isr_stubs:
    .set duffos_isr_vector, 0
    .rept 256
        duffos_isr_stub %duffos_isr_vector, duffos_isr_common
        .set duffos_isr_vector, duffos_isr_vector + 1
    .endr

    .p2align 4
    duffos_isr_common:
        push rax
        push rbx
        push rcx
        push rdx
        push rsi
        push rdi
        push rbp
        push r8
        push r9
        push r10
        push r11
        push r12
        push r13
        push r14
        push r15
        cld
        // A program may have set the flag that lets the kernel touch the
        // memory of programs (AC); the kernel runs without it.
        pushfq
        and qword ptr [rsp], -0x40001
        popfq
        mov rdi, rsp
        call {dispatch}
        pop r15
        pop r14
        pop r13
        pop r12
        pop r11
        pop r10
        pop r9
        pop r8
        pop rbp
        pop rdi
        pop rsi
        pop rdx
        pop rcx
        pop rbx
        pop rax
        add rsp, 16
        iretq
    .purgem duffos_isr_stub
    .noaltmacro
    "#,
    dispatch = sym interrupt_dispatch,
);

unsafe extern "C" {
    /// First entry stub; see the assembly above.
    static duffos_isr_stubs: u8;
}

/// Size of one entry stub in bytes (the `.p2align 4` in the assembly).
const STUB_SIZE: u64 = 16;

/// One 16-byte IDT gate descriptor.
#[repr(C)]
#[derive(Clone, Copy)]
struct GateDescriptor {
    offset_low: u16,
    selector: u16,
    ist: u8,
    type_attributes: u8,
    offset_middle: u16,
    offset_high: u32,
    reserved: u32,
}

impl GateDescriptor {
    const MISSING: Self = Self {
        offset_low: 0,
        selector: 0,
        ist: 0,
        type_attributes: 0,
        offset_middle: 0,
        offset_high: 0,
        reserved: 0,
    };

    /// Present 64-bit interrupt gate (interrupts stay masked in the handler).
    /// `from_programs` lets code in ring 3 raise the interrupt itself.
    fn interrupt_gate(handler: u64, ist: u8, from_programs: bool) -> Self {
        Self {
            offset_low: handler as u16,
            selector: KERNEL_CODE_SELECTOR,
            ist,
            type_attributes: if from_programs { 0xEE } else { 0x8E },
            offset_middle: (handler >> 16) as u16,
            offset_high: (handler >> 32) as u32,
            reserved: 0,
        }
    }
}

/// A table of interrupts, alone in its page.
#[repr(C, align(4096))]
struct Table([GateDescriptor; 256]);

const NO_TABLE: Table = Table([GateDescriptor::MISSING; 256]);
/// The table for the short way.
static IDT: HardwareCell<Table> = HardwareCell::new(NO_TABLE);
/// That for the careful one ([`gate`]).
static IDT_OF_THE_GATE: HardwareCell<Table> = HardwareCell::new(NO_TABLE);

/// Signature of a handler of the processor's own interrupts: the timer, errors
/// of its APIC, and what processors tell each other. Those of devices are in
/// [`crate::irq`].
pub type Handler = fn(&mut InterruptFrame);

/// Registered handlers for vectors 32..=255, stored as function addresses
/// (zero means none).
static HANDLERS: [AtomicUsize; 256] = [const { AtomicUsize::new(0) }; 256];

static BREAKPOINTS: AtomicU64 = AtomicU64::new(0);
static SPURIOUS: AtomicU64 = AtomicU64::new(0);
static UNHANDLED: AtomicU64 = AtomicU64::new(0);

/// Builds both tables and loads the one for the short way. Every vector gets a gate in each,
/// so no interrupt can ever hit a missing descriptor.
///
/// Must be called once during single-threaded boot, after [`gdt::init`].
pub fn init() {
    // The symbol is defined by the assembly above; only its address is used.
    let stubs = &raw const duffos_isr_stubs as u64;
    for (table, stubs, stacks) in [(&IDT, stubs, 0), (&IDT_OF_THE_GATE, gate::code(), gdt::IST_OF_THE_GATE)] {
        for vector in 0..256u64 {
            let ist = match vector {
                vector::DOUBLE_FAULT => gdt::IST_DOUBLE_FAULT + stacks,
                vector::NMI => gdt::IST_NMI + stacks,
                vector::MACHINE_CHECK => gdt::IST_MACHINE_CHECK + stacks,
                _ => 0,
            };
            // A program that raises any other vector itself gets a general
            // protection fault, which ends it.
            let from_programs = vector == SYSCALL_VECTOR as u64;
            let gate = GateDescriptor::interrupt_gate(stubs + vector * STUB_SIZE, ist, from_programs);
            // SAFETY: single-threaded boot with interrupts masked; neither table is
            // loaded yet, so nothing reads it concurrently.
            unsafe { (*table.get()).0[vector as usize] = gate };
        }
    }
    load();
}

/// The table that belongs to the way the kernel takes.
fn table() -> u64 {
    if gate::is_used() { table_of_the_gate() } else { IDT.get() as u64 }
}

/// Address of the table for the short way, for tests.
#[cfg(feature = "crash-test")]
pub fn table_of_the_short_way() -> u64 {
    IDT.get() as u64
}

/// Address of the table for the careful way.
pub fn table_of_the_gate() -> u64 {
    IDT_OF_THE_GATE.get() as u64
}

/// Makes this processor use the table that belongs to the way the kernel takes. All of them
/// share it.
pub fn load() {
    let pointer = DescriptorTablePointer {
        limit: (size_of::<Table>() - 1) as u16,
        base: table(),
    };
    // SAFETY: both tables are `static`, and were filled in by `init` before any other
    // processor was started.
    unsafe { asm!("lidt [{}]", in(reg) &pointer, options(readonly, nostack, preserves_flags)) };
}

/// Reads the IDT register back from the CPU and checks that it points at the
/// kernel's table.
pub fn is_loaded() -> bool {
    let mut pointer = DescriptorTablePointer { limit: 0, base: 0 };
    // SAFETY: `sidt` stores ten bytes into `pointer`.
    unsafe { asm!("sidt [{}]", in(reg) &mut pointer, options(nostack, preserves_flags)) };
    let base = pointer.base;
    base == table()
}

/// Installs the handler for an interrupt vector (32..=254).
pub fn register_handler(vector: u8, handler: Handler) {
    if vector >= 32 && vector != SPURIOUS_VECTOR && vector != SYSCALL_VECTOR {
        HANDLERS[vector as usize].store(handler as usize, Ordering::Release);
    }
}

/// Removes the handler of an interrupt vector.
pub fn unregister_handler(vector: u8) {
    HANDLERS[vector as usize].store(0, Ordering::Release);
}

/// Raises a breakpoint exception and checks that the handler ran and returned
/// to the next instruction. Proves that the IDT, the entry stubs and `iretq`
/// work before anything depends on them. Then writes a register that refuses it,
/// which must not stop the kernel.
pub fn self_test() -> bool {
    /// The rights of pages of the kernel by their keys (IA32_PKRS). Where it
    /// exists, its upper half has to be zero.
    const PROTECTION_KEYS: u32 = 0x6E1;
    let before = BREAKPOINTS.load(Ordering::SeqCst);
    // SAFETY: the breakpoint handler only increments a counter and returns.
    // The counter is memory, hence no `nomem`.
    unsafe { asm!("int3", options(nostack)) };
    // Some virtual machines let every write pass, so the answer says nothing.
    // What counts is that the kernel goes on.
    // SAFETY: no processor takes the value.
    unsafe { cpu::try_wrmsr(PROTECTION_KEYS, 1 << 32) };
    BREAKPOINTS.load(Ordering::SeqCst) == before + 1
}

/// Number of interrupts that arrived on vectors without a handler.
pub fn unhandled_count() -> u64 {
    UNHANDLED.load(Ordering::Relaxed)
}

/// Number of spurious local APIC interrupts.
pub fn spurious_count() -> u64 {
    SPURIOUS.load(Ordering::Relaxed)
}

/// Common Rust entry point for every interrupt and exception, whichever way the kernel
/// takes.
pub(super) extern "sysv64" fn interrupt_dispatch(frame: &mut InterruptFrame) {
    let vector = frame.vector;
    // The two low bits of the code segment are the ring the CPU was in.
    let from_program = frame.cs & 3 == 3;
    if vector < 32 {
        // What a program does wrong ends the program, unless it only wanted a page
        // that is on the disk. The three exceptions
        // that say the machine itself is in trouble stop the system wherever
        // they arrive.
        let machine = matches!(vector, vector::NMI | vector::DOUBLE_FAULT | vector::MACHINE_CHECK);
        if vector == vector::NMI {
            // Another processor may be showing the panic screen, and this is how
            // it stops the others.
            crate::panic::stop_for_another();
            #[cfg(feature = "crash-test")]
            if crate::user::gate_test::is_expected(frame) {
                return;
            }
        }
        if from_program && !machine {
            crate::user::fault(frame);
            return;
        }
        if vector == vector::BREAKPOINT {
            BREAKPOINTS.fetch_add(1, Ordering::SeqCst);
            return;
        }
        if vector == vector::GENERAL_PROTECTION
            && let Some(way_on) = cpu::way_on_after(frame.rip)
        {
            // The kernel has tried a register that this processor does not have.
            frame.rip = way_on;
            return;
        }
        crate::panic::fatal_exception(frame);
    }
    if vector == SPURIOUS_VECTOR as u64 {
        // Spurious interrupts must not be acknowledged.
        SPURIOUS.fetch_add(1, Ordering::Relaxed);
        return;
    }
    if vector == SYSCALL_VECTOR as u64 {
        // Not a device: there is nothing to acknowledge.
        if from_program {
            crate::user::syscall::handle(frame);
        } else {
            UNHANDLED.fetch_add(1, Ordering::Relaxed);
        }
        return;
    }

    super::idle::end_of_rest();
    let number = (vector & 0xFF) as u8;
    if irq::VECTORS.contains(&number) {
        // A device. Its handlers come first here, and then the
        // acknowledgement, see there.
        if !irq::dispatch(number) {
            UNHANDLED.fetch_add(1, Ordering::Relaxed);
            return;
        }
    } else {
        // Acknowledge first. The handler runs with interrupts masked, so this
        // cannot cause nesting, and it lets the timer handler switch tasks
        // without leaving the interrupt marked as in service.
        super::apic::end_of_interrupt();

        let handler = HANDLERS[number as usize].load(Ordering::Acquire);
        if handler == 0 {
            UNHANDLED.fetch_add(1, Ordering::Relaxed);
            return;
        }
        // SAFETY: the only non-zero values ever stored are `Handler` function
        // pointers, in `register_handler`.
        let handler: Handler = unsafe { core::mem::transmute(handler) };
        handler(frame);
    }
    // The handler may have made a task ready, or the time of the running
    // task may be up. Everything about this interrupt is done at this point,
    // so the switch can happen right here: the interrupted task continues
    // from this line when it gets the CPU back.
    crate::task::make_room();
    // On the way back into a program: this is where a program is ended that
    // somebody wants ended. It holds nothing of the kernel's at this moment.
    if from_program {
        crate::user::at_border();
    }
}

/// Human-readable name of a CPU exception vector.
pub fn exception_name(vector: u64) -> &'static str {
    match vector {
        0 => "Divide error (#DE)",
        1 => "Debug exception (#DB)",
        2 => "Non-maskable interrupt (NMI)",
        3 => "Breakpoint (#BP)",
        4 => "Overflow (#OF)",
        5 => "Bound range exceeded (#BR)",
        6 => "Invalid opcode (#UD)",
        7 => "Device not available (#NM)",
        8 => "Double fault (#DF)",
        10 => "Invalid TSS (#TS)",
        11 => "Segment not present (#NP)",
        12 => "Stack-segment fault (#SS)",
        13 => "General protection fault (#GP)",
        14 => "Page fault (#PF)",
        16 => "x87 floating-point exception (#MF)",
        17 => "Alignment check (#AC)",
        18 => "Machine check (#MC)",
        19 => "SIMD floating-point exception (#XM)",
        20 => "Virtualization exception (#VE)",
        21 => "Control protection exception (#CP)",
        28 => "Hypervisor injection exception (#HV)",
        29 => "VMM communication exception (#VC)",
        30 => "Security exception (#SX)",
        _ => "Reserved exception",
    }
}
