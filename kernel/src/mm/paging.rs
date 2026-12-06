//! Virtual memory: the kernel's page tables.
//!
//! # Address space layout
//!
//! ```text
//! 0x0000_0000_0000_0000  page 0 is never mapped (null pointer guard)
//! 0x0000_0000_0000_1000  identity map of physical memory: virtual == physical
//!        ...             (all RAM, at least the first 4 GiB, 2 MiB pages)
//! 0xFFFF_8000_0000_0000  kernel heap, grows upwards on demand
//! 0xFFFF_9000_0000_0000  kernel task stacks, each below an unmapped guard page
//! ```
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

use core::fmt;
use core::sync::atomic::{AtomicU64, Ordering};

use super::image::KernelImage;
use super::memmap::{PAGE_SIZE, PhysicalMemoryMap, RegionKind};
use super::phys;
use crate::arch::cpu;
use crate::drivers::framebuffer::FramebufferInfo;
use crate::sync::SpinLock;

/// Size of a large page mapped by a page directory entry.
pub const LARGE_PAGE_SIZE: u64 = 2 * 1024 * 1024;

/// Start of the kernel heap region.
pub const HEAP_BASE: u64 = 0xFFFF_8000_0000_0000;
/// Start of the kernel stack region.
pub const STACKS_BASE: u64 = 0xFFFF_9000_0000_0000;

const ENTRY_PRESENT: u64 = 1 << 0;
const ENTRY_WRITABLE: u64 = 1 << 1;
const ENTRY_WRITE_THROUGH: u64 = 1 << 3;
const ENTRY_CACHE_DISABLE: u64 = 1 << 4;
const ENTRY_LARGE: u64 = 1 << 7;
const ENTRY_NO_EXECUTE: u64 = 1 << 63;
/// Bits 12..51: the physical address stored in an entry.
const ENTRY_ADDRESS: u64 = 0x000F_FFFF_FFFF_F000;

const CR0_WRITE_PROTECT: u64 = 1 << 16;
const CR4_LA57: u64 = 1 << 12;
const MSR_EFER: u32 = 0xC000_0080;
const EFER_NXE: u64 = 1 << 11;
const MSR_PAT: u32 = 0x277;
/// PAT with entry 1 changed from write-through to write-combining; all other
/// entries keep their power-on values.
const PAT_WITH_WRITE_COMBINING: u64 = 0x0007_0406_0007_0106;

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
    /// Firmware runtime code. Firmware images mix code and data, so this is
    /// the one place where a mapping is both writable and executable.
    pub const FIRMWARE_CODE: Self = Self { writable: true, executable: true, cache: CacheMode::WriteBack };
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

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            MapError::OutOfMemory => "out of physical memory",
            MapError::BadAddress => "invalid address",
            MapError::UnsupportedLargePage => "unexpected 1 GiB page",
            MapError::NotReady => "page tables are not initialized",
        })
    }
}

/// Index into the page table at `level` (1 = page table ... 5 = PML5).
fn table_index(address: u64, level: u8) -> usize {
    ((address >> (12 + 9 * (level as u32 - 1))) & 0x1FF) as usize
}

/// Returns whether `address` is canonical for the given number of levels.
fn is_canonical(address: u64, levels: u8) -> bool {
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
}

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
        if !is_canonical(address, self.levels) {
            return Err(MapError::BadAddress);
        }
        let mut table = self.root;
        let mut level = self.levels;
        while level > target_level {
            // SAFETY: `table` is the identity-mapped address of a page table
            // frame owned by these page tables; the index is below 512.
            let entry = unsafe { &mut *(table as *mut u64).add(table_index(address, level)) };
            if *entry & ENTRY_PRESENT == 0 {
                let frame = phys::alloc_zeroed_frame().ok_or(MapError::OutOfMemory)?;
                // Intermediate entries are permissive; the leaf decides.
                *entry = frame | ENTRY_PRESENT | ENTRY_WRITABLE;
            } else if *entry & ENTRY_LARGE != 0 {
                if level != 2 {
                    return Err(MapError::UnsupportedLargePage);
                }
                let frame = phys::alloc_zeroed_frame().ok_or(MapError::OutOfMemory)?;
                let base = *entry & ENTRY_ADDRESS & !(LARGE_PAGE_SIZE - 1);
                let flags = *entry & !(ENTRY_ADDRESS | ENTRY_LARGE);
                for index in 0..512u64 {
                    // SAFETY: `frame` is a freshly allocated page table.
                    unsafe { (frame as *mut u64).add(index as usize).write((base + index * PAGE_SIZE) | flags) };
                }
                *entry = frame | ENTRY_PRESENT | ENTRY_WRITABLE;
            }
            table = *entry & ENTRY_ADDRESS;
            level -= 1;
        }
        // SAFETY: as above.
        Ok(unsafe { (table as *mut u64).add(table_index(address, level)) })
    }

    /// Maps one 4 KiB page.
    fn map_page(&mut self, virt: u64, phys: u64, protection: Protection) -> Result<(), MapError> {
        if !virt.is_multiple_of(PAGE_SIZE) || !phys.is_multiple_of(PAGE_SIZE) {
            return Err(MapError::BadAddress);
        }
        let entry = self.entry(virt, 1)?;
        // SAFETY: `entry` points into a live page table.
        unsafe { entry.write(phys | self.leaf_bits(protection)) };
        Ok(())
    }

    /// Maps one 2 MiB page.
    fn map_large_page(&mut self, virt: u64, phys: u64, protection: Protection) -> Result<(), MapError> {
        if !virt.is_multiple_of(LARGE_PAGE_SIZE) || !phys.is_multiple_of(LARGE_PAGE_SIZE) {
            return Err(MapError::BadAddress);
        }
        let entry = self.entry(virt, 2)?;
        // SAFETY: `entry` points into a live page directory.
        unsafe { entry.write(phys | self.leaf_bits(protection) | ENTRY_LARGE) };
        Ok(())
    }

    /// Removes the 4 KiB mapping of `virt` and returns the physical address
    /// it pointed to, if it was mapped.
    fn unmap_page(&mut self, virt: u64) -> Option<u64> {
        let entry = self.entry(virt, 1).ok()?;
        // SAFETY: `entry` points into a live page table.
        let value = unsafe { entry.read() };
        if value & ENTRY_PRESENT == 0 {
            return None;
        }
        // SAFETY: as above.
        unsafe { entry.write(0) };
        Some(value & ENTRY_ADDRESS)
    }

    /// Identity-maps every 4 KiB page that overlaps `[start, end)` with the
    /// given protection, replacing whatever mapped those pages before.
    fn identity_map_range(&mut self, start: u64, end: u64, protection: Protection) -> Result<(), MapError> {
        let mut page = start / PAGE_SIZE * PAGE_SIZE;
        while page < end {
            if page != 0 {
                self.map_page(page, page, protection)?;
            }
            page = page.checked_add(PAGE_SIZE).ok_or(MapError::BadAddress)?;
        }
        Ok(())
    }
}

static TABLES: SpinLock<Option<PageTables>> = SpinLock::new("page-tables", None);

/// End of the identity-mapped range, for lock-free validation of physical
/// addresses found in firmware tables.
static IDENTITY_LIMIT: AtomicU64 = AtomicU64::new(0);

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

    let root = phys::alloc_zeroed_frame().ok_or(MapError::OutOfMemory)?;
    let mut tables = PageTables {
        root,
        levels,
        no_execute,
        write_combining: has_pat,
        identity_limit: 0,
        active: false,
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
            tables.identity_map_range(region.start, region.end(), Protection::FIRMWARE_CODE)?;
        }
    }

    // UEFI runtime services stay callable (used as a fallback for power-off).
    for region in map.regions().iter().filter(|r| r.kind == RegionKind::RuntimeCode) {
        tables.identity_map_range(region.start, region.end(), Protection::FIRMWARE_CODE)?;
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
    // SAFETY: the MSRs exist (`build` checked CPUID). The new tables
    // identity-map all memory the kernel is using right now - its image, the
    // current stack, the descriptor tables and the framebuffer - so execution
    // continues seamlessly after CR3 is loaded. NXE must be on before a table
    // with no-execute bits becomes active, and the PAT must be programmed
    // before a mapping refers to its write-combining entry.
    unsafe {
        if tables.write_combining {
            cpu::wrmsr(MSR_PAT, PAT_WITH_WRITE_COMBINING);
        }
        if tables.no_execute {
            cpu::wrmsr(MSR_EFER, cpu::rdmsr(MSR_EFER) | EFER_NXE);
        }
        cpu::write_cr0(cpu::read_cr0() | CR0_WRITE_PROTECT);
        cpu::write_cr3(tables.root);
    }
    tables.active = true;
    IDENTITY_LIMIT.store(tables.identity_limit, Ordering::Release);
    Ok(ActiveState {
        root: tables.root,
        no_execute: tables.no_execute,
        write_combining: tables.write_combining,
    })
}

/// Reloads CR3, dropping every cached translation.
fn flush_tlb() {
    // SAFETY: rewriting the current value keeps the same address space.
    unsafe { cpu::write_cr3(cpu::read_cr3()) };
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
    let mut guard = TABLES.lock();
    let tables = active_tables(&mut guard)?;
    tables.identity_map_range(phys, end, Protection::MMIO)?;
    flush_tlb();
    Ok(phys)
}

/// Returns whether `[address, address + size)` lies inside the identity map,
/// i.e. whether physical memory at that address can be read directly.
pub fn is_identity_mapped(address: u64, size: u64) -> bool {
    let limit = IDENTITY_LIMIT.load(Ordering::Acquire);
    address >= PAGE_SIZE && address.checked_add(size).is_some_and(|end| end <= limit)
}

/// Maps `pages` new zero-filled pages at `virt`. On failure nothing stays
/// mapped.
pub fn map_kernel_pages(virt: u64, pages: usize) -> Result<(), MapError> {
    let mut guard = TABLES.lock();
    let tables = active_tables(&mut guard)?;
    for index in 0..pages {
        let address = virt + index as u64 * PAGE_SIZE;
        let result = phys::alloc_zeroed_frame()
            .ok_or(MapError::OutOfMemory)
            .and_then(|frame| {
                tables.map_page(address, frame, Protection::DATA).inspect_err(|_| {
                    phys::free_frames(frame, 1);
                })
            });
        if let Err(error) = result {
            for undo in 0..index {
                if let Some(frame) = tables.unmap_page(virt + undo as u64 * PAGE_SIZE) {
                    phys::free_frames(frame, 1);
                }
            }
            flush_tlb();
            return Err(error);
        }
    }
    Ok(())
}

/// Unmaps `pages` pages at `virt` and frees their frames.
pub fn unmap_kernel_pages(virt: u64, pages: usize) {
    let mut guard = TABLES.lock();
    let Ok(tables) = active_tables(&mut guard) else {
        return;
    };
    for index in 0..pages {
        if let Some(frame) = tables.unmap_page(virt + index as u64 * PAGE_SIZE) {
            phys::free_frames(frame, 1);
        }
    }
    flush_tlb();
}

/// Translates a virtual address using the page tables that are active right
/// now. Takes no lock, so the panic handler can use it to check whether an
/// address is safe to read.
pub fn translate(address: u64) -> Option<u64> {
    let levels: u8 = if cpu::read_cr4() & CR4_LA57 != 0 { 5 } else { 4 };
    if !is_canonical(address, levels) {
        return None;
    }
    let mut table = cpu::read_cr3() & ENTRY_ADDRESS;
    let mut level = levels;
    loop {
        // SAFETY: page table frames are RAM and all RAM is identity mapped,
        // both under the firmware's tables and under the kernel's.
        let entry = unsafe { (table as *const u64).add(table_index(address, level)).read() };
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
