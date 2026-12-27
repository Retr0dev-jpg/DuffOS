//! I/O APIC: routes device interrupt lines to the local APIC.
//!
//! The ACPI MADT says where each I/O APIC is, which numbers its inputs have
//! among those of all (their global system interrupt, GSI), and which of the
//! 16 interrupts of the old PC are wired differently from the default. Who gets
//! which vector is the business of [`crate::irq`], the only caller.

use core::fmt;

use duffos_kcore::acpi::{InterruptOverride, IoApicEntry, MAX_IO_APICS, MAX_OVERRIDES, Wiring};

use crate::mm::paging;
use crate::sync::SpinLock;

/// Offset of the register select register in the MMIO window.
const SELECT: u64 = 0x00;
/// Offset of the data register in the MMIO window.
const WINDOW: u64 = 0x10;

const REG_ID: u32 = 0x00;
const REG_VERSION: u32 = 0x01;
/// First of the redirection table registers (two per interrupt line).
const REG_REDIRECTION: u32 = 0x10;

const REDIRECTION_ACTIVE_LOW: u32 = 1 << 13;
/// Set by the I/O APIC, for lines that interrupt by their level: a processor has
/// been told of the interrupt and has not acknowledged it yet.
const REDIRECTION_UNDER_WAY: u32 = 1 << 14;
const REDIRECTION_LEVEL: u32 = 1 << 15;
const REDIRECTION_MASKED: u32 = 1 << 16;

/// Largest number of interrupt lines one I/O APIC can have.
const MAX_LINES: u32 = 240;

#[derive(Clone, Copy)]
struct IoApic {
    /// Address of the mapped register window.
    base: u64,
    /// First global system interrupt of this controller.
    gsi_base: u32,
    /// Number of interrupt lines.
    lines: u32,
}

impl IoApic {
    fn read(&self, register: u32) -> u32 {
        // SAFETY: `base` is the mapped register window of an I/O APIC; the
        // select/window pair is the documented access method. Callers hold
        // the state lock, so the two accesses are not interleaved.
        unsafe {
            core::ptr::write_volatile((self.base + SELECT) as *mut u32, register);
            core::ptr::read_volatile((self.base + WINDOW) as *const u32)
        }
    }

    fn write(&self, register: u32, value: u32) {
        // SAFETY: as in `read`.
        unsafe {
            core::ptr::write_volatile((self.base + SELECT) as *mut u32, register);
            core::ptr::write_volatile((self.base + WINDOW) as *mut u32, value);
        }
    }

    /// Programs one redirection entry. The upper half (destination) is
    /// written first so the line is never unmasked with a stale destination.
    fn set_redirection(&self, line: u32, low: u32, destination: u32) {
        let register = REG_REDIRECTION + line * 2;
        self.write(register, low | REDIRECTION_MASKED);
        self.write(register + 1, destination << 24);
        self.write(register, low);
    }

    /// Masks a line and leaves the rest of its entry alone. If one of its
    /// interrupts is being handled, the I/O APIC waits for the end of it and
    /// knows it by the vector; and a line that is told to interrupt by changing
    /// may keep an interrupt in mind that the device has taken back.
    fn mask(&self, line: u32) {
        let register = REG_REDIRECTION + line * 2;
        self.write(register, self.read(register) | REDIRECTION_MASKED);
    }

    fn unmask(&self, line: u32) {
        let register = REG_REDIRECTION + line * 2;
        self.write(register, self.read(register) & !REDIRECTION_MASKED);
    }
}

struct State {
    io_apics: [Option<IoApic>; MAX_IO_APICS],
    overrides: [InterruptOverride; MAX_OVERRIDES],
    override_count: usize,
}

static STATE: SpinLock<State> = SpinLock::new(
    "io-apic",
    State {
        io_apics: [None; MAX_IO_APICS],
        overrides: [InterruptOverride {
            source: 0,
            gsi: 0,
            flags: 0,
        }; MAX_OVERRIDES],
        override_count: 0,
    },
);

/// Errors of the I/O APIC driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IoApicError {
    /// The register window could not be mapped.
    MapFailed(paging::MapError),
    /// The registers read back as garbage: nothing is there.
    NotResponding,
    /// More I/O APICs than the kernel keeps track of.
    TooMany,
    /// No I/O APIC handles the global system interrupt of this line.
    NoRoute,
}

impl fmt::Display for IoApicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IoApicError::MapFailed(error) => write!(f, "cannot map the registers: {error}"),
            IoApicError::NotResponding => f.write_str("controller does not respond"),
            IoApicError::TooMany => f.write_str("too many I/O APICs"),
            IoApicError::NoRoute => f.write_str("no I/O APIC handles this interrupt line"),
        }
    }
}

/// Facts about one I/O APIC, for the boot log.
#[derive(Debug, Clone, Copy)]
pub struct IoApicReport {
    pub id: u8,
    pub version: u8,
    pub lines: u32,
    pub gsi_base: u32,
}

/// Takes over one I/O APIC listed in the MADT and masks all of its lines.
pub fn register(entry: &IoApicEntry) -> Result<IoApicReport, IoApicError> {
    let base = paging::map_mmio(entry.address as u64, 0x20).map_err(IoApicError::MapFailed)?;
    let mut state = STATE.lock();
    let slot = state
        .io_apics
        .iter_mut()
        .find(|slot| slot.is_none())
        .ok_or(IoApicError::TooMany)?;

    let mut io_apic = IoApic {
        base,
        gsi_base: entry.gsi_base,
        lines: 0,
    };
    let version = io_apic.read(REG_VERSION);
    let lines = ((version >> 16) & 0xFF) + 1;
    if version == u32::MAX || lines > MAX_LINES {
        return Err(IoApicError::NotResponding);
    }
    io_apic.lines = lines;
    for line in 0..lines {
        io_apic.set_redirection(line, REDIRECTION_MASKED, 0);
    }
    let report = IoApicReport {
        id: (io_apic.read(REG_ID) >> 24) as u8 & 0xF,
        version: version as u8,
        lines,
        gsi_base: entry.gsi_base,
    };
    *slot = Some(io_apic);
    Ok(report)
}

/// Records the MADT's interrupt source overrides for later routing.
pub fn set_overrides(overrides: &[InterruptOverride]) {
    let mut state = STATE.lock();
    let count = overrides.len().min(MAX_OVERRIDES);
    state.overrides[..count].copy_from_slice(&overrides[..count]);
    state.override_count = count;
}

/// The wiring of interrupt `number`, whose line usually is what `level` and
/// `active_low` say, as the MADT has it ([`Wiring::of`]).
pub fn wiring(number: u32, level: bool, active_low: bool) -> Wiring {
    let state = STATE.lock();
    Wiring::of(number, level, active_low, &state.overrides[..state.override_count])
}

impl State {
    /// The controller and line number that handle a global system interrupt.
    fn locate(&self, gsi: u32) -> Option<(IoApic, u32)> {
        self.io_apics.iter().flatten().find_map(|io_apic| {
            let line = gsi.checked_sub(io_apic.gsi_base)?;
            (line < io_apic.lines).then_some((*io_apic, line))
        })
    }
}

/// Routes an interrupt line to `vector` on the processor whose local APIC has
/// the number `target`, and unmasks it.
pub fn route(wiring: &Wiring, vector: u8, target: u8) -> Result<(), IoApicError> {
    let state = STATE.lock();
    let (io_apic, line) = state.locate(wiring.gsi).ok_or(IoApicError::NoRoute)?;
    let mut low = vector as u32;
    if wiring.active_low {
        low |= REDIRECTION_ACTIVE_LOW;
    }
    if wiring.level {
        low |= REDIRECTION_LEVEL;
    }
    io_apic.set_redirection(line, low, target as u32);
    Ok(())
}

/// Masks the interrupt line that ends at `gsi` again.
pub fn mask(gsi: u32) {
    let state = STATE.lock();
    if let Some((io_apic, line)) = state.locate(gsi) {
        io_apic.mask(line);
    }
}

/// Lets the interrupt line that ends at `gsi` through again after [`mask`].
pub fn unmask(gsi: u32) {
    let state = STATE.lock();
    if let Some((io_apic, line)) = state.locate(gsi) {
        io_apic.unmask(line);
    }
}

/// Whether the last interrupt of a line that interrupts by its level is not over
/// yet. It is when a processor acknowledges it, which the I/O APIC knows by the
/// vector: with another one in its place it would wait for good, and the line
/// would be silent.
pub fn is_under_way(wiring: &Wiring) -> bool {
    let state = STATE.lock();
    wiring.level
        && state.locate(wiring.gsi).is_some_and(|(io_apic, line)| {
            io_apic.read(REG_REDIRECTION + line * 2) & REDIRECTION_UNDER_WAY != 0
        })
}

/// Masks every line of every I/O APIC (used during shutdown). Returns the
/// number of lines masked.
pub fn mask_all() -> u32 {
    let state = STATE.lock();
    let mut masked = 0;
    for io_apic in state.io_apics.iter().flatten() {
        for line in 0..io_apic.lines {
            io_apic.set_redirection(line, REDIRECTION_MASKED, 0);
        }
        masked += io_apic.lines;
    }
    masked
}
