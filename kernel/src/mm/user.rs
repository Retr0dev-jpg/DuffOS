//! The address space of a program.
//!
//! An [`AddressSpace`] owns the page tables that map the part of one program
//! ([`paging::USER_BASE`] to [`paging::USER_END`]) and every frame mapped
//! there. Its top-level table also holds the kernel's entries, which
//! `paging` keeps up to date, so the kernel runs the same in every address
//! space. Where a program must not run with that one, there is a second one behind it, with
//! the same entries for the part of the program ([`super::split`]).
//!
//! The kernel never reads or writes memory through the addresses of a
//! program. When a system call passes a pointer, the kernel looks the
//! address up in the program's tables ([`AddressSpace::is_accessible`]), which says
//! whether the program itself may read or write there, and then reaches the
//! frame through its own map of physical memory ([`AddressSpace::read`],
//! [`AddressSpace::write`]). A pointer that is wrong is an error for the
//! program, never a page fault in the kernel.
//!
//! The threads of a program share its address space, and use it on several processors
//! at the same time. The kernel works on it for one of them at a time: whoever does has
//! the lock of the memory of the program, so no page goes away between the look at its
//! entry and the end of the copy. What is in the page can change under the copy
//! all the same, so whoever wants to rely on what was in the memory looks at the
//! copy.
//!
//! The code and the constants of a program that runs already, or of a library that another program has
//! opened, are not put into memory once more:
//! the address space maps the same frames ([`super::shared`]). Their entries are marked,
//! nobody can write there, and whoever takes pages away leaves the frames of these alone.
//!
//! A page that the program has for itself can be on the disk ([`moving`]). Its entry says so, and
//! nothing else tells it from one that is there: it counts, whoever may use it may, and it is brought
//! in for that. That is why the kernel needs the address space to itself also where it only reads.
//!
//! Used is not the same as loaded. A processor goes on with the address space
//! of a program while tasks of the kernel run, which need none of their own,
//! so it may still have the one of a program that has ended. Which processors
//! have it is kept for each ([`tlb`]). They are asked whenever pages are taken
//! away, and dropping an [`AddressSpace`] begins with having them leave it.

mod moving;

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use duffos_kcore::swap::{self as rules, ACCESSED, decode};
use duffos_lang::{Say, Speaker, say};

use super::aside::{self, SetAside};
use super::cushion;
use super::memmap::PAGE_SIZE;
use super::paging::{
    self, BATCH, ENTRY_ADDRESS, ENTRY_LARGE, ENTRY_NO_EXECUTE, ENTRY_PRESENT, ENTRY_SHARED, ENTRY_USER,
    ENTRY_WRITABLE, MapError, USER_BASE, USER_END, USER_ENTRIES, read_entry, table_index, write_entry,
};
use super::phys;
use super::shared::Shared;
use super::split;
use super::swap::{self, Waiting};
use super::tlb::{self, SpaceId};
use crate::arch::cpu;
use crate::task;
pub use moving::{Lost, Swept};

/// Frames that programs leave free whatever they ask for, so that the
/// kernel can still grow its heap and its tables. Set by [`init`].
static RESERVED_FRAMES: AtomicUsize = AtomicUsize::new(usize::MAX);
/// The same with the frames that are in the cushion of the kernel by now ([`cushion`]).
static KEPT_BACK: AtomicUsize = AtomicUsize::new(0);

/// Frames that are kept back besides, for looking at a password: whoever is locked out
/// because the programs have all the memory could not even close one of them.
static PASSWORD_FRAMES: AtomicUsize = AtomicUsize::new(0);

/// The least that is kept back for the kernel: 4 MiB.
const MIN_RESERVED_FRAMES: usize = 1024;

/// Decides how much memory stays out of the reach of programs: a sixteenth
/// of all that is managed, and at least [`MIN_RESERVED_FRAMES`]. The cushion for
/// the small requests of the kernel is filled out of it. Returns the number of frames.
pub fn init() -> usize {
    let (_, tracked) = phys::frame_counts();
    let reserved = (tracked / 16).max(MIN_RESERVED_FRAMES);
    RESERVED_FRAMES.store(reserved, Ordering::Release);
    KEPT_BACK.store(reserved, Ordering::Release);
    // Where there is not even that much, the memory keeper fills it as soon as there is.
    let cushion = cushion::fill(reserved);
    RESERVED_FRAMES.store(reserved - cushion, Ordering::Release);
    reserved
}

/// How many frames are kept back for the kernel, with those that it has set aside for small
/// requests. Zero before [`init`].
pub fn kept_back() -> usize {
    KEPT_BACK.load(Ordering::Acquire)
}

/// Keeps `bytes` more back for the kernel, which needs so much to look at a password; 0 if
/// there is none to look at.
pub fn keep_for_passwords(bytes: usize) {
    PASSWORD_FRAMES.store(bytes.div_ceil(PAGE_SIZE as usize), Ordering::Release);
}

/// All that is kept back: a program gets no frame if less than this were free afterwards.
pub(super) fn reserved_frames() -> usize {
    RESERVED_FRAMES.load(Ordering::Acquire).saturating_add(PASSWORD_FRAMES.load(Ordering::Acquire))
}

/// Sets `frames` frames aside that the kernel is about to take for something that a program has asked
/// for: programs leave them free until the caller has taken them, or until what this returns is gone, and
/// nobody else is told that they are there. If what is kept back for the kernel would not stay whole, this
/// waits until memory of programs is on the disk, if there is swap. `None` if there is not enough.
pub fn set_aside(frames: usize) -> Option<SetAside> {
    let (aside, is_enough) = wait_for(frames);
    is_enough.then_some(aside)
}

/// The same for somebody who asks for the memory even if that leaves less than is kept back for the kernel, and is
/// told then whether he may have it (`room.rs`). The frames are set aside in any case: if programs went on taking
/// them between that answer and the last frame, he would take what is missing from the kernel, and a program would
/// have to go for it.
pub fn set_aside_anyhow(frames: usize) -> SetAside {
    wait_for(frames).0
}

/// Sets frames aside and waits for them. Returns whether they are there.
fn wait_for(frames: usize) -> (SetAside, bool) {
    let aside = SetAside::new(frames);
    let is_enough = || aside.promise(reserved_frames(), || phys::frame_counts().0);
    let is_enough = or_wait(|| is_enough().then_some(())).is_some();
    (aside, is_enough)
}

/// A frame for a program, filled with zeros, unless that would eat into what is
/// kept back for the kernel, or is set aside for somebody ([`set_aside`]).
fn alloc_user_frame() -> Option<u64> {
    phys::alloc_zeroed_frame_beyond(reserved_frames().saturating_add(aside::left_by_programs()))
}

/// The same as long as another page may go for it: then a little more stays free.
fn alloc_user_frame_beyond_spare() -> Option<u64> {
    match swap::spare() {
        Some(spare) => phys::alloc_zeroed_frame_beyond(spare.saturating_add(aside::left_by_programs())),
        None => alloc_user_frame(),
    }
}

/// The same for whoever has no pages of a program at hand that could make room for it: waits until
/// memory of others is on the disk, if there is swap.
pub(super) fn wait_for_user_frame() -> Option<u64> {
    or_wait(alloc_user_frame)
}

/// The same for a table at the top of an address space, with a second one behind it if `split`
/// says so.
fn alloc_top_table(split: bool) -> Option<u64> {
    let _aside = SetAside::new(2);
    // What others have only asked for does not count: two that wait here would both leave it to the other one.
    or_wait(|| phys::alloc_zeroed_even_beyond(reserved_frames().saturating_add(aside::promised()), split))
}

/// Tries `alloc` until it finds something or waiting for it is in vain.
fn or_wait<T>(alloc: impl Fn() -> Option<T>) -> Option<T> {
    let mut waiting = Waiting::new();
    loop {
        if let Some(found) = alloc() {
            return Some(found);
        }
        if !waiting.wait_for_room() {
            return None;
        }
    }
}

/// What a program may do with a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    pub writable: bool,
    pub executable: bool,
}

impl Access {
    /// Code: read and run.
    pub const CODE: Self = Self { writable: false, executable: true };
    /// Constants: read.
    pub const READ_ONLY: Self = Self { writable: false, executable: false };
    /// Data: read and write.
    pub const DATA: Self = Self { writable: true, executable: false };
}

/// What the kernel wants with memory of a program.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    /// To read it, which the program may do as well wherever it has a page.
    Read,
    /// To write what the program could have written itself.
    Write,
    /// To put something there before the program runs, whether that may write there or not.
    Fill,
}

/// Why a page could not be mapped for a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserMapError {
    /// There is no frame left that programs may have.
    OutOfMemory,
    /// The program has as many pages as it may have.
    Limit,
    /// The address is not in the part of a program, or not at the start of
    /// a page.
    BadAddress,
    /// There is a page at the address already.
    AlreadyMapped,
    /// Address spaces cannot be made (yet, or too many exist).
    Tables(MapError),
}

impl Say for UserMapError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            UserMapError::OutOfMemory => say!(to, "there is not enough memory"),
            UserMapError::Limit => say!(to, "it would have more memory than a program may have"),
            UserMapError::BadAddress => say!(to, "the address is not one a program can have"),
            UserMapError::AlreadyMapped => say!(to, "two of its pages would be at the same address"),
            UserMapError::Tables(error) => say!(to, "no address space can be made for it ({error})", error = error),
        }
    }
}

impl fmt::Display for UserMapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// The page tables and the memory of one program.
pub struct AddressSpace {
    /// The name by which processors load it and are asked about it.
    id: SpaceId,
    /// Physical address of the top-level table.
    root: u64,
    /// The table whose entries [`USER_ENTRIES`] are the program's: the
    /// top-level table with four levels, the one below its first entry with
    /// five.
    low: u64,
    /// Whether the CPU supports the no-execute bit.
    no_execute: bool,
    /// Whether there is a second table behind each of the two, for the program to run with.
    split: bool,
    /// Frames that hold page tables, the ones above included.
    table_frames: usize,
    /// Pages that the program has.
    pages: usize,
    /// Those among them whose frames are not its own.
    shared_pages: usize,
    /// Those among them that are on the disk.
    away: usize,
    /// Those among them that are in memory and could go to the disk.
    could_go: usize,
    /// Where the search for pages goes on that nobody has used for a while.
    hand: u64,
    /// What stays in memory for the moment.
    held: Range<u64>,
    /// A page was wanted and did not come back.
    lost: Option<Lost>,
    /// What these belong to: the program itself, and the libraries that it has opened.
    shared: Vec<Arc<Shared>>,
    /// The most pages the program may have.
    limit_pages: usize,
}

// SAFETY: the address space owns its frames; the raw addresses in it are
// not tied to a task.
unsafe impl Send for AddressSpace {}

impl AddressSpace {
    /// An address space with nothing in the part of the program, which may
    /// hold up to `limit_pages` pages.
    pub fn new(limit_pages: usize) -> Result<Self, UserMapError> {
        let layout = paging::user_layout().map_err(UserMapError::Tables)?;
        // The frames of each table at the top: the second one is behind the first.
        let frames = if layout.split { 2 } else { 1 };
        let root = alloc_top_table(layout.split).ok_or(UserMapError::OutOfMemory)?;
        let low = if layout.levels == 5 {
            match alloc_top_table(layout.split) {
                Some(low) => low,
                None => {
                    phys::free_frames(root, frames);
                    return Err(UserMapError::OutOfMemory);
                }
            }
        } else {
            root
        };
        let id = match paging::adopt_user_root(root, low) {
            Ok(id) => id,
            Err(error) => {
                phys::free_frames(root, frames);
                if low != root {
                    phys::free_frames(low, frames);
                }
                return Err(UserMapError::Tables(error));
            }
        };
        Ok(Self {
            id,
            root,
            low,
            no_execute: layout.no_execute,
            split: layout.split,
            table_frames: if low == root { frames } else { 2 * frames },
            pages: 0,
            shared_pages: 0,
            away: 0,
            could_go: 0,
            hand: USER_BASE,
            held: 0..0,
            lost: None,
            shared: Vec::new(),
            limit_pages,
        })
    }

    /// The name by which a processor loads it.
    pub fn id(&self) -> SpaceId {
        self.id
    }

    /// Pages that the program has, those on the disk included.
    pub fn pages(&self) -> usize {
        self.pages
    }

    /// Those among them that are on the disk.
    pub fn pages_on_the_disk(&self) -> usize {
        self.away
    }

    /// The most pages the program may have.
    pub fn limit_pages(&self) -> usize {
        self.limit_pages
    }

    /// The frames that are its own: the pages in memory that it shares with nobody, and the tables.
    pub fn own_frames(&self) -> usize {
        self.pages - self.shared_pages - self.away + self.table_frames
    }

    /// The pages that are counted for this one: its own, also those on the disk, and what it shares
    /// with others if that is not counted for one of them.
    pub fn counted_pages(&self) -> usize {
        let shared = self.shared.iter().filter(|shared| shared.counts_for(self.id.serial()));
        self.own_frames() + self.away + shared.map(|shared| shared.pages()).sum::<usize>()
    }

    /// The frames that would come back if it went now: its own, and what it could share with others
    /// if none of them has it at this moment.
    pub fn frames_to_come_back(&self) -> usize {
        let shared = self.shared.iter().filter(|shared| Arc::strong_count(shared) == 1);
        self.own_frames() + shared.map(|shared| shared.pages()).sum::<usize>()
    }

    /// Frees everything. Returns how many frames came back: those that others still use have not.
    pub fn free(mut self) -> usize {
        let (own, serial, shared) = (self.own_frames(), self.id.serial(), core::mem::take(&mut self.shared));
        drop(self);
        let freed = |shared: Arc<Shared>| {
            shared.leave(serial);
            Arc::into_inner(shared).map_or(0, |shared| shared.pages())
        };
        own + shared.into_iter().map(freed).sum::<usize>()
    }

    /// Whether `address` is the start of a page in the part of a program. The last page of it
    /// is none: the address behind it is not one that a processor takes, and a system call from
    /// the last two bytes would have to return there, which the processor refuses in the
    /// kernel and not in the program.
    fn is_user_page(address: u64) -> bool {
        (USER_BASE..USER_END - PAGE_SIZE).contains(&address) && address.is_multiple_of(PAGE_SIZE)
    }

    /// The entry that maps the page at `address`, which must be in the part
    /// of a program. Tables that are missing on the way are made if `create`
    /// says so; without it, `None` means that there is no page.
    fn leaf(&mut self, address: u64, create: bool) -> Result<Option<*mut u64>, UserMapError> {
        let mut table = self.low;
        for level in (2..=4).rev() {
            // SAFETY: `table` is a page table frame of this address space,
            // reached through the map of physical memory; the index is
            // below 512, and at the first step it is one of the program's
            // own entries, because the address is in the program's part.
            let entry = unsafe { (table as *mut u64).add(table_index(address, level)) };
            // SAFETY: as above.
            let mut value = unsafe { read_entry(entry) };
            if value & ENTRY_PRESENT == 0 {
                if !create {
                    return Ok(None);
                }
                let frame = self.new_frame().ok_or(UserMapError::OutOfMemory)?;
                self.table_frames += 1;
                // The leaf decides about writing and running; the levels
                // above only have to let ring 3 through.
                value = frame | ENTRY_PRESENT | ENTRY_WRITABLE | ENTRY_USER;
                // SAFETY: as above; the new table is empty. If there are two tables at the
                // top, the one with the program's own entries has its second one behind it.
                unsafe {
                    if level == 4 && self.split {
                        split::enter(entry, value, self.no_execute);
                    } else {
                        write_entry(entry, value);
                    }
                }
            }
            table = value & ENTRY_ADDRESS;
        }
        // SAFETY: as above.
        Ok(Some(unsafe { (table as *mut u64).add(table_index(address, 1)) }))
    }

    /// Maps a new page, filled with zeros, at `address`.
    fn map(&mut self, address: u64, access: Access) -> Result<(), UserMapError> {
        self.enter(address, access, None)
    }

    /// Maps a page at `address`, where none may be yet: the one in the frame `shared`, which others
    /// have as well, or a new one. The frame for that is asked for last, when nothing else can go wrong
    /// any more.
    fn enter(&mut self, address: u64, access: Access, shared: Option<u64>) -> Result<(), UserMapError> {
        if !Self::is_user_page(address) {
            return Err(UserMapError::BadAddress);
        }
        if self.pages >= self.limit_pages {
            return Err(UserMapError::Limit);
        }
        let Some(entry) = self.leaf(address, true)? else {
            return Err(UserMapError::OutOfMemory);
        };
        // SAFETY: `entry` points into a page table of this address space.
        if unsafe { read_entry(entry) } != 0 {
            return Err(UserMapError::AlreadyMapped);
        }
        let frame = match shared {
            Some(frame) => frame | ENTRY_SHARED,
            None => self.new_frame().ok_or(UserMapError::OutOfMemory)?,
        };
        // Whoever asks for memory is about to use it: it is not the first that goes to the disk.
        let mut bits = ENTRY_PRESENT | ENTRY_USER | ACCESSED;
        if access.writable {
            bits |= ENTRY_WRITABLE;
        }
        if !access.executable && self.no_execute {
            bits |= ENTRY_NO_EXECUTE;
        }
        // SAFETY: as above. The page was not mapped before, so no processor
        // remembers anything about it that would have to be forgotten.
        unsafe { write_entry(entry, frame | bits) };
        self.pages += 1;
        self.could_go += usize::from(rules::could_go(frame | bits));
        Ok(())
    }

    /// Maps `count` new pages from `address` on. On failure nothing stays
    /// mapped.
    pub fn map_range(&mut self, address: u64, count: usize, access: Access) -> Result<(), UserMapError> {
        for index in 0..count {
            let page = Self::page(address, index);
            if let Err(error) = page.and_then(|page| self.map(page, access)) {
                self.unmap_range(address, index);
                return Err(error);
            }
        }
        Ok(())
    }

    /// The address of the page `index` pages behind the one at `address`.
    fn page(address: u64, index: usize) -> Result<u64, UserMapError> {
        let offset = (index as u64).checked_mul(PAGE_SIZE);
        offset.and_then(|offset| address.checked_add(offset)).ok_or(UserMapError::BadAddress)
    }

    /// Takes a hold on what others have as well, before [`Self::map_shared`] maps any of it. The address space
    /// keeps it as long as it is there. If it is counted for nobody yet, it is for this one.
    pub fn share(&mut self, shared: &Arc<Shared>) -> Result<(), UserMapError> {
        self.shared.try_reserve(1).map_err(|_| UserMapError::OutOfMemory)?;
        shared.counts_for(self.id.serial());
        self.shared.push(shared.clone());
        Ok(())
    }

    /// Gives back a hold on what is not mapped here any more.
    pub fn stop_sharing(&mut self, shared: &Arc<Shared>) {
        self.shared.retain(|other| !Arc::ptr_eq(other, shared));
        shared.leave(self.id.serial());
    }

    /// Maps `count` pages of what the address space shares with others from `address` on, beginning
    /// with number `first` of them. Nobody can write there. On failure some of them stay mapped.
    pub fn map_shared(
        &mut self,
        address: u64,
        shared: &Shared,
        first: usize,
        count: usize,
        executable: bool,
    ) -> Result<(), UserMapError> {
        for index in 0..count {
            let frame = shared.frame(first + index).ok_or(UserMapError::BadAddress)?;
            self.enter(Self::page(address, index)?, Access { writable: false, executable }, Some(frame))?;
            self.shared_pages += 1;
        }
        Ok(())
    }

    /// Clears the entry of the page at `address`. Returns what it was. The frame in it
    /// must not be freed before the processors have forgotten the
    /// page. For one that was on the disk nothing is left to do.
    fn clear(&mut self, address: u64) -> Option<u64> {
        if !Self::is_user_page(address) {
            return None;
        }
        let entry = self.leaf(address, false).ok()??;
        // SAFETY: `entry` points into a page table of this address space.
        let value = unsafe { read_entry(entry) };
        if value == 0 {
            return None;
        }
        // SAFETY: as above.
        unsafe { write_entry(entry, 0) };
        self.pages -= 1;
        self.could_go -= usize::from(rules::could_go(value));
        if let Some(away) = decode(value) {
            swap::free_slot(away.slot);
            self.away -= 1;
        } else if value & ENTRY_SHARED != 0 {
            self.shared_pages -= 1;
        }
        Some(value)
    }

    /// Takes away the pages that there are among the `count` pages from
    /// `address` on, and frees the frames of those that nobody else has. Returns how many there were.
    ///
    /// Many of them go in one step: a processor that has to be asked costs the
    /// same for one page as for all.
    pub fn unmap_range(&mut self, address: u64, count: usize) -> usize {
        let mut taken = 0;
        for done in (0..count).step_by(BATCH) {
            let start = address.wrapping_add(done as u64 * PAGE_SIZE);
            let pages = (count - done).min(BATCH);
            let mut entries = [0; BATCH];
            let mut found = 0;
            for index in 0..pages as u64 {
                if let Some(entry) = self.clear(start.wrapping_add(index * PAGE_SIZE)) {
                    taken += 1;
                    if entry & ENTRY_PRESENT != 0 {
                        entries[found] = entry;
                        found += 1;
                    }
                }
            }
            if found != 0 {
                tlb::flush_space(self.id, start, pages);
            }
            for &entry in entries[..found].iter().filter(|&entry| entry & ENTRY_SHARED == 0) {
                phys::free_frames(entry & ENTRY_ADDRESS, 1);
            }
        }
        taken
    }

    /// Looks `address` up the way the CPU would for code in ring 3: returns the entry of its
    /// page if the program has one there, in memory or on the disk.
    fn entry(&self, address: u64) -> Option<u64> {
        if !(USER_BASE..USER_END).contains(&address) {
            return None;
        }
        let mut table = self.low;
        for level in (1..=4).rev() {
            // SAFETY: `table` is a page table frame of this address space;
            // the index is below 512.
            let entry = unsafe { read_entry((table as *const u64).add(table_index(address, level))) };
            // Every level has to be there and has to let ring 3 through.
            // The part of a program holds no large pages.
            let is_there = entry & ENTRY_PRESENT != 0 || level == 1 && decode(entry).is_some();
            if !is_there || entry & ENTRY_USER == 0 || (level > 1 && entry & ENTRY_LARGE != 0) {
                return None;
            }
            if level == 1 {
                return Some(entry);
            }
            table = entry & ENTRY_ADDRESS;
        }
        None
    }

    /// The entry of the page at `address`, if the kernel may do that with it. What others
    /// have as well is not written to by anybody.
    fn allowed(&self, address: u64, purpose: Use) -> Option<u64> {
        self.entry(address).filter(|entry| match purpose {
            Use::Read => true,
            Use::Write => entry & ENTRY_WRITABLE != 0,
            Use::Fill => entry & ENTRY_SHARED == 0,
        })
    }

    /// The physical address behind `address`, if the kernel may do that with it. If the page is on the
    /// disk, it comes back for that.
    fn physical(&mut self, address: u64, purpose: Use) -> Option<u64> {
        let mut entry = self.allowed(address, purpose)?;
        if entry & ENTRY_PRESENT == 0 {
            entry = self.entry_after_return(address)?;
        }
        Some((entry & ENTRY_ADDRESS) | (address & (PAGE_SIZE - 1)))
    }

    /// Goes through `[address, address + length)` page by page and hands
    /// `visit` the physical address and the length of each piece. Returns
    /// `false`, having visited what came before, at the first byte that is
    /// not to be used that way.
    fn pieces(&mut self, address: u64, length: usize, purpose: Use, mut visit: impl FnMut(u64, usize)) -> bool {
        let Some(end) = address.checked_add(length as u64) else {
            return false;
        };
        let mut at = address;
        while at < end {
            let Some(physical) = self.physical(at, purpose) else {
                return false;
            };
            let in_page = (PAGE_SIZE - (at & (PAGE_SIZE - 1))).min(end - at);
            visit(physical, in_page as usize);
            at += in_page;
        }
        true
    }

    /// Whether the program may read (or, with `write`, read and write) all
    /// of `[address, address + length)`. What of it is on the disk stays there.
    pub fn is_accessible(&self, address: u64, length: usize, write: bool) -> bool {
        let purpose = if write { Use::Write } else { Use::Read };
        let Some(end) = address.checked_add(length as u64) else {
            return false;
        };
        let mut pages = (address & !(PAGE_SIZE - 1)..end).step_by(PAGE_SIZE as usize);
        length == 0 || pages.all(|page| self.allowed(page, purpose).is_some())
    }

    /// Copies memory of the program into `buffer`. Returns `false`, with the
    /// buffer partly filled, if the program may not read all of it.
    pub fn read(&mut self, address: u64, buffer: &mut [u8]) -> bool {
        let mut done = 0;
        let length = buffer.len();
        self.pieces(address, length, Use::Read, |physical, piece| {
            // The address is the program's, and may have been found wrong.
            cpu::speculation_barrier();
            // SAFETY: `physical` is inside a frame that is mapped for the
            // program and that all of RAM's own map reaches; the piece ends
            // at the end of that frame at the latest, and `buffer` has room
            // for it, since the pieces add up to its length.
            unsafe { core::ptr::copy_nonoverlapping(physical as *const u8, buffer.as_mut_ptr().add(done), piece) };
            done += piece;
        })
    }

    /// The number of 32 bits at `address`, a multiple of four, read in one piece and not before
    /// anything that the caller did earlier. `None` if the program may not read it.
    pub fn read_number(&mut self, address: u64) -> Option<u32> {
        let physical = self.physical(address, Use::Read).filter(|_| address.is_multiple_of(4))?;
        cpu::speculation_barrier();
        // SAFETY: as in `read`; four bytes from a multiple of four lie in one frame. Threads of
        // the program may write there meanwhile, which is why it is an atomic number here.
        Some(unsafe { &*(physical as *const AtomicU32) }.load(Ordering::SeqCst))
    }

    /// Copies `data` into memory of the program. Returns `false`, with part
    /// of it written, if the program may not write to all of it.
    pub fn write(&mut self, address: u64, data: &[u8]) -> bool {
        // What the program may write, the kernel writes for it.
        self.store(address, data, Use::Write)
    }

    /// Copies `data` into memory of the program, whether the program itself
    /// may write there or not. For the loader, which fills pages that are
    /// read-only for the program. Those that others have as well are full already, and are
    /// refused.
    pub fn fill(&mut self, address: u64, data: &[u8]) -> bool {
        self.store(address, data, Use::Fill)
    }

    fn store(&mut self, address: u64, data: &[u8], purpose: Use) -> bool {
        let mut done = 0;
        self.pieces(address, data.len(), purpose, |physical, piece| {
            cpu::speculation_barrier();
            // SAFETY: as in `read`, in the other direction. The frame is one of the
            // program's own, whose threads may use it meanwhile; the kernel keeps nothing
            // there.
            unsafe { core::ptr::copy_nonoverlapping(data.as_ptr().add(done), physical as *mut u8, piece) };
            done += piece;
        })
    }

    /// Frees the table at `table` on `level` and everything below it that belongs to this
    /// address space. Returns the number of frames freed.
    fn free_table(table: u64, level: u8) -> usize {
        let mut freed = 0;
        for index in 0..512 {
            // SAFETY: `table` is a page table frame that this address space
            // owns and that is about to be freed.
            let entry = unsafe { (table as *const u64).add(index).read() };
            if entry & ENTRY_PRESENT == 0 {
                if let Some(away) = decode(entry).filter(|_| level == 1) {
                    swap::free_slot(away.slot);
                }
                continue;
            }
            if level == 1 {
                if entry & ENTRY_SHARED == 0 {
                    phys::free_frames(entry & ENTRY_ADDRESS, 1);
                    freed += 1;
                }
            } else {
                freed += Self::free_table(entry & ENTRY_ADDRESS, level - 1);
            }
        }
        phys::free_frames(table, 1);
        freed + 1
    }
}

impl Drop for AddressSpace {
    fn drop(&mut self) {
        // The task that cleans up after a program is never one of the program's
        // own, and it has waited for those to be over. A task that still
        // ran with these tables would load them again after they are gone.
        assert!(!task::any_runs_with(self.id), "an address space was dropped while it was in use");
        let serial = self.id.serial();
        // From here on nobody loads them. A processor may have them still.
        tlb::leave(self.id);
        paging::release_user_root(self.id);
        if cfg!(feature = "test-mirror") && self.split {
            split::check(self.root, self.low, self.pages - self.away);
        }
        let frames = if self.split { 2 } else { 1 };
        let mut freed = 0;
        for index in USER_ENTRIES {
            // SAFETY: `low` is a page table frame of this address space.
            let entry = unsafe { (self.low as *const u64).add(index).read() };
            if entry & ENTRY_PRESENT != 0 {
                freed += Self::free_table(entry & ENTRY_ADDRESS, 3);
            }
        }
        // The kernel's entries in the tables at the top lead to tables
        // of the kernel, which stay.
        if self.low != self.root {
            phys::free_frames(self.low, frames);
            freed += frames;
        }
        phys::free_frames(self.root, frames);
        freed += frames;
        debug_assert_eq!(freed, self.own_frames());
        // Nothing leads to what it had together with others any more, so its holds on that go.
        for shared in self.shared.drain(..) {
            shared.leave(serial);
        }
    }
}
