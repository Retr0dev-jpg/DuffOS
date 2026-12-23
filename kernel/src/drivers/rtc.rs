//! CMOS real-time clock: the wall-clock date and time.
//!
//! The clock is read on demand; no interrupt is used. It is written when the
//! user sets it by hand, and never otherwise. What the registers mean is in
//! `duffos_kcore::rtc`.

use core::fmt;
use core::sync::atomic::{AtomicU8, Ordering};

pub use duffos_kcore::rtc::DateTime;
use duffos_kcore::rtc::{self as registers, Raw, decode, encode, is_century};

use crate::arch::port::{inb, outb};
use crate::sync::SpinLock;

const CMOS_INDEX: u16 = 0x70;
const CMOS_DATA: u16 = 0x71;

const REG_SECONDS: u8 = 0x00;
const REG_MINUTES: u8 = 0x02;
const REG_HOURS: u8 = 0x04;
const REG_DAY: u8 = 0x07;
const REG_MONTH: u8 = 0x08;
const REG_YEAR: u8 = 0x09;
const REG_STATUS_A: u8 = 0x0A;
const REG_STATUS_B: u8 = 0x0B;

const STATUS_A_UPDATE_IN_PROGRESS: u8 = 1 << 7;
/// The clock stands still, and whoever set this bit may write to it.
const STATUS_B_SET: u8 = 1 << 7;

/// Serializes the index/data port pair.
static CMOS_PORTS: SpinLock<()> = SpinLock::new("cmos-ports", ());
/// CMOS index of the century byte, or 0 if the machine has none.
static CENTURY_REGISTER: AtomicU8 = AtomicU8::new(0);

/// Why the clock could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RtcError {
    /// The clock never produced two identical consecutive readings.
    Unstable,
    /// The registers hold values that are not a date.
    InvalidDate,
}

impl fmt::Display for RtcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RtcError::Unstable => "clock did not give a stable reading",
            RtcError::InvalidDate => "clock registers do not hold a valid date",
        })
    }
}

/// Reads a register of the clock. The caller holds [`CMOS_PORTS`].
fn get(index: u8) -> u8 {
    // SAFETY: standard CMOS index/data port pair. Bit 7 of the index port is
    // kept clear, which leaves non-maskable interrupts enabled.
    unsafe {
        outb(CMOS_INDEX, index & 0x7F);
        inb(CMOS_DATA)
    }
}

/// Writes one. The caller holds [`CMOS_PORTS`].
fn put(index: u8, value: u8) {
    // SAFETY: as above; the callers write to the registers of the clock only.
    unsafe {
        outb(CMOS_INDEX, index & 0x7F);
        outb(CMOS_DATA, value);
    }
}

fn read_register(index: u8) -> u8 {
    let _guard = CMOS_PORTS.lock();
    get(index)
}

fn read_raw(century_register: u8) -> Raw {
    // Do not read while the clock is rolling over to the next second.
    let mut spins = 0;
    while read_register(REG_STATUS_A) & STATUS_A_UPDATE_IN_PROGRESS != 0 && spins < 100_000 {
        spins += 1;
    }
    [
        read_register(REG_SECONDS),
        read_register(REG_MINUTES),
        read_register(REG_HOURS),
        read_register(REG_DAY),
        read_register(REG_MONTH),
        read_register(REG_YEAR),
        if century_register != 0 { read_register(century_register) } else { 0 },
    ]
}

/// Tells the driver where the century is kept and reads the clock for the
/// first time. `century_register` is the CMOS index of the century byte from
/// the ACPI FADT, or 0 if there is none.
pub fn init(century_register: u8) -> Result<DateTime, RtcError> {
    CENTURY_REGISTER.store(registers::century_register(century_register), Ordering::Relaxed);
    now()
}

/// Reads the current date and time.
pub fn now() -> Result<DateTime, RtcError> {
    read(CENTURY_REGISTER.load(Ordering::Relaxed))
}

fn read(century_register: u8) -> Result<DateTime, RtcError> {
    let mut raw = read_raw(century_register);
    let mut stable = false;
    for _ in 0..8 {
        let again = read_raw(century_register);
        if again == raw {
            stable = true;
            break;
        }
        raw = again;
    }
    if !stable {
        return Err(RtcError::Unstable);
    }

    decode(raw, read_register(REG_STATUS_B)).ok_or(RtcError::InvalidDate)
}

/// Sets the clock. `false`, and nothing done, if it cannot keep the year.
/// Whether there is a clock that keeps what it is told, [`now`] says
/// afterwards.
pub fn set(time: &DateTime) -> bool {
    let century_register = CENTURY_REGISTER.load(Ordering::Relaxed);
    // From the moment the clock is halted until it goes on, nobody reads it: a
    // reader takes the lock for each register, and one that has begun before
    // finds other numbers the second time and begins anew.
    let _guard = CMOS_PORTS.lock();
    let status_b = get(REG_STATUS_B);
    let Some([second, minute, hour, day, month, year, century]) = encode(time, status_b) else {
        return false;
    };
    put(REG_STATUS_B, status_b | STATUS_B_SET);
    put(REG_SECONDS, second);
    put(REG_MINUTES, minute);
    put(REG_HOURS, hour);
    put(REG_DAY, day);
    put(REG_MONTH, month);
    put(REG_YEAR, year);
    // What the board keeps there may be something else.
    if century_register != 0 && is_century(get(century_register), status_b) {
        put(century_register, century);
    }
    put(REG_STATUS_B, status_b & !STATUS_B_SET);
    true
}
