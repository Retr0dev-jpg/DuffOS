//! CMOS real-time clock: the wall-clock date and time.
//!
//! DuffOS uses the clock for one thing only: time stamps on files it creates
//! or changes. The clock is read on demand; no interrupt is used.

use core::fmt;
use core::sync::atomic::{AtomicU8, Ordering};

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
const STATUS_B_24_HOUR: u8 = 1 << 1;
const STATUS_B_BINARY: u8 = 1 << 2;
const HOURS_PM: u8 = 1 << 7;

/// Serializes the index/data port pair.
static CMOS_PORTS: SpinLock<()> = SpinLock::new("cmos-ports", ());
/// CMOS index of the century byte, or 0 if the machine has none.
static CENTURY_REGISTER: AtomicU8 = AtomicU8::new(0);

/// A calendar date and time of day, as kept by the hardware clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl fmt::Display for DateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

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

fn read_register(index: u8) -> u8 {
    let _guard = CMOS_PORTS.lock();
    // SAFETY: standard CMOS index/data port pair. Bit 7 of the index port is
    // kept clear, which leaves non-maskable interrupts enabled.
    unsafe {
        outb(CMOS_INDEX, index & 0x7F);
        inb(CMOS_DATA)
    }
}

/// Raw register contents: seconds, minutes, hours, day, month, year, century.
type Raw = [u8; 7];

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

fn from_bcd(value: u8) -> u8 {
    (value >> 4) * 10 + (value & 0x0F)
}

/// Tells the driver where the century is kept and reads the clock for the
/// first time. `century_register` is the CMOS index of the century byte from
/// the ACPI FADT, or 0 if there is none.
pub fn init(century_register: u8) -> Result<DateTime, RtcError> {
    CENTURY_REGISTER.store(century_register, Ordering::Relaxed);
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

    let status_b = read_register(REG_STATUS_B);
    let binary = status_b & STATUS_B_BINARY != 0;
    let decode = |value: u8| if binary { value } else { from_bcd(value) };

    let [second, minute, raw_hour, day, month, year, century] = raw;
    let pm = raw_hour & HOURS_PM != 0;
    let mut hour = decode(raw_hour & !HOURS_PM);
    if status_b & STATUS_B_24_HOUR == 0 {
        // 12-hour mode: 12 AM is midnight, 12 PM is noon.
        hour = hour % 12 + if pm { 12 } else { 0 };
    }
    let century = decode(century);
    let year = decode(year) as u16 + if (19..=29).contains(&century) { century as u16 * 100 } else { 2000 };

    let time = DateTime {
        year,
        month: decode(month),
        day: decode(day),
        hour,
        minute: decode(minute),
        // A leap second would not fit into a FAT time stamp anyway.
        second: decode(second).min(59),
    };
    let valid = (1..=12).contains(&time.month) && (1..=31).contains(&time.day) && time.hour < 24 && time.minute < 60;
    if valid { Ok(time) } else { Err(RtcError::InvalidDate) }
}
