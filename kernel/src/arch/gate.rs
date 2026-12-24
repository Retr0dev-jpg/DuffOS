//! The careful way into the kernel and out of it, for processors that need more than
//! the short one of [`super::interrupts`] does.
//!
//! What a processor may need on every way in and on every way out, because it guesses
//! ([`duffos_kcore::speculation`]):
//!
//! * **Separate page tables.** A program runs with a table that does not have the kernel
//!   ([`split`]), and the kernel with the one that has everything. CR3 changes between the
//!   two. They are neighbours, and one bit of CR3 says which of them it is
//!   ([`split::PROGRAMS`]).
//! * **IBRS**: in the kernel it is on, in a program it is off.
//! * **Emptied buffers**: the last thing before a program goes on is `verw`.
//!
//! Which of the three it is stands in every processor's own page, as bits ([`GUARD_TABLES`]).
//! Which way the kernel takes is decided once, at boot ([`init`]): there are two tables of
//! interrupts, and the processor is given the one or the other. Whoever needs none of the
//! three keeps the short way, which knows nothing of all this.
//!
//! # What a program sees of the kernel
//!
//! Whatever happens while a program runs, the processor begins to handle it with the
//! tables of the program. So these have to have what it touches before CR3 is another one,
//! and after it is another one again on the way out. That is all of it, and each has pages
//! of its own with nothing else in them:
//!
//! * the code in this file (two pages, to be run),
//! * the table of interrupts and that of the segments (a page each, to be read),
//! * the task state segments (two pages, to be read),
//! * an *entry page* for each processor (to be read and written).
//!
//! A program can touch none of them, but on a processor that is open to Meltdown it can
//! find out what is in them. So nothing is there that it must not know. All of it lies where it
//! lies for the kernel too: nothing here has two addresses.
//!
//! # The entry page
//!
//! It has a few numbers at its beginning and four small stacks, each with sixteen bytes
//! above its top ([`Head`]): one for whatever interrupts a program, which the CPU goes to by
//! itself, and one for each of the exceptions that have a stack of their own. The word at the
//! top of each says where to go on: on the stack of the task that is the program, or
//! on the emergency stack. A small stack is used for a dozen instructions, up to the moment
//! at which the kernel's tables are loaded.
//!
//! Every program's tables have the entry pages of all processors, since its threads run on any
//! of them. So a program that finds out what is there learns where another one runs that very
//! moment, and where its stack is; and where the kernel was when something came that cannot be
//! masked. It learns nothing that the other one, or the kernel, had in a register: RAX, for which
//! there is no other place at first, is wiped out as soon as it has one, on every way.
//!
//! # The ways
//!
//! In all of this interrupts are masked, and only what cannot be masked comes in between:
//! an NMI or a machine check, or a mistake.
//!
//! * `duffos_gate_in`, for all vectors but three. It looks at CR3 and not at the ring:
//!   if the bit is set, it clears it. If the CPU comes from a program, it moves what the
//!   CPU has pushed to the stack of the task and switches IBRS on. If it comes from the
//!   kernel, it stays where it is, on the stack that the kernel was on.
//! * `duffos_gate_emergency`, for the three. It can come at any moment, between any two
//!   instructions of this file too. So it takes nothing for granted, notes CR3 and IBRS as
//!   they are, goes to the kernel's, and puts back what it has found if it ever returns.
//! * `duffos_gate_out`, the way back into a program: IBRS off, what the CPU will pop goes
//!   to the entry page, the registers of the program come back, and there, on a stack that
//!   both tables have, the bit in CR3 is set and the buffers are emptied.
//!
//! An exception in this file itself can only be a mistake of the kernel: the CPU refuses
//! what it is to go back to. It is handled like a double fault, on the emergency stack
//! for that, because the stack it arrives on is one of the small ones.

use core::arch::global_asm;
use core::mem::offset_of;
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};

use super::cpu::{IrqGuard, RFLAGS_IF};
use super::gdt::{self, EMERGENCY_STACK_COUNT, KERNEL_DATA_SELECTOR};
use super::interrupts::{self, InterruptFrame, duffos_isr_stub};
use super::percpu::{self, MAX_CPUS};
use super::speculation::SPEC_CTRL;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::paging::{MapError, Protection};
use crate::mm::{phys, split};

/// Bytes of the code in this file, the stubs included.
pub const CODE_BYTES: usize = 2 * PAGE_SIZE as usize;
/// What has to be done, as bits: separate page tables, IBRS, emptied buffers.
const GUARD_TABLES: u16 = 1 << 0;
const GUARD_IBRS: u16 = 1 << 1;
const GUARD_BUFFERS: u16 = 1 << 2;

/// What is above a small stack. The stack pointer that the CPU is told leads here.
#[repr(C, align(16))]
struct Head {
    /// Where to go on: the top of a real stack.
    go_on: AtomicU64,
    /// A segment of the kernel for `verw`, which wants to be given one.
    segment: AtomicU16,
    /// The bits from above once more, where they can be reached from the stack.
    guards: AtomicU16,
}

/// A small stack. It holds 72 bytes at its top, and as many again if there is a mistake.
#[repr(C, align(16))]
struct Small {
    words: [AtomicU64; 124],
    head: Head,
}

/// The numbers at the beginning of an entry page.
#[repr(C, align(64))]
struct Numbers {
    /// The bits from above.
    guards: AtomicU64,
    /// What the register with IBRS holds in the kernel, and what it holds in a program.
    in_kernel: AtomicU64,
    in_programs: AtomicU64,
}

/// The page of a processor.
#[repr(C, align(4096))]
struct EntryPage {
    numbers: Numbers,
    /// For the double fault, the NMI, the machine check, and for all that interrupts a
    /// program.
    stacks: [Small; EMERGENCY_STACK_COUNT + 1],
}

const _: () = assert!(size_of::<EntryPage>() == PAGE_SIZE as usize);

/// Where the head of the small stack with this number is in the page.
const fn head_at(stack: usize) -> usize {
    offset_of!(EntryPage, stacks) + stack * size_of::<Small>() + offset_of!(Small, head)
}

/// The small stack for what interrupts a program.
const ENTRY_STACK: usize = EMERGENCY_STACK_COUNT;

/// The entry pages, zero for a processor that has none (yet).
static ENTRY_PAGES: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];
/// Whether the kernel takes the careful way.
static USED: AtomicBool = AtomicBool::new(false);
/// Whether programs run with tables of their own.
static SPLIT: AtomicBool = AtomicBool::new(false);

/// Shifted right by one, the selector of a task state segment is this far from being the
/// place of the processor in a table with words of eight bytes.
const SELECTORS: usize = gdt::tss_selector(0) / 2;
const _: () = assert!(gdt::tss_selector(1) - gdt::tss_selector(0) == 2 * size_of::<u64>());

/// What `duffos_gate_emergency` keeps above the frame of what it has interrupted.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Found {
    /// Keeps the stack at a multiple of sixteen.
    _rest: u64,
    /// The register with IBRS, zero if it is left alone.
    pub branches: u64,
    pub cr3: u64,
    /// Where on the small stack it goes back to.
    small: u64,
}

// The offsets of the registers in an interrupt frame.
const FRAME_RAX: usize = offset_of!(InterruptFrame, rax);
const FRAME_RIP: usize = offset_of!(InterruptFrame, rip);
const FRAME_CS: usize = offset_of!(InterruptFrame, cs);
const FRAME_RFLAGS: usize = offset_of!(InterruptFrame, rflags);
const FRAME_RSP: usize = offset_of!(InterruptFrame, rsp);
const FRAME_SS: usize = offset_of!(InterruptFrame, ss);
const FRAME_BYTES: usize = size_of::<InterruptFrame>();

// The words that both small stacks have in the end, from the last one that is pushed up to
// the head: RAX, vector, error code, RIP, CS, RFLAGS, RSP, SS.
//
// Four things hold everywhere here:
//
// * No instruction jumps to an address out of memory or a register, and none returns, before
//   IBRS is on: the processor could have learned from the program where that leads.
// * Behind every look at a bit or at the ring that decides whether a guard is needed there is
//   `lfence` on the side without the guard, or an instruction that waits by itself: `iretq`,
//   or a new CR3. Otherwise the processor could guess that the guard is not needed.
// * Up to the new CR3 on the way in, and from it on the way out, nothing is touched but what
//   the program's tables have.
// * What was in RAX is wiped out in the entry page once it is somewhere else.
global_asm!(
    duffos_isr_stub!(),
    r#"
    // The number of this processor is in its task register. Loads the address of its entry
    // page into `page`; `scratch` is the name of a register of 64 bits, `low` that of its
    // lower half.
    .macro duffos_gate_page page, scratch, low
        str \low
        shr \low, 1
        lea \page, [rip + {entry_pages}]
        mov \page, [\page + \scratch - {selectors}]
    .endm

    // All registers but RAX, in the order of the frame.
    .macro duffos_gate_save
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
    .endm

    .macro duffos_gate_restore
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
    .endm

    // What the kernel's code expects, and its call. A program may have set the flag that lets
    // the kernel touch the memory of programs (AC); the kernel runs without it.
    .macro duffos_gate_dispatch
        cld
        pushfq
        and qword ptr [rsp], -0x40001
        popfq
        mov rdi, rsp
        call {dispatch}
    .endm

    .section .gate, "xr"
    .p2align 12
    .global duffos_gate_code
    duffos_gate_code:
    .set duffos_gate_vector, 0
    .rept 256
        .if (duffos_gate_vector == 2) || (duffos_gate_vector == 8) || (duffos_gate_vector == 18)
        duffos_isr_stub %duffos_gate_vector, duffos_gate_emergency
        .else
        duffos_isr_stub %duffos_gate_vector, duffos_gate_in
        .endif
        .set duffos_gate_vector, duffos_gate_vector + 1
    .endr

    .p2align 4
    duffos_gate_in:
        push rax
        mov rax, cr3
        btr rax, {programs_bit}
        jnc 2f
        mov cr3, rax
    .global duffos_gate_in_kernels_tables
    duffos_gate_in_kernels_tables:
    2:
        test byte ptr [rsp + 32], 3
        jz 5f

    .global duffos_gate_in_from_a_program
    duffos_gate_in_from_a_program:
        // From a program, so this is the entry page of this processor. What the CPU and the
        // stub have pushed moves to the stack of the task.
        mov rax, rsp
        mov rsp, [rax + 64]
        push [rax + 56]
        push [rax + 48]
        push [rax + 40]
        push [rax + 32]
        push [rax + 24]
        push [rax + 16]
        push [rax + 8]
        push [rax]
        mov qword ptr [rax], 0
        duffos_gate_save
        test byte ptr [rax + 64 + {head_guards}], {ibrs}
        jz 3f
        mov eax, dword ptr [rax + 64 - {entry_head} + {in_kernel}]
        xor edx, edx
        mov ecx, {spec_ctrl}
        wrmsr
    .global duffos_gate_in_kernels_branches
    duffos_gate_in_kernels_branches:
        jmp 4f
    3:
        lfence
    4:
        duffos_gate_dispatch
        jmp duffos_gate_out

    5:
        // From the kernel: from this file, or from anywhere else.
        push rbx
        mov rax, [rsp + 32]
        lea rbx, [rip + duffos_gate_code]
        sub rax, rbx
        cmp rax, {code_bytes}
        pop rbx
        jb 6f
    16:
        lfence
        duffos_gate_save
        duffos_gate_dispatch
        duffos_gate_restore
        pop rax
        add rsp, 16
        iretq

    6:
        // In this file. With interrupts on, it was before the `cli` of the way out, on the stack
        // of the task: an interrupt like any other in the kernel.
        test byte ptr [rsp + 41], {interrupts_on}
        jnz 16b
        // A mistake on one of the ways here, which nobody returns from. It is shown on the
        // emergency stack for double faults. CR3 is the kernel's by now.
        push rcx
        duffos_gate_page rax, rcx, ecx
        mov rcx, [rax + {double_fault_head}]
        mov rax, rsp
        mov rsp, rcx
        mov rcx, cr3
        jmp 8f

    .p2align 4
    duffos_gate_emergency:
        // Two registers, so that nothing else is needed before the other tables are there.
        push rax
        push rcx
        mov rcx, cr3
        mov rax, rcx
        btr rax, {programs_bit}
        jnc 7f
        mov cr3, rax
    7:
        mov rax, rsp
        mov rsp, [rax + 72]
    8:
        // RAX leads to what was pushed on the small stack, and stays; RCX is CR3 as it was
        // found. First what `Found` says, from its end on, and then the frame.
        push rax
        push rcx
        push 0
        push 0
        push [rax + 64]
        push [rax + 56]
        push [rax + 48]
        push [rax + 40]
        push [rax + 32]
        push [rax + 24]
        push [rax + 16]
        push [rax + 8]
        push rbx
        push [rax]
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
        duffos_gate_page rbx, rax, eax
        test byte ptr [rbx + {guards}], {ibrs}
        jz 9f
        mov ecx, {spec_ctrl}
        rdmsr
        mov dword ptr [rsp + {frame_bytes} + {found_branches}], eax
        mov eax, dword ptr [rbx + {in_kernel}]
        xor edx, edx
        wrmsr
        jmp 10f
    9:
        lfence
    10:
        duffos_gate_dispatch

        // It returns if a test wanted it. Everything as it was, IBRS and CR3 too, wherever
        // that was; the last steps are made on the small stack, which both tables have.
        duffos_gate_page rbx, rax, eax
        test byte ptr [rbx + {guards}], {ibrs}
        jz 11f
        mov ecx, {spec_ctrl}
        mov eax, dword ptr [rsp + {frame_bytes} + {found_branches}]
        xor edx, edx
        wrmsr
    11:
        mov rbx, [rsp + {frame_bytes} + {found_small}]
        mov rax, [rsp + {frame_bytes} + {found_cr3}]
        mov [rbx], rax
        mov [rsp + {frame_rax}], rbx
        duffos_gate_restore
        mov rsp, [rsp]
        pop rax
        mov cr3, rax
        test byte ptr [rsp + 64 + {head_guards}], {buffers}
        jz 12f
        verw word ptr [rsp + 64 + {head_segment}]
    12:
        pop rax
        mov qword ptr [rsp - 8], 0
        add rsp, 16
        iretq

    .p2align 4
    .global duffos_gate_leave
    duffos_gate_leave:
        mov rsp, rdi
    duffos_gate_out:
        cli
        duffos_gate_page rbx, rax, eax
        test byte ptr [rbx + {guards}], {ibrs}
        jz 13f
        mov ecx, {spec_ctrl}
        mov eax, dword ptr [rbx + {in_programs}]
        xor edx, edx
        wrmsr
    .global duffos_gate_out_programs_branches
    duffos_gate_out_programs_branches:
    13:
        // All eight words are written, also the two that nobody reads: what the last way in
        // has left there was perhaps another program's.
        lea rbx, [rbx + {entry_head} - 64]
        mov rax, [rsp + {frame_rax}]
        mov [rbx], rax
        xor eax, eax
        mov [rbx + 8], rax
        mov [rbx + 16], rax
        mov rax, [rsp + {frame_rip}]
        mov [rbx + 24], rax
        mov rax, [rsp + {frame_cs}]
        mov [rbx + 32], rax
        mov rax, [rsp + {frame_rflags}]
        mov [rbx + 40], rax
        mov rax, [rsp + {frame_rsp}]
        mov [rbx + 48], rax
        mov rax, [rsp + {frame_ss}]
        mov [rbx + 56], rax
        // The registers come from the stack of the task, and with the last one the entry
        // page.
        mov [rsp + {frame_rax}], rbx
        duffos_gate_restore
        mov rsp, [rsp]
        test byte ptr [rsp + 64 + {head_guards}], {tables}
        jz 14f
        mov rax, cr3
        or rax, {programs}
        mov cr3, rax
    .global duffos_gate_out_programs_tables
    duffos_gate_out_programs_tables:
    14:
        test byte ptr [rsp + 64 + {head_guards}], {buffers}
        jz 15f
        verw word ptr [rsp + 64 + {head_segment}]
    15:
        pop rax
        mov qword ptr [rsp - 8], 0
        add rsp, 16
        iretq

    .org duffos_gate_code + {code_bytes}
    .text
    .purgem duffos_gate_page
    .purgem duffos_gate_save
    .purgem duffos_gate_restore
    .purgem duffos_gate_dispatch
    .purgem duffos_isr_stub
    .noaltmacro
    "#,
    dispatch = sym interrupts::interrupt_dispatch,
    entry_pages = sym ENTRY_PAGES,
    selectors = const SELECTORS,
    programs = const split::PROGRAMS,
    programs_bit = const split::PROGRAMS.trailing_zeros(),
    code_bytes = const CODE_BYTES,
    spec_ctrl = const SPEC_CTRL,
    tables = const GUARD_TABLES,
    ibrs = const GUARD_IBRS,
    buffers = const GUARD_BUFFERS,
    guards = const offset_of!(Numbers, guards),
    in_kernel = const offset_of!(Numbers, in_kernel),
    in_programs = const offset_of!(Numbers, in_programs),
    head_guards = const offset_of!(Head, guards),
    head_segment = const offset_of!(Head, segment),
    entry_head = const head_at(ENTRY_STACK),
    interrupts_on = const RFLAGS_IF >> 8,
    double_fault_head = const head_at(gdt::IST_DOUBLE_FAULT as usize - 1),
    frame_bytes = const FRAME_BYTES,
    frame_rax = const FRAME_RAX,
    frame_rip = const FRAME_RIP,
    frame_cs = const FRAME_CS,
    frame_rflags = const FRAME_RFLAGS,
    frame_rsp = const FRAME_RSP,
    frame_ss = const FRAME_SS,
    found_branches = const offset_of!(Found, branches),
    found_cr3 = const offset_of!(Found, cr3),
    found_small = const offset_of!(Found, small),
);

unsafe extern "sysv64" {
    /// First stub; see the assembly above.
    static duffos_gate_code: u8;
    /// See the assembly above.
    fn duffos_gate_leave(frame: *const InterruptFrame) -> !;
}

/// Address of the code in this file, which begins with a stub for each vector.
pub fn code() -> u64 {
    // The symbol is defined by the assembly above; only its address is used.
    &raw const duffos_gate_code as u64
}

/// Whether an instruction is one of this file.
pub fn is_on_the_way(address: u64) -> bool {
    (code()..code() + CODE_BYTES as u64).contains(&address)
}

/// Whether the kernel takes this way.
#[inline]
pub fn is_used() -> bool {
    USED.load(Ordering::Relaxed)
}

/// Whether programs run with tables of their own.
pub fn splits_tables() -> bool {
    SPLIT.load(Ordering::Relaxed)
}

/// The kernel takes this way from here on, on this processor and on all that start later,
/// and programs have tables of their own if `tables` says so.
///
/// Called once, on the first processor, before there is a program and before the others
/// are started. If it fails there must never be a program.
pub fn init(tables: bool) -> Result<(), MapError> {
    if tables {
        split::begin()?;
        for (start, pages, protection) in parts() {
            split::show(start, pages, protection)?;
        }
        SPLIT.store(true, Ordering::Relaxed);
    }
    let _irq = IrqGuard::new();
    // SAFETY: this is the only processor that runs, no program has run on it yet, and its
    // emergency stacks are the ones that it has.
    unsafe { prepare(percpu::index())? };
    USED.store(true, Ordering::Release);
    interrupts::load();
    Ok(())
}

/// What a program's tables have of the kernel if they are not the kernel's own: addresses,
/// numbers of pages, and rights. The entry pages are those of the processors that have one.
pub fn parts() -> impl Iterator<Item = (u64, usize, Protection)> {
    let code = (code(), CODE_BYTES / PAGE_SIZE as usize, Protection::CODE);
    let interrupts = (interrupts::table_of_the_gate(), 1, Protection::READ_ONLY);
    let segments = gdt::pages().map(|(start, pages)| (start, pages, Protection::READ_ONLY));
    let entry_pages = ENTRY_PAGES.iter().map(|page| page.load(Ordering::Acquire)).filter(|&page| page != 0);
    [code, interrupts].into_iter().chain(segments).chain(entry_pages.map(|page| (page, 1, Protection::DATA)))
}

/// Gives a processor its entry page, and its task state segment the stacks in it. The segment
/// has the emergency stacks already ([`gdt::prepare`]).
///
/// # Safety
///
/// As for [`gdt::set_stacks_of_the_gate`].
pub unsafe fn prepare(cpu: usize) -> Result<(), MapError> {
    // Every table of the programs reaches it through the same entry for 512 GiB.
    let address = phys::alloc_contiguous(1, 1, split::SHOWN_END).ok_or(MapError::OutOfMemory)?;
    // SAFETY: the frame was just allocated, and is identity mapped like all memory.
    unsafe { core::ptr::write_bytes(address as *mut u8, 0, PAGE_SIZE as usize) };
    if splits_tables()
        && let Err(error) = split::show(address, 1, Protection::DATA)
    {
        phys::free_frames(address, 1);
        return Err(error);
    }
    let page = page_at(address);
    for (small, top) in page.stacks.iter().zip(gdt::emergency_stacks(cpu)) {
        small.head.go_on.store(top, Ordering::Relaxed);
    }
    for small in &page.stacks {
        small.head.segment.store(KERNEL_DATA_SELECTOR, Ordering::Relaxed);
    }
    set_guards(page, GuardedBranches::default(), false);
    ENTRY_PAGES[cpu].store(address, Ordering::Release);
    let top = |stack: usize| address + head_at(stack) as u64;
    // SAFETY: guaranteed by the caller; the page is never given back.
    unsafe { gdt::set_stacks_of_the_gate(cpu, top(ENTRY_STACK), core::array::from_fn(top)) };
    Ok(())
}

/// The entry page at `address`.
fn page_at(address: u64) -> &'static EntryPage {
    // SAFETY: only `prepare` and `own_page` ask, for a frame that belongs to a processor or is
    // about to. It is identity mapped and never given back, and all that is in it is atomic.
    unsafe { &*(address as *const EntryPage) }
}

/// The entry page of this processor. Interrupts must be masked.
fn own_page() -> &'static EntryPage {
    page_at(ENTRY_PAGES[percpu::index()].load(Ordering::Relaxed))
}

/// Names the stack on which whatever interrupts a program is handled, on this processor.
/// Interrupts must be masked.
#[inline]
pub fn set_kernel_stack(top: u64) {
    own_page().stacks[ENTRY_STACK].head.go_on.store(top, Ordering::Relaxed);
}

/// What the register with IBRS is to hold in the kernel and in programs, if it has to be
/// changed between the two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuardedBranches {
    pub in_kernel: u64,
    pub in_programs: u64,
}

/// What this processor does on every way from here on, beside what has been decided for all
/// of them ([`splits_tables`]): `branches` if they are not alike, and `buffers`, which are
/// emptied. The register is as in the kernel already.
pub fn guard(branches: GuardedBranches, buffers: bool) {
    let _irq = IrqGuard::new();
    set_guards(own_page(), branches, buffers);
}

fn set_guards(page: &EntryPage, branches: GuardedBranches, buffers: bool) {
    let mut guards = 0;
    if splits_tables() {
        guards |= GUARD_TABLES;
    }
    if branches.in_kernel != branches.in_programs {
        guards |= GUARD_IBRS;
    }
    if buffers {
        guards |= GUARD_BUFFERS;
    }
    // What cannot be masked may come in between, and finds either the old bits or the new
    // ones; the values come first, so that they are there for those.
    page.numbers.in_kernel.store(branches.in_kernel, Ordering::Release);
    page.numbers.in_programs.store(branches.in_programs, Ordering::Release);
    page.numbers.guards.store(guards as u64, Ordering::Release);
    for small in &page.stacks {
        small.head.guards.store(guards, Ordering::Release);
    }
}

/// Goes on in ring 3 with the registers in `frame`. The stack of the caller is left as it is.
///
/// # Safety
///
/// Interrupts must be masked, the way must be in use, and the address space of the program
/// that the frame belongs to must be loaded. Nothing on the stack may be needed again.
pub unsafe fn leave(frame: &InterruptFrame) -> ! {
    // SAFETY: the way out reads the frame, goes to the entry page, which `prepare` has made,
    // and leaves for ring 3 with what is in it; and guaranteed by the caller.
    unsafe { duffos_gate_leave(frame) }
}

/// Test builds only: what an NMI that comes back looks at, wherever it came.
#[cfg(feature = "crash-test")]
pub mod test_hooks {
    use super::*;
    use crate::arch::percpu;

    unsafe extern "sysv64" {
        // Places in the assembly above. Up to the first, the tables of a program that was
        // interrupted are loaded; from the second on it is certain that there was one; up to the
        // third, IBRS is as in a program. On the way out it is that from the fourth on again, and
        // from the fifth on the tables are.
        static duffos_gate_in_kernels_tables: u8;
        static duffos_gate_in_from_a_program: u8;
        static duffos_gate_in_kernels_branches: u8;
        static duffos_gate_out_programs_branches: u8;
        static duffos_gate_out_programs_tables: u8;
    }

    /// The address of the entry page of this processor, zero if it has none. Interrupts must be
    /// masked.
    pub fn entry_page() -> u64 {
        ENTRY_PAGES[percpu::index()].load(Ordering::Relaxed)
    }

    /// Whether the tables and IBRS have to be those of a program where the interrupted code was.
    fn is_as_in_programs(frame: &InterruptFrame) -> (bool, bool) {
        if frame.cs & 3 == 3 {
            return (true, true);
        }
        let at = |place: &u8| &raw const *place as u64;
        // SAFETY: the symbols are defined by the assembly above, one byte each, and not changed.
        let [in_tables, in_program, in_branches, out_branches, out_tables] = unsafe {
            [
                at(&duffos_gate_in_kernels_tables),
                at(&duffos_gate_in_from_a_program),
                at(&duffos_gate_in_kernels_branches),
                at(&duffos_gate_out_programs_branches),
                at(&duffos_gate_out_programs_tables),
            ]
        };
        if !is_on_the_way(frame.rip) {
            return (false, false);
        }
        // What was interrupted before, by the interrupt that is on its way in here, shows by the
        // stack: the CPU goes to the entry page only from a program.
        let on_the_entry_page = frame.rsp & !(PAGE_SIZE - 1) == entry_page();
        match frame.rip {
            rip if rip < in_tables => (on_the_entry_page, on_the_entry_page),
            rip if rip < in_program => (false, on_the_entry_page),
            rip if rip < in_branches => (false, true),
            rip if rip < out_branches => (false, false),
            rip if rip < out_tables => (false, true),
            _ => (true, true),
        }
    }

    /// Stops the kernel if the emergency that `frame` belongs to has found CR3 or IBRS in another
    /// state than the one of the place that it has interrupted.
    pub fn check_what_was_found(frame: &InterruptFrame) {
        let above = &raw const *frame as u64 + size_of::<InterruptFrame>() as u64;
        // SAFETY: `duffos_gate_emergency` has written this right above the frame.
        let found = unsafe { (above as *const Found).read() };
        let numbers = &own_page().numbers;
        let guards = numbers.guards.load(Ordering::Relaxed) as u16;
        let (tables, branches) = is_as_in_programs(frame);
        let tables = tables && guards & GUARD_TABLES != 0;
        assert!(
            (found.cr3 & split::PROGRAMS != 0) == tables,
            "an NMI has found the wrong page tables ({:#x}) at {:#x}",
            found.cr3,
            frame.rip
        );
        let value = if branches { &numbers.in_programs } else { &numbers.in_kernel }.load(Ordering::Relaxed);
        assert!(
            guards & GUARD_IBRS == 0 || found.branches == value,
            "an NMI has found {:#x} in the register with IBRS and not {value:#x}, at {:#x}",
            found.branches,
            frame.rip
        );
    }
}
