//! Timekeeping: the system tick, uptime and calibrated delays.
//!
//! The local APIC timer drives a periodic interrupt at [`TICK_HZ`]. Its input
//! frequency is not documented anywhere, so it is measured at boot against a
//! clock with a known frequency: the PIT, or the ACPI power management timer
//! on machines whose PIT does not respond. The same measurement gives the
//! frequency of the CPU's time-stamp counter, which is used for short delays
//! and timeouts that must work with interrupts masked.

use core::fmt;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_kcore::acpi::Fadt;
use duffos_kcore::deadline::Span;

use crate::acpi::registers;
use crate::arch::interrupts::{self, InterruptFrame, TIMER_VECTOR};
use crate::arch::{apic, cpu, pit};
use crate::mm::tlb;

/// Frequency of the system tick.
pub const TICK_HZ: u64 = 100;
/// Milliseconds per tick.
pub const MS_PER_TICK: u64 = 1000 / TICK_HZ;

/// Length of the calibration measurement.
const CALIBRATION_MS: u64 = 50;
/// Frequency of the ACPI power management timer.
const PM_TIMER_HZ: u64 = 3_579_545;
/// Upper bound on reference clock polls, so a dead reference cannot hang the
/// boot. Far above what 50 ms take on any machine or emulator.
const MAX_POLLS: u32 = 5_000_000;
/// The slowest time-stamp counter considered plausible.
const MIN_TSC_HZ: u64 = 100_000_000;

static TICKS: AtomicU64 = AtomicU64::new(0);
static TSC_HZ: AtomicU64 = AtomicU64::new(0);

/// Result of the timer calibration.
#[derive(Debug, Clone, Copy)]
pub struct Calibration {
    /// Name of the reference clock that was used.
    pub reference: &'static str,
    /// Name of the reference clock that was tried before it and gave no
    /// usable measurement, if there was one.
    pub rejected: Option<&'static str>,
    /// Local APIC timer counts per second (with the divider in effect).
    pub apic_timer_hz: u64,
    /// Time-stamp counter increments per second.
    pub tsc_hz: u64,
}

/// Why the timers could not be calibrated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeError {
    /// Neither the PIT nor the ACPI PM timer produced a usable measurement.
    NoReferenceClock,
    /// The measurement succeeded but the result makes no sense.
    Implausible,
}

impl fmt::Display for TimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            TimeError::NoReferenceClock => "neither the PIT nor the ACPI PM timer responds",
            TimeError::Implausible => "measured frequencies are implausible",
        })
    }
}

/// Raw counts taken over one reference interval.
struct Measurement {
    reference: &'static str,
    apic_ticks: u64,
    tsc_ticks: u64,
    reference_ticks: u64,
    reference_hz: u64,
}

fn measure_with_pit() -> Option<Measurement> {
    let count = (pit::FREQUENCY_HZ * CALIBRATION_MS / 1000) as u16;
    let one_shot = pit::OneShot::prepare(count);
    one_shot.start();
    apic::timer_start_measurement();
    let tsc_start = cpu::rdtsc();
    let mut polls = 0;
    while !one_shot.expired() {
        polls += 1;
        if polls > MAX_POLLS {
            apic::timer_stop();
            return None;
        }
    }
    let tsc_ticks = cpu::rdtsc().wrapping_sub(tsc_start);
    let apic_ticks = apic::timer_elapsed() as u64;
    apic::timer_stop();
    Some(Measurement {
        reference: "PIT",
        apic_ticks,
        tsc_ticks,
        reference_ticks: one_shot.count(),
        reference_hz: pit::FREQUENCY_HZ,
    })
}

fn measure_with_pm_timer(fadt: &Fadt) -> Option<Measurement> {
    let register = fadt.pm_timer?;
    let mask = if fadt.pm_timer_32bit { u32::MAX } else { 0x00FF_FFFF };
    let read = || registers::read32(&register).map(|value| value & mask);
    let target = PM_TIMER_HZ * CALIBRATION_MS / 1000;

    let mut last = read()?;
    apic::timer_start_measurement();
    let tsc_start = cpu::rdtsc();
    let mut elapsed = 0u64;
    let mut polls = 0;
    while elapsed < target {
        let now = read()?;
        elapsed += (now.wrapping_sub(last) & mask) as u64;
        last = now;
        polls += 1;
        if polls > MAX_POLLS {
            apic::timer_stop();
            return None;
        }
    }
    let tsc_ticks = cpu::rdtsc().wrapping_sub(tsc_start);
    let apic_ticks = apic::timer_elapsed() as u64;
    apic::timer_stop();
    Some(Measurement {
        reference: "ACPI PM timer",
        apic_ticks,
        tsc_ticks,
        reference_ticks: elapsed,
        reference_hz: PM_TIMER_HZ,
    })
}

impl Measurement {
    /// Converts the raw counts to frequencies, rejecting nonsense such as a
    /// reference clock that "expired" instantly.
    fn evaluate(&self) -> Option<Calibration> {
        let scale = |ticks: u64| (ticks as u128 * self.reference_hz as u128 / self.reference_ticks.max(1) as u128) as u64;
        let calibration = Calibration {
            reference: self.reference,
            rejected: None,
            apic_timer_hz: scale(self.apic_ticks),
            tsc_hz: scale(self.tsc_ticks),
        };
        let plausible = calibration.tsc_hz >= MIN_TSC_HZ
            && calibration.apic_timer_hz >= TICK_HZ * 1000
            && calibration.apic_timer_hz / TICK_HZ <= u32::MAX as u64;
        plausible.then_some(calibration)
    }
}

/// Measures the local APIC timer and the TSC. The local APIC must be enabled
/// and interrupts must be masked.
pub fn calibrate(fadt: Option<&Fadt>) -> Result<Calibration, TimeError> {
    let mut measured = false;
    if let Some(measurement) = measure_with_pit() {
        measured = true;
        if let Some(calibration) = measurement.evaluate() {
            return Ok(calibration);
        }
    }
    if let Some(measurement) = fadt.and_then(measure_with_pm_timer) {
        measured = true;
        if let Some(calibration) = measurement.evaluate() {
            return Ok(Calibration { rejected: Some("PIT"), ..calibration });
        }
    }
    Err(if measured { TimeError::Implausible } else { TimeError::NoReferenceClock })
}

fn on_tick(_frame: &mut InterruptFrame) {
    let now = TICKS.fetch_add(1, Ordering::Relaxed) + 1;
    crate::random::stir(crate::random::Event::Tick);
    // The USB controllers are not asked to interrupt; they are looked at
    // here. That comes first, because the scheduler may leave this handler
    // for another task.
    crate::drivers::usb::on_tick();
    // Nor can every network adapter: one byte of memory says whether a frame
    // has come.
    crate::net::on_tick();
    crate::task::on_tick(now);
}

/// Starts the periodic system tick. Interrupts are delivered once the caller
/// unmasks them.
pub fn start(calibration: &Calibration) {
    TSC_HZ.store(calibration.tsc_hz, Ordering::Release);
    interrupts::register_handler(TIMER_VECTOR, on_tick);
    apic::timer_start_periodic((calibration.apic_timer_hz / TICK_HZ) as u32);
}

/// Stops the system tick (used during shutdown).
pub fn stop() {
    apic::timer_stop();
    interrupts::unregister_handler(TIMER_VECTOR);
}

/// Ticks since the timer was started.
pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}

/// Increments of the time-stamp counter in a second, as measured at boot.
pub fn tsc_hz() -> u64 {
    TSC_HZ.load(Ordering::Acquire)
}

/// Milliseconds since the timer was started, with tick resolution.
pub fn uptime_ms() -> u64 {
    ticks() * MS_PER_TICK
}

/// A point in the future, measured with the time-stamp counter. Works with
/// interrupts masked, which makes it suitable for hardware timeouts.
#[derive(Clone, Copy)]
pub struct Deadline(Span);

impl Deadline {
    /// A deadline `microseconds` from now.
    pub fn after_us(microseconds: u64) -> Self {
        // Before calibration nothing is known about the TSC; assume a fast
        // one so that waits are too long rather than too short.
        let hz = match TSC_HZ.load(Ordering::Acquire) {
            0 => 5_000_000_000,
            hz => hz,
        };
        Self(Span::new(cpu::rdtsc(), microseconds, hz))
    }

    /// A deadline `milliseconds` from now.
    pub fn after_ms(milliseconds: u64) -> Self {
        Self::after_us(milliseconds.saturating_mul(1000))
    }

    /// Whether the deadline has passed.
    pub fn expired(&self) -> bool {
        self.0.is_over(cpu::rdtsc())
    }
}

/// Busy-waits for at least `microseconds`.
pub fn delay_us(microseconds: u64) {
    let deadline = Deadline::after_us(microseconds);
    while !deadline.expired() {
        if !cpu::interrupts_enabled() {
            tlb::serve();
        }
        cpu::pause();
    }
}

/// Waits until `count` more ticks have been counted or `timeout_ms` has
/// passed, and returns the number of ticks seen. Proves that timer interrupts
/// are being delivered, so it deliberately does not halt the CPU.
pub fn wait_for_ticks(count: u64, timeout_ms: u64) -> u64 {
    let start = ticks();
    let deadline = Deadline::after_ms(timeout_ms);
    while ticks() - start < count && !deadline.expired() {
        cpu::pause();
    }
    ticks() - start
}
