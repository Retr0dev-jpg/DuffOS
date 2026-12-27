//! How this processor rests while it has nothing to do.
//!
//! What a rest can look like, and which one is worth it, is told and decided in
//! [`duffos_kcore::idle`]. Until the firmware has been asked ([`offer`]), and for good
//! where it knows nothing better or the processor cannot do it, a processor is halted as
//! any processor can be.
//!
//! The idle task of a processor calls [`rest`] when it has found nothing to do. The interrupt
//! that ends the rest says so first thing ([`end_of_rest`]): what it brings may be a task that
//! runs for a while, and that is no rest any more. How long the rests are is what the choice
//! goes by the next time.

use core::arch::asm;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_kcore::idle::{self, Abilities, DEPTHS, Enter, MOST, Rest, Rests};

use super::percpu::{self, PerCpu};
use super::{cpu, smp, speculation};
use crate::time;

/// The ways to rest that the firmware offers, as numbers that are read and written in one go. The
/// idle tasks read them without a lock, while somebody may be writing other ones: each number
/// is good by itself.
static OFFERED: [AtomicU64; MOST] = [const { AtomicU64::new(0) }; MOST];

/// What this processor says about its ways to rest.
pub fn abilities() -> Abilities {
    Abilities::of(|leaf, part| cpu::cpuid(leaf, part).into())
}

/// Offers these ways to rest to all processors. Each takes those that it can. Interrupts
/// must be enabled, and no spin lock may be held.
pub fn offer(rests: &Rests) {
    // Nobody rests in a new way that he has not looked at.
    smp::on_each(|| percpu::this().rests.store(0, Ordering::Relaxed));
    for (place, bits) in OFFERED.iter().zip(rests.to_bits()) {
        place.store(bits, Ordering::Relaxed);
    }
    smp::on_each(join);
}

/// Has this processor look which of the ways it can rest in. Interrupts must be masked.
pub fn join() {
    let abilities = abilities();
    let can = offered().filter(|(_, rest)| abilities.can(rest)).fold(0, |can, (place, _)| can | 1 << place);
    percpu::this().rests.store(can, Ordering::Release);
}

/// The ways there are, each with its place.
fn offered() -> impl Iterator<Item = (usize, Rest)> {
    OFFERED.iter().enumerate().filter_map(|(place, bits)| Some((place, Rest::from_bits(bits.load(Ordering::Relaxed))?)))
}

/// Those of them that are in the set `can`, a bit for each place.
fn usable(can: u8) -> impl Iterator<Item = Rest> {
    offered().filter(move |(place, _)| can & 1 << place != 0).map(|(_, rest)| rest)
}

/// The best way for this processor to rest now. Most have only one, and nothing is worked out.
fn choose(cpu: &PerCpu) -> Rest {
    let can = cpu.rests.load(Ordering::Acquire);
    let mut ways = usable(can);
    let chosen = if can.count_ones() > 1 {
        let expected = cpu.forecast_us.load(Ordering::Relaxed).min(time::next_interrupt_us(cpu));
        idle::choose(ways, expected)
    } else {
        ways.next()
    };
    chosen.unwrap_or(Rest::HALT)
}

/// Has this processor rest until the next interrupt. For its idle task, which has masked
/// interrupts and has looked for something to do since. They are enabled on return.
///
/// # Safety
///
/// The same as for [`cpu::enable_interrupts`].
pub unsafe fn rest(cpu: &PerCpu) {
    time::rest_begins(cpu);
    let Rest { enter, depth, .. } = choose(cpu);
    cpu.rests_in.store(depth, Ordering::Relaxed);
    // Zero stands for a processor that works.
    cpu.rests_since.store(time::stamp().max(1), Ordering::Relaxed);
    // SAFETY: guaranteed by the caller; and `mwait` with its number is only chosen where the
    // processor says that it has both ([`join`]).
    unsafe { wait_in(enter, cpu) };
}

/// Sends the processor to rest, and lets interrupts in.
///
/// No wake-up can be lost. Whoever has something for this processor writes that into its record
/// and sends an interrupt then ([`smp::have_it_look`]), and a device only sends one. The caller
/// has masked interrupts before it looked at the record. So there are two cases: what was
/// written before that has been seen, and nobody comes here; or the interrupt is still to come, or
/// waits. The processor takes none between `sti` and the instruction behind it. One that waits,
/// or comes at that moment, therefore finds the processor resting and ends that at once, and
/// never slips in between the two. This is the same for `hlt` and for `mwait`.
///
/// That a write to the record ends the rest as well, which is what `monitor` is for, is not
/// relied on: there are processors on which it does not. But without it `mwait` does nothing.
/// The look at the record behind `monitor` only saves a way into the rest and back.
///
/// `mwait` could also be told to end with an interrupt that is masked, and leave it waiting.
/// Not every processor can do that, and an emulator says that it can and then refuses.
///
/// # Safety
///
/// Interrupts are masked, and it is fine for the handler of any of them to run now: the
/// interrupt tables are in place, and the caller holds no lock. The processor has the
/// instruction and the state that `enter` names, and its timer goes on in it.
unsafe fn wait_in(enter: Enter, cpu: &PerCpu) {
    match enter {
        Enter::Halt => {
            speculation::before_halt(cpu);
            // SAFETY: guaranteed by the caller.
            unsafe { cpu::wait_for_interrupt() };
        }
        Enter::Mwait(number) => {
            // SAFETY: the processor has the instruction, which reads the record.
            unsafe { asm!("monitor", in("rax") cpu.reschedule.as_ptr(), in("ecx") 0, in("edx") 0, options(nostack, preserves_flags)) };
            if cpu.reschedule.load(Ordering::SeqCst) {
                // SAFETY: guaranteed by the caller.
                unsafe { cpu::enable_interrupts() };
                return;
            }
            speculation::before_halt(cpu);
            // SAFETY: guaranteed by the caller; `mwait` only pauses execution. The handler of
            // the interrupt that ends it may change memory, hence no `nomem`.
            unsafe { asm!("sti", "mwait", in("eax") number, in("ecx") 0, options(nostack)) };
        }
    }
}

/// This processor works again, if it did not. For the beginning of every interrupt, and for the
/// idle task, which a rest can come back to without one. Interrupts must be masked.
#[inline]
pub fn end_of_rest() {
    let cpu = percpu::this();
    if cpu.rests_since.load(Ordering::Relaxed) != 0 {
        has_rested(cpu);
        time::rest_ends(cpu);
    }
}

fn has_rested(cpu: &PerCpu) {
    let since = cpu.rests_since.swap(0, Ordering::Relaxed);
    let rested = time::stamp().saturating_sub(since);
    cpu.rested[usize::from(cpu.rests_in.load(Ordering::Relaxed)) % DEPTHS].fetch_add(rested, Ordering::Relaxed);
    let rested_us = u32::try_from(time::microseconds(rested)).unwrap_or(u32::MAX);
    let before = cpu.forecast_us.load(Ordering::Relaxed);
    cpu.forecast_us.store(idle::forecast(before, rested_us), Ordering::Relaxed);
}

/// The ways to rest that the first processor uses.
pub fn used() -> impl Iterator<Item = Rest> {
    let mut ways = usable(percpu::of(0).rests.load(Ordering::Relaxed)).peekable();
    let only_halts = ways.peek().is_none().then_some(Rest::HALT);
    only_halts.into_iter().chain(ways)
}

/// How long all processors together have rested, in milliseconds, for each depth that they use
/// or have used.
pub fn rested() -> impl Iterator<Item = (usize, u64)> {
    let in_use = used().fold(0u8, |depths, rest| depths | 1 << (usize::from(rest.depth) % DEPTHS));
    let hz_per_ms = (time::tsc_hz() / 1000).max(1);
    (0..DEPTHS).filter_map(move |depth| {
        let steps: u64 = (0..percpu::MAX_CPUS).map(|number| percpu::of(number).rested[depth].load(Ordering::Relaxed)).sum();
        (steps != 0 || in_use & 1 << depth != 0).then_some((depth, steps / hz_per_ms))
    })
}
