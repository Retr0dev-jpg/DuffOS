//! Global Descriptor Table and Task State Segment.
//!
//! Long mode needs very little segmentation: a code segment and a data
//! segment for the kernel, the same pair for the programs, and a TSS. The
//! TSS matters twice. It holds the Interrupt Stack Table: dedicated stacks
//! for the exceptions that must work even when the current kernel stack is
//! unusable (double fault, NMI, machine check). And it holds the stack the
//! CPU switches to when an interrupt arrives while a program runs: the
//! kernel stack of the task that the program is, which the scheduler puts
//! there at every task switch ([`set_kernel_stack`]).
//!
//! The order of the segments (kernel code, kernel data, user data, user
//! code) is the one the `syscall` and `sysret` instructions expect, so that
//! they could be used one day without moving a selector.

use core::arch::asm;
use core::mem::size_of;

use crate::sync::HardwareCell;

/// Selector of the kernel code segment.
pub const KERNEL_CODE_SELECTOR: u16 = 0x08;
/// Selector of the kernel data segment.
pub const KERNEL_DATA_SELECTOR: u16 = 0x10;
/// Selector of the data segment of the programs, as a program holds it:
/// with privilege level 3 asked for.
pub const USER_DATA_SELECTOR: u16 = 0x18 | 3;
/// Selector of the code segment of the programs, as a program holds it.
pub const USER_CODE_SELECTOR: u16 = 0x20 | 3;
/// Selector of the task state segment.
const TSS_SELECTOR: u16 = 0x28;

/// Interrupt Stack Table slot used by the double fault handler.
pub const IST_DOUBLE_FAULT: u8 = 1;
/// Interrupt Stack Table slot used by the NMI handler.
pub const IST_NMI: u8 = 2;
/// Interrupt Stack Table slot used by the machine check handler.
pub const IST_MACHINE_CHECK: u8 = 3;

/// Size of each emergency stack. The panic screen is rendered on these.
const IST_STACK_SIZE: usize = 32 * 1024;

/// 64-bit Task State Segment (Intel SDM vol. 3, figure 8-11).
#[repr(C, packed)]
struct TaskStateSegment {
    reserved0: u32,
    privilege_stacks: [u64; 3],
    reserved1: u64,
    interrupt_stacks: [u64; 7],
    reserved2: u64,
    reserved3: u16,
    io_map_base: u16,
}

#[repr(C, align(16))]
struct EmergencyStack([u8; IST_STACK_SIZE]);

/// Operand of `lgdt` / `lidt`.
#[repr(C, packed)]
pub struct DescriptorTablePointer {
    pub limit: u16,
    pub base: u64,
}

struct Tables {
    /// Null, kernel code, kernel data, user data, user code, TSS (two
    /// slots).
    gdt: [u64; 7],
    tss: TaskStateSegment,
}

static TABLES: HardwareCell<Tables> = HardwareCell::new(Tables {
    gdt: [0; 7],
    tss: TaskStateSegment {
        reserved0: 0,
        privilege_stacks: [0; 3],
        reserved1: 0,
        interrupt_stacks: [0; 7],
        reserved2: 0,
        reserved3: 0,
        io_map_base: 0,
    },
});

static EMERGENCY_STACKS: [HardwareCell<EmergencyStack>; 3] = [
    HardwareCell::new(EmergencyStack([0; IST_STACK_SIZE])),
    HardwareCell::new(EmergencyStack([0; IST_STACK_SIZE])),
    HardwareCell::new(EmergencyStack([0; IST_STACK_SIZE])),
];

/// 64-bit ring 0 code segment: present, executable, readable, long mode.
const KERNEL_CODE_DESCRIPTOR: u64 = 0x00AF_9A00_0000_FFFF;
/// Ring 0 data segment: present, writable.
const KERNEL_DATA_DESCRIPTOR: u64 = 0x00CF_9200_0000_FFFF;
/// Ring 3 data segment: present, writable.
const USER_DATA_DESCRIPTOR: u64 = 0x00CF_F200_0000_FFFF;
/// 64-bit ring 3 code segment: present, executable, readable, long mode.
const USER_CODE_DESCRIPTOR: u64 = 0x00AF_FA00_0000_FFFF;

/// Builds the GDT and TSS, loads them and reloads every segment register.
///
/// Must be called once, during single-threaded boot with interrupts masked.
pub fn init() {
    let tables = TABLES.get();
    // SAFETY: early boot is single-threaded with interrupts masked, so this
    // is the only code touching the tables. They are `static`, so the
    // addresses given to the CPU stay valid forever.
    unsafe {
        for (slot, stack) in EMERGENCY_STACKS.iter().enumerate() {
            // Stacks grow down: the entry is the address one past the end.
            let top = stack.get() as u64 + IST_STACK_SIZE as u64;
            (*tables).tss.interrupt_stacks[slot] = top;
        }
        // No I/O permission bitmap: point past the end of the segment.
        (*tables).tss.io_map_base = size_of::<TaskStateSegment>() as u16;

        let tss_base = &raw const (*tables).tss as u64;
        let tss_limit = (size_of::<TaskStateSegment>() - 1) as u64;
        // System descriptor type 0x9: available 64-bit TSS, present, DPL 0.
        let tss_low = (tss_limit & 0xFFFF)
            | (tss_base & 0xFF_FFFF) << 16
            | 0x89 << 40
            | (tss_limit >> 16 & 0xF) << 48
            | (tss_base >> 24 & 0xFF) << 56;
        let tss_high = tss_base >> 32;
        (*tables).gdt = [
            0,
            KERNEL_CODE_DESCRIPTOR,
            KERNEL_DATA_DESCRIPTOR,
            USER_DATA_DESCRIPTOR,
            USER_CODE_DESCRIPTOR,
            tss_low,
            tss_high,
        ];

        let pointer = DescriptorTablePointer {
            limit: (size_of::<[u64; 7]>() - 1) as u16,
            base: &raw const (*tables).gdt as u64,
        };
        // Load the table, then reload CS with a far return and the data
        // segment registers with plain moves, and finally the task register.
        asm!(
            "lgdt [{pointer}]",
            "push {code}",
            "lea {scratch}, [rip + 2f]",
            "push {scratch}",
            "retfq",
            "2:",
            "mov ds, {data:x}",
            "mov es, {data:x}",
            "mov fs, {data:x}",
            "mov gs, {data:x}",
            "mov ss, {data:x}",
            "ltr {tss:x}",
            pointer = in(reg) &pointer,
            code = in(reg) KERNEL_CODE_SELECTOR as u64,
            data = in(reg) KERNEL_DATA_SELECTOR as u64,
            tss = in(reg) TSS_SELECTOR as u64,
            scratch = out(reg) _,
            options(preserves_flags),
        );
    }
}

/// Names the stack an interrupt uses that arrives while a program runs: the
/// kernel stack of the task that the program is. `top` is the address after
/// its last byte.
///
/// Called by the scheduler at every task switch, with interrupts masked.
pub fn set_kernel_stack(top: u64) {
    // SAFETY: there is one CPU and interrupts are masked, so nothing reads
    // or writes the field at the same time; the CPU itself only reads it
    // when an interrupt takes it out of ring 3, which cannot happen here.
    unsafe { (*TABLES.get()).tss.privilege_stacks[0] = top };
}

/// Reads back from the CPU what it makes of the two segments of the
/// programs: whether a program may use them, and whether the code segment is
/// one for 64-bit code.
pub fn user_segments_usable() -> bool {
    let rights = |selector: u16| -> Option<u32> {
        let (rights, found): (u32, u8);
        // SAFETY: `lar` only reads the descriptor table; it clears the zero
        // flag instead of faulting where a selector names nothing usable.
        unsafe {
            asm!(
                "lar {rights:e}, {selector:e}",
                "setz {found}",
                selector = in(reg) selector as u32,
                rights = out(reg) rights,
                found = out(reg_byte) found,
                options(readonly, nostack),
            );
        }
        (found != 0).then_some(rights)
    };
    // Bits 8 to 15 are the access byte: present, level 3, code or data.
    // Bit 21 marks 64-bit code.
    let code = rights(USER_CODE_SELECTOR).is_some_and(|rights| rights >> 8 & 0xFF == 0xFA || rights >> 8 & 0xFF == 0xFB);
    let long = rights(USER_CODE_SELECTOR).is_some_and(|rights| rights & 1 << 21 != 0);
    let data = rights(USER_DATA_SELECTOR).is_some_and(|rights| rights >> 8 & 0xFF == 0xF2 || rights >> 8 & 0xFF == 0xF3);
    code && long && data
}

/// Number of emergency stacks reachable through the Interrupt Stack Table.
pub const EMERGENCY_STACK_COUNT: usize = EMERGENCY_STACKS.len();

/// Reads the descriptor table and task registers back from the CPU and
/// checks that they hold what [`init`] loaded.
pub fn is_loaded() -> bool {
    let mut pointer = DescriptorTablePointer { limit: 0, base: 0 };
    let (code, task): (u16, u16);
    // SAFETY: `sgdt` stores ten bytes into `pointer`; the other instructions
    // only read registers.
    unsafe {
        asm!(
            "sgdt [{pointer}]",
            "mov {code:x}, cs",
            "str {task:x}",
            pointer = in(reg) &mut pointer,
            code = out(reg) code,
            task = out(reg) task,
            options(nostack, preserves_flags),
        );
    }
    let base = pointer.base;
    // SAFETY: only the address of the static is taken.
    let expected = unsafe { &raw const (*TABLES.get()).gdt } as u64;
    base == expected && code == KERNEL_CODE_SELECTOR && task == TSS_SELECTOR
}

/// Returns whether `address` lies on one of the emergency stacks.
pub fn is_emergency_stack(address: u64) -> bool {
    EMERGENCY_STACKS.iter().any(|stack| {
        let base = stack.get() as u64;
        (base..=base + IST_STACK_SIZE as u64).contains(&address)
    })
}
