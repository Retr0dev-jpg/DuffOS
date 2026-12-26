//! ACPI: the firmware's description of the machine.
//!
//! There are two kinds of tables. Some have numbers at fixed places. The kernel
//! reads those of them it needs early in the start: the MADT (interrupt
//! controllers) and the FADT (power management registers); see
//! `duffos_kcore::acpi` for the parsers, and for how the soft-off sleep type is
//! obtained before anybody can run a program.
//!
//! The others, the DSDT and the SSDTs, have programs: what devices there are on the
//! board, which interrupt each has, how one is switched on. [`interpreter`] runs them,
//! [`host`] is what they get at, and [`firmware`] is how a driver asks them. A start can
//! do without ([`why_left_out`]), and then the kernel gets by with the first kind.
//!
//! When something happens that the firmware has to tell, a button is pressed for one,
//! there is an interrupt ([`events`]), and a task that does what has to be done
//! ([`task`]). On a laptop much of it comes from a small computer of its own on the
//! board ([`ec`]). The battery, the temperatures and the brightness of the screen are
//! looked after by the same task ([`devices`]).
//!
//! This module finds the tables in physical memory, validates them and keeps
//! the parsed results for the rest of the kernel. [`registers`] reads and
//! writes the hardware registers the tables point to.

pub mod devices;
pub mod ec;
pub mod events;
pub mod firmware;
mod host;
pub mod interpreter;
pub mod processors;
pub mod registers;
pub mod task;

use core::fmt;

use duffos_kcore::acpi::{self as parse, Fadt, Madt, RsdpError, SDT_HEADER_LEN, SleepType};
use duffos_kcore::label::Label;

use crate::boot::{self, RsdpLocation, origin};
use crate::mm::paging;
use crate::sync::InitCell;

/// Maximum number of tables recorded from the root table.
const MAX_TABLES: usize = 64;
/// Upper bound for a plausible table length.
const MAX_TABLE_LEN: u64 = 16 * 1024 * 1024;

/// One system description table.
#[derive(Clone, Copy)]
pub struct Table {
    signature: [u8; 4],
    /// Physical address of the table.
    pub address: u64,
    pub revision: u8,
    /// Whether the bytes of the table add up to zero as required.
    pub checksum_ok: bool,
    bytes: &'static [u8],
}

/// Text of a fixed-size ASCII field, without padding.
fn ascii_field(field: &[u8]) -> &str {
    core::str::from_utf8(field).map_or("?", |text| text.trim_matches(|ch| ch == ' ' || ch == '\0'))
}

impl Table {
    /// Four-character table signature, e.g. `FACP`.
    pub fn signature(&self) -> &str {
        ascii_field(&self.signature)
    }

    /// The name its maker has given it, to tell it from others of the same kind.
    pub fn name(&self) -> Label<8> {
        // The header has it behind the one of the maker.
        Label::decode(self.bytes[16..24].iter().copied())
    }

    /// The complete table, header included.
    pub fn bytes(&self) -> &'static [u8] {
        self.bytes
    }

    /// The table contents after the common header.
    pub fn body(&self) -> &'static [u8] {
        &self.bytes[SDT_HEADER_LEN..]
    }
}

/// Returns `len` bytes of physical memory if the range can be read.
fn physical_bytes(address: u64, len: u64) -> Option<&'static [u8]> {
    if !paging::is_identity_mapped(address, len) {
        return None;
    }
    // SAFETY: the range is identity mapped (checked above). It holds firmware
    // tables, which live in memory the kernel never allocates or writes
    // (ACPI reclaimable, ACPI NVS or reserved regions), so a shared reference
    // with static lifetime is sound.
    Some(unsafe { core::slice::from_raw_parts(address as *const u8, len as usize) })
}

/// Reads and validates the table at a physical address.
fn table_at(address: u64) -> Option<Table> {
    let header = parse::parse_sdt_header(physical_bytes(address, SDT_HEADER_LEN as u64)?)?;
    if header.length as u64 > MAX_TABLE_LEN {
        return None;
    }
    let bytes = physical_bytes(address, header.length as u64)?;
    Some(Table {
        signature: header.signature,
        address,
        revision: header.revision,
        checksum_ok: parse::checksum_ok(bytes),
        bytes,
    })
}

/// Why the ACPI tables could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcpiError {
    /// The root pointer lies outside of readable memory.
    RootPointerUnreadable,
    /// The root pointer is damaged.
    RootPointer(RsdpError),
    /// Neither the XSDT nor the RSDT could be read.
    NoRootTable,
    /// [`init`] was called twice.
    AlreadyInitialized,
}

impl fmt::Display for AcpiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            AcpiError::RootPointerUnreadable => "root pointer is outside of mapped memory",
            AcpiError::RootPointer(RsdpError::Truncated) => "root pointer is truncated",
            AcpiError::RootPointer(RsdpError::BadSignature) => "root pointer has no valid signature",
            AcpiError::RootPointer(RsdpError::BadChecksum) => "root pointer has a wrong checksum",
            AcpiError::NoRootTable => "neither XSDT nor RSDT is readable",
            AcpiError::AlreadyInitialized => "already initialized",
        })
    }
}

/// Everything the kernel learned from ACPI.
pub struct Acpi {
    /// Whether the 64-bit XSDT is used rather than the 32-bit RSDT.
    pub uses_xsdt: bool,
    oem_id: [u8; 6],
    tables: [Option<Table>; MAX_TABLES],
    table_count: usize,
    /// Root table entries that could not be read.
    pub unreadable_tables: usize,
    /// Interrupt controller description, if the machine has a MADT.
    pub madt: Option<Madt>,
    /// Power management description, if the machine has a FADT.
    pub fadt: Option<Fadt>,
    /// The DSDT (not listed in the root table; the FADT points to it).
    pub dsdt: Option<Table>,
    /// Sleep type values for power-off, if `_S5_` was found.
    pub soft_off: Option<SleepType>,
}

impl Acpi {
    /// OEM identifier from the root pointer.
    pub fn oem_id(&self) -> &str {
        ascii_field(&self.oem_id)
    }

    /// All tables listed in the root table.
    pub fn tables(&self) -> impl Iterator<Item = &Table> {
        self.tables[..self.table_count].iter().flatten()
    }

    /// Number of tables listed in the root table.
    pub fn table_count(&self) -> usize {
        self.table_count
    }

    /// The first table with the given signature.
    pub fn find(&self, signature: &[u8; 4]) -> Option<&Table> {
        self.tables().find(|table| &table.signature == signature)
    }
}

static ACPI: InitCell<Acpi> = InitCell::new();

/// Reads the ACPI tables starting from the root pointer the firmware handed
/// over. Requires the kernel page tables to be active.
pub fn init(location: RsdpLocation) -> Result<&'static Acpi, AcpiError> {
    let rsdp_bytes = physical_bytes(location.address, parse::RSDP_V2_LEN as u64)
        .or_else(|| physical_bytes(location.address, parse::RSDP_V1_LEN as u64))
        .ok_or(AcpiError::RootPointerUnreadable)?;
    let rsdp = parse::parse_rsdp(rsdp_bytes).map_err(AcpiError::RootPointer)?;

    let xsdt = rsdp
        .xsdt_address
        .and_then(table_at)
        .filter(|table| &table.signature == b"XSDT");
    let (root, uses_xsdt) = match xsdt {
        Some(table) => (table, true),
        None => {
            let rsdt = table_at(rsdp.rsdt_address as u64)
                .filter(|table| &table.signature == b"RSDT")
                .ok_or(AcpiError::NoRootTable)?;
            (rsdt, false)
        }
    };

    let mut acpi = Acpi {
        uses_xsdt,
        oem_id: rsdp.oem_id,
        tables: [None; MAX_TABLES],
        table_count: 0,
        unreadable_tables: 0,
        madt: None,
        fadt: None,
        dsdt: None,
        soft_off: None,
    };
    for address in parse::root_table_entries(root.bytes(), uses_xsdt) {
        if address == 0 {
            continue;
        }
        match table_at(address) {
            Some(table) if acpi.table_count < MAX_TABLES => {
                acpi.tables[acpi.table_count] = Some(table);
                acpi.table_count += 1;
            }
            _ => acpi.unreadable_tables += 1,
        }
    }

    acpi.madt = acpi.find(b"APIC").and_then(|table| parse::parse_madt(table.bytes()));
    acpi.fadt = acpi.find(b"FACP").and_then(|table| parse::parse_fadt(table.bytes()));
    acpi.dsdt = acpi
        .fadt
        .and_then(|fadt| table_at(fadt.dsdt_address))
        .filter(|table| &table.signature == b"DSDT");
    // `_S5_` is normally defined in the DSDT; some firmware puts it in an SSDT.
    acpi.soft_off = acpi.dsdt.and_then(|table| parse::find_s5(table.body())).or_else(|| {
        acpi.tables()
            .filter(|table| &table.signature == b"SSDT")
            .find_map(|table| parse::find_s5(table.body()))
    });

    ACPI.set(acpi).map_err(|_| AcpiError::AlreadyInitialized)?;
    ACPI.get().ok_or(AcpiError::AlreadyInitialized)
}

/// The ACPI information, once [`init`] has succeeded.
pub fn get() -> Option<&'static Acpi> {
    ACPI.get()
}

/// Why the programs in the tables are not run in this start, if they are not: the
/// answer is for the log.
pub fn why_left_out() -> Option<&'static str> {
    if boot::safe_mode() {
        Some("this is safe mode")
    } else if origin::start().is_some_and(|start| start.options.acpi_off) {
        Some("this start was told to do without them (acpi=off)")
    } else {
        None
    }
}
