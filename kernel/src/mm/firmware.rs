//! The address space in which the services of the firmware run.
//!
//! The firmware leaves a few services behind that work while the system runs: its
//! variables, the end of the power. Their code and data stay in memory, and they
//! are called at the addresses they were loaded to
//! (`SetVirtualAddressMap` is not used), so what they need has to be mapped where
//! it is. But only for them. In the tables of the kernel, and with that in those of
//! all programs, this memory can be read and neither written to nor run: whoever
//! gets the kernel to jump or to write to a wrong place finds nothing there.
//!
//! While a service runs, the processor has the tables that are built here. They are
//! those of the kernel but for the memory of the firmware, which is mapped as
//! [`duffos_boot::runtime`] says: code that is not written to, data that is not run,
//! the registers of a device without a cache. Only if the firmware does not say
//! which part is which are there pages that can be both, and the log says so.
//!
//! # How they are made
//!
//! A table that leads to the memory of the firmware is a copy of the kernel's, with
//! other entries for that memory; every other table is the kernel's own. A copy does
//! not follow when the kernel changes the original later on: it maps the registers of a
//! device, or splits a large page. So the tables are only good for what the kernel has
//! mapped when they are made, which is all that is needed for a call: its code, its data
//! in the image, the heap and the stacks (whose tables are shared). What a driver uses
//! is not. Nothing but the call itself runs with these tables: interrupts are masked, and
//! a panic goes back to those of the kernel first.

use alloc::vec::Vec;

use duffos_boot::runtime::{Access, Layout, Piece};

use super::memmap::PAGE_SIZE;
use super::paging::{
    self, ENTRY_ADDRESS, ENTRY_CACHE_DISABLE, ENTRY_LARGE, ENTRY_NO_EXECUTE, ENTRY_PRESENT, ENTRY_WRITABLE,
    ENTRY_WRITE_THROUGH, HEAP_BASE, LARGE_PAGE_SIZE, MapError, STACKS_BASE, USER_BASE, USER_END, is_canonical,
    read_entry, table_index, write_entry,
};
use super::phys;

/// The tables while they are made.
struct Tables {
    root: u64,
    /// 4 or 5.
    levels: u8,
    no_execute: bool,
    /// The frames that are not the kernel's, the top-level table first.
    own: Vec<u64>,
}

/// Builds the tables, with the memory of the firmware as `layout` says, and answers
/// the physical address of the top-level one and how many there are. They stay for as
/// long as the system runs.
///
/// Only at the start, while no other processor runs: the kernel must not change the
/// tables that are copied here. But not before the heap and the first stack have tables,
/// which is [`MapError::NotReady`]: what the kernel enters into its top-level table later
/// on is missing in the copy, and a call would end without a stack, and the computer
/// with it.
pub fn build(layout: &Layout) -> Result<(u64, usize), MapError> {
    let kernel = paging::user_layout()?;
    let mut tables = Tables {
        root: 0,
        levels: kernel.levels,
        no_execute: kernel.no_execute,
        own: Vec::new(),
    };
    // Its frame has an even number, as that of every top-level table ([`super::split`]).
    tables.own.try_reserve(1).map_err(|_| MapError::OutOfMemory)?;
    tables.root = phys::alloc_zeroed_even_beyond(0, false).ok_or(MapError::OutOfMemory)?;
    tables.own.push(tables.root);
    paging::copy_kernel_root(tables.root);
    let mapped = if [HEAP_BASE, STACKS_BASE].into_iter().all(|address| tables.leads_on(address)) {
        layout.pieces.iter().try_for_each(|piece| tables.map(piece))
    } else {
        Err(MapError::NotReady)
    };
    if let Err(error) = mapped {
        for &frame in &tables.own {
            phys::free_frames(frame, 1);
        }
        return Err(error);
    }
    Ok((tables.root, tables.own.len()))
}

impl Tables {
    fn new_table(&mut self) -> Result<u64, MapError> {
        self.own.try_reserve(1).map_err(|_| MapError::OutOfMemory)?;
        let frame = phys::alloc_zeroed_frame().ok_or(MapError::OutOfMemory)?;
        self.own.push(frame);
        Ok(frame)
    }

    /// Whether the top-level table has an entry for `address`.
    fn leads_on(&self, address: u64) -> bool {
        // SAFETY: the table is a frame, identity mapped like all memory, and the index is
        // below 512.
        let entry = unsafe { read_entry((self.root as *const u64).add(table_index(address, self.levels))) };
        entry & ENTRY_PRESENT != 0
    }

    fn leaf_bits(&self, access: Access) -> u64 {
        let never_run = if self.no_execute { ENTRY_NO_EXECUTE } else { 0 };
        ENTRY_PRESENT
            | match access {
                Access::Code => 0,
                Access::ReadOnly => never_run,
                Access::Data => ENTRY_WRITABLE | never_run,
                Access::CodeAndData => ENTRY_WRITABLE,
                Access::Device => ENTRY_WRITABLE | never_run | ENTRY_CACHE_DISABLE | ENTRY_WRITE_THROUGH,
            }
    }

    /// Maps a piece at its physical address, with 2 MiB pages where they fit.
    fn map(&mut self, piece: &Piece) -> Result<(), MapError> {
        let is_the_kernels = is_canonical(piece.start, self.levels)
            && is_canonical(piece.end - 1, self.levels)
            && (piece.end <= USER_BASE || USER_END <= piece.start);
        if !is_the_kernels || !piece.start.is_multiple_of(PAGE_SIZE) || !piece.end.is_multiple_of(PAGE_SIZE) {
            return Err(MapError::BadAddress);
        }
        let bits = self.leaf_bits(piece.access);
        // Page 0 stays what it is for the kernel: nothing.
        let mut address = piece.start.max(PAGE_SIZE);
        while address < piece.end {
            let large = address.is_multiple_of(LARGE_PAGE_SIZE) && piece.end - address >= LARGE_PAGE_SIZE;
            let (level, bytes, size) = if large { (2, LARGE_PAGE_SIZE, ENTRY_LARGE) } else { (1, PAGE_SIZE, 0) };
            let entry = self.entry(address, level)?;
            // SAFETY: the entry is in a table of this address space alone, which no
            // processor has loaded yet.
            unsafe { write_entry(entry, address | bits | size) };
            address += bytes;
        }
        Ok(())
    }

    /// The entry that maps `address` at `target` (1 for a page of 4 KiB, 2 for one of
    /// 2 MiB). Every table on the way to it is one of these tables' own then.
    fn entry(&mut self, address: u64, target: u8) -> Result<*mut u64, MapError> {
        let mut table = self.root;
        for level in (target + 1..=self.levels).rev() {
            // SAFETY: `table` is a frame of these tables, identity mapped like all
            // memory, and the index is below 512.
            let entry = unsafe { (table as *mut u64).add(table_index(address, level)) };
            // SAFETY: as above.
            let value = unsafe { read_entry(entry) };
            let below = value & ENTRY_ADDRESS;
            let is_table = value & ENTRY_PRESENT != 0 && value & ENTRY_LARGE == 0;
            if is_table && self.own.contains(&below) {
                table = below;
                continue;
            }
            let copy = self.new_table()?;
            if is_table {
                // SAFETY: both are frames, one of the kernel's tables and one that was
                // just allocated. Nobody changes the first meanwhile (see `build`).
                unsafe { core::ptr::copy_nonoverlapping(below as *const u64, copy as *mut u64, 512) };
            } else if value & ENTRY_PRESENT != 0 {
                if level != 2 {
                    return Err(MapError::UnsupportedLargePage);
                }
                let base = below & !(LARGE_PAGE_SIZE - 1);
                let flags = value & !(ENTRY_ADDRESS | ENTRY_LARGE);
                for index in 0..512u64 {
                    // SAFETY: the frame was just allocated, and the index is below 512.
                    unsafe { (copy as *mut u64).add(index as usize).write((base + index * PAGE_SIZE) | flags) };
                }
            }
            // The entries on the way allow everything; the last one decides.
            // SAFETY: as above, and the copy leads where the entry did.
            unsafe { write_entry(entry, copy | ENTRY_PRESENT | ENTRY_WRITABLE) };
            table = copy;
        }
        // SAFETY: as above.
        Ok(unsafe { (table as *mut u64).add(table_index(address, target)) })
    }
}
