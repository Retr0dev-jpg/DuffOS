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
//! All processors share one descriptor table, but each has a TSS of its own
//! in it: they run different programs, and two of them can be in trouble at
//! the same time. Which TSS a processor has loaded is also how it knows its
//! number ([`super::percpu`]). The descriptors of the TSSs begin at a place in
//! the table where that number can be read off the selector without a
//! subtraction, and where a task register that was never loaded, which holds
//! 0, means processor 0.
//!
//! The descriptor table and the TSSs each have pages of their own, with
//! nothing else in them. The CPU reads both while a program runs, so an
//! address space that leaves the rest of the kernel out has to map them
//! ([`pages`]), and what lay beside them would be mapped with them.
//!
//! Where the kernel takes the careful way in ([`super::gate`]), a TSS says other
//! stacks, small ones that such an address space maps as well, and the scheduler
//! puts the stack of the task into the page they are in. The tops of the emergency
//! stacks stay where they are, in the first slots of the table, and those of the small
//! ones are in slots of their own.
//!
//! The order of the segments (kernel code, kernel data, user data, user
//! code) is the one the `syscall` and `sysret` instructions expect, so that
//! they could be used one day without moving a selector.

use core::arch::asm;
use core::mem::size_of;

use super::gate;
use super::percpu::{self, MAX_CPUS};
use crate::mm::memmap::PAGE_SIZE;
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
/// Bytes of the descriptor of a task state segment, which takes two slots of
/// the table.
const TSS_DESCRIPTOR_BYTES: usize = 16;
/// Selector of the task state segment of processor 0; those of the others
/// follow it.
const FIRST_TSS_SELECTOR: usize = MAX_CPUS * TSS_DESCRIPTOR_BYTES;

/// Interrupt Stack Table slot used by the double fault handler.
pub const IST_DOUBLE_FAULT: u8 = 1;
/// Interrupt Stack Table slot used by the NMI handler.
pub const IST_NMI: u8 = 2;
/// Interrupt Stack Table slot used by the machine check handler.
pub const IST_MACHINE_CHECK: u8 = 3;
/// How far behind each of those is the slot with the small stack on which the careful
/// way in begins.
pub const IST_OF_THE_GATE: u8 = EMERGENCY_STACK_COUNT as u8;

/// Emergency stacks of a processor, one for each of the slots above.
pub const EMERGENCY_STACK_COUNT: usize = 3;
/// Size of each emergency stack. The panic screen is rendered on these.
const IST_STACK_SIZE: usize = 32 * 1024;
/// The same in pages.
pub const EMERGENCY_STACK_PAGES: usize = IST_STACK_SIZE / PAGE_SIZE as usize;

/// 64-bit Task State Segment (Intel SDM vol. 3, figure 8-11).
#[derive(Clone, Copy)]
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

/// Slots of the descriptor table: the segments at its start, and the
/// descriptors of the TSSs.
const GDT_SLOTS: usize = (FIRST_TSS_SELECTOR + MAX_CPUS * TSS_DESCRIPTOR_BYTES) / size_of::<u64>();

/// The descriptor table, alone in its page.
#[repr(C, align(4096))]
struct DescriptorTable([u64; GDT_SLOTS]);

/// The TSS of one processor. The CPU wants the part it reads in one page:
/// with 128 bytes for each, none lies across the border between two.
#[derive(Clone, Copy)]
#[repr(C, align(128))]
struct TaskState(TaskStateSegment);

/// The TSSs of all processors, alone in their pages.
#[repr(C, align(4096))]
struct TaskStates([TaskState; MAX_CPUS]);

const _: () = assert!(size_of::<DescriptorTable>().is_multiple_of(PAGE_SIZE as usize));
const _: () = assert!(size_of::<TaskStates>().is_multiple_of(PAGE_SIZE as usize));

static GDT: HardwareCell<DescriptorTable> = HardwareCell::new(DescriptorTable([0; GDT_SLOTS]));
static TSS: HardwareCell<TaskStates> = HardwareCell::new(TaskStates(
    [TaskState(TaskStateSegment {
        reserved0: 0,
        privilege_stacks: [0; 3],
        reserved1: 0,
        interrupt_stacks: [0; 7],
        reserved2: 0,
        reserved3: 0,
        io_map_base: 0,
    }); MAX_CPUS],
));

/// The emergency stacks of processor 0, which needs them before there is an
/// allocator to ask.
static EMERGENCY_STACKS: [HardwareCell<EmergencyStack>; EMERGENCY_STACK_COUNT] = [
    HardwareCell::new(EmergencyStack([0; IST_STACK_SIZE])),
    HardwareCell::new(EmergencyStack([0; IST_STACK_SIZE])),
    HardwareCell::new(EmergencyStack([0; IST_STACK_SIZE])),
];

// All four say that they have been used. The CPU writes that into a descriptor that does
// not say it yet when it loads the segment, and it may do so while a program runs whose
// address space maps this table to be read only.
/// 64-bit ring 0 code segment: present, executable, readable, long mode.
const KERNEL_CODE_DESCRIPTOR: u64 = 0x00AF_9B00_0000_FFFF;
/// Ring 0 data segment: present, writable.
const KERNEL_DATA_DESCRIPTOR: u64 = 0x00CF_9300_0000_FFFF;
/// Ring 3 data segment: present, writable.
const USER_DATA_DESCRIPTOR: u64 = 0x00CF_F300_0000_FFFF;
/// 64-bit ring 3 code segment: present, executable, readable, long mode.
const USER_CODE_DESCRIPTOR: u64 = 0x00AF_FB00_0000_FFFF;

/// The number of the processor whose task register holds `selector`.
#[inline]
pub fn cpu_of_task_register(selector: u32) -> usize {
    selector as usize / TSS_DESCRIPTOR_BYTES % MAX_CPUS
}

/// The selector of the TSS of a processor.
pub(super) const fn tss_selector(cpu: usize) -> usize {
    FIRST_TSS_SELECTOR + cpu * TSS_DESCRIPTOR_BYTES
}

/// Builds the GDT and the TSS of processor 0, loads them and reloads every
/// segment register.
///
/// Must be called once, during single-threaded boot with interrupts masked.
pub fn init() {
    // SAFETY: early boot is single-threaded with interrupts masked, so this
    // is the only code touching the table, and no CPU uses it yet.
    let table = unsafe { &mut (*GDT.get()).0 };
    for (selector, descriptor) in [
        (KERNEL_CODE_SELECTOR, KERNEL_CODE_DESCRIPTOR),
        (KERNEL_DATA_SELECTOR, KERNEL_DATA_DESCRIPTOR),
        (USER_DATA_SELECTOR, USER_DATA_DESCRIPTOR),
        (USER_CODE_SELECTOR, USER_CODE_DESCRIPTOR),
    ] {
        table[selector as usize / size_of::<u64>()] = descriptor;
    }
    // Stacks grow down: what the CPU is told is the address one past the end.
    let stacks = EMERGENCY_STACKS.each_ref().map(|stack| stack.get() as u64 + IST_STACK_SIZE as u64);
    // SAFETY: as above; processor 0 is the one that runs this, and the stacks
    // are its own.
    unsafe {
        prepare(0, stacks);
        load(0);
    }
}

/// Fills in the TSS of a processor and its descriptor. `stacks` are the tops
/// of its emergency stacks.
///
/// # Safety
///
/// The processor must not use its TSS yet, nobody else may work on the tables
/// at the same time, and the stacks must stay where they are for good.
pub unsafe fn prepare(cpu: usize, stacks: [u64; EMERGENCY_STACK_COUNT]) {
    // SAFETY: nobody else reads or writes this TSS, as the caller has made sure.
    // It is `static`, so the address that the CPU is told stays valid for good.
    unsafe {
        let tss = &raw mut (*TSS.get()).0[cpu].0;
        for (slot, top) in stacks.into_iter().enumerate() {
            (*tss).interrupt_stacks[slot] = top;
        }
        // No I/O permission bitmap: point past the end of the segment.
        (*tss).io_map_base = size_of::<TaskStateSegment>() as u16;
        prepare_again(cpu);
    }
}

/// Writes the descriptor of the TSS of a processor, which has been filled in. A
/// processor marks a descriptor as busy when it loads it, and loads none that is
/// marked. One that is started a second time needs a fresh one.
///
/// # Safety
///
/// The processor must not run, and nobody else may work on the tables at the same
/// time.
pub unsafe fn prepare_again(cpu: usize) {
    // SAFETY: nobody else uses the two slots of this descriptor, as the caller has
    // made sure.
    unsafe {
        let base = &raw const (*TSS.get()).0[cpu].0 as u64;
        let limit = (size_of::<TaskStateSegment>() - 1) as u64;
        // System descriptor type 0x9: available 64-bit TSS, present, DPL 0.
        let low = (limit & 0xFFFF)
            | (base & 0xFF_FFFF) << 16
            | 0x89 << 40
            | (limit >> 16 & 0xF) << 48
            | (base >> 24 & 0xFF) << 56;
        let slot = tss_selector(cpu) / size_of::<u64>();
        (*GDT.get()).0[slot] = low;
        (*GDT.get()).0[slot + 1] = base >> 32;
    }
}

/// Makes this processor use the descriptor table and the TSS of the processor
/// with the number `cpu`, which it is from here on.
///
/// # Safety
///
/// Interrupts must be masked, [`prepare`] must have been called for `cpu`, or
/// [`prepare_again`] since it was last loaded, and no other processor may have
/// loaded its TSS.
pub unsafe fn load(cpu: usize) {
    let pointer = DescriptorTablePointer {
        limit: (GDT_SLOTS * size_of::<u64>() - 1) as u16,
        base: GDT.get() as u64,
    };
    // SAFETY: the table has the segments that are loaded here and the TSS, as
    // the caller has made sure, and it is `static`. Load the table, then
    // reload CS with a far return and the data segment registers with plain
    // moves, and finally the task register.
    unsafe {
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
            // The two that have a base of their own have the base zero now. The way out to a
            // program empties a register whose segment is the kernel's, and what becomes of
            // the base then is not the same everywhere; an empty one it leaves alone.
            "mov fs, {none:x}",
            "mov gs, {none:x}",
            "ltr {tss:x}",
            pointer = in(reg) &pointer,
            code = in(reg) KERNEL_CODE_SELECTOR as u64,
            data = in(reg) KERNEL_DATA_SELECTOR as u64,
            none = in(reg) 0u64,
            tss = in(reg) tss_selector(cpu) as u64,
            scratch = out(reg) _,
            options(preserves_flags),
        );
    }
}

/// Names the stack an interrupt uses that arrives while a program runs: the
/// kernel stack of the task that the program is. `top` is the address after
/// its last byte.
///
/// Called by the scheduler at every task switch, with interrupts masked. This
/// is the only place that knows where the CPU looks for it, or the careful way in
/// that the kernel takes instead.
#[inline]
pub fn set_kernel_stack(top: u64) {
    if gate::is_used() {
        gate::set_kernel_stack(top);
        return;
    }
    // SAFETY: a processor only writes to its own TSS, and with interrupts
    // masked it does one thing at a time. The CPU itself only reads the field
    // when an interrupt takes it out of ring 3, which cannot happen here.
    unsafe { (*TSS.get()).0[percpu::index()].0.privilege_stacks[0] = top };
}

/// Enters the small stacks of the careful way in ([`gate`]) into the TSS of a processor:
/// `entry` for whatever interrupts a program, for good, and one for each of the emergency
/// stacks.
///
/// # Safety
///
/// No program may run on the processor before it uses the table of interrupts that goes with
/// these stacks, nobody else may work on its TSS at the same time, and the stacks must stay
/// where they are for good.
pub unsafe fn set_stacks_of_the_gate(cpu: usize, entry: u64, emergency: [u64; EMERGENCY_STACK_COUNT]) {
    // SAFETY: the CPU reads none of these fields before a program runs or the other table of
    // interrupts is in use, and nobody else writes them, as the caller has made sure.
    unsafe {
        let tss = &raw mut (*TSS.get()).0[cpu].0;
        (*tss).privilege_stacks[0] = entry;
        for (slot, top) in emergency.into_iter().enumerate() {
            (*tss).interrupt_stacks[IST_OF_THE_GATE as usize + slot] = top;
        }
    }
}

/// The tops of the emergency stacks of a processor, which has been prepared.
pub fn emergency_stacks(cpu: usize) -> [u64; EMERGENCY_STACK_COUNT] {
    // SAFETY: these fields are written once, before the processor uses its TSS, and only read
    // afterwards. Those of a processor that was never prepared are zero.
    let stacks = unsafe { (*TSS.get()).0[cpu].0.interrupt_stacks };
    core::array::from_fn(|slot| stacks[slot])
}

/// The pages of the descriptor table and those of the TSSs, as addresses and numbers of pages.
pub fn pages() -> [(u64, usize); 2] {
    [
        (GDT.get() as u64, size_of::<DescriptorTable>() / PAGE_SIZE as usize),
        (TSS.get() as u64, size_of::<TaskStates>() / PAGE_SIZE as usize),
    ]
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
    // Bits 8 to 15 are the access byte: present, level 3, code or data, and used.
    // Bit 21 marks 64-bit code.
    let code = rights(USER_CODE_SELECTOR).is_some_and(|rights| rights >> 8 & 0xFF == 0xFB);
    let long = rights(USER_CODE_SELECTOR).is_some_and(|rights| rights & 1 << 21 != 0);
    let data = rights(USER_DATA_SELECTOR).is_some_and(|rights| rights >> 8 & 0xFF == 0xF3);
    code && long && data
}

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
    base == GDT.get() as u64 && code == KERNEL_CODE_SELECTOR && task as usize == tss_selector(0)
}

/// Returns whether `address` lies on one of the emergency stacks of any
/// processor.
pub fn is_emergency_stack(address: u64) -> bool {
    (0..MAX_CPUS).any(|cpu| {
        emergency_stacks(cpu)
            .into_iter()
            .any(|top| top != 0 && (top - IST_STACK_SIZE as u64..=top).contains(&address))
    })
}
