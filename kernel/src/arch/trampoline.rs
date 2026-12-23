//! The page in which a processor begins, and its way from there into the kernel.
//!
//! A processor that is told to start does what the one of an old PC did when it
//! was switched on: it runs in 16-bit mode, without paging, and sees one
//! megabyte. So there is one page down there with the few instructions that
//! bring it to 64-bit mode and to the page tables of the kernel, and with a block
//! of what they need for that. The page is taken from the memory map
//! ([`mm::low_page`]) and stays what it is for good: after a deep sleep even the
//! first processor begins in it.
//!
//! ```text
//! 0x000  entry in 16-bit mode, with the page as code segment
//! 0x100  entry in 32-bit mode, flat and without paging
//! 0xF00  the block (`Block`)
//! ```
//!
//! The page is ordinary memory, which nobody can run, but for the moments in which
//! a processor is on its way ([`Trampoline::fill`]); then nobody can write to it.
//! And there is one more page: in 32-bit mode the address of the page tables has
//! 32 bits, but the first table of the kernel may lie anywhere. A copy of it below
//! 4 GiB serves until 64-bit mode is reached. The tables below it may lie where they
//! want.

use core::arch::global_asm;
use core::fmt;
use core::mem::offset_of;

use super::cpu;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::paging::{self, MapError, Protection};
use crate::mm::{self, phys};

// The code of the page. It runs at another address than the one it is linked to,
// and in 16-bit and 32-bit mode where the linker knows nothing about: hence
// numbers and no names, from the start of the page in 16-bit mode and from the
// address in EBX afterwards. The two far jumps go through the block, where
// `Trampoline::fill` has put the addresses of the two parts that follow.
global_asm!(
    r#"
    .text
    .p2align 8
    .global duffos_trampoline
    duffos_trampoline:
    .code16
        cli
        cld
        mov bx, cs
        mov ds, bx
        lgdt [0xF20]
        mov eax, cr0
        or eax, 1
        mov cr0, eax
        // Nothing comes between the two: the processor makers ask for a jump right
        // after the change of the mode.
        jmp fword ptr [0xF28]

    .p2align 8
    .global duffos_trampoline_32
    duffos_trampoline_32:
    .code32
        // mov ebx, with the address of the page behind it.
        .byte 0xBB
        .long 0
        cli
        cld
        // Who comes from the part above has the table already. Firmware that wakes
        // the computer begins here, with one of its own. The segment of the code
        // begins at zero either way; that of the data may still begin at the page.
        lgdt cs:[ebx + 0xF20]
        mov ax, 0x10
        mov ds, ax
        mov ss, ax
        mov eax, [ebx + 0xF38]
        mov cr4, eax
        mov eax, [ebx + 0xF3C]
        mov cr3, eax
        mov ecx, 0xC0000080
        rdmsr
        or eax, [ebx + 0xF40]
        wrmsr
        // Paging, write protection for the kernel as well, protected mode; and
        // with the two bits for them clear the caches are on.
        mov eax, 0x80010001
        mov cr0, eax
        jmp fword ptr [ebx + 0xF30]

    .global duffos_trampoline_64
    duffos_trampoline_64:
    .code64
        mov ax, 0x10
        mov ds, ax
        mov es, ax
        mov ss, ax
        mov rax, [rbx + 0xF48]
        mov cr3, rax
        mov rsp, [rbx + 0xF50]
        mov rdi, [rbx + 0xF58]
        mov rax, [rbx + 0xF60]
        xor ebp, ebp
        call rax
        ud2
    .global duffos_trampoline_end
    duffos_trampoline_end:
    "#
);

unsafe extern "C" {
    // See the assembly above. Only the addresses are used.
    static duffos_trampoline: u8;
    static duffos_trampoline_32: u8;
    static duffos_trampoline_64: u8;
    static duffos_trampoline_end: u8;
}

/// Where the 32-bit part begins.
const ENTRY_32: usize = 0x100;
/// Where the address of the page belongs in it.
const PAGE_IN_ENTRY_32: usize = ENTRY_32 + 1;
/// Where the block begins.
const BLOCK: usize = 0xF00;

/// The selector of a segment of 32-bit code in the table of the block.
const CODE_32: u16 = 0x08;
/// That of 64-bit code.
const CODE_64: u16 = 0x18;
/// The table: nothing, 32-bit code, data, 64-bit code, all of them flat.
const SEGMENTS: [u64; 4] = [0, 0x00CF_9A00_0000_FFFF, 0x00CF_9200_0000_FFFF, 0x00AF_9A00_0000_FFFF];

const CR4_PAE: u64 = 1 << 5;
const CR4_MACHINE_CHECK: u64 = 1 << 6;
const CR4_LA57: u64 = 1 << 12;
const EFER_LONG_MODE: u32 = 1 << 8;

/// Where a far jump goes.
#[repr(C)]
struct Far {
    offset: u32,
    selector: u16,
    unused: u16,
}

/// What the code of the page reads.
#[repr(C)]
struct Block {
    segments: [u64; 4],
    /// The operand of `lgdt`: the last byte of the table and its address, whose
    /// halves come one after the other.
    segments_pointer: [u16; 4],
    to_32: Far,
    to_64: Far,
    cr4: u32,
    /// The first table of the kernel, or a copy of it, below 4 GiB.
    low_table: u32,
    /// The bits to set in EFER.
    efer: u32,
    unused: u32,
    table: u64,
    stack: u64,
    argument: u64,
    entry: u64,
}

const _: () = assert!(BLOCK + offset_of!(Block, segments_pointer) == 0xF20);
const _: () = assert!(BLOCK + offset_of!(Block, to_32) == 0xF28);
const _: () = assert!(BLOCK + offset_of!(Block, to_64) == 0xF30);
const _: () = assert!(BLOCK + offset_of!(Block, cr4) == 0xF38);
const _: () = assert!(BLOCK + offset_of!(Block, low_table) == 0xF3C);
const _: () = assert!(BLOCK + offset_of!(Block, efer) == 0xF40);
const _: () = assert!(BLOCK + offset_of!(Block, table) == 0xF48);
const _: () = assert!(BLOCK + offset_of!(Block, stack) == 0xF50);
const _: () = assert!(BLOCK + offset_of!(Block, argument) == 0xF58);
const _: () = assert!(BLOCK + offset_of!(Block, entry) == 0xF60);
const _: () = assert!(BLOCK + size_of::<Block>() <= PAGE_SIZE as usize);

/// Why no processor can be brought into the kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrampolineError {
    /// The first megabyte has no free page.
    NoPage,
    /// There is no memory below 4 GiB for the copy of the table.
    NoTable,
}

impl fmt::Display for TrampolineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            TrampolineError::NoPage => "there is no free page below 1 MiB to start them from",
            TrampolineError::NoTable => "there is no memory below 4 GiB for their first page table",
        })
    }
}

/// The page while it is in use. Afterwards nobody can run it any more, and the
/// copy of the table is given back: no processor may be on its way then.
pub struct Trampoline {
    page: u64,
    low_table: u64,
}

impl Trampoline {
    pub fn new() -> Result<Self, TrampolineError> {
        let page = mm::low_page().ok_or(TrampolineError::NoPage)?;
        let low_table = phys::alloc_contiguous(1, 1, 1 << 32).ok_or(TrampolineError::NoTable)?;
        paging::copy_kernel_root(low_table);
        Ok(Self { page, low_table })
    }

    /// What the interrupt that starts a processor says about where it begins.
    pub fn vector(&self) -> u8 {
        (self.page / PAGE_SIZE) as u8
    }

    /// Makes the page ready for the next processor, which goes on in `entry`, on
    /// the stack whose first byte that is not its own any more is at `stack`, with
    /// `argument`. Interrupts are masked there. The last one must have left the
    /// page by now.
    pub fn fill(&self, entry: extern "sysv64" fn(u64) -> !, stack: u64, argument: u64) -> Result<(), MapError> {
        paging::protect(self.page, 1, Protection::DATA)?;
        let start = &raw const duffos_trampoline as usize;
        let part = |symbol: *const u8| symbol as usize - start;
        let length = part(&raw const duffos_trampoline_end);
        assert!(part(&raw const duffos_trampoline_32) == ENTRY_32 && length <= BLOCK, "the start page is laid out wrong");
        let page = self.page as u32;
        let segments = page + BLOCK as u32;
        let block = Block {
            segments: SEGMENTS,
            segments_pointer: [size_of_val(&SEGMENTS) as u16 - 1, segments as u16, (segments >> 16) as u16, 0],
            to_32: Far {
                offset: page + ENTRY_32 as u32,
                selector: CODE_32,
                unused: 0,
            },
            to_64: Far {
                offset: page + part(&raw const duffos_trampoline_64) as u32,
                selector: CODE_64,
                unused: 0,
            },
            cr4: (cpu::read_cr4() & (CR4_LA57 | CR4_MACHINE_CHECK) | CR4_PAE) as u32,
            low_table: self.low_table as u32,
            efer: EFER_LONG_MODE | paging::no_execute_in_efer() as u32,
            unused: 0,
            table: paging::kernel_root(),
            stack,
            argument,
            entry: entry as usize as u64,
        };
        // SAFETY: the page is free memory that was set aside for this alone, it
        // is mapped at its physical address, and was just made writable. The code
        // is as long as said and ends before the block, as was made sure of, and
        // the block ends with the page. The address behind the first byte of the
        // 32-bit part need not be a multiple of four.
        unsafe {
            let to = self.page as *mut u8;
            core::ptr::copy_nonoverlapping(&raw const duffos_trampoline, to, length);
            to.add(PAGE_IN_ENTRY_32).cast::<u32>().write_unaligned(page);
            to.add(BLOCK).cast::<Block>().write(block);
        }
        paging::protect(self.page, 1, Protection::CODE)
    }
}

impl Drop for Trampoline {
    fn drop(&mut self) {
        // Nothing is mapped that was not before, so this needs no memory and
        // cannot fail.
        let _ = paging::protect(self.page, 1, Protection::DATA);
        phys::free_frames(self.low_table, 1);
    }
}
