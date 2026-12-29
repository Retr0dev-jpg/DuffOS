//! Virtual memory: the kernel's page tables.
//!
//! # Address space layout
//!
//! ```text
//! 0x0000_0000_0000_0000  page 0 is never mapped (null pointer guard)
//! 0x0000_0000_0000_1000  identity map of physical memory: virtual == physical
//!        ...             (all RAM, at least the first 4 GiB, 2 MiB pages)
//! 0x0000_4000_0000_0000  the part of a program, different in every address
//!        ...             space (see `mm/user.rs`); the kernel maps nothing here
//! 0x0000_8000_0000_0000  end of the part of a program
//! 0xFFFF_8000_0000_0000  kernel heap, grows upwards on demand
//! 0xFFFF_9000_0000_0000  kernel task stacks, each below an unmapped guard page
//! 0xFFFF_A000_0000_0000  large pieces of the kernel's memory, each above another
//!                        such page (see `mm/large.rs`)
//! ```
//!
//! # One address space for each program
//!
//! Every program has a top-level table of its own. It holds the same entries
//! as the kernel's, so the kernel is mapped alike in all of them and a task
//! switch can change the address space while kernel code runs. What differs
//! is the part of the program: 128 entries of the table that maps 512 GiB
//! with each entry, which the kernel's tables never use (they refuse
//! addresses in that range).
//!
//! Because the kernel is the same everywhere, its own tasks run in whatever
//! address space they find loaded. So the tables of a program may be loaded
//! while a task runs that has nothing to do with it, and they have to be
//! left ([`tlb::leave`]) before they are freed.
//!
//! An entry that the kernel adds to its own top-level table later (device
//! registers far up in the address space, for instance) is written into the
//! tables of all programs at the same moment, under the same lock. Tables
//! below the top level are shared, so changes there need nothing.
//!
//! No kernel mapping carries the user bit on any level, and a mapping of a
//! program carries it on every level.
//!
//! On a processor that lets programs read what their tables forbid, a program runs with
//! another top-level table, which has nearly nothing of the kernel ([`super::split`]). The
//! one described here is loaded whenever the kernel runs, there too. The frame of every
//! top-level table has an even number because of that.
//!
//! The firmware has an address space of its own as well, for the moments in which
//! the kernel asks it for something: [`super::firmware`].
//!
//! The kernel image itself lives in the identity map, wherever the firmware
//! loaded it. Its sections are remapped with 4 KiB pages so that code is not
//! writable and data is not executable.
//!
//! Page table frames are accessed through the identity map, so a physical
//! table address can be used as a pointer directly.
//!
//! The code works with both 4-level and 5-level paging: the firmware decides
//! which one is active (CR4.LA57) and it cannot be changed while in long mode.
//!
//! # What the processors remember
//!
//! A processor keeps the translations it has looked up and does not notice
//! when an entry changes. A page is therefore taken away in three steps,
//! always in this order: its entry is cleared, all processors are made to
//! forget the page ([`super::tlb`]), and only then does its frame go back to
//! the allocator. The other way round somebody else could own the frame while
//! an old translation still leads into it. The second step is the slow one,
//! so many pages go through the three together. A page that was not mapped
//! before needs no such care: a processor does not remember that there was
//! nothing.

use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use duffos_lang::{Say, Speaker, say};

use super::aside;
use super::image::KernelImage;
use super::memmap::{PAGE_SIZE, PhysicalMemoryMap, Region, RegionKind};
use super::phys;
use super::split;
use super::tlb::{self, SpaceId};
use crate::arch::cpu::{self, IrqGuard};
use crate::drivers::framebuffer::FramebufferInfo;
use crate::sync::SpinLock;

/// Size of a large page mapped by a page directory entry.
pub const LARGE_PAGE_SIZE: u64 = 2 * 1024 * 1024;

/// Start of the kernel heap region.
pub const HEAP_BASE: u64 = 0xFFFF_8000_0000_0000;
/// Start of the kernel stack region.
pub const STACKS_BASE: u64 = 0xFFFF_9000_0000_0000;
/// Start of the region for memory that is wanted for a moment ([`super::workspace`]).
pub const WORKSPACE_BASE: u64 = 0xFFFF_9800_0000_0000;
/// Start of the region for large pieces of the kernel's memory.
pub const LARGE_BASE: u64 = 0xFFFF_A000_0000_0000;

pub(super) const ENTRY_PRESENT: u64 = 1 << 0;
pub(super) const ENTRY_WRITABLE: u64 = 1 << 1;
/// Code in ring 3 may use the mapping.
pub(super) const ENTRY_USER: u64 = 1 << 2;
pub(super) const ENTRY_WRITE_THROUGH: u64 = 1 << 3;
pub(super) const ENTRY_CACHE_DISABLE: u64 = 1 << 4;
pub(super) const ENTRY_LARGE: u64 = 1 << 7;
/// The processor takes no notice of this one. It says that the frame does not belong to the
/// address space whose page it is ([`super::shared`]).
pub(super) const ENTRY_SHARED: u64 = 1 << 10;
pub(super) const ENTRY_NO_EXECUTE: u64 = 1 << 63;
/// Bits 12..51: the physical address stored in an entry.
pub(super) const ENTRY_ADDRESS: u64 = 0x000F_FFFF_FFFF_F000;

/// The part of the address space that belongs to a program.
pub const USER_BASE: u64 = duffos_abi::layout::USER_BASE;
/// First address above the part of a program.
pub const USER_END: u64 = duffos_abi::layout::USER_END;
/// Most address spaces of programs that can exist at the same time: one for each program
/// that can run, and some for those that are being started. Whether there is room for another
/// program is only asked when it has been loaded, and several can be started at once.
pub const MAX_USER_SPACES: usize = crate::user::MAX_PROGRAMS + 8;

const CR0_WRITE_PROTECT: u64 = 1 << 16;
const CR4_PAGE_GLOBAL: u64 = 1 << 7;
const CR4_LA57: u64 = 1 << 12;
const EFER_NXE: u64 = 1 << 11;
const MSR_PAT: u32 = 0x277;
/// PAT with entry 1 changed from write-through to write-combining; all other
/// entries keep their power-on values.
const PAT_WITH_WRITE_COMBINING: u64 = 0x0007_0406_0007_0106;

/// Most pages that are entered or taken away in one go, with interrupts
/// masked.
pub(super) const BATCH: usize = 64;

const GIB: u64 = 1024 * 1024 * 1024;

/// How a mapping is cached by the CPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheMode {
    /// Normal RAM.
    WriteBack,
    /// Device registers: every access reaches the device.
    Uncached,
    /// Framebuffers: writes are batched, reads are slow.
    WriteCombining,
}

/// Access rights and caching of a mapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Protection {
    pub writable: bool,
    pub executable: bool,
    pub cache: CacheMode,
}

impl Protection {
    /// Read/write data, never executable.
    pub const DATA: Self = Self { writable: true, executable: false, cache: CacheMode::WriteBack };
    /// Read-only data.
    pub const READ_ONLY: Self = Self { writable: false, executable: false, cache: CacheMode::WriteBack };
    /// Executable, read-only code.
    pub const CODE: Self = Self { writable: false, executable: true, cache: CacheMode::WriteBack };
    /// Everything at once, for a kernel image that nobody can tell the parts of.
    const CODE_AND_DATA: Self = Self { writable: true, executable: true, cache: CacheMode::WriteBack };
    /// Memory-mapped device registers.
    pub const MMIO: Self = Self { writable: true, executable: false, cache: CacheMode::Uncached };
    /// The framebuffer.
    pub const FRAMEBUFFER: Self = Self { writable: true, executable: false, cache: CacheMode::WriteCombining };
}

/// Errors from page table manipulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapError {
    /// No physical frame was available for a page table or a page.
    OutOfMemory,
    /// The address is not canonical or not page aligned.
    BadAddress,
    /// A 1 GiB page is in the way; the kernel never creates or splits those.
    UnsupportedLargePage,
    /// Paging was used before [`init`] or initialized twice.
    NotReady,
}

impl Say for MapError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            MapError::OutOfMemory => say!(to, "out of physical memory"),
            MapError::BadAddress => say!(to, "invalid address"),
            MapError::UnsupportedLargePage => say!(to, "unexpected 1 GiB page"),
            MapError::NotReady => say!(to, "page tables are not initialized"),
        }
    }
}

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// Reads an entry of a page table.
///
/// The processors read the tables by themselves, at any time, while one of them
/// changes an entry, so every entry is read and written as a whole.
///
/// # Safety
///
/// `entry` must point into a page table frame that is not freed meanwhile.
pub(super) unsafe fn read_entry(entry: *const u64) -> u64 {
    // SAFETY: the frame is there, as the caller has made sure, and an entry of a
    // table is aligned.
    unsafe { (*entry.cast::<AtomicU64>()).load(Ordering::Acquire) }
}

/// Writes an entry of a page table. What was written before it is there for
/// every processor that finds the new entry: the table below it above all, which
/// was a frame with anything in it a moment ago.
///
/// # Safety
///
/// As for [`read_entry`], and `value` must not lead a processor to memory it has
/// no business with.
pub(super) unsafe fn write_entry(entry: *mut u64, value: u64) {
    // SAFETY: as above.
    unsafe { (*entry.cast::<AtomicU64>()).store(value, Ordering::Release) };
}

/// Writes an entry of a page table like [`write_entry`], and returns what was there until then. A
/// processor that notes in the entry that the page was used does so before or after it, and not in
/// between.
///
/// # Safety
///
/// As for [`write_entry`].
pub(super) unsafe fn exchange_entry(entry: *mut u64, value: u64) -> u64 {
    // SAFETY: as above.
    unsafe { (*entry.cast::<AtomicU64>()).swap(value, Ordering::AcqRel) }
}

/// Takes `bits` out of an entry of a page table and leaves the others as they are, whatever a processor
/// notes there meanwhile.
///
/// # Safety
///
/// As for [`write_entry`].
pub(super) unsafe fn clear_in_entry(entry: *mut u64, bits: u64) {
    // SAFETY: as above.
    unsafe { (*entry.cast::<AtomicU64>()).fetch_and(!bits, Ordering::AcqRel) };
}

/// Index into the page table at `level` (1 = page table ... 5 = PML5).
pub(super) fn table_index(address: u64, level: u8) -> usize {
    ((address >> (12 + 9 * (level as u32 - 1))) & 0x1FF) as usize
}

/// Returns whether `address` is canonical for the given number of levels.
pub(super) fn is_canonical(address: u64, levels: u8) -> bool {
    let bits = 12 + 9 * levels as u32; // 48 or 57
    let upper = (address as i64) >> (bits - 1);
    upper == 0 || upper == -1
}

struct PageTables {
    /// Physical address of the top-level table.
    root: u64,
    /// 4 or 5.
    levels: u8,
    /// Whether the CPU supports the no-execute bit.
    no_execute: bool,
    /// Whether the CPU has a Page Attribute Table, so that PAT entry 1 can
    /// be programmed for write-combining.
    write_combining: bool,
    /// End of the identity-mapped range.
    identity_limit: u64,
    /// Whether CR3 points at these tables yet.
    active: bool,
    /// The top-level tables of the programs, which follow the kernel's.
    user_roots: [UserRoot; MAX_USER_SPACES],
    /// If programs have a second top-level table ([`super::split`]), where the tables of
    /// what it shows of the kernel begin; zero if they have none.
    shown: u64,
}

/// The tables of a program that hold entries of the kernel.
#[derive(Clone, Copy)]
struct UserRoot {
    /// Physical address of its top-level table; zero for a free slot.
    root: u64,
    /// The table whose entries 128 to 255 are the program's own: the
    /// top-level table itself with four levels; with five, the one below
    /// its first entry.
    low: u64,
}

impl UserRoot {
    const NONE: Self = Self { root: 0, low: 0 };
}

/// The entries of the table that maps 512 GiB with each entry which belong
/// to the program.
pub(super) const USER_ENTRIES: core::ops::Range<usize> = 128..256;

impl PageTables {
    fn leaf_bits(&self, protection: Protection) -> u64 {
        let mut bits = ENTRY_PRESENT;
        if protection.writable {
            bits |= ENTRY_WRITABLE;
        }
        if !protection.executable && self.no_execute {
            bits |= ENTRY_NO_EXECUTE;
        }
        bits |= match protection.cache {
            CacheMode::WriteBack => 0,
            CacheMode::Uncached => ENTRY_CACHE_DISABLE | ENTRY_WRITE_THROUGH,
            // PAT index 1. Without PAT support this falls back to normal
            // caching, which is always correct for a framebuffer.
            CacheMode::WriteCombining if self.write_combining => ENTRY_WRITE_THROUGH,
            CacheMode::WriteCombining => 0,
        };
        bits
    }

    /// Returns a pointer to the entry that maps `address` at `target_level`
    /// (1 for a 4 KiB page, 2 for a 2 MiB page). Missing intermediate tables
    /// are created and a 2 MiB page in the way is split into 4 KiB pages.
    fn entry(&mut self, address: u64, target_level: u8) -> Result<*mut u64, MapError> {
        // The part of the programs is not the kernel's to map.
        if !is_canonical(address, self.levels) || (USER_BASE..USER_END).contains(&address) {
            return Err(MapError::BadAddress);
        }
        let mut table = self.root;
        let mut level = self.levels;
        while level > target_level {
            let index = table_index(address, level);
            // SAFETY: `table` is the identity-mapped address of a page table
            // frame owned by these page tables; the index is below 512.
            let entry = unsafe { (table as *mut u64).add(index) };
            // SAFETY: as above.
            let mut value = unsafe { read_entry(entry) };
            if value & ENTRY_PRESENT == 0 {
                let frame = phys::alloc_zeroed_frame().ok_or(MapError::OutOfMemory)?;
                // Intermediate entries are permissive; the leaf decides.
                value = frame | ENTRY_PRESENT | ENTRY_WRITABLE;
                // SAFETY: as above; the new table is empty.
                unsafe { write_entry(entry, value) };
                self.share_entry(table, index, value);
            } else if value & ENTRY_LARGE != 0 {
                if level != 2 {
                    return Err(MapError::UnsupportedLargePage);
                }
                let frame = phys::alloc_zeroed_frame().ok_or(MapError::OutOfMemory)?;
                let base = value & ENTRY_ADDRESS & !(LARGE_PAGE_SIZE - 1);
                let flags = value & !(ENTRY_ADDRESS | ENTRY_LARGE);
                for index in 0..512u64 {
                    // SAFETY: `frame` is a freshly allocated page table.
                    unsafe { (frame as *mut u64).add(index as usize).write((base + index * PAGE_SIZE) | flags) };
                }
                value = frame | ENTRY_PRESENT | ENTRY_WRITABLE;
                // SAFETY: as above; the new table leads where the large page
                // did, and somebody may be reading there this moment.
                unsafe { write_entry(entry, value) };
            }
            table = value & ENTRY_ADDRESS;
            level -= 1;
        }
        // SAFETY: as above.
        Ok(unsafe { (table as *mut u64).add(table_index(address, level)) })
    }

    /// Returns a pointer to the entry of the 4 KiB page at `address`. Unlike
    /// [`Self::entry`] it changes nothing and needs no memory: `None` means
    /// that a table on the way is missing, or that a 2 MiB page is there.
    fn find(&self, address: u64) -> Option<*mut u64> {
        if !is_canonical(address, self.levels) || (USER_BASE..USER_END).contains(&address) {
            return None;
        }
        let mut table = self.root;
        for level in (2..=self.levels).rev() {
            // SAFETY: `table` is the identity-mapped address of a page table
            // frame owned by these page tables; the index is below 512.
            let entry = unsafe { read_entry((table as *const u64).add(table_index(address, level))) };
            if entry & ENTRY_PRESENT == 0 || entry & ENTRY_LARGE != 0 {
                return None;
            }
            table = entry & ENTRY_ADDRESS;
        }
        // SAFETY: as above.
        Some(unsafe { (table as *mut u64).add(table_index(address, 1)) })
    }

    /// The table of the kernel whose entries 128 to 255 are left to the
    /// programs: the top-level table with four levels; with five, the one
    /// below its first entry (zero if there is none).
    fn low_table(&self) -> u64 {
        if self.levels == 4 {
            return self.root;
        }
        // SAFETY: the root is a page table frame of these tables.
        let first = unsafe { read_entry(self.root as *const u64) };
        if first & ENTRY_PRESENT != 0 { first & ENTRY_ADDRESS } else { 0 }
    }

    /// Writes an entry that the kernel has just added to one of the tables
    /// that every program has a copy of into all those copies.
    fn share_entry(&mut self, table: u64, index: usize, value: u64) {
        let top = table == self.root;
        let low = self.levels == 5 && table == self.low_table();
        if !top && !low {
            // A table below those: the programs' tables point at it.
            return;
        }
        for user in self.user_roots.iter().filter(|user| user.root != 0) {
            let target = if low {
                user.low
            } else if self.levels == 5 && index == 0 {
                // With five levels a program has a table of its own below
                // the first entry; that entry never changes.
                continue;
            } else {
                user.root
            };
            // SAFETY: `target` is a page table frame of a program's address
            // space, registered by `adopt_user_root` and identity mapped;
            // the index is below 512 and never one of the program's own
            // entries, since `entry` refuses addresses in that range.
            unsafe { write_entry((target as *mut u64).add(index), value) };
        }
    }

    /// Maps one 4 KiB page. Returns whether the page was mapped before, be it
    /// as a part of a 2 MiB page that was split for it: then the CPU may
    /// remember the old mapping and has to be made to forget it. The other
    /// pages of one that was split lead where they led before, so what the
    /// CPU remembers of them stays true.
    fn map_page(&mut self, virt: u64, phys: u64, protection: Protection) -> Result<bool, MapError> {
        if !virt.is_multiple_of(PAGE_SIZE) || !phys.is_multiple_of(PAGE_SIZE) {
            return Err(MapError::BadAddress);
        }
        let entry = self.entry(virt, 1)?;
        // SAFETY: `entry` points into a live page table.
        let before = unsafe { read_entry(entry) };
        // SAFETY: as above.
        unsafe { write_entry(entry, phys | self.leaf_bits(protection)) };
        Ok(before & ENTRY_PRESENT != 0)
    }

    /// Maps one 2 MiB page.
    fn map_large_page(&mut self, virt: u64, phys: u64, protection: Protection) -> Result<(), MapError> {
        if !virt.is_multiple_of(LARGE_PAGE_SIZE) || !phys.is_multiple_of(LARGE_PAGE_SIZE) {
            return Err(MapError::BadAddress);
        }
        let entry = self.entry(virt, 2)?;
        // SAFETY: `entry` points into a live page directory.
        unsafe { write_entry(entry, phys | self.leaf_bits(protection) | ENTRY_LARGE) };
        Ok(())
    }

    /// Removes the 4 KiB mapping of `virt` and returns the physical address
    /// it pointed to, if it was mapped. The frame there must not be freed
    /// before the CPU has forgotten the page.
    fn unmap_page(&mut self, virt: u64) -> Option<u64> {
        let entry = self.find(virt)?;
        // SAFETY: `entry` points into a live page table.
        let value = unsafe { read_entry(entry) };
        if value & ENTRY_PRESENT == 0 {
            return None;
        }
        // SAFETY: as above.
        unsafe { write_entry(entry, 0) };
        Some(value & ENTRY_ADDRESS)
    }

    /// Identity-maps every 4 KiB page that overlaps `[start, end)` with the
    /// given protection, replacing whatever mapped those pages before.
    /// Returns whether anything did.
    fn identity_map_range(&mut self, start: u64, end: u64, protection: Protection) -> Result<bool, MapError> {
        let mut replaced = false;
        let mut page = start / PAGE_SIZE * PAGE_SIZE;
        while page < end {
            if page != 0 {
                replaced |= self.map_page(page, page, protection)?;
            }
            page = page.checked_add(PAGE_SIZE).ok_or(MapError::BadAddress)?;
        }
        Ok(replaced)
    }
}

static TABLES: SpinLock<Option<PageTables>> = SpinLock::new("page-tables", None);

/// End of the identity-mapped range, for lock-free validation of physical
/// addresses found in firmware tables.
static IDENTITY_LIMIT: AtomicU64 = AtomicU64::new(0);
/// Physical address of the kernel's own top-level table, once it is active.
static KERNEL_ROOT: AtomicU64 = AtomicU64::new(0);
/// What the tables expect of a processor: that it knows the no-execute bit, and
/// that it has a Page Attribute Table. For those that come later, which must not
/// wait for a lock on their way.
static USES_NO_EXECUTE: AtomicBool = AtomicBool::new(false);
static USES_PAT: AtomicBool = AtomicBool::new(false);

/// Facts about the new address space, for the boot log.
#[derive(Debug, Clone, Copy)]
pub struct PagingReport {
    pub levels: u8,
    pub identity_limit: u64,
    /// Number of kernel image sections that received their own protection.
    pub protected_sections: usize,
}

/// Builds the kernel page tables. They do not take effect until
/// [`activate`] is called.
///
/// Must be called once during single-threaded boot with interrupts masked,
/// after the frame allocator is running.
pub fn build(
    map: &PhysicalMemoryMap,
    image: Option<&KernelImage>,
    framebuffer: Option<FramebufferInfo>,
) -> Result<PagingReport, MapError> {
    let mut guard = TABLES.lock();
    if guard.is_some() {
        return Err(MapError::NotReady);
    }

    let levels = if cpu::read_cr4() & CR4_LA57 != 0 { 5 } else { 4 };
    let extended = cpu::cpuid(0x8000_0000, 0).eax;
    let no_execute = extended >= 0x8000_0001 && cpu::cpuid(0x8000_0001, 0).edx & (1 << 20) != 0;
    let has_pat = cpu::cpuid(1, 0).edx & (1 << 16) != 0;

    let root = phys::alloc_zeroed_even_beyond(0, false).ok_or(MapError::OutOfMemory)?;
    let mut tables = PageTables {
        root,
        levels,
        no_execute,
        write_combining: has_pat,
        identity_limit: 0,
        active: false,
        user_roots: [UserRoot::NONE; MAX_USER_SPACES],
        shown: 0,
    };

    // Identity map: all RAM, and at least the low 4 GiB where firmware tables
    // and most device registers live.
    let identity_limit = map
        .highest_ram_address()
        .checked_next_multiple_of(GIB)
        .ok_or(MapError::BadAddress)?
        .max(4 * GIB);
    let mut address = LARGE_PAGE_SIZE;
    while address < identity_limit {
        tables.map_large_page(address, address, Protection::DATA)?;
        address += LARGE_PAGE_SIZE;
    }
    // The first 2 MiB use small pages so that page 0 can stay unmapped.
    tables.identity_map_range(PAGE_SIZE, LARGE_PAGE_SIZE, Protection::DATA)?;

    // The kernel image: read-only by default, then each section as declared.
    let mut protected_sections = 0;
    if let Some(image) = image {
        tables.identity_map_range(image.base, image.base + image.size, Protection::READ_ONLY)?;
        for section in image.sections() {
            let protection = match (section.executable, section.writable) {
                (true, false) => Protection::CODE,
                (false, true) => Protection::DATA,
                (false, false) => Protection::READ_ONLY,
                // A writable and executable section would defeat the purpose;
                // the kernel has none, but refuse to make one executable.
                (true, true) => Protection::DATA,
            };
            tables.identity_map_range(section.start, section.start + section.size, protection)?;
            protected_sections += 1;
        }
    } else {
        // Without section information the image cannot be told apart from
        // data, so everything loaded by the firmware loader stays executable.
        for region in map.regions().iter().filter(|r| r.kind == RegionKind::Loader) {
            tables.identity_map_range(region.start, region.end(), Protection::CODE_AND_DATA)?;
        }
    }

    // What belongs to the services of the firmware is not the kernel's to change or
    // to run. The firmware has tables of its own for that (`mm/firmware.rs`).
    let is_theirs = |region: &&Region| matches!(region.kind, RegionKind::RuntimeCode | RegionKind::RuntimeData);
    for region in map.regions().iter().filter(is_theirs) {
        tables.identity_map_range(region.start, region.end(), Protection::READ_ONLY)?;
    }

    if let Some(fb) = framebuffer {
        tables.identity_map_range(fb.base, fb.base + fb.size as u64, Protection::FRAMEBUFFER)?;
    }

    tables.identity_limit = identity_limit;
    *guard = Some(tables);
    Ok(PagingReport {
        levels,
        identity_limit,
        protected_sections,
    })
}

/// What [`activate`] turned on, for the boot log.
#[derive(Debug, Clone, Copy)]
pub struct ActiveState {
    /// Physical address of the top-level table now in CR3.
    pub root: u64,
    pub no_execute: bool,
    pub write_combining: bool,
}

/// Switches the CPU to the page tables created by [`build`], turning on
/// no-execute and supervisor write protection on the way.
pub fn activate() -> Result<ActiveState, MapError> {
    let mut guard = TABLES.lock();
    let tables = guard.as_mut().ok_or(MapError::NotReady)?;
    USES_NO_EXECUTE.store(tables.no_execute, Ordering::Relaxed);
    USES_PAT.store(tables.write_combining, Ordering::Relaxed);
    KERNEL_ROOT.store(tables.root, Ordering::Release);
    // SAFETY: the new tables identity-map all memory the kernel is using right
    // now - its image, the current stack, the descriptor tables and the
    // framebuffer - so execution continues seamlessly.
    unsafe { activate_on_this_cpu() };
    tables.active = true;
    IDENTITY_LIMIT.store(tables.identity_limit, Ordering::Release);
    Ok(ActiveState {
        root: tables.root,
        no_execute: tables.no_execute,
        write_combining: tables.write_combining,
    })
}

/// Makes this processor use the kernel's tables, with everything they expect of
/// it.
///
/// # Safety
///
/// [`activate`] is the caller, or has been called. The code that runs and its
/// stack must be mapped by the kernel's tables where they are now.
pub unsafe fn activate_on_this_cpu() {
    // SAFETY: the MSRs exist: `build` has checked CPUID on the first processor,
    // and the others of a machine are of the same kind. NXE must be on before a
    // table with no-execute bits becomes active, and the PAT must be programmed
    // before a mapping refers to its write-combining entry. No table of the kernel
    // makes a page a global one. Those of the firmware may have, and what the
    // processor remembers of them would stay when the new tables are loaded; that
    // the bit goes off makes it forget them.
    unsafe {
        if USES_PAT.load(Ordering::Relaxed) {
            cpu::wrmsr(MSR_PAT, PAT_WITH_WRITE_COMBINING);
        }
        cpu::wrmsr(cpu::EFER, cpu::rdmsr(cpu::EFER) | no_execute_in_efer());
        cpu::write_cr0(cpu::read_cr0() | CR0_WRITE_PROTECT);
        cpu::write_cr3(kernel_root());
        cpu::write_cr4(cpu::read_cr4() & !CR4_PAGE_GLOBAL);
    }
}

/// The bit of the register EFER that makes the no-execute bit of the tables
/// count; zero if this machine does not have it.
pub fn no_execute_in_efer() -> u64 {
    if USES_NO_EXECUTE.load(Ordering::Relaxed) { EFER_NXE } else { 0 }
}

/// Writes a copy of the kernel's top-level table into the frame at `frame`,
/// which the caller has just allocated.
pub fn copy_kernel_root(frame: u64) {
    let guard = TABLES.lock();
    if let Some(tables) = guard.as_ref() {
        // SAFETY: both are frames, identity mapped like all RAM; the lock keeps
        // the table from being changed meanwhile.
        unsafe { core::ptr::copy_nonoverlapping(tables.root as *const u64, frame as *mut u64, 512) };
    }
}

/// What other tables need to know about the kernel's: those of a program, and those
/// of the firmware.
#[derive(Clone, Copy, Debug)]
pub struct UserLayout {
    /// 4 or 5.
    pub levels: u8,
    /// Whether the CPU supports the no-execute bit.
    pub no_execute: bool,
    /// Whether a program has a second top-level table to run with ([`super::split`]).
    pub split: bool,
}

/// How the address spaces of programs are laid out on this machine, or why
/// there can be none.
pub fn user_layout() -> Result<UserLayout, MapError> {
    let guard = TABLES.lock();
    let tables = guard.as_ref().filter(|tables| tables.active).ok_or(MapError::NotReady)?;
    let low = tables.low_table();
    if low == 0 {
        return Err(MapError::NotReady);
    }
    // The kernel must have left the part of the programs alone.
    for index in USER_ENTRIES {
        // SAFETY: `low` is a page table frame of the kernel's tables.
        if unsafe { (low as *const u64).add(index).read() } != 0 {
            return Err(MapError::BadAddress);
        }
    }
    Ok(UserLayout {
        levels: tables.levels,
        no_execute: tables.no_execute,
        split: tables.shown != 0,
    })
}

/// Programs have two top-level tables from here on, and what the second one shows of the
/// kernel is in tables that begin with the empty one at `frame`. For [`super::split`] alone.
pub(super) fn set_shown(frame: u64) -> Result<(), MapError> {
    let mut guard = TABLES.lock();
    let tables = active_tables(&mut guard)?;
    if tables.shown != 0 || tables.user_roots.iter().any(|user| user.root != 0) {
        return Err(MapError::NotReady);
    }
    tables.shown = frame;
    Ok(())
}

/// Where those tables begin, and the bits of an entry there with the rights `protection`.
pub(super) fn shown(protection: Protection) -> Result<(u64, u64), MapError> {
    let mut guard = TABLES.lock();
    let tables = active_tables(&mut guard)?;
    if tables.shown == 0 { Err(MapError::NotReady) } else { Ok((tables.shown, tables.leaf_bits(protection))) }
}

/// Makes the two fresh, zero-filled frames `root` and `low` the top of a
/// program's address space: fills them with the entries of the kernel and
/// keeps them up to date from here on. With four levels `low` is `root`. If programs have a
/// second top-level table, there is one more such frame behind each of the two.
///
/// Returns the name by which the address space can be loaded. Fails if
/// [`MAX_USER_SPACES`] spaces exist.
pub(super) fn adopt_user_root(root: u64, low: u64) -> Result<SpaceId, MapError> {
    let mut guard = TABLES.lock();
    let tables = active_tables(&mut guard)?;
    let kernel_low = tables.low_table();
    let levels = tables.levels;
    if kernel_low == 0 || (levels == 4) != (root == low) {
        return Err(MapError::NotReady);
    }
    let slot = tables.user_roots.iter().position(|user| user.root == 0).ok_or(MapError::OutOfMemory)?;
    // SAFETY: all four are page table frames, identity mapped: two of the
    // kernel's tables, and two that the caller has just allocated and that
    // nothing else refers to yet, like those behind them. The lock keeps the kernel's
    // from changing.
    unsafe {
        if levels == 5 {
            core::ptr::copy_nonoverlapping(tables.root as *const u64, root as *mut u64, 512);
            // The first entry leads to the program's own copy of the table
            // below it. It covers the map of physical memory as well as the
            // part of the program, so it has to let ring 3 through; the
            // kernel's entries below do not.
            (root as *mut u64).write(low | ENTRY_PRESENT | ENTRY_WRITABLE | ENTRY_USER);
        }
        core::ptr::copy_nonoverlapping(kernel_low as *const u64, low as *mut u64, 512);
        for index in USER_ENTRIES {
            (low as *mut u64).add(index).write(0);
        }
        if tables.shown != 0 {
            split::fill(root, low, tables.shown);
        }
    }
    tables.user_roots[slot] = UserRoot { root, low };
    Ok(tlb::register(slot, root))
}

/// Forgets a program's address space, which no processor has loaded any more:
/// its tables are no longer written to.
pub(super) fn release_user_root(space: SpaceId) {
    if let Some(tables) = TABLES.lock().as_mut() {
        tables.user_roots[tlb::release(space)] = UserRoot::NONE;
    }
}

/// Physical address of the kernel's own top-level table. It maps the kernel the
/// way those of the programs do, and nothing else.
pub fn kernel_root() -> u64 {
    KERNEL_ROOT.load(Ordering::Acquire)
}

/// Whether the CPU uses the kernel's own top-level table. When no program has
/// an address space it has to.
pub fn kernel_tables_loaded() -> bool {
    cpu::read_cr3() & ENTRY_ADDRESS == kernel_root()
}

/// Number of address spaces of programs that exist right now.
pub fn user_space_count() -> usize {
    TABLES
        .lock()
        .as_ref()
        .map_or(0, |tables| tables.user_roots.iter().filter(|user| user.root != 0).count())
}

/// Returns the kernel tables once they are the active address space.
fn active_tables(guard: &mut Option<PageTables>) -> Result<&mut PageTables, MapError> {
    guard.as_mut().filter(|tables| tables.active).ok_or(MapError::NotReady)
}

/// Makes the device registers at `[phys, phys + size)` accessible and returns
/// the address to use, which equals the physical address.
pub fn map_mmio(phys: u64, size: u64) -> Result<u64, MapError> {
    let end = phys.checked_add(size).ok_or(MapError::BadAddress)?;
    if phys < PAGE_SIZE {
        return Err(MapError::BadAddress);
    }
    let result = {
        let mut guard = TABLES.lock();
        active_tables(&mut guard)?.identity_map_range(phys, end, Protection::MMIO)
    };
    // Registers inside the map of physical memory were mapped as ordinary
    // memory until now; those above it were not mapped at all. After a
    // failure it is not known how far the change came.
    if !matches!(result, Ok(false)) {
        let first = phys / PAGE_SIZE;
        tlb::flush_kernel(first * PAGE_SIZE, (end.div_ceil(PAGE_SIZE) - first) as usize);
    }
    result.map(|_| phys)
}

/// Gives `pages` pages of the map of physical memory, from the address `phys` on,
/// another protection. Memory of a device that lies above that map is mapped with it. No
/// spin lock may be held: all processors have to forget the old one.
pub fn protect(phys: u64, pages: usize, protection: Protection) -> Result<(), MapError> {
    let end = phys + pages as u64 * PAGE_SIZE;
    let result = {
        let mut guard = TABLES.lock();
        active_tables(&mut guard)?.identity_map_range(phys, end, protection)
    };
    // Whatever became of it: some of the pages may have been changed.
    tlb::flush_kernel(phys, pages);
    result.map(|_| ())
}

/// Returns whether `[address, address + size)` lies inside the identity map,
/// i.e. whether physical memory at that address can be read directly.
pub fn is_identity_mapped(address: u64, size: u64) -> bool {
    let limit = IDENTITY_LIMIT.load(Ordering::Acquire);
    address >= PAGE_SIZE && address.checked_add(size).is_some_and(|end| end <= limit)
}

/// Frames on their way into the page tables. Each is filled with zeros but for
/// its first word, which leads to the next one: the list needs no memory of its
/// own, which the heap could not give, for which most of them are.
pub(super) struct FrameList {
    /// Physical address of the first; zero for an empty list.
    first: u64,
}

impl FrameList {
    /// As many frames as asked for, or none.
    pub(super) fn allocate(count: usize) -> Option<Self> {
        let mut list = Self { first: 0 };
        for _ in 0..count {
            let frame = phys::alloc_zeroed_frame()?;
            // SAFETY: the frame was just allocated and is identity mapped.
            unsafe { (frame as *mut u64).write(list.first) };
            list.first = frame;
            aside::took_one();
        }
        Some(list)
    }

    /// Takes the first frame out. It is filled with zeros.
    fn take(&mut self) -> Option<u64> {
        if self.first == 0 {
            return None;
        }
        let frame = self.first;
        // SAFETY: the frame is in the list, so it belongs to nobody else.
        self.first = unsafe { (frame as *mut u64).replace(0) };
        Some(frame)
    }
}

impl Drop for FrameList {
    fn drop(&mut self) {
        while let Some(frame) = self.take() {
            phys::free_frames(frame, 1);
        }
    }
}

/// Maps `pages` new zero-filled pages at `virt`, where nothing is mapped: no
/// processor has anything to forget. On failure nothing is mapped.
///
/// Everything that can fail comes first: the frames, and the tables that are
/// missing. If the pages were entered as the frames come, a failure in the
/// middle would mean to take pages away again and to have every processor
/// forget them, and that is not allowed in here: somebody who holds a spin lock
/// may want memory, and the heap then grows in the middle of that.
///
/// The pages are cleared with no lock held and interrupts as they are for the
/// caller. That takes the longest by far. The lock of the page tables is taken
/// for a few steps at a time, and never for all of a large piece.
pub fn map_kernel_pages(virt: u64, pages: usize) -> Result<(), MapError> {
    // Whoever asks for more than there is gets nothing, and at once: to take
    // all frames just to find that out would leave none to anybody else in
    // the meantime.
    if pages > phys::frame_counts().0 {
        return Err(MapError::OutOfMemory);
    }
    // The frames before the tables. A table that was made stays, and it is
    // the size of the wish that says how many are needed: a wish that cannot
    // be granted must not leave tables behind for all of it.
    let mut frames = FrameList::allocate(pages).ok_or(MapError::OutOfMemory)?;
    let address = |index: usize| virt + index as u64 * PAGE_SIZE;
    // One table of the lowest level is enough for 2 MiB.
    for index in (0..pages).filter(|&index| index == 0 || address(index).is_multiple_of(LARGE_PAGE_SIZE)) {
        let mut guard = TABLES.lock();
        active_tables(&mut guard)?.entry(address(index), 1)?;
    }
    for start in (0..pages).step_by(BATCH) {
        let mut guard = TABLES.lock();
        let tables = active_tables(&mut guard)?;
        for index in start..pages.min(start + BATCH) {
            let frame = frames.take().ok_or(MapError::OutOfMemory)?;
            tables.map_page(address(index), frame, Protection::DATA)?;
        }
    }
    Ok(())
}

/// Unmaps `pages` pages at `virt` and frees their frames. No spin lock may be
/// held: all processors have to forget the pages.
pub fn unmap_kernel_pages(virt: u64, pages: usize) {
    for done in (0..pages).step_by(BATCH) {
        let start = virt + done as u64 * PAGE_SIZE;
        let count = (pages - done).min(BATCH);
        let mut frames = [0; BATCH];
        let mut found = 0;
        {
            let mut guard = TABLES.lock();
            let Ok(tables) = active_tables(&mut guard) else {
                return;
            };
            for index in 0..count as u64 {
                if let Some(frame) = tables.unmap_page(start + index * PAGE_SIZE) {
                    frames[found] = frame;
                    found += 1;
                }
            }
        }
        if found != 0 {
            tlb::flush_kernel(start, count);
        }
        for &frame in &frames[..found] {
            phys::free_frames(frame, 1);
        }
    }
}

/// Lets two mapped pages of the kernel change places without telling any
/// processor. For self-tests, which do that then.
pub fn exchange_pages(first: u64, second: u64) {
    let guard = TABLES.lock();
    let found = guard.as_ref().and_then(|tables| tables.find(first).zip(tables.find(second)));
    if let Some((first, second)) = found {
        // SAFETY: both point into live page tables, and the lock keeps others
        // away from them.
        unsafe {
            let (was_first, was_second) = (read_entry(first), read_entry(second));
            write_entry(first, was_second);
            write_entry(second, was_first);
        }
    }
}

/// Proves that the CPU forgets the pages that are taken away. Nothing else
/// would show it if it did not: what an old translation leads to is memory
/// too, only somebody else's by then. And that a request which cannot be
/// granted takes nothing.
///
/// Uses the addresses of the first task stacks, so it has to run before there
/// are any.
pub fn self_test() -> Result<(), &'static str> {
    // As many pages as are forgotten one by one, then so many that both ways
    // of forgetting and more than one batch are needed.
    for pages in [tlb::MAX_SINGLE_FLUSHES, BATCH + 1] {
        if !leads_to_new_frames(pages).map_err(|_| "there is no memory for the test")? {
            return Err("the CPU still finds memory that was taken away");
        }
    }
    // One page more than there is: that is refused, and nothing is gone after
    // it, no table that was made for it either.
    let (free, _) = phys::frame_counts();
    if map_kernel_pages(STACKS_BASE, free + 1) != Err(MapError::OutOfMemory) || phys::frame_counts().0 != free {
        return Err("a request for more memory than there is costs memory");
    }
    Ok(())
}

/// Maps the same `pages` addresses twice, to other frames the second time.
/// Returns whether all of them lead to the new frames then.
fn leads_to_new_frames(pages: usize) -> Result<bool, MapError> {
    let addresses = || (0..pages as u64).map(|index| STACKS_BASE + index * PAGE_SIZE);
    map_kernel_pages(STACKS_BASE, pages)?;
    for address in addresses() {
        // SAFETY: the page was just mapped, and nobody else knows about it.
        // The access makes the CPU look its translation up and keep it.
        unsafe { (address as *mut u64).write_volatile(0) };
    }
    unmap_kernel_pages(STACKS_BASE, pages);
    // One of the frames that came back is held on to, or the second round
    // would get the same ones in the same order.
    let held = phys::alloc_frame().ok_or(MapError::OutOfMemory)?;
    let mapped = map_kernel_pages(STACKS_BASE, pages);
    phys::free_frames(held, 1);
    mapped?;
    let mut right = true;
    for address in addresses() {
        // The page tables say which frame it is, whatever the CPU remembers.
        let Some(frame) = translate(address) else {
            right = false;
            break;
        };
        // SAFETY: the frame belongs to the page that was just mapped. It is
        // written by way of the map of physical memory and read by way of
        // the page. If the CPU remembers the frame from the first round, the
        // read finds that one, which may be anybody's but is not written to.
        right &= unsafe {
            (frame as *mut u64).write_volatile(address);
            (address as *const u64).read_volatile() == address
        };
    }
    unmap_kernel_pages(STACKS_BASE, pages);
    Ok(right)
}

/// Translates a virtual address using the page tables that are active right
/// now. Takes no lock, so the panic handler can use it to check whether an
/// address is safe to read.
pub fn translate(address: u64) -> Option<u64> {
    // They may be the tables of a program that the calling task has nothing
    // to do with. If another task ran before the last of them has been read,
    // the program could be over by then and its tables freed.
    let _irq = IrqGuard::new();
    let levels: u8 = if cpu::read_cr4() & CR4_LA57 != 0 { 5 } else { 4 };
    if !is_canonical(address, levels) {
        return None;
    }
    let mut table = cpu::read_cr3() & ENTRY_ADDRESS;
    let mut level = levels;
    loop {
        // SAFETY: page table frames are RAM and all RAM is identity mapped,
        // both under the firmware's tables and under the kernel's. The ones
        // that CR3 leads to are not freed while interrupts are masked.
        let entry = unsafe { read_entry((table as *const u64).add(table_index(address, level))) };
        if entry & ENTRY_PRESENT == 0 {
            return None;
        }
        if level == 1 || entry & ENTRY_LARGE != 0 {
            let page_size = 1u64 << (12 + 9 * (level as u32 - 1));
            let base = entry & ENTRY_ADDRESS & !(page_size - 1);
            return Some(base | address & (page_size - 1));
        }
        table = entry & ENTRY_ADDRESS;
        level -= 1;
    }
}
