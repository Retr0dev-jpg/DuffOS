//! Timekeeping: the system tick, uptime and calibrated delays.
//!
//! The local APIC timer drives a periodic interrupt at [`TICK_HZ`]. Its input
//! frequency is not documented anywhere, so it is measured at boot against a
//! clock with a known frequency: the PIT, or the ACPI power management timer
//! on machines whose PIT does not respond, and where the system was held up
//! whenever the PIT was asked. The same measurement gives the
//! frequency of the CPU's time-stamp counter, which is used for short delays
//! and timeouts that must work with interrupts masked.
//!
//! Every processor has a timer and a time-stamp counter. The timer of the first
//! one is the clock of the system; those of the others only end the turns of their
//! tasks. What it loses is made up for ([`duffos_kcore::ticks`]). The counters are
//! compared when the processors start, and [`stamp`] says the same on all of them.
//!
//! # While nobody works
//!
//! A processor that is interrupted a hundred times in a second never rests deeply. So the idle
//! task has the timer stop before it rests ([`rest_begins`]), and whatever ends the rest has it
//! tick again, before anything else is done ([`rest_ends`]). Nobody else ever sees a timer that
//! stands still.
//!
//! A further processor needs its timer for nothing while it has no task. That of the first one
//! is the clock. It is stopped only when no processor has a task and none is wanted, and is then
//! set to come once: when the first wait is over that has an end, and a second after the
//! last tick at the latest. Nobody waits for longer than before. Meanwhile [`ticks`] is
//! worked out from the time-stamp counter, which goes at the same speed all the time where this is
//! done at all ([`let_the_tick_stop`]).
//!
//! That speed was measured at the start, for a moment, and somebody may have held up the
//! system then. So it is measured once more, for some seconds, against a clock of the board
//! ([`measure_on`]). From then on the clock goes by the counter alone.
//!
//! Some have to be looked at with every tick: a device that does not interrupt, a key that is
//! held down and repeats. As long as there is one of them the clock ticks on
//! ([`who_wants_the_tick`]). A driver that wants to look at something now and then only waits
//! for that time, like any task.

use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use duffos_kcore::acpi::{AddressSpace, Fadt, GenericAddress};
use duffos_kcore::deadline::{self, Span};
use duffos_kcore::ticks::{self as counting, Counted, Long, Look, Ticks};

use crate::acpi::{self, registers};
use crate::arch::cpu::IrqGuard;
use crate::arch::interrupts::{self, InterruptFrame, TIMER_VECTOR};
use crate::arch::{apic, cpu, idle, percpu, pit};
use crate::arch::percpu::PerCpu;
use crate::drivers::usb;
use crate::klog::{log_info, log_warn};
use crate::mm::tlb;
use crate::sync::SpinLock;
use crate::{net, proof, random, task};

/// Frequency of the system tick.
pub const TICK_HZ: u64 = 100;
/// Milliseconds per tick.
pub const MS_PER_TICK: u64 = 1000 / TICK_HZ;

/// Length of one calibration measurement.
const CALIBRATION_MS: u64 = 50;
/// It is measured until the result is sure, but not more often than this.
const MOST_MEASUREMENTS: u32 = 5;
/// Frequency of the ACPI power management timer, and how much of what it shows is looked at. It
/// may have eight bits more and says so in the tables, but not every board that says so has them.
/// This is enough for somebody who looks every second.
const PM_TIMER_HZ: u64 = 3_579_545;
const PM_TIMER_BITS: u32 = 0x00FF_FFFF;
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
/// Steps of the time-stamp counter in a tick: the clock goes by them.
static TICK_STEPS: AtomicU64 = AtomicU64::new(0);

/// The speed of the counter is being measured over a longer time.
static LONG: SpinLock<Option<Long>> = SpinLock::new("long-measurement", None);
/// The tick for the next look for that. One that never comes if there is nothing to look at.
static LOOK_AT: AtomicU64 = AtomicU64::new(u64::MAX);
/// The clocks are looked at so many times at once, and the look with the least doubt counts.
const LOOKS: usize = 3;

/// How many ticks the clock can be without its timer, since the last one that it had.
const MOST_WITHOUT: u64 = TICK_HZ;
/// Stopping the timer is not worth it for fewer than this.
const LEAST_WITHOUT: u64 = 2;
/// Nor if the next rest is expected to be shorter than this, in microseconds.
const WORTH_IT_US: u32 = (MS_PER_TICK * 1000 / 2) as u32;

/// The timers may stop while nobody works.
static CAN_STOP: AtomicBool = AtomicBool::new(false);
/// What the time-stamp counter said when the tick with the number zero began, as long as the
/// timer of the clock is stopped. Zero while it ticks.
static ZERO_BEGAN: AtomicU64 = AtomicU64::new(0);
/// The tick for which it comes then.
static COMES_FOR: AtomicU64 = AtomicU64::new(0);
/// It has been set to come once, for the next tick, and ticks from there on.
static COMES_ONCE: AtomicBool = AtomicBool::new(false);
/// The last tick with which the timer has come.
static LAST: AtomicU64 = AtomicU64::new(0);
/// How often the timers of all processors have interrupted.
static INTERRUPTS: AtomicU64 = AtomicU64::new(0);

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
    let read = || registers::read32(&register).map(|value| value & PM_TIMER_BITS);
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
        elapsed += (now.wrapping_sub(last) & PM_TIMER_BITS) as u64;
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
            apic_timer_hz: scale(self.tsc.of_another(self.apic_ticks)),
            tsc_hz: scale(self.tsc.steps),
        };
        let plausible = calibration.tsc_hz >= MIN_TSC_HZ
            && calibration.apic_timer_hz >= TICK_HZ * 1000
            && calibration.apic_timer_hz / TICK_HZ <= u32::MAX as u64;
        plausible.then_some(calibration)
    }
}

/// Measures with one reference clock until the result is sure. If none is, the one with the
/// least doubt counts. Returns as well what the time-stamp counter has counted.
fn measure_until_sure(measure: impl Fn() -> Option<Measurement>) -> Result<(Calibration, Counted), TimeError> {
    let mut best = measure().ok_or(TimeError::NoReferenceClock)?;
    for _ in 1..MOST_MEASUREMENTS {
        if best.tsc.is_sure() {
            break;
        }
        let again = measure().ok_or(TimeError::NoReferenceClock)?;
        if again.tsc.is_surer_than(&best.tsc) {
            best = again;
        }
    }
    Ok((best.evaluate().ok_or(TimeError::Implausible)?, best.tsc))
}

/// Measures the local APIC timer and the TSC. The local APIC must be enabled
/// and interrupts must be masked.
pub fn calibrate(fadt: Option<&Fadt>) -> Result<Calibration, TimeError> {
    let with_pit = match measure_until_sure(measure_with_pit) {
        Ok((calibration, counted)) if counted.is_sure() => return Ok(calibration),
        with_pit => with_pit,
    };
    let with_pm_timer = measure_until_sure(|| fadt.and_then(measure_with_pm_timer));
    match (with_pit, with_pm_timer) {
        // The PIT only says that the time is over, and not since when. On a computer with much else
        // to do a virtual machine is seldom there at that moment. The other one says how late it is.
        (Ok((_, pit)), Ok((calibration, counted))) if counted.is_surer_than(&pit) => Ok(calibration),
        (Ok((calibration, _)), _) => Ok(calibration),
        (Err(_), Ok((calibration, _))) => Ok(Calibration { rejected: Some("PIT"), ..calibration }),
        (Err(error), Err(TimeError::NoReferenceClock)) => Err(error),
        (Err(_), Err(error)) => Err(error),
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
    INTERRUPTS.fetch_add(1, Ordering::Relaxed);
    proof::end_failed_trial();
    if percpu::index() != 0 {
        // The time of the running task is up. The clock, and everything that
        // goes by it, is the affair of the first processor.
        task::on_slice_over();
        return;
    }
    if COMES_ONCE.swap(false, Ordering::Relaxed) {
        start_on_this_cpu();
    }
    let (passed, anew) = COUNT.lock().as_mut().map_or((1, None), |count| {
        let passed = count.interrupt(stamp());
        (passed, count.is_beside().then(|| count.to_next()))
    });
    if let Some(to_next) = anew {
        COMES_ONCE.store(true, Ordering::Relaxed);
        apic::timer_start_once(counts_of(to_next));
    }
    let now = TICKS.fetch_add(passed, Ordering::Relaxed) + passed;
    LAST.store(now, Ordering::Relaxed);
    if now >= LOOK_AT.load(Ordering::Relaxed) {
        measure_on(now);
    }
    random::stir(random::Event::Tick);
    // USB keys that are held down repeat, and controllers that cannot
    // interrupt are looked at. That comes first, because the scheduler may
    // leave this handler for another task.
    usb::on_tick();
    // Nor can every network adapter: one byte of memory says whether a frame
    // has come.
    net::on_tick();
    crate::mm::keeper::on_tick(now);
    crate::mm::swap::on_tick(now);
    task::on_tick(now);
}

/// From now on the timers can stop while nobody works. Returns why they cannot, if so.
pub fn let_the_tick_stop() -> Result<(), &'static str> {
    if !idle::abilities().counter_goes_on {
        return Err("the time-stamp counter does not always go at one speed");
    }
    CAN_STOP.store(true, Ordering::Relaxed);
    if let Some(first) = look_at_both() {
        *LONG.lock() = Some(Long::new(PM_TIMER_HZ, PM_TIMER_BITS, first));
        LOOK_AT.store(ticks() + TICK_HZ, Ordering::Release);
    }
    who_wants_the_tick().map_or(Ok(()), Err)
}

/// The timer of the power management. Only if it has a port, as on every PC: that can be read
/// at any time.
fn pm_timer() -> Option<&'static GenericAddress> {
    let fadt = acpi::get()?.fadt.as_ref()?;
    fadt.pm_timer.as_ref().filter(|register| register.space == AddressSpace::Io)
}

/// Looks at that timer and at the time-stamp counter.
fn look_at_both() -> Option<Look> {
    let register = pm_timer()?;
    let _irq = IrqGuard::new();
    let look = |_| {
        let before = stamp();
        let other = registers::read32(register)? & PM_TIMER_BITS;
        Some(Look { before, other, after: stamp() })
    };
    (0..LOOKS).filter_map(look).min_by_key(Look::doubt)
}

/// One look more for the speed of the counter, at the tick `now`. Once that is known the clock
/// goes by it.
fn measure_on(now: u64) {
    LOOK_AT.store(now + TICK_HZ, Ordering::Relaxed);
    let at_first = tsc_hz();
    let Some(look) = look_at_both() else { return };
    let Some(hz) = LONG.lock().as_mut().and_then(|long| long.look(look, at_first)) else { return };
    LOOK_AT.store(u64::MAX, Ordering::Relaxed);
    // Nothing explains so much: one of the clocks is not what it should be.
    if hz.abs_diff(at_first) > at_first / 10 {
        log_warn!(
            "Clock — by the ACPI PM timer the time-stamp counter makes {} MHz, and {} were measured at the start; it goes on as before",
            hz / 1_000_000,
            at_first / 1_000_000
        );
        *LONG.lock() = None;
        return;
    }
    let steps = hz / TICK_HZ;
    if let Some(count) = COUNT.lock().as_mut() {
        count.go_by(steps);
    }
    // The timer was measured in the same moment as the counter, and is as wrong. If it were left at
    // that, it would come late by so much for whoever waits.
    let steps_at_first = TICK_STEPS.swap(steps, Ordering::Release).max(1);
    let count = u64::from(TICK_COUNT.load(Ordering::Relaxed)) * steps / steps_at_first;
    TICK_COUNT.store(u32::try_from(count).unwrap_or(u32::MAX), Ordering::Release);
    if hz.abs_diff(at_first) > at_first / 1000 {
        log_info!(
            "Clock — the time-stamp counter makes {} MHz, and not {}, as was measured at the start",
            hz / 1_000_000,
            at_first / 1_000_000
        );
    }
}

/// How many steps the time-stamp counter makes in a second, if the clock goes by it alone.
pub fn exact_hz() -> Option<u64> {
    let is_known = LOOK_AT.load(Ordering::Relaxed) == u64::MAX && LONG.lock().is_some();
    is_known.then(|| TICK_STEPS.load(Ordering::Relaxed) * TICK_HZ)
}

/// Who has to be looked at with every tick now, and why, if there is somebody.
fn who_wants_the_tick() -> Option<&'static str> {
    if usb::wants_the_tick() {
        Some("USB has to be looked at")
    } else if net::wants_the_tick() {
        Some("the network adapter has to be looked at")
    } else if random::wants_the_tick() {
        Some("it is collected from for random numbers")
    } else {
        None
    }
}

/// So many steps of the time-stamp counter as counts of the timer: rather one too many, for
/// who comes too early has to come again.
fn counts_of(steps: u64) -> u32 {
    let in_a_tick = TICK_STEPS.load(Ordering::Relaxed).max(1);
    let counts = steps.saturating_mul(TICK_COUNT.load(Ordering::Relaxed).into()) / in_a_tick + 1;
    u32::try_from(counts).unwrap_or(u32::MAX)
}

/// This processor, whose record is `cpu`, has nothing to do and is about to rest. Stops its
/// timer, if nobody needs it and the rest is likely to be long enough. For the idle task,
/// with interrupts masked since it has looked for something to do.
pub fn rest_begins(cpu: &PerCpu) {
    if !CAN_STOP.load(Ordering::Relaxed) || cpu.forecast_us.load(Ordering::Relaxed) < WORTH_IT_US {
        return;
    }
    // Somebody has to notice when nothing moves on any more in the first start of a new version,
    // and that may be the only processor that still takes interrupts.
    if proof::is_watched() {
        return;
    }
    if percpu::index() != 0 {
        apic::timer_stop();
        cpu.timer_rests.store(true, Ordering::Relaxed);
        return;
    }
    // Nobody else can change this any more: who does not work begins to only because this
    // processor has been interrupted, and that ends the rest.
    let Some(quiet_until) = task::quiet_until() else { return };
    let counted = TICKS.load(Ordering::Relaxed);
    let until = quiet_until.min(LAST.load(Ordering::Relaxed) + MOST_WITHOUT);
    if until < counted + LEAST_WITHOUT || who_wants_the_tick().is_some() {
        return;
    }
    let (zero, due) = match COUNT.lock().as_ref() {
        Some(count) => (count.begin_of(0, counted), count.begin_of(until, counted)),
        None => return,
    };
    cpu.timer_rests.store(true, Ordering::Relaxed);
    COMES_FOR.store(until, Ordering::Relaxed);
    // One step more or less is nothing, and zero stands for a clock that ticks.
    ZERO_BEGAN.store(zero | 1, Ordering::Release);
    apic::timer_start_once(counts_of((due.wrapping_sub(stamp()) as i64).max(0) as u64));
}

/// The rest of this processor, whose record is `cpu`, is over: its timer ticks again, if it did
/// not, and the clock says what it would say if it always had. Interrupts must be masked.
pub fn rest_ends(cpu: &PerCpu) {
    if !cpu.timer_rests.swap(false, Ordering::Relaxed) {
        return;
    }
    if percpu::index() != 0 {
        start_on_this_cpu();
        return;
    }
    let counted = TICKS.load(Ordering::Relaxed);
    let most = COMES_FOR.load(Ordering::Relaxed).saturating_sub(counted);
    let (passed, to_next) = match COUNT.lock().as_mut() {
        Some(count) => (count.go_on(stamp(), most), count.to_next()),
        None => return,
    };
    TICKS.store(counted + passed, Ordering::Relaxed);
    ZERO_BEGAN.store(0, Ordering::Release);
    // The ticks begin at the moments at which they always would have.
    COMES_ONCE.store(true, Ordering::Relaxed);
    apic::timer_start_once(counts_of(to_next));
}

/// How often the timers of all processors have interrupted since the start.
pub fn interrupt_count() -> u64 {
    INTERRUPTS.load(Ordering::Relaxed)
}

/// Starts the periodic system tick. Interrupts are delivered once the caller
/// unmasks them.
pub fn start(calibration: &Calibration) {
    TSC_HZ.store(calibration.tsc_hz, Ordering::Release);
    TICK_COUNT.store((calibration.apic_timer_hz / TICK_HZ) as u32, Ordering::Release);
    TICK_STEPS.store(calibration.tsc_hz / TICK_HZ, Ordering::Release);
    *COUNT.lock() = Some(Ticks::new(calibration.tsc_hz / TICK_HZ, stamp()));
    interrupts::register_handler(TIMER_VECTOR, on_tick);
    start_on_this_cpu();
}

/// Starts the timer of this processor, which ends the turns of its tasks. The
/// timers of all processors run at the pace that was measured on the first one.
pub fn start_on_this_cpu() {
    apic::timer_start_periodic(TICK_COUNT.load(Ordering::Acquire));
}

/// In how many microseconds the timer of this processor, whose record is `cpu`, interrupts it
/// again. Interrupts must be masked.
pub fn next_interrupt_us(cpu: &PerCpu) -> u32 {
    if cpu.timer_rests.load(Ordering::Relaxed) && percpu::index() != 0 {
        return u32::MAX;
    }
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
    // What the timer has counted is put right before this one says that it ticks again.
    let zero = ZERO_BEGAN.load(Ordering::Acquire);
    let counted = TICKS.load(Ordering::Relaxed);
    if zero == 0 {
        return counted;
    }
    // The last one may have been counted a moment before it began.
    counted.max(counting::begun(stamp(), zero, TICK_STEPS.load(Ordering::Acquire)))
}

/// What the time-stamp counter says, in milliseconds, at the speed by which the clock goes.
/// `None` while that is being measured, for afterwards it is another one.
#[cfg(feature = "crash-test")]
pub fn counter_ms() -> Option<u64> {
    let steps = TICK_STEPS.load(Ordering::Acquire).max(1);
    let is_measured = LOOK_AT.load(Ordering::Relaxed) == u64::MAX;
    is_measured.then(|| (u128::from(stamp()) * u128::from(MS_PER_TICK) / u128::from(steps)) as u64)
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

/// For test builds: the timers go over from coming once to ticking far more often than they would.
#[cfg(feature = "crash-test")]
pub mod test_hooks {
    use super::*;

    /// How often the timer goes over each time, and the most counts after which it is to come once.
    const CHANGES: u32 = 64;
    const MOST_COUNTS: u32 = 8;

    /// Has the timer of this processor come once, almost at once, and tick again right behind that,
    /// many times over. If it ticks for a moment with the few counts that were meant for once,
    /// QEMU stands still as a whole within half a minute of this ([`apic::timer_start_periodic`]).
    /// Not on the first processor, whose timer is the clock. Interrupts must be masked.
    pub fn change_timer() {
        if percpu::index() == 0 {
            return;
        }
        for change in 0..CHANGES {
            apic::timer_start_once(1 + change % MOST_COUNTS);
            start_on_this_cpu();
        }
    }
}
