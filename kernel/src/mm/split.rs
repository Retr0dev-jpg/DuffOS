//! The table that a program runs with where it must not have the kernel's pages in it.
//!
//! Some processors read for a program what its page tables forbid, and only say no
//! afterwards ("Meltdown", [`duffos_kcore::speculation`]). What is not in the tables cannot be
//! read. So on such a processor every address space has two top-level tables: the one of
//! [`super::user`], with the program and all of the kernel, which is loaded while the
//! kernel runs, and a second one with the program and the few pages of the kernel
//! without which the processor could not leave the program again.
//!
//! # The two of them
//!
//! They are two frames, one right after the other, and the number of the first is even. So
//! one bit of CR3 ([`PROGRAMS`]) says which of the two is loaded, and the way in and the way
//! out of the kernel ([`crate::arch::gate`]) change nothing but that bit: they need not know
//! which program it is. For that to be true whatever is loaded, *every* top-level
//! table that a processor ever has loaded while programs can run has an even frame: the
//! kernel's own, that of the firmware, and the first one of each program. The bit
//! is only ever set on the last few instructions before a program goes on, and cleared
//! by the first few after it was interrupted. Whoever else reads CR3 finds the first table.
//!
//! What lies below the top level the two share where it belongs to the program: 128
//! entries that are the same in both. In the first, they do not let anybody run what is
//! there, since the kernel has no business to; that decides nothing for the program, whose
//! own rights are in the tables below.
//!
//! With five levels, the entries of a program are in the table below the first entry of
//! the top level, and that table exists twice too. The top level of the second has
//! only that one entry.
//!
//! # What is shown of the kernel
//!
//! One entry, the first one of the table that maps 512 GiB with each, which leads to the same
//! tables for all programs ([`show`]). The pages are where they are for the kernel, so all of
//! them are memory below 512 GiB. Only the kernel can touch them.
//!
//! # Forgetting
//!
//! A processor keeps what it has looked up in the tables only until CR3 is written, because
//! the kernel makes no page a global one. The way in and the way out write it each time. So:
//!
//! * a processor that runs a program knows nothing of the pages of the kernel but those that
//!   are shown;
//! * whoever takes a page of a program away asks the processors that have the address space
//!   loaded ([`super::tlb`]), and an answer comes from the kernel, on the first table: the
//!   processor has forgotten everything on its way in, and forgets once more on its way out,
//!   before the program can use anything. What it does in between concerns the first table.
//!   That is so for each of the processors on which threads of one program run at the same
//!   time: they have the same two tables, and each its own CR3;
//! * a page of the kernel is never taken away from what is shown. A page that is added, for a
//!   processor that starts, was not there before, and nobody remembers that there was nothing.

use super::memmap::PAGE_SIZE;
use super::paging::{
    self, ENTRY_ADDRESS, ENTRY_LARGE, ENTRY_NO_EXECUTE, ENTRY_PRESENT, ENTRY_USER, ENTRY_WRITABLE, MapError,
    Protection, USER_ENTRIES, read_entry, table_index, write_entry,
};
use super::phys;
use crate::arch::gate;

/// The bit of CR3 that says that the second table is loaded, and how far behind the first it
/// is.
pub const PROGRAMS: u64 = PAGE_SIZE;
/// End of what can be shown of the kernel: what one entry of the fourth level maps.
pub const SHOWN_END: u64 = 1 << 39;
/// The levels below that entry, down to the one whose entries are pages.
const LEVELS_BELOW: u8 = 3;

/// Bits of an entry that the processor sets by itself: that it was used, and written to.
const ENTRY_USED: u64 = 1 << 5 | 1 << 6;

/// From here on every new address space has two tables, with nothing of the kernel in the
/// second one yet. Before there is a program.
pub fn begin() -> Result<(), MapError> {
    let frame = phys::alloc_zeroed_frame().ok_or(MapError::OutOfMemory)?;
    paging::set_shown(frame)
}

/// Shows `pages` pages of the kernel from `start` on to all programs, those that are there and
/// those that come. They are in the map of physical memory.
pub fn show(start: u64, pages: usize, protection: Protection) -> Result<(), MapError> {
    let (top, bits) = paging::shown(protection)?;
    for address in (0..pages as u64).map(|index| start + index * PAGE_SIZE) {
        // Where it is for the kernel, and nowhere else.
        if address >= SHOWN_END || paging::translate(address) != Some(address) {
            return Err(MapError::BadAddress);
        }
        let mut table = top;
        for level in (2..=LEVELS_BELOW).rev() {
            // SAFETY: `table` is a frame of these tables, which are never freed, identity
            // mapped like all memory, and the index is below 512. Whoever starts processors is
            // the only one here, one at a time.
            let entry = unsafe { (table as *mut u64).add(table_index(address, level)) };
            // SAFETY: as above.
            let mut value = unsafe { read_entry(entry) };
            if value & ENTRY_PRESENT == 0 {
                let frame = phys::alloc_zeroed_frame().ok_or(MapError::OutOfMemory)?;
                value = frame | ENTRY_PRESENT | ENTRY_WRITABLE;
                // SAFETY: as above; the new table is empty.
                unsafe { write_entry(entry, value) };
            }
            table = value & ENTRY_ADDRESS;
        }
        // SAFETY: as above. The page is one that `gate` wants shown.
        unsafe { write_entry((table as *mut u64).add(table_index(address, 1)), address | bits) };
    }
    Ok(())
}

/// Fills in the second tables of a new address space, which are empty: `root` and `low` are
/// the first ones, as for [`paging::adopt_user_root`], and `top` is where the tables of what
/// is shown begin.
///
/// # Safety
///
/// Behind each of the two has to be a frame that belongs to the same address space, filled
/// with zeros, and no processor may have loaded any of them yet.
pub(super) unsafe fn fill(root: u64, low: u64, top: u64) {
    // SAFETY: guaranteed by the caller; the frames are identity mapped.
    unsafe {
        write_entry((low + PROGRAMS) as *mut u64, top | ENTRY_PRESENT | ENTRY_WRITABLE);
        if low != root {
            // Ring 3 has to come through here, as in the first table.
            let entry = (low + PROGRAMS) | ENTRY_PRESENT | ENTRY_WRITABLE | ENTRY_USER;
            write_entry((root + PROGRAMS) as *mut u64, entry);
        }
    }
}

/// Enters a table of the program into both tables. `entry` is the place in the first one.
///
/// # Safety
///
/// `entry` must point to one of the program's own entries in the table that has a second one
/// behind it, and `value` must lead to a table that belongs to the program.
pub(super) unsafe fn enter(entry: *mut u64, value: u64, no_execute: bool) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        write_entry(entry.byte_add(PROGRAMS as usize), value);
        write_entry(entry, value | if no_execute { ENTRY_NO_EXECUTE } else { 0 });
    }
}

/// Looks through everything that the second tables of an address space lead to, and stops
/// the kernel if a program had more than it should: anything but its own `pages` pages and
/// what [`gate::parts`] says, or that with other rights. For builds for tests.
pub(super) fn check(root: u64, low: u64, pages: usize) {
    let second = |table: u64| (table + PROGRAMS) as *const u64;
    // SAFETY, for all of them: the tables belong to the address space, which exists, or are
    // those of what is shown, which stay. All are identity mapped, and indices are below 512.
    let read = |table: *const u64, index: usize| unsafe { read_entry(table.add(index)) };
    if low != root {
        assert!(read(second(root), 0) & ENTRY_ADDRESS == second(low) as u64, "the second table leads elsewhere");
        assert!((1..512).all(|index| read(second(root), index) == 0), "a program has more than one top-level entry");
    }
    let mut found = 0;
    for index in 0..512 {
        let entry = read(second(low), index);
        if USER_ENTRIES.contains(&index) {
            let first = read(low as *const u64, index);
            let same = (entry ^ first) & !(ENTRY_NO_EXECUTE | ENTRY_USED) == 0;
            assert!(same, "the two tables of a program lead to different places");
            if entry & ENTRY_PRESENT != 0 {
                found += leaves(entry & ENTRY_ADDRESS, LEVELS_BELOW, 0, &mut |_, page| {
                    assert!(page & ENTRY_USER != 0, "a page of the kernel is among those of a program");
                });
            }
        } else if index != 0 {
            assert!(entry == 0, "a program has entry {index} of the kernel");
        }
    }
    assert!(found == pages, "a program has {found} pages in its table and not {pages}");

    let top = read(second(low), 0);
    assert!(top & ENTRY_USER == 0, "what is shown of the kernel is open to programs");
    let shown = leaves(top & ENTRY_ADDRESS, LEVELS_BELOW, 0, &mut |address, page| {
        let part = gate::parts().find(|&(start, pages, _)| (start..start + pages as u64 * PAGE_SIZE).contains(&address));
        let bits = part.and_then(|(_, _, protection)| paging::shown(protection).ok()).map(|(_, bits)| address | bits);
        assert!(bits == Some(page & !ENTRY_USED), "a program has {address:#x} of the kernel, with the entry {page:#x}");
    });
    assert!(shown == gate::parts().map(|(_, pages, _)| pages).sum(), "{shown} pages of the kernel are shown");
}

/// Calls `visit` with the address and the entry of each page below `table`, which maps what
/// begins at `base` and is on `level`. Returns how many there are.
fn leaves(table: u64, level: u8, base: u64, visit: &mut dyn FnMut(u64, u64)) -> usize {
    let mut found = 0;
    for index in 0..512u64 {
        // SAFETY: as in `check`.
        let entry = unsafe { read_entry((table as *const u64).add(index as usize)) };
        if entry & ENTRY_PRESENT == 0 {
            continue;
        }
        let address = base + (index << (12 + 9 * (level as u32 - 1)));
        if level == 1 {
            visit(address, entry);
            found += 1;
        } else {
            assert!(entry & ENTRY_LARGE == 0, "a program has a large page at {address:#x}");
            found += leaves(entry & ENTRY_ADDRESS, level - 1, address, visit);
        }
    }
    found
}
