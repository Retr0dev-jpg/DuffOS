//! The physical memory map handed over by the firmware.
//!
//! The UEFI memory map is copied into a kernel-owned table once boot services
//! have been exited. Every later consumer (frame allocator, paging) reads this
//! copy and never touches firmware data structures.

use uefi::mem::memory_map::{MemoryAttribute, MemoryMap, MemoryMapOwned, MemoryType};

use crate::sync::InitCell;

/// Size of a physical page frame.
pub const PAGE_SIZE: u64 = 4096;

/// Maximum number of regions the kernel keeps.
pub const MAX_REGIONS: usize = 512;

/// How the kernel treats a region of physical memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionKind {
    /// Free RAM the kernel may allocate.
    Usable,
    /// RAM used by UEFI boot services. Left untouched (see docs/internals/memory-layout.md).
    BootServices,
    /// The kernel image and data allocated by it before exiting boot services.
    Loader,
    /// UEFI runtime services code; must stay as it is ([`super::firmware`]).
    RuntimeCode,
    /// UEFI runtime services data; must stay as it is, too.
    RuntimeData,
    /// ACPI tables.
    AcpiReclaimable,
    /// ACPI firmware memory that must be preserved.
    AcpiNvs,
    /// Memory-mapped device registers.
    Mmio,
    /// Anything else: reserved, unusable, persistent or unknown.
    Reserved,
}

impl RegionKind {
    fn from_uefi(ty: MemoryType) -> Self {
        match ty {
            MemoryType::CONVENTIONAL => RegionKind::Usable,
            MemoryType::BOOT_SERVICES_CODE | MemoryType::BOOT_SERVICES_DATA => {
                RegionKind::BootServices
            }
            MemoryType::LOADER_CODE | MemoryType::LOADER_DATA => RegionKind::Loader,
            MemoryType::RUNTIME_SERVICES_CODE => RegionKind::RuntimeCode,
            MemoryType::RUNTIME_SERVICES_DATA => RegionKind::RuntimeData,
            MemoryType::ACPI_RECLAIM => RegionKind::AcpiReclaimable,
            MemoryType::ACPI_NON_VOLATILE => RegionKind::AcpiNvs,
            MemoryType::MMIO | MemoryType::MMIO_PORT_SPACE => RegionKind::Mmio,
            _ => RegionKind::Reserved,
        }
    }

    /// Returns whether the region is backed by RAM (as opposed to device
    /// registers or holes).
    pub fn is_ram(self) -> bool {
        !matches!(self, RegionKind::Mmio | RegionKind::Reserved)
    }
}

/// One contiguous range of physical memory.
#[derive(Clone, Copy, Debug)]
pub struct Region {
    /// Physical address of the first byte (page aligned).
    pub start: u64,
    /// Length in 4 KiB pages.
    pub pages: u64,
    pub kind: RegionKind,
    /// The firmware uses it for the services that it offers while the system runs:
    /// memory of its own, and the registers of a device now and then.
    pub runtime: bool,
    /// It can be cached like any memory. The registers of a device cannot.
    pub cached: bool,
}

impl Region {
    /// Physical address one past the last byte, saturating on overflow.
    pub fn end(&self) -> u64 {
        self.start
            .saturating_add(self.pages.saturating_mul(PAGE_SIZE))
    }
}

/// Kernel copy of the firmware memory map.
pub struct PhysicalMemoryMap {
    regions: [Region; MAX_REGIONS],
    len: usize,
    /// Number of regions the firmware reported (may exceed `len`).
    reported: usize,
}

impl PhysicalMemoryMap {
    /// The regions, in the order the firmware reported them.
    pub fn regions(&self) -> &[Region] {
        &self.regions[..self.len]
    }

    /// Number of regions the firmware reported.
    pub fn reported_regions(&self) -> usize {
        self.reported
    }

    /// Total bytes of free RAM.
    pub fn usable_bytes(&self) -> u64 {
        self.regions()
            .iter()
            .filter(|region| region.kind == RegionKind::Usable)
            .map(|region| region.pages.saturating_mul(PAGE_SIZE))
            .sum()
    }

    /// Total bytes of RAM of any kind.
    pub fn ram_bytes(&self) -> u64 {
        self.regions()
            .iter()
            .filter(|region| region.kind.is_ram())
            .map(|region| region.pages.saturating_mul(PAGE_SIZE))
            .sum()
    }

    /// Highest physical address covered by a RAM region.
    pub fn highest_ram_address(&self) -> u64 {
        self.regions()
            .iter()
            .filter(|region| region.kind.is_ram())
            .map(Region::end)
            .max()
            .unwrap_or(0)
    }

    /// The highest page of free RAM that a processor can begin in, which it does
    /// in the mode of the old PC: that reaches the first megabyte, of which the
    /// upper part is not RAM.
    fn low_page(&self) -> Option<u64> {
        const LOWEST: u64 = PAGE_SIZE;
        const END: u64 = 0x9_F000;
        self.regions()
            .iter()
            .filter(|region| region.kind == RegionKind::Usable)
            .map(|region| (region.start.max(LOWEST), region.end().min(END)))
            .filter(|&(start, end)| start < end)
            .map(|(_, end)| end - PAGE_SIZE)
            .max()
    }
}

static MAP: InitCell<PhysicalMemoryMap> = InitCell::new();

/// Copies the UEFI memory map into the kernel's table. Returns the table, or
/// `None` if it was already initialized.
pub fn init(firmware_map: &MemoryMapOwned) -> Option<&'static PhysicalMemoryMap> {
    let mut map = PhysicalMemoryMap {
        regions: [Region {
            start: 0,
            pages: 0,
            kind: RegionKind::Reserved,
            runtime: false,
            cached: false,
        }; MAX_REGIONS],
        len: 0,
        reported: 0,
    };
    // One without pages is no region, and nothing is missing without it.
    for descriptor in firmware_map.entries().filter(|descriptor| descriptor.page_count > 0) {
        map.reported += 1;
        if map.len < MAX_REGIONS {
            map.regions[map.len] = Region {
                start: descriptor.phys_start,
                pages: descriptor.page_count,
                kind: RegionKind::from_uefi(descriptor.ty),
                runtime: descriptor.att.contains(MemoryAttribute::RUNTIME),
                cached: descriptor.att.contains(MemoryAttribute::WRITE_BACK),
            };
            map.len += 1;
        }
    }
    MAP.set(map).ok()?;
    MAP.get()
}

/// The map, once [`init`] has copied it.
pub fn get() -> Option<&'static PhysicalMemoryMap> {
    MAP.get()
}

/// The page of the first megabyte that is kept for processors to begin in, the
/// others at the start and all of them after a sleep. `None` if this machine has
/// none to spare. The frame allocator leaves the first megabyte alone, so the
/// page is nobody else's.
pub fn low_page() -> Option<u64> {
    MAP.get()?.low_page()
}
