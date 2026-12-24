//! Parsers for the ACPI tables DuffOS uses.
//!
//! Everything here is a pure function over a byte slice: the kernel locates
//! and maps the tables, this module only interprets them. No AML interpreter
//! is included. The one piece of information that lives in AML and is needed
//! for power-off, the `_S5_` sleep type, is extracted with the well-known
//! pattern search (see [`find_s5`]).
//!
//! Offsets follow the ACPI specification, version 6.5, chapter 5.

use crate::acpi_events::{GpeBlock, Pm1Block};

/// Length of the header shared by all system description tables.
pub const SDT_HEADER_LEN: usize = 36;
/// Length of an ACPI 1.0 root pointer.
pub const RSDP_V1_LEN: usize = 20;
/// Length of an ACPI 2.0+ root pointer.
pub const RSDP_V2_LEN: usize = 36;

fn u8_at(bytes: &[u8], offset: usize) -> Option<u8> {
    bytes.get(offset).copied()
}

fn u16_at(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(offset..offset.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?))
}

fn u64_at(bytes: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(offset..offset.checked_add(8)?)?.try_into().ok()?))
}

/// ACPI checksum rule: all bytes of a structure add up to zero (mod 256).
pub fn checksum_ok(bytes: &[u8]) -> bool {
    bytes.iter().fold(0u8, |sum, &byte| sum.wrapping_add(byte)) == 0
}

/// The Root System Description Pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rsdp {
    pub revision: u8,
    pub oem_id: [u8; 6],
    /// Physical address of the RSDT (32-bit table pointers).
    pub rsdt_address: u32,
    /// Physical address of the XSDT (64-bit table pointers), ACPI 2.0+ only.
    pub xsdt_address: Option<u64>,
}

/// Why a root pointer was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RsdpError {
    /// Fewer bytes than the structure needs.
    Truncated,
    /// The `RSD PTR ` signature is missing.
    BadSignature,
    /// The checksum over the first 20 bytes is wrong.
    BadChecksum,
}

/// Parses the root pointer. `bytes` must hold at least [`RSDP_V1_LEN`] bytes;
/// the ACPI 2.0 fields are used only if [`RSDP_V2_LEN`] bytes are present and
/// their checksum is correct.
pub fn parse_rsdp(bytes: &[u8]) -> Result<Rsdp, RsdpError> {
    let v1 = bytes.get(..RSDP_V1_LEN).ok_or(RsdpError::Truncated)?;
    if &v1[..8] != b"RSD PTR " {
        return Err(RsdpError::BadSignature);
    }
    if !checksum_ok(v1) {
        return Err(RsdpError::BadChecksum);
    }
    let revision = v1[15];
    let mut oem_id = [0u8; 6];
    oem_id.copy_from_slice(&v1[9..15]);
    let rsdt_address = u32_at(v1, 16).ok_or(RsdpError::Truncated)?;

    let xsdt_address = if revision >= 2 {
        bytes
            .get(..RSDP_V2_LEN)
            .filter(|v2| checksum_ok(v2))
            .and_then(|v2| u64_at(v2, 24))
            .filter(|&address| address != 0)
    } else {
        None
    };
    Ok(Rsdp {
        revision,
        oem_id,
        rsdt_address,
        xsdt_address,
    })
}

/// The header every system description table starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SdtHeader {
    pub signature: [u8; 4],
    /// Length of the whole table, header included.
    pub length: u32,
    pub revision: u8,
    pub oem_id: [u8; 6],
}

/// Parses a table header. Returns `None` if fewer than [`SDT_HEADER_LEN`]
/// bytes are given or the length field is smaller than the header itself.
pub fn parse_sdt_header(bytes: &[u8]) -> Option<SdtHeader> {
    let header = bytes.get(..SDT_HEADER_LEN)?;
    let length = u32_at(header, 4)?;
    if (length as usize) < SDT_HEADER_LEN {
        return None;
    }
    let mut signature = [0u8; 4];
    signature.copy_from_slice(&header[0..4]);
    let mut oem_id = [0u8; 6];
    oem_id.copy_from_slice(&header[10..16]);
    Some(SdtHeader {
        signature,
        length,
        revision: header[8],
        oem_id,
    })
}

/// Iterates over the table addresses listed in an RSDT (`wide == false`,
/// 4-byte entries) or an XSDT (`wide == true`, 8-byte entries). `table` is
/// the complete table including its header.
pub fn root_table_entries(table: &[u8], wide: bool) -> impl Iterator<Item = u64> + '_ {
    let entry_size = if wide { 8 } else { 4 };
    let body = table.get(SDT_HEADER_LEN..).unwrap_or(&[]);
    body.chunks_exact(entry_size).map(move |entry| {
        let mut raw = [0u8; 8];
        raw[..entry_size].copy_from_slice(entry);
        u64::from_le_bytes(raw)
    })
}

// ---------------------------------------------------------------------------
// MADT
// ---------------------------------------------------------------------------

/// Maximum number of I/O APICs recorded from the MADT.
pub const MAX_IO_APICS: usize = 8;
/// Maximum number of interrupt source overrides recorded from the MADT.
pub const MAX_OVERRIDES: usize = 24;
/// Maximum number of processors recorded from the MADT.
pub const MAX_PROCESSORS: usize = 64;

/// An I/O APIC listed in the MADT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IoApicEntry {
    pub id: u8,
    /// Physical address of the register window.
    pub address: u32,
    /// First global system interrupt handled by this I/O APIC.
    pub gsi_base: u32,
}

/// Says that an ISA interrupt line is wired to a different global system
/// interrupt, or with a different polarity or trigger mode, than the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InterruptOverride {
    /// ISA interrupt line (IRQ number).
    pub source: u8,
    /// Global system interrupt the line is connected to.
    pub gsi: u32,
    /// MPS INTI flags: polarity in bits 0-1, trigger mode in bits 2-3.
    pub flags: u16,
}

impl InterruptOverride {
    /// Whether the line is active low. ISA lines are active high unless an
    /// override says otherwise.
    pub fn active_low(&self) -> bool {
        self.flags & 0b11 == 0b11
    }

    /// Whether the line is level triggered. ISA lines are edge triggered
    /// unless an override says otherwise.
    pub fn level_triggered(&self) -> bool {
        (self.flags >> 2) & 0b11 == 0b11
    }

    /// Whether the line is active low, for a device whose lines are what
    /// `usual` says where the override leaves it open.
    pub fn active_low_or(&self, usual: bool) -> bool {
        if self.flags & 0b11 == 0 { usual } else { self.active_low() }
    }

    /// Whether the line is level triggered, likewise.
    pub fn level_triggered_or(&self, usual: bool) -> bool {
        if (self.flags >> 2) & 0b11 == 0 { usual } else { self.level_triggered() }
    }
}

/// Where an interrupt line ends, and what it does to interrupt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wiring {
    /// The input of an I/O APIC where it ends, as a global system interrupt.
    pub gsi: u32,
    /// It interrupts as long as it is in this state, not at the change to it.
    pub level: bool,
    pub active_low: bool,
}

impl Wiring {
    /// The line of interrupt `number`, which ACPI and the devices of the old PC
    /// know by its number there. The lines of such a device usually are what
    /// `level` and `active_low` say; the one of `overrides` for this number has
    /// the last word on both, and on where the line ends.
    pub fn of(number: u32, level: bool, active_low: bool, overrides: &[InterruptOverride]) -> Self {
        match overrides.iter().find(|entry| entry.source as u32 == number) {
            Some(entry) => Self {
                gsi: entry.gsi,
                level: entry.level_triggered_or(level),
                active_low: entry.active_low_or(active_low),
            },
            None => Self {
                gsi: number,
                level,
                active_low,
            },
        }
    }
}

/// The parts of the Multiple APIC Description Table the kernel uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Madt {
    /// Physical address of the local APIC registers.
    pub local_apic_address: u64,
    /// Whether the machine also has the two legacy 8259 PICs.
    pub has_legacy_pics: bool,
    /// Number of processors marked as enabled.
    pub enabled_cpus: usize,
    cpus: [u32; MAX_PROCESSORS],
    cpu_count: usize,
    io_apics: [IoApicEntry; MAX_IO_APICS],
    io_apic_count: usize,
    overrides: [InterruptOverride; MAX_OVERRIDES],
    override_count: usize,
}

impl Madt {
    /// The APIC IDs of the processors that are there, in the order the table
    /// lists them, as many as there is room for. Sockets that are empty, in
    /// which a processor could be put while the machine runs, are not among
    /// them.
    pub fn cpus(&self) -> &[u32] {
        &self.cpus[..self.cpu_count]
    }

    /// Adds an entry for a processor. `everybody` is the APIC ID that means all
    /// processors in the form of the entry.
    fn add_processor(&mut self, apic_id: u32, everybody: u32, flags: u32) {
        /// The processor is there and can be used. Without this bit the one
        /// next to it says whether it could still come.
        const ENABLED: u32 = 1 << 0;
        // No processor can have that ID, but some firmware fills up its table with
        // such entries. Whoever took one for a processor and told it to start again
        // from the beginning would tell all of them, the one that runs as well.
        // Firmware may also list the same processor in the old form and in the new
        // one, though it should not.
        if flags & ENABLED == 0 || apic_id == everybody || self.cpus().contains(&apic_id) {
            return;
        }
        self.enabled_cpus += 1;
        if let Some(room) = self.cpus.get_mut(self.cpu_count) {
            *room = apic_id;
            self.cpu_count += 1;
        }
    }

    /// I/O APICs, in the order the table lists them.
    pub fn io_apics(&self) -> &[IoApicEntry] {
        &self.io_apics[..self.io_apic_count]
    }

    /// Interrupt source overrides for ISA interrupt lines.
    pub fn overrides(&self) -> &[InterruptOverride] {
        &self.overrides[..self.override_count]
    }

    /// The override for ISA interrupt line `irq`, if there is one.
    pub fn override_for(&self, irq: u8) -> Option<&InterruptOverride> {
        self.overrides().iter().find(|entry| entry.source == irq)
    }
}

/// Parses a complete MADT (signature `APIC`), header included. Unknown entry
/// types are skipped; a malformed entry ends the scan.
pub fn parse_madt(table: &[u8]) -> Option<Madt> {
    let mut madt = Madt {
        local_apic_address: u32_at(table, 36)? as u64,
        has_legacy_pics: u32_at(table, 40)? & 1 != 0,
        enabled_cpus: 0,
        cpus: [0; MAX_PROCESSORS],
        cpu_count: 0,
        io_apics: [IoApicEntry::default(); MAX_IO_APICS],
        io_apic_count: 0,
        overrides: [InterruptOverride::default(); MAX_OVERRIDES],
        override_count: 0,
    };

    let mut offset = 44;
    while let (Some(kind), Some(length)) = (u8_at(table, offset), u8_at(table, offset + 1)) {
        let length = length as usize;
        let Some(entry) = table.get(offset..offset + length).filter(|_| length >= 2) else {
            break;
        };
        match kind {
            // Processor Local APIC.
            0 if length >= 8 => madt.add_processor(entry[3] as u32, u8::MAX as u32, u32_at(entry, 4)?),
            // I/O APIC.
            1 if length >= 12 => {
                if madt.io_apic_count < MAX_IO_APICS {
                    madt.io_apics[madt.io_apic_count] = IoApicEntry {
                        id: entry[2],
                        address: u32_at(entry, 4)?,
                        gsi_base: u32_at(entry, 8)?,
                    };
                    madt.io_apic_count += 1;
                }
            }
            // Interrupt Source Override (bus 0 is ISA, the only one defined).
            2 if length >= 10 => {
                if entry[2] == 0 && madt.override_count < MAX_OVERRIDES {
                    madt.overrides[madt.override_count] = InterruptOverride {
                        source: entry[3],
                        gsi: u32_at(entry, 4)?,
                        flags: u16_at(entry, 8)?,
                    };
                    madt.override_count += 1;
                }
            }
            // Local APIC Address Override.
            5 if length >= 12 => madt.local_apic_address = u64_at(entry, 4)?,
            // Processor Local x2APIC.
            9 if length >= 16 => madt.add_processor(u32_at(entry, 4)?, u32::MAX, u32_at(entry, 8)?),
            _ => {}
        }
        offset += length;
    }
    Some(madt)
}

// ---------------------------------------------------------------------------
// FADT
// ---------------------------------------------------------------------------

/// Where a register described by a Generic Address Structure lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressSpace {
    /// Memory-mapped register.
    Memory,
    /// I/O port.
    Io,
    /// PCI configuration space of a device on bus 0.
    PciConfig,
    /// Anything else (embedded controller, SMBus, ...): not supported.
    Other(u8),
}

/// A register location (ACPI "Generic Address Structure").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenericAddress {
    pub space: AddressSpace,
    /// Register width in bits.
    pub bit_width: u8,
    pub address: u64,
}

impl GenericAddress {
    /// The register `bytes` behind this one in the same block, `bit_width` wide.
    pub const fn behind(self, bytes: u8, bit_width: u8) -> Self {
        Self {
            space: self.space,
            bit_width,
            address: self.address.wrapping_add(bytes as u64),
        }
    }

    /// An I/O port register, as described by the legacy 32-bit FADT fields.
    fn io(port: u32, bit_width: u8) -> Option<Self> {
        (port != 0).then_some(Self {
            space: AddressSpace::Io,
            bit_width,
            address: port as u64,
        })
    }

    /// Parses the 12-byte structure at `offset`. An all-zero address means
    /// "register not present".
    fn parse(table: &[u8], offset: usize) -> Option<Self> {
        let raw = table.get(offset..offset.checked_add(12)?)?;
        let address = u64_at(raw, 4)?;
        if address == 0 {
            return None;
        }
        Some(Self {
            space: match raw[0] {
                0 => AddressSpace::Memory,
                1 => AddressSpace::Io,
                2 => AddressSpace::PciConfig,
                other => AddressSpace::Other(other),
            },
            bit_width: raw[1],
            address,
        })
    }
}

/// The parts of the Fixed ACPI Description Table the kernel uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fadt {
    pub revision: u8,
    /// Physical address of the DSDT.
    pub dsdt_address: u64,
    /// I/O port that switches the machine between legacy and ACPI mode, or 0.
    pub smi_command_port: u32,
    /// Value to write to the SMI command port to enable ACPI mode.
    pub acpi_enable: u8,
    /// The interrupt that tells of events, the "system control interrupt": the
    /// number of a line of the old PC. It goes on as long as there is an event. The
    /// line is low then, unless the MADT says something else about it; on many
    /// machines it does, and the line is high.
    pub sci_interrupt: u16,
    /// Physical address of the FACS, see [`parse_facs`].
    pub facs_address: Option<u64>,
    /// The events that every computer has, and their second block on machines
    /// that split it.
    pub pm1a_events: Option<Pm1Block>,
    pub pm1b_events: Option<Pm1Block>,
    /// PM1a control register: sleep type and sleep enable bits.
    pub pm1a_control: Option<GenericAddress>,
    /// PM1b control register, on machines that split the PM1 block.
    pub pm1b_control: Option<GenericAddress>,
    /// The ACPI power management timer (3.579545 MHz).
    pub pm_timer: Option<GenericAddress>,
    /// Whether the PM timer is 32 bits wide instead of 24.
    pub pm_timer_32bit: bool,
    /// The events that the maker of the board has given a meaning to.
    pub gpe0: Option<GpeBlock>,
    pub gpe1: Option<GpeBlock>,
    /// The power button and the sleep button are events of the PM1 block. If one
    /// of them is not, it is a device in the DSDT, or there is none.
    pub fixed_power_button: bool,
    pub fixed_sleep_button: bool,
    /// The computer saves as much when it is idle as in S3, says the firmware, and
    /// is meant to be put to sleep that way.
    pub low_power_idle: bool,
    /// Register that resets the machine, if the firmware supports it.
    pub reset_register: Option<GenericAddress>,
    /// Value to write to the reset register.
    pub reset_value: u8,
    /// Whether the firmware says an 8042 keyboard controller exists. `None`
    /// if the table is too old to say.
    pub has_8042: Option<bool>,
    /// "Hardware-reduced ACPI": there are no PM1 registers at all, no general
    /// purpose events, no FACS and no interrupt for them.
    pub hardware_reduced: bool,
    /// What such a computer has instead of the PM1 registers to go to sleep, one
    /// byte each: where it is told to, and where it says that it woke up.
    pub sleep_control: Option<GenericAddress>,
    pub sleep_status: Option<GenericAddress>,
    /// CMOS index of the RTC century register, or 0.
    pub century_register: u8,
}

/// These two say that the button is NOT in the PM1 block.
const FADT_FLAG_POWER_BUTTON: u32 = 1 << 4;
const FADT_FLAG_SLEEP_BUTTON: u32 = 1 << 5;
const FADT_FLAG_TIMER_32BIT: u32 = 1 << 8;
const FADT_FLAG_RESET_SUPPORTED: u32 = 1 << 10;
const FADT_FLAG_HARDWARE_REDUCED: u32 = 1 << 20;
const FADT_FLAG_LOW_POWER_IDLE: u32 = 1 << 21;

/// Parses a complete FADT (signature `FACP`), header included.
///
/// The 64-bit "X" fields of ACPI 2.0+ take precedence over the legacy 32-bit
/// fields when they are present and non-zero. The FACS is the exception: some
/// firmware names two, and only looks at the one in the old field. Linux takes that
/// one for the same reason.
pub fn parse_fadt(table: &[u8]) -> Option<Fadt> {
    let revision = u8_at(table, 8)?;
    let flags = u32_at(table, 112).unwrap_or(0);
    let pm1_control_width = u8_at(table, 89).map_or(16, |len| len.saturating_mul(8));

    let legacy_dsdt = u32_at(table, 40)? as u64;
    let dsdt_address = u64_at(table, 140).filter(|&address| address != 0).unwrap_or(legacy_dsdt);

    let legacy_register = |offset: usize, bit_width: u8| {
        u32_at(table, offset).and_then(|port| GenericAddress::io(port, bit_width))
    };
    let pm1a_control = GenericAddress::parse(table, 172).or_else(|| legacy_register(64, pm1_control_width));
    let pm1b_control = GenericAddress::parse(table, 184).or_else(|| legacy_register(68, pm1_control_width));
    let pm_timer = GenericAddress::parse(table, 208).or_else(|| legacy_register(76, 32));

    let hardware_reduced = flags & FADT_FLAG_HARDWARE_REDUCED != 0;
    let events = |wide: usize, legacy: usize| {
        let block = GenericAddress::parse(table, wide).or_else(|| legacy_register(legacy, 32));
        block.filter(|_| !hardware_reduced)
    };
    // The length in the table (offset 88) is not looked at. It is 4 on every
    // machine; where the table says something else, the table is wrong.
    let pm1a_events = events(148, 56).map(Pm1Block::at);
    let pm1b_events = events(160, 60).map(Pm1Block::at);
    // These two have a length of their own, half of it for the status registers. The
    // first row of events begins at 0, and the second one somewhere behind its end.
    let gpe = |wide, legacy, length, base| {
        let bytes = u8_at(table, length).unwrap_or(0) / 2;
        events(wide, legacy).filter(|_| bytes != 0).map(|registers| GpeBlock { registers, bytes, base })
    };
    let gpe0 = gpe(220, 80, 92, 0);
    let gpe1 = gpe(232, 84, 93, u8_at(table, 94).unwrap_or(0) as u16)
        .filter(|second| gpe0.is_none_or(|first| second.base >= first.events().end));
    let facs_address = u32_at(table, 36)
        .map(u64::from)
        .filter(|&address| address != 0)
        .or_else(|| u64_at(table, 132).filter(|&address| address != 0))
        .filter(|_| !hardware_reduced);

    let reset_register = if flags & FADT_FLAG_RESET_SUPPORTED != 0 {
        GenericAddress::parse(table, 116)
    } else {
        None
    };

    Some(Fadt {
        revision,
        dsdt_address,
        smi_command_port: u32_at(table, 48)?,
        acpi_enable: u8_at(table, 52)?,
        sci_interrupt: u16_at(table, 46)?,
        facs_address,
        pm1a_events,
        pm1b_events,
        pm1a_control,
        pm1b_control,
        pm_timer,
        pm_timer_32bit: flags & FADT_FLAG_TIMER_32BIT != 0,
        gpe0,
        gpe1,
        fixed_power_button: pm1a_events.is_some() && flags & FADT_FLAG_POWER_BUTTON == 0,
        fixed_sleep_button: pm1a_events.is_some() && flags & FADT_FLAG_SLEEP_BUTTON == 0,
        low_power_idle: flags & FADT_FLAG_LOW_POWER_IDLE != 0,
        reset_register,
        reset_value: u8_at(table, 128).unwrap_or(0),
        // IAPC_BOOT_ARCH exists since ACPI 2.0 (table revision 3).
        has_8042: if revision >= 3 { u16_at(table, 109).map(|arch| arch & 0b10 != 0) } else { None },
        hardware_reduced,
        sleep_control: GenericAddress::parse(table, 244),
        sleep_status: GenericAddress::parse(table, 256),
        century_register: u8_at(table, 108).unwrap_or(0),
    })
}

// ---------------------------------------------------------------------------
// FACS
// ---------------------------------------------------------------------------

/// Length of a FACS, as far as it means something: what has to be readable for
/// [`parse_facs`].
pub const FACS_LEN: usize = 64;
/// Where the firmware goes when it wakes from S3: four bytes with the address of
/// code in real mode. This place and the next two are offsets from the start.
pub const FACS_WAKING_VECTOR: usize = 12;
/// The lock that both take before they touch hardware that both use; four bytes,
/// see [`lock_taken`].
pub const FACS_GLOBAL_LOCK: usize = 16;
/// The other way to wake: eight bytes with the address of code in protected mode.
/// The firmware takes this one if it is not 0. See [`Facs::version`].
pub const FACS_WIDE_WAKING_VECTOR: usize = 24;

/// The Firmware ACPI Control Structure: a piece of memory that the firmware and
/// the system both write to. It has neither the header of a table nor a
/// checksum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facs {
    /// From 1 on there is [`FACS_WIDE_WAKING_VECTOR`]. QEMU says 0, and its
    /// firmware goes by it all the same.
    pub version: u8,
    /// Another number than before the sleep: the hardware has been changed.
    pub hardware_signature: u32,
}

/// Parses a FACS. `bytes` are at least [`FACS_LEN`].
pub fn parse_facs(bytes: &[u8]) -> Option<Facs> {
    let bytes = bytes.get(..FACS_LEN)?;
    if &bytes[..4] != b"FACS" || (u32_at(bytes, 4)? as usize) < FACS_LEN {
        return None;
    }
    Some(Facs {
        version: bytes[32],
        hardware_signature: u32_at(bytes, 8)?,
    })
}

const LOCK_PENDING: u32 = 1 << 0;
const LOCK_OWNED: u32 = 1 << 1;

/// What somebody who wants the lock in the FACS writes there in place of
/// `lock`, in one step with looking that it still is the same. Whether the lock is
/// taken then; if it is not, the firmware has it, and has been told that somebody
/// waits. It interrupts when it gives the lock back (the event
/// [`PM1_GLOBAL`](crate::acpi_events::PM1_GLOBAL)).
pub const fn lock_taken(lock: u32) -> (u32, bool) {
    let owned = lock & LOCK_OWNED != 0;
    let waits = if owned { LOCK_PENDING } else { 0 };
    ((lock & !LOCK_PENDING) | LOCK_OWNED | waits, !owned)
}

/// What the owner of the lock writes in place of `lock` to give it back, and
/// whether the firmware waits for it and has to be told, with the bit `GBL_RLS` of
/// the PM1 control register.
pub const fn lock_given_back(lock: u32) -> (u32, bool) {
    (lock & !(LOCK_OWNED | LOCK_PENDING), lock & LOCK_PENDING != 0)
}

// ---------------------------------------------------------------------------
// ECDT
// ---------------------------------------------------------------------------

/// The Embedded Controller Boot Resources Table: where the embedded controller is,
/// for whoever needs it before the DSDT has been read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ecdt<'a> {
    /// The register for commands and for the status.
    pub control: GenericAddress,
    /// The register for data.
    pub data: GenericAddress,
    /// What `_UID` of its device says.
    pub uid: u32,
    /// The general purpose event it raises.
    pub event: u8,
    /// Its device in the DSDT, as `\_SB.PCI0.LPCB.EC0`.
    pub path: &'a str,
}

/// Parses a complete ECDT (signature `ECDT`), header included. `None` if a
/// register or the name is missing: there are laptops with such a table, and
/// nothing in it can be believed.
pub fn parse_ecdt(table: &[u8]) -> Option<Ecdt<'_>> {
    let name = table.get(65..)?;
    let end = name.iter().position(|&byte| byte == 0).unwrap_or(name.len());
    let path = core::str::from_utf8(&name[..end]).ok()?.trim();
    Some(Ecdt {
        control: GenericAddress::parse(table, 36)?,
        data: GenericAddress::parse(table, 48)?,
        uid: u32_at(table, 60)?,
        event: u8_at(table, 64)?,
        path: Some(path).filter(|path| !path.is_empty())?,
    })
}

// ---------------------------------------------------------------------------
// MCFG
// ---------------------------------------------------------------------------

/// One entry of the MCFG, the table that says where the configuration of the PCI
/// devices is in memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigWindow {
    /// Where bus 0 is, or would be.
    pub base: u64,
    /// The number of a group of buses. A PC has one, 0, and large computers have
    /// several.
    pub segment: u16,
    pub first_bus: u8,
    pub last_bus: u8,
}

/// Parses a complete MCFG (signature `MCFG`), header included: its entries, up to
/// the first that is cut off.
pub fn parse_mcfg(table: &[u8]) -> impl Iterator<Item = ConfigWindow> {
    // The header is followed by eight bytes with nothing in them.
    let (entries, _) = table.get(44..).unwrap_or_default().as_chunks::<16>();
    entries.iter().filter_map(|entry| {
        let window = ConfigWindow {
            base: u64_at(entry, 0)?,
            segment: u16_at(entry, 8)?,
            first_bus: u8_at(entry, 10)?,
            last_bus: u8_at(entry, 11)?,
        };
        (window.first_bus <= window.last_bus).then_some(window)
    })
}

// ---------------------------------------------------------------------------
// _S5_
// ---------------------------------------------------------------------------

/// Sleep type values for the "soft off" state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SleepType {
    /// Value for the SLP_TYP field of the PM1a control register.
    pub a: u8,
    /// Value for the SLP_TYP field of the PM1b control register.
    pub b: u8,
}

const AML_ZERO_OP: u8 = 0x00;
const AML_ONE_OP: u8 = 0x01;
const AML_NAME_OP: u8 = 0x08;
const AML_BYTE_PREFIX: u8 = 0x0A;
const AML_PACKAGE_OP: u8 = 0x12;
const AML_ROOT_CHAR: u8 = b'\\';

/// Decodes one small integer constant at `offset`; returns the value and the
/// offset after it.
fn aml_small_integer(aml: &[u8], offset: usize) -> Option<(u8, usize)> {
    match *aml.get(offset)? {
        AML_BYTE_PREFIX => Some((*aml.get(offset + 1)?, offset + 2)),
        value @ (AML_ZERO_OP | AML_ONE_OP) => Some((value, offset + 1)),
        _ => None,
    }
}

/// Finds `Name (_S5, Package () { a, b, ... })` in an AML byte stream (the
/// body of the DSDT or an SSDT) and returns the two sleep type values.
///
/// This is not an AML interpreter: it looks for the name followed by a
/// package of small integer constants, which is how every firmware encodes
/// this object in practice.
pub fn find_s5(aml: &[u8]) -> Option<SleepType> {
    let mut search = 0;
    while let Some(found) = aml.get(search..)?.windows(4).position(|window| window == b"_S5_") {
        let name = search + found;
        search = name + 4;

        let named = name >= 1 && aml[name - 1] == AML_NAME_OP
            || name >= 2 && aml[name - 1] == AML_ROOT_CHAR && aml[name - 2] == AML_NAME_OP;
        if !named || aml.get(name + 4) != Some(&AML_PACKAGE_OP) {
            continue;
        }
        // PkgLength: the two top bits of the lead byte give the number of
        // additional length bytes.
        let Some(&lead) = aml.get(name + 5) else {
            continue;
        };
        let elements_at = name + 5 + 1 + (lead >> 6) as usize;
        let Some(&element_count) = aml.get(elements_at) else {
            continue;
        };
        if element_count < 2 {
            continue;
        }
        let Some((a, next)) = aml_small_integer(aml, elements_at + 1) else {
            continue;
        };
        let Some((b, _)) = aml_small_integer(aml, next) else {
            continue;
        };
        return Some(SleepType { a, b });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_checksum(mut bytes: Vec<u8>, checksum_at: usize) -> Vec<u8> {
        bytes[checksum_at] = 0;
        let sum = bytes.iter().fold(0u8, |sum, &b| sum.wrapping_add(b));
        bytes[checksum_at] = 0u8.wrapping_sub(sum);
        bytes
    }

    fn sdt(signature: &[u8; 4], revision: u8, body: &[u8]) -> Vec<u8> {
        let mut table = vec![0u8; SDT_HEADER_LEN];
        table[0..4].copy_from_slice(signature);
        table[4..8].copy_from_slice(&((SDT_HEADER_LEN + body.len()) as u32).to_le_bytes());
        table[8] = revision;
        table[10..16].copy_from_slice(b"DUFFOS");
        table.extend_from_slice(body);
        with_checksum(table, 9)
    }

    fn rsdp_v2(rsdt: u32, xsdt: u64) -> Vec<u8> {
        let mut bytes = vec![0u8; RSDP_V2_LEN];
        bytes[0..8].copy_from_slice(b"RSD PTR ");
        bytes[9..15].copy_from_slice(b"DUFFOS");
        bytes[15] = 2;
        bytes[16..20].copy_from_slice(&rsdt.to_le_bytes());
        bytes[20..24].copy_from_slice(&(RSDP_V2_LEN as u32).to_le_bytes());
        bytes[24..32].copy_from_slice(&xsdt.to_le_bytes());
        // First the checksum of the 20-byte part, then the extended one.
        let sum = bytes[..RSDP_V1_LEN].iter().fold(0u8, |s, &b| s.wrapping_add(b));
        bytes[8] = 0u8.wrapping_sub(sum);
        with_checksum(bytes, 32)
    }

    #[test]
    fn checksum_rule() {
        assert!(checksum_ok(&[]));
        assert!(checksum_ok(&[0x10, 0xF0]));
        assert!(!checksum_ok(&[0x10, 0xF1]));
    }

    #[test]
    fn rsdp_version_2() {
        let bytes = rsdp_v2(0x1234_5000, 0x1_2345_6000);
        let rsdp = parse_rsdp(&bytes).unwrap();
        assert_eq!(rsdp.revision, 2);
        assert_eq!(&rsdp.oem_id, b"DUFFOS");
        assert_eq!(rsdp.rsdt_address, 0x1234_5000);
        assert_eq!(rsdp.xsdt_address, Some(0x1_2345_6000));
    }

    #[test]
    fn rsdp_version_1_ignores_extended_fields() {
        let mut bytes = rsdp_v2(0x1234_5000, 0x1_2345_6000);
        bytes[15] = 0;
        let sum = {
            bytes[8] = 0;
            bytes[..RSDP_V1_LEN].iter().fold(0u8, |s, &b| s.wrapping_add(b))
        };
        bytes[8] = 0u8.wrapping_sub(sum);
        let rsdp = parse_rsdp(&bytes[..RSDP_V1_LEN]).unwrap();
        assert_eq!(rsdp.revision, 0);
        assert_eq!(rsdp.xsdt_address, None);
    }

    #[test]
    fn rsdp_with_bad_extended_checksum_falls_back_to_rsdt() {
        let mut bytes = rsdp_v2(0x1000, 0x2000);
        bytes[33] ^= 0xFF;
        let rsdp = parse_rsdp(&bytes).unwrap();
        assert_eq!(rsdp.rsdt_address, 0x1000);
        assert_eq!(rsdp.xsdt_address, None);
    }

    #[test]
    fn rsdp_errors() {
        let good = rsdp_v2(0x1000, 0x2000);
        assert_eq!(parse_rsdp(&good[..10]), Err(RsdpError::Truncated));
        let mut bad_signature = good.clone();
        bad_signature[0] = b'X';
        assert_eq!(parse_rsdp(&bad_signature), Err(RsdpError::BadSignature));
        let mut bad_checksum = good.clone();
        bad_checksum[16] ^= 1;
        assert_eq!(parse_rsdp(&bad_checksum), Err(RsdpError::BadChecksum));
    }

    #[test]
    fn sdt_header_and_root_entries() {
        let mut body = Vec::new();
        body.extend_from_slice(&0x1111_0000u64.to_le_bytes());
        body.extend_from_slice(&0x2_2222_0000u64.to_le_bytes());
        let xsdt = sdt(b"XSDT", 1, &body);
        let header = parse_sdt_header(&xsdt).unwrap();
        assert_eq!(&header.signature, b"XSDT");
        assert_eq!(header.length as usize, xsdt.len());
        assert_eq!(&header.oem_id, b"DUFFOS");
        assert!(checksum_ok(&xsdt));
        let entries: Vec<u64> = root_table_entries(&xsdt, true).collect();
        assert_eq!(entries, [0x1111_0000, 0x2_2222_0000]);

        let rsdt = sdt(b"RSDT", 1, &[0x00, 0x00, 0x11, 0x11, 0x00, 0x00, 0x22, 0x22, 0xFF]);
        let entries: Vec<u64> = root_table_entries(&rsdt, false).collect();
        assert_eq!(entries, [0x1111_0000, 0x2222_0000], "a trailing partial entry is ignored");

        assert!(parse_sdt_header(&xsdt[..20]).is_none());
        let mut short_length = xsdt.clone();
        short_length[4..8].copy_from_slice(&10u32.to_le_bytes());
        assert!(parse_sdt_header(&short_length).is_none());
    }

    fn sample_madt() -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&0xFEE0_0000u32.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes()); // PCAT_COMPAT
        // Two processors, the second one disabled.
        body.extend_from_slice(&[0, 8, 0, 0, 1, 0, 0, 0]);
        body.extend_from_slice(&[0, 8, 1, 1, 0, 0, 0, 0]);
        // I/O APIC id 2 at 0xFEC00000, GSI base 0.
        body.extend_from_slice(&[1, 12, 2, 0]);
        body.extend_from_slice(&0xFEC0_0000u32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        // IRQ 0 -> GSI 2, bus defaults.
        body.extend_from_slice(&[2, 10, 0, 0]);
        body.extend_from_slice(&2u32.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        // IRQ 9 -> GSI 9, level triggered, active low.
        body.extend_from_slice(&[2, 10, 0, 9]);
        body.extend_from_slice(&9u32.to_le_bytes());
        body.extend_from_slice(&0x000Fu16.to_le_bytes());
        // An entry type this parser does not know (local APIC NMI).
        body.extend_from_slice(&[4, 6, 0xFF, 0, 0, 1]);
        // One enabled x2APIC processor.
        body.extend_from_slice(&[9, 16, 0, 0]);
        body.extend_from_slice(&300u32.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&7u32.to_le_bytes());
        sdt(b"APIC", 3, &body)
    }

    #[test]
    fn madt_entries() {
        let madt = parse_madt(&sample_madt()).unwrap();
        assert_eq!(madt.local_apic_address, 0xFEE0_0000);
        assert!(madt.has_legacy_pics);
        assert_eq!(madt.enabled_cpus, 2);
        assert_eq!(madt.cpus(), [0, 300]);
        assert_eq!(
            madt.io_apics(),
            [IoApicEntry {
                id: 2,
                address: 0xFEC0_0000,
                gsi_base: 0
            }]
        );
        assert_eq!(madt.overrides().len(), 2);
        let timer = madt.override_for(0).unwrap();
        assert_eq!(timer.gsi, 2);
        assert!(!timer.active_low());
        assert!(!timer.level_triggered());
        let sci = madt.override_for(9).unwrap();
        assert!(sci.active_low());
        assert!(sci.level_triggered());
        assert!(madt.override_for(1).is_none());
    }

    /// A MADT with nothing in it but processors: the APIC ID and the flags of
    /// each, and whether its entry has the new form.
    fn madt_of(processors: &[(u32, u32, bool)]) -> Madt {
        let mut body = vec![0u8; 8];
        for &(id, flags, new) in processors {
            if new {
                body.extend_from_slice(&[9, 16, 0, 0]);
                body.extend_from_slice(&id.to_le_bytes());
                body.extend_from_slice(&flags.to_le_bytes());
                body.extend_from_slice(&[0; 4]);
            } else {
                // The number that ACPI gives it is not the one of its APIC.
                body.extend_from_slice(&[0, 8, 77, id as u8]);
                body.extend_from_slice(&flags.to_le_bytes());
            }
        }
        parse_madt(&sdt(b"APIC", 5, &body)).unwrap()
    }

    #[test]
    fn processors_that_are_there() {
        let madt = madt_of(&[(0, 1, false), (2, 1, false), (4, 0, false), (6, 1, true), (300, 1, true)]);
        assert_eq!(madt.cpus(), [0, 2, 6, 300]);
        assert_eq!(madt.enabled_cpus, 4);
    }

    #[test]
    fn an_empty_socket_is_no_processor() {
        // The second bit alone: one could be put there while the machine runs.
        // Both of them: it is there.
        let madt = madt_of(&[(0, 1, false), (1, 2, false), (2, 2, true), (3, 3, false)]);
        assert_eq!(madt.cpus(), [0, 3]);
        assert_eq!(madt.enabled_cpus, 2);
    }

    #[test]
    fn a_processor_that_is_listed_twice_counts_once() {
        let madt = madt_of(&[(0, 1, false), (1, 1, false), (1, 1, true), (0, 1, true), (2, 1, true)]);
        assert_eq!(madt.cpus(), [0, 1, 2]);
        assert_eq!(madt.enabled_cpus, 3);
    }

    #[test]
    fn the_id_that_means_everybody_is_no_processor() {
        // In the new form 255 is an ID like any other.
        let madt = madt_of(&[(0, 1, false), (255, 1, false), (u32::MAX, 1, true), (255, 1, true)]);
        assert_eq!(madt.cpus(), [0, 255]);
        assert_eq!(madt.enabled_cpus, 2);
    }

    #[test]
    fn more_processors_than_there_is_room_for() {
        let processors: Vec<(u32, u32, bool)> = (0..MAX_PROCESSORS as u32 + 6).map(|id| (id, 1, true)).collect();
        let madt = madt_of(&processors);
        assert_eq!(madt.cpus().len(), MAX_PROCESSORS);
        assert_eq!(madt.cpus().last(), Some(&(MAX_PROCESSORS as u32 - 1)));
        assert_eq!(madt.enabled_cpus, MAX_PROCESSORS + 6);
    }

    #[test]
    fn an_override_may_leave_open_what_the_line_is_like() {
        // Polarity in the lower two bits (0 open, 1 high, 3 low), trigger in
        // the two above (0 open, 1 edge, 3 level).
        let line = |flags| InterruptOverride { source: 9, gsi: 9, flags };
        for usual in [false, true] {
            assert_eq!(line(0b0000).active_low_or(usual), usual);
            assert_eq!(line(0b0000).level_triggered_or(usual), usual);
            assert_eq!((line(0b0001).active_low_or(usual), line(0b0001).level_triggered_or(usual)), (false, usual));
            assert_eq!((line(0b1100).active_low_or(usual), line(0b1100).level_triggered_or(usual)), (usual, true));
            assert_eq!((line(0b0111).active_low_or(usual), line(0b0111).level_triggered_or(usual)), (true, false));
        }
    }

    #[test]
    fn a_line_is_wired_as_the_overrides_say() {
        let overrides = [
            InterruptOverride { source: 0, gsi: 2, flags: 0b0000 },
            InterruptOverride { source: 9, gsi: 20, flags: 0b0100 },
        ];
        let wiring = |gsi, level, active_low| Wiring { gsi, level, active_low };
        // The timer of the old PC ends elsewhere; the rest is left open.
        assert_eq!(Wiring::of(0, false, false, &overrides), wiring(2, false, false));
        // The interrupt of ACPI usually is there as long as its line is low. This
        // table says that the change is what counts, and nothing about which.
        assert_eq!(Wiring::of(9, true, true, &overrides), wiring(20, false, true));
        // There is none for these two. The table has only eight bits for the
        // number, and those of the second are the ones of the timer.
        assert_eq!(Wiring::of(1, false, false, &overrides), wiring(1, false, false));
        assert_eq!(Wiring::of(0x100, true, true, &overrides), wiring(0x100, true, true));
    }

    #[test]
    fn madt_address_override_and_garbage() {
        let mut body = Vec::new();
        body.extend_from_slice(&0xFEE0_0000u32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&[5, 12, 0, 0]);
        body.extend_from_slice(&0x1_FEE0_0000u64.to_le_bytes());
        // Zero-length entry: must stop the scan instead of looping forever.
        body.extend_from_slice(&[0, 0, 0, 0]);
        body.extend_from_slice(&[0, 8, 0, 0, 1, 0, 0, 0]);
        let madt = parse_madt(&sdt(b"APIC", 3, &body)).unwrap();
        assert_eq!(madt.local_apic_address, 0x1_FEE0_0000);
        assert!(!madt.has_legacy_pics);
        assert_eq!(madt.enabled_cpus, 0);

        // Entry that claims to be longer than the table.
        let mut body = Vec::new();
        body.extend_from_slice(&[0u8; 8]);
        body.extend_from_slice(&[1, 200, 0, 0]);
        let madt = parse_madt(&sdt(b"APIC", 3, &body)).unwrap();
        assert!(madt.io_apics().is_empty());

        assert!(parse_madt(&[0u8; 30]).is_none());
    }

    fn gas(space: u8, bit_width: u8, address: u64) -> [u8; 12] {
        let mut raw = [0u8; 12];
        raw[0] = space;
        raw[1] = bit_width;
        raw[4..12].copy_from_slice(&address.to_le_bytes());
        raw
    }

    /// An ACPI 6 style FADT similar to the one QEMU generates.
    fn sample_fadt() -> Vec<u8> {
        let mut table = vec![0u8; 276];
        table[0..4].copy_from_slice(b"FACP");
        table[4..8].copy_from_slice(&276u32.to_le_bytes());
        table[8] = 6;
        table[36..40].copy_from_slice(&0x1FFD_0040u32.to_le_bytes()); // FIRMWARE_CTRL
        table[40..44].copy_from_slice(&0x1FF7_0000u32.to_le_bytes()); // DSDT
        table[46..48].copy_from_slice(&9u16.to_le_bytes()); // SCI_INT
        table[48..52].copy_from_slice(&0xB2u32.to_le_bytes()); // SMI_CMD
        table[52] = 0x02; // ACPI_ENABLE
        table[56..60].copy_from_slice(&0x600u32.to_le_bytes()); // PM1a_EVT_BLK
        table[64..68].copy_from_slice(&0x604u32.to_le_bytes()); // PM1a_CNT_BLK
        table[76..80].copy_from_slice(&0x608u32.to_le_bytes()); // PM_TMR_BLK
        table[80..84].copy_from_slice(&0x620u32.to_le_bytes()); // GPE0_BLK
        table[88] = 4; // PM1_EVT_LEN
        table[89] = 2; // PM1_CNT_LEN
        table[92] = 16; // GPE0_BLK_LEN
        table[108] = 0x32; // CENTURY
        table[109..111].copy_from_slice(&0x0002u16.to_le_bytes()); // 8042 present
        table[112..116].copy_from_slice(&(FADT_FLAG_TIMER_32BIT | FADT_FLAG_RESET_SUPPORTED).to_le_bytes());
        table[116..128].copy_from_slice(&gas(1, 8, 0xCF9));
        table[128] = 0x0F;
        table[140..148].copy_from_slice(&0x1FF7_0000u64.to_le_bytes()); // X_DSDT
        table[148..160].copy_from_slice(&gas(1, 32, 0x600));
        table[172..184].copy_from_slice(&gas(1, 16, 0x604));
        table[208..220].copy_from_slice(&gas(1, 32, 0x608));
        table[220..232].copy_from_slice(&gas(1, 128, 0x620));
        with_checksum(table, 9)
    }

    #[test]
    fn fadt_modern() {
        let fadt = parse_fadt(&sample_fadt()).unwrap();
        assert_eq!(fadt.revision, 6);
        assert_eq!(fadt.dsdt_address, 0x1FF7_0000);
        assert_eq!(fadt.smi_command_port, 0xB2);
        assert_eq!(fadt.acpi_enable, 2);
        let io = |address, bit_width| GenericAddress {
            space: AddressSpace::Io,
            bit_width,
            address,
        };
        assert_eq!(fadt.pm1a_control, Some(io(0x604, 16)));
        assert_eq!(fadt.pm1b_control, None);
        assert_eq!(fadt.pm_timer, Some(io(0x608, 32)));
        assert!(fadt.pm_timer_32bit);
        assert_eq!(fadt.reset_register, Some(io(0xCF9, 8)));
        assert_eq!(fadt.reset_value, 0x0F);
        assert_eq!(fadt.has_8042, Some(true));
        assert!(!fadt.hardware_reduced);
        assert_eq!(fadt.century_register, 0x32);

        assert_eq!((fadt.sci_interrupt, fadt.facs_address), (9, Some(0x1FFD_0040)));
        let events = Pm1Block { status: io(0x600, 16), enable: io(0x602, 16) };
        assert_eq!((fadt.pm1a_events, fadt.pm1b_events), (Some(events), None));
        assert_eq!(fadt.gpe0, Some(GpeBlock { registers: io(0x620, 128), bytes: 8, base: 0 }));
        assert_eq!(fadt.gpe1, None);
        assert!(fadt.fixed_power_button && fadt.fixed_sleep_button && !fadt.low_power_idle);
        assert_eq!((fadt.sleep_control, fadt.sleep_status), (None, None));
    }

    #[test]
    fn fadt_acpi_1_uses_legacy_fields() {
        // ACPI 1.0 FADT: 116 bytes, no reset register, no X fields.
        let mut table = sample_fadt();
        table.truncate(116);
        table[4..8].copy_from_slice(&116u32.to_le_bytes());
        table[8] = 1;
        table[68..72].copy_from_slice(&0x704u32.to_le_bytes()); // PM1b_CNT_BLK
        let fadt = parse_fadt(&table).unwrap();
        assert_eq!(fadt.dsdt_address, 0x1FF7_0000);
        assert_eq!(fadt.pm1a_control.unwrap().address, 0x604);
        assert_eq!(fadt.pm1a_control.unwrap().bit_width, 16);
        assert_eq!(fadt.pm1b_control.unwrap().address, 0x704);
        assert_eq!(fadt.pm_timer.unwrap().address, 0x608);
        assert_eq!(fadt.reset_register, None);
        assert_eq!(fadt.has_8042, None);
        assert_eq!(fadt.facs_address, Some(0x1FFD_0040));
        assert_eq!(fadt.pm1a_events.map(|block| block.enable.address), Some(0x602));
        assert_eq!(fadt.gpe0.map(|block| (block.registers.address, block.events())), Some((0x620, 0..64)));
    }

    #[test]
    fn fadt_with_two_rows_of_events() {
        let mut table = sample_fadt();
        table[84..88].copy_from_slice(&0x680u32.to_le_bytes()); // GPE1_BLK
        table[93] = 8; // GPE1_BLK_LEN
        table[94] = 0x80; // GPE1_BASE
        let gpe1 = |table: &[u8]| parse_fadt(table).unwrap().gpe1;
        let second = gpe1(&table).unwrap();
        assert_eq!((second.registers.address, second.bytes, second.events()), (0x680, 4, 0x80..0xa0));
        // One without a length does not exist, whatever its address is.
        table[93] = 0;
        assert_eq!(gpe1(&table), None);
        // And two events with the same number would be one method for both.
        (table[93], table[94]) = (8, 0x3f);
        assert_eq!(gpe1(&table), None);
        table[94] = 0x40;
        assert_eq!(gpe1(&table).unwrap().base, 0x40);
        // The new field for its registers counts, if it says something.
        table[232..244].copy_from_slice(&gas(0, 64, 0xFED0_1000));
        assert_eq!(gpe1(&table).unwrap().enable(3).address, 0xFED0_1007);
        table[232..244].fill(0);
        // A second row can be all there is.
        table[80..84].fill(0);
        table[220..232].fill(0);
        table[94] = 0x10;
        let fadt = parse_fadt(&table).unwrap();
        assert_eq!((fadt.gpe0, fadt.gpe1.unwrap().events()), (None, 0x10..0x30));
    }

    #[test]
    fn fadt_buttons_may_be_devices_instead() {
        let buttons = |flags: u32| {
            let mut table = sample_fadt();
            table[112..116].copy_from_slice(&flags.to_le_bytes());
            let fadt = parse_fadt(&table).unwrap();
            (fadt.fixed_power_button, fadt.fixed_sleep_button, fadt.low_power_idle)
        };
        assert_eq!(buttons(FADT_FLAG_POWER_BUTTON), (false, true, false));
        // The flags of QEMU: the power button is there, and no sleep button.
        assert_eq!(buttons(0x84A5), (true, false, false));
        assert_eq!(buttons(1 << 21), (true, true, true));
        // Without the registers there is nothing they could be in.
        let mut table = sample_fadt();
        table[56..60].fill(0);
        table[148..160].fill(0);
        let fadt = parse_fadt(&table).unwrap();
        assert!(!fadt.fixed_power_button && !fadt.fixed_sleep_button);
    }

    #[test]
    fn fadt_that_names_two_facs() {
        let facs = |old: u32, new: u64| {
            let mut table = sample_fadt();
            table[36..40].copy_from_slice(&old.to_le_bytes());
            table[132..140].copy_from_slice(&new.to_le_bytes());
            parse_fadt(&table).unwrap().facs_address
        };
        assert_eq!(facs(0x1000, 0x2000), Some(0x1000));
        assert_eq!(facs(0, 0x1_0000_2000), Some(0x1_0000_2000));
        assert_eq!(facs(0, 0), None);
    }

    #[test]
    fn fadt_reset_register_needs_the_flag() {
        let mut table = sample_fadt();
        table[112..116].copy_from_slice(&0u32.to_le_bytes());
        let fadt = parse_fadt(&table).unwrap();
        assert_eq!(fadt.reset_register, None);
        assert!(!fadt.pm_timer_32bit);
        assert!(parse_fadt(&table[..40]).is_none());
    }

    #[test]
    fn fadt_memory_mapped_and_hardware_reduced() {
        let mut table = sample_fadt();
        table[112..116].copy_from_slice(&(FADT_FLAG_RESET_SUPPORTED | FADT_FLAG_HARDWARE_REDUCED).to_le_bytes());
        table[116..128].copy_from_slice(&gas(0, 8, 0xFED0_0000));
        table[244..256].copy_from_slice(&gas(0, 8, 0xFED0_0010));
        table[256..268].copy_from_slice(&gas(0, 8, 0xFED0_0011));
        let fadt = parse_fadt(&table).unwrap();
        assert!(fadt.hardware_reduced);
        let memory = |address| GenericAddress {
            space: AddressSpace::Memory,
            bit_width: 8,
            address,
        };
        assert_eq!(fadt.reset_register, Some(memory(0xFED0_0000)));
        assert_eq!(fadt.sleep_control, Some(memory(0xFED0_0010)));
        assert_eq!(fadt.sleep_status, Some(memory(0xFED0_0011)));
        // What else the table says about events is a leftover.
        assert_eq!((fadt.pm1a_events, fadt.gpe0, fadt.facs_address), (None, None, None));
        assert!(!fadt.fixed_power_button && !fadt.fixed_sleep_button);
    }

    #[test]
    fn tables_that_end_too_early() {
        let mut fadt = sample_fadt();
        fadt[84..88].copy_from_slice(&0x680u32.to_le_bytes());
        (fadt[93], fadt[94]) = (8, 0x80);
        let rows = |fadt: &Fadt| [fadt.gpe0, fadt.gpe1].map(|row| row.map(|row| (row.registers.address, row.events())));
        let whole = rows(&parse_fadt(&fadt).unwrap());
        assert_eq!(whole, [Some((0x620, 0..64)), Some((0x680, 0x80..0xa0))]);
        for end in 0..fadt.len() {
            let short = parse_fadt(&fadt[..end]);
            // From the length of ACPI 1.0 on there is all of it, and before that
            // a row is as in the whole table, or it is not there.
            assert!(short.is_some() || end < 116, "{end}");
            for (row, wanted) in short.iter().flat_map(rows).zip(&whole) {
                assert!(row == *wanted || row.is_none() && end < 116, "{end}: {row:?}");
            }
        }
    }

    #[test]
    fn facs_of_different_versions() {
        let mut bytes = [0; 64];
        bytes[..4].copy_from_slice(b"FACS");
        bytes[4] = 64;
        bytes[8..12].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        assert_eq!(parse_facs(&bytes), Some(Facs { version: 0, hardware_signature: 0x1234_5678 }));
        bytes[32] = 2;
        assert_eq!(parse_facs(&bytes).unwrap().version, 2);
        assert_eq!(parse_facs(&bytes[..63]), None);
        bytes[4] = 36;
        assert_eq!(parse_facs(&bytes), None);
        (bytes[0], bytes[4]) = (b'X', 64);
        assert_eq!(parse_facs(&bytes), None);
    }

    #[test]
    fn the_lock_is_for_one_at_a_time() {
        // Nobody has it, and nobody waits.
        let (lock, taken) = lock_taken(0);
        assert_eq!((lock, taken), (LOCK_OWNED, true));
        // The other side wants it as well, twice, and leaves a note.
        let (lock, taken) = lock_taken(lock);
        assert_eq!((lock, taken), (LOCK_OWNED | LOCK_PENDING, false));
        assert_eq!(lock_taken(lock), (LOCK_OWNED | LOCK_PENDING, false));
        // Giving it back clears both, and the note says that somebody has to be told.
        assert_eq!(lock_given_back(lock), (0, true));
        assert_eq!(lock_given_back(LOCK_OWNED), (0, false));
        // A note that is left over from before is none for the new owner.
        assert_eq!(lock_taken(LOCK_PENDING), (LOCK_OWNED, true));
        // The other bits belong to nobody, and stay.
        assert_eq!(lock_taken(0xFFFF_FFF0), (0xFFFF_FFF2, true));
        assert_eq!(lock_given_back(0xFFFF_FFF3), (0xFFFF_FFF0, true));
    }

    #[test]
    fn mcfg_says_where_the_buses_are() {
        let entry = |base: u64, segment: u16, first: u8, last: u8| [&base.to_le_bytes()[..], &segment.to_le_bytes(), &[first, last], &[0; 4]].concat();
        let table = [&[0; 44][..], &entry(0xB000_0000, 0, 0, 255), &entry(0x20_0000_0000, 1, 8, 7), &entry(0x40_0000_0000, 2, 3, 3)].concat();
        let first = ConfigWindow { base: 0xB000_0000, segment: 0, first_bus: 0, last_bus: 255 };
        let third = ConfigWindow { base: 0x40_0000_0000, segment: 2, first_bus: 3, last_bus: 3 };
        assert!(parse_mcfg(&table).eq([first, third]));
        assert!(parse_mcfg(&table[..75]).eq([first]));
        assert_eq!(parse_mcfg(&table[..59]).count() + parse_mcfg(&[]).count(), 0);
    }

    #[test]
    fn ecdt_names_the_controller() {
        let ecdt = |control: [u8; 12], data: [u8; 12], path: &[u8]| {
            let mut body = Vec::new();
            body.extend_from_slice(&control);
            body.extend_from_slice(&data);
            body.extend_from_slice(&1u32.to_le_bytes());
            body.push(0x17);
            body.extend_from_slice(path);
            sdt(b"ECDT", 1, &body)
        };
        let (control, data) = (gas(1, 8, 0x66), gas(1, 8, 0x62));
        let port = |address| GenericAddress { space: AddressSpace::Io, bit_width: 8, address };
        let path = "\\_SB.PCI0.LPCB.EC0";
        let wanted = Ecdt { control: port(0x66), data: port(0x62), uid: 1, event: 0x17, path };
        assert_eq!(parse_ecdt(&ecdt(control, data, b"\\_SB.PCI0.LPCB.EC0\0")), Some(wanted));
        // The zero at the end is missing, or it is not the end.
        assert_eq!(parse_ecdt(&ecdt(control, data, b"\\_SB.PCI0.LPCB.EC0")), Some(wanted));
        assert_eq!(parse_ecdt(&ecdt(control, data, b"\\_SB.PCI0.LPCB.EC0\0\0rubbish")), Some(wanted));
        // Tables that say nothing.
        assert_eq!(parse_ecdt(&ecdt(control, data, b"\0")), None);
        assert_eq!(parse_ecdt(&ecdt(control, data, b"")), None);
        assert_eq!(parse_ecdt(&ecdt(control, data, b"\xff\xfe\0")), None);
        assert_eq!(parse_ecdt(&ecdt(gas(1, 8, 0), data, b"\\EC0\0")), None);
        assert_eq!(parse_ecdt(&ecdt(control, gas(1, 8, 0), b"\\EC0\0")), None);
        assert_eq!(parse_ecdt(&ecdt(control, data, b"\\EC0\0")[..60]), None);
    }

    #[test]
    fn s5_with_zero_ops() {
        // Name (_S5, Package (0x04) { Zero, Zero, Zero, Zero }) as in QEMU.
        let aml = [0x10, 0x20, 0x08, b'_', b'S', b'5', b'_', 0x12, 0x06, 0x04, 0x00, 0x00, 0x00, 0x00];
        assert_eq!(find_s5(&aml), Some(SleepType { a: 0, b: 0 }));
    }

    #[test]
    fn s5_with_byte_prefixes_and_root_prefix() {
        // Name (\_S5, Package (0x04) { 0x07, 0x05, Zero, Zero }).
        let aml = [
            0x08, b'\\', b'_', b'S', b'5', b'_', 0x12, 0x08, 0x04, 0x0A, 0x07, 0x0A, 0x05, 0x00, 0x00,
        ];
        assert_eq!(find_s5(&aml), Some(SleepType { a: 7, b: 5 }));
    }

    #[test]
    fn s5_mixed_encodings_and_long_package_length() {
        // Two-byte PkgLength (lead byte 0x4x), elements: One, 0x02.
        let aml = [0x08, b'_', b'S', b'5', b'_', 0x12, 0x47, 0x00, 0x02, 0x01, 0x0A, 0x02];
        assert_eq!(find_s5(&aml), Some(SleepType { a: 1, b: 2 }));
    }

    #[test]
    fn s5_skips_references_and_finds_the_definition() {
        // First a method that merely mentions _S5_, then the real object.
        let mut aml = vec![0x14, 0x09, b'_', b'P', b'T', b'S', 0x01, b'_', b'S', b'5', b'_', 0x70];
        aml.extend_from_slice(&[0x08, b'_', b'S', b'5', b'_', 0x12, 0x06, 0x04, 0x0A, 0x05, 0x0A, 0x05, 0x00, 0x00]);
        assert_eq!(find_s5(&aml), Some(SleepType { a: 5, b: 5 }));
    }

    #[test]
    fn s5_absent_or_malformed() {
        assert_eq!(find_s5(&[]), None);
        assert_eq!(find_s5(b"_S5"), None);
        assert_eq!(find_s5(&[0x08, b'_', b'S', b'4', b'_', 0x12, 0x06, 0x04, 0, 0, 0, 0]), None);
        // Name without a package.
        assert_eq!(find_s5(&[0x08, b'_', b'S', b'5', b'_', 0x0A, 0x05]), None);
        // Package cut off after the element count.
        assert_eq!(find_s5(&[0x08, b'_', b'S', b'5', b'_', 0x12, 0x06, 0x04]), None);
        // Package with one element only.
        assert_eq!(find_s5(&[0x08, b'_', b'S', b'5', b'_', 0x12, 0x03, 0x01, 0x00]), None);
        // Elements that are not small integer constants.
        assert_eq!(find_s5(&[0x08, b'_', b'S', b'5', b'_', 0x12, 0x06, 0x02, 0x0C, 1, 2, 3, 4, 0x00]), None);
    }
}
