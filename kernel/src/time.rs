//! Timekeeping: the system tick, uptime and calibrated delays.
//!
//! The local APIC timer drives a periodic interrupt at [`TICK_HZ`]. Its input
//! frequency is not documented anywhere, so it is measured at boot against a
//! clock with a known frequency: the PIT, or the ACPI power management timer
//! on machines whose PIT does not respond. The same measurement gives the
//! frequency of the CPU's time-stamp counter, which is used for short delays
//! and timeouts that must work with interrupts masked.
//!
//! Every processor has a timer and a time-stamp counter. The timer of the first
//! one is the clock of the system; those of the others only end the turns of their
//! tasks. What it loses is made up for ([`duffos_kcore::ticks`]). The counters are
//! compared when the processors start, and [`stamp`] says the same on all of them.

use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use duffos_kcore::acpi::Fadt;
use duffos_kcore::deadline::{self, Span};
use duffos_kcore::ticks::{Counted, Ticks};

use crate::acpi::registers;
use crate::arch::cpu::IrqGuard;
use crate::arch::interrupts::{self, InterruptFrame, TIMER_VECTOR};
use crate::arch::{apic, cpu, percpu, pit};
use crate::mm::tlb;
use crate::sync::SpinLock;

/// Frequency of the system tick.
pub const TICK_HZ: u64 = 100;
/// Milliseconds per tick.
pub const MS_PER_TICK: u64 = 1000 / TICK_HZ;

/// Length of one calibration measurement.
const CALIBRATION_MS: u64 = 50;
/// It is measured until the result is sure, but not more often than this.
const MOST_MEASUREMENTS: u32 = 5;
/// Frequency of the ACPI power management timer.
const PM_TIMER_HZ: u64 = 3_579_545;
/// Upper bound on reference clock polls, so a dead reference cannot hang the
/// boot. Far above what 50 ms take on any machine or emulator.
const MAX_POLLS: u32 = 5_000_000;
/// The slowest time-stamp counter considered plausible.
const MIN_TSC_HZ: u64 = 100_000_000;

static TICKS: AtomicU64 = AtomicU64::new(0);
/// Says how many ticks go by with an interrupt. There once the timer runs.
static COUNT: SpinLock<Option<Ticks>> = SpinLock::new("ticks", None);
static TSC_HZ: AtomicU64 = AtomicU64::new(0);
/// What the timer of the local APIC counts down from in a tick.
static TICK_COUNT: AtomicU32 = AtomicU32::new(0);
/// The time-stamp counter of some processor is apart from that of the first one.
static COUNTERS_DIFFER: AtomicBool = AtomicBool::new(false);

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
    tsc: Counted,
    reference_ticks: u64,
    reference_hz: u64,
}

fn measure_with_pit() -> Option<Measurement> {
    let count = (pit::FREQUENCY_HZ * CALIBRATION_MS / 1000) as u16;
    let one_shot = pit::OneShot::prepare(count);
    let before = cpu::rdtsc();
    one_shot.start();
    apic::timer_start_measurement();
    let began = (before, cpu::rdtsc());
    let mut polls = 0;
    let mut last_look = began.1;
    loop {
        let now = cpu::rdtsc();
        if one_shot.expired() {
            break;
        }
        last_look = now;
        polls += 1;
        if polls > MAX_POLLS {
            apic::timer_stop();
            return None;
        }
    }
    let apic_ticks = apic::timer_elapsed() as u64;
    let tsc = Counted::between(began, (last_look, cpu::rdtsc()));
    apic::timer_stop();
    Some(Measurement {
        reference: "PIT",
        apic_ticks,
        tsc,
        reference_ticks: one_shot.count(),
        reference_hz: pit::FREQUENCY_HZ,
    })
}

fn measure_with_pm_timer(fadt: &Fadt) -> Option<Measurement> {
    let register = fadt.pm_timer?;
    let mask = if fadt.pm_timer_32bit { u32::MAX } else { 0x00FF_FFFF };
    let read = || registers::read32(&register).map(|value| value & mask);
    let target = PM_TIMER_HZ * CALIBRATION_MS / 1000;

    let before = cpu::rdtsc();
    let mut last = read()?;
    apic::timer_start_measurement();
    let began = (before, cpu::rdtsc());
    let mut elapsed = 0u64;
    let mut polls = 0;
    // This clock says how late it is, so only the last look itself can be held up.
    let mut look = began.1;
    while elapsed < target {
        look = cpu::rdtsc();
        let now = read()?;
        elapsed += (now.wrapping_sub(last) & mask) as u64;
        last = now;
        polls += 1;
        if polls > MAX_POLLS {
            apic::timer_stop();
            return None;
        }
    }
    let apic_ticks = apic::timer_elapsed() as u64;
    let tsc = Counted::between(began, (look, cpu::rdtsc()));
    apic::timer_stop();
    Some(Measurement {
        reference: "ACPI PM timer",
        apic_ticks,
        tsc,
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
            tsc_hz: scale(self.tsc.steps),
        };
        let plausible = calibration.tsc_hz >= MIN_TSC_HZ
            && calibration.apic_timer_hz >= TICK_HZ * 1000
            && calibration.apic_timer_hz / TICK_HZ <= u32::MAX as u64;
        plausible.then_some(calibration)
    }
}

/// Measures with one reference clock until the result is sure. If none is, the one with the
/// least doubt counts.
fn measure_until_sure(measure: impl Fn() -> Option<Measurement>) -> Result<Calibration, TimeError> {
    let mut best = measure().ok_or(TimeError::NoReferenceClock)?;
    for _ in 1..MOST_MEASUREMENTS {
        if best.tsc.is_sure() {
            break;
        }
        let again = measure().ok_or(TimeError::NoReferenceClock)?;
        if again.tsc.doubt < best.tsc.doubt {
            best = again;
        }
    }
    best.evaluate().ok_or(TimeError::Implausible)
}

/// Measures the local APIC timer and the TSC. The local APIC must be enabled
/// and interrupts must be masked.
pub fn calibrate(fadt: Option<&Fadt>) -> Result<Calibration, TimeError> {
    let with_pit = match measure_until_sure(measure_with_pit) {
        Ok(calibration) => return Ok(calibration),
        Err(error) => error,
    };
    match measure_until_sure(|| fadt.and_then(measure_with_pm_timer)) {
        Ok(calibration) => Ok(Calibration { rejected: Some("PIT"), ..calibration }),
        Err(TimeError::NoReferenceClock) => Err(with_pit),
        Err(error) => Err(error),
    }
}

/// What the time-stamp counter of the first processor says now, on whichever
/// processor this is asked. For everything that is measured from here to there:
/// a task can go on elsewhere in the middle of it.
///
/// On nearly every machine all counters say the same, and then this is what the
/// one of this processor says.
#[inline]
pub fn stamp() -> u64 {
    if !COUNTERS_DIFFER.load(Ordering::Relaxed) {
        return cpu::rdtsc();
    }
    let _irq = IrqGuard::new();
    cpu::rdtsc().wrapping_sub(percpu::this().counter_ahead.load(Ordering::Relaxed) as u64)
}

/// The time-stamp counter of the processor with the number `cpu` is ahead of that
/// of the first one by `ahead`, or behind it if that is negative. Said before the
/// processor runs anything.
pub fn correct_counter(cpu: usize, ahead: i64) {
    percpu::of(cpu).counter_ahead.store(ahead, Ordering::Relaxed);
    if ahead != 0 {
        COUNTERS_DIFFER.store(true, Ordering::Release);
    }
}

fn on_tick(_frame: &mut InterruptFrame) {
    crate::proof::end_failed_trial();
    if percpu::index() != 0 {
        // The time of the running task is up. The clock, and everything that
        // goes by it, is the affair of the first processor.
        crate::task::on_slice_over();
        return;
    }
    let passed = COUNT.lock().as_mut().map_or(1, |count| count.interrupt(stamp()));
    let now = TICKS.fetch_add(passed, Ordering::Relaxed) + passed;
    crate::random::stir(crate::random::Event::Tick);
    // USB keys that are held down repeat, and controllers that cannot
    // interrupt are looked at. That comes first, because the scheduler may
    // leave this handler for another task.
    crate::drivers::usb::on_tick();
    // Nor can every network adapter: one byte of memory says whether a frame
    // has come.
    crate::net::on_tick();
    crate::mm::keeper::on_tick(now);
    crate::mm::swap::on_tick(now);
    crate::task::on_tick(now);
}

/// Starts the periodic system tick. Interrupts are delivered once the caller
/// unmasks them.
pub fn start(calibration: &Calibration) {
    TSC_HZ.store(calibration.tsc_hz, Ordering::Release);
    TICK_COUNT.store((calibration.apic_timer_hz / TICK_HZ) as u32, Ordering::Release);
    *COUNT.lock() = Some(Ticks::new(calibration.tsc_hz / TICK_HZ, stamp()));
    interrupts::register_handler(TIMER_VECTOR, on_tick);
    start_on_this_cpu();
}

/// Starts the timer of this processor, which ends the turns of its tasks. The
/// timers of all processors run at the pace that was measured on the first one.
pub fn start_on_this_cpu() {
    apic::timer_start_periodic(TICK_COUNT.load(Ordering::Acquire));
}

/// In how many microseconds the timer of this processor interrupts it again. Interrupts must
/// be masked.
pub fn next_interrupt_us() -> u32 {
    let in_a_tick = u64::from(TICK_COUNT.load(Ordering::Relaxed)).max(1);
    let left = u64::from(apic::timer_left()) * (MS_PER_TICK * 1000) / in_a_tick;
    u32::try_from(left).unwrap_or(u32::MAX)
}

/// Stops the system tick (used during shutdown). The other processors must have
/// been halted before.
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

/// So many increments of it in microseconds.
pub fn microseconds(increments: u64) -> u64 {
    (increments as u128 * 1_000_000 / tsc_hz().max(1) as u128) as u64
}

/// Milliseconds since the timer was started, with tick resolution.
pub fn uptime_ms() -> u64 {
    ticks() * MS_PER_TICK
}

/// How many milliseconds so many ticks are, for a wait whose length a program has chosen. That
/// can be all but for ever, and rounded up to whole ticks it is more than a number can say.
pub fn ms_of(ticks: u64) -> u64 {
    ticks.saturating_mul(MS_PER_TICK)
}

/// How fast the time-stamp counter is. Before it was measured nothing is known of it;
/// a fast one is assumed, so that waits are too long rather than too short.
fn hz_or_a_fast_one() -> u64 {
    match TSC_HZ.load(Ordering::Acquire) {
        0 => 5_000_000_000,
        hz => hz,
    }
}

/// A point in the future, measured with the time-stamp counter. Works with
/// interrupts masked, which makes it suitable for hardware timeouts.
#[derive(Clone, Copy)]
pub struct Deadline(Span);

impl Deadline {
    /// A deadline `microseconds` from now.
    pub fn after_us(microseconds: u64) -> Self {
        Self(Span::new(stamp(), microseconds, hz_or_a_fast_one()))
    }

    /// A deadline `milliseconds` from now.
    pub fn after_ms(milliseconds: u64) -> Self {
        Self::after_us(milliseconds.saturating_mul(1000))
    }

    /// Whether the deadline has passed.
    pub fn expired(&self) -> bool {
        self.0.is_over(stamp())
    }
}

/// How long this processor waits for another one before it takes that one for lost.
/// Time in which the whole computer stood still is not counted (see
/// [`deadline::Patience`]).
pub struct Patience(deadline::Patience);

impl Patience {
    /// `milliseconds` from now on.
    pub fn of_ms(milliseconds: u64) -> Self {
        Self(deadline::Patience::new(stamp(), milliseconds.saturating_mul(1000), hz_or_a_fast_one()))
    }

    /// Whether it has come to its end. To be asked in every round of the wait.
    pub fn is_over(&mut self) -> bool {
        self.0.is_over(stamp())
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

/// The same for the path of a panic, which can come before the speed of the counter was
/// measured. It is taken for one of the fastest then: the wait gets too long, and is not
/// over at once.
pub fn delay_us_after_panic(microseconds: u64) {
    /// More than any processor counts in a second.
    const FASTEST_HZ: u64 = 6_000_000_000;
    let hz = match tsc_hz() {
        0 => FASTEST_HZ,
        hz => hz,
    };
    let span = Span::new(stamp(), microseconds, hz);
    while !span.is_over(stamp()) {
        cpu::pause();
    }
}

/// Waits until the timer has interrupted `count` times or `timeout_ms` has
/// passed, and returns how often it did. Proves that timer interrupts are being
/// delivered, so it deliberately does not halt the CPU. An interrupt that stands
/// for several ticks, because some were lost, is one all the same.
pub fn wait_for_interrupts(count: u64, timeout_ms: u64) -> u64 {
    let deadline = Deadline::after_ms(timeout_ms);
    let (mut seen, mut last) = (0, ticks());
    while seen < count && !deadline.expired() {
        cpu::pause();
        let now = ticks();
        if now != last {
            (seen, last) = (seen + 1, now);
        }
    }
    seen
}
