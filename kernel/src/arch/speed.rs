//! How fast this processor is to be, where it can be told.
//!
//! The words are worked out in [`duffos_kcore::speed`]. Here they are written, on each processor
//! for itself: each has these registers of its own, and a computer can have two kinds of
//! cores. Every register is touched only where `cpuid` says that there is one, and even so a
//! virtual machine may refuse it. A processor that does stays as the firmware has set it
//! up, and nobody is offered the choice.

use core::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use duffos_kcore::settings::Pace;
use duffos_kcore::speed::{ENERGY_BIAS, HWP_CAPABILITIES, HWP_INTERRUPT, HWP_REQUEST, Hwp, PM_ENABLE};

use super::{cpu, percpu, smp};

/// The pace that all processors have been given, as its place in [`Pace::ALL`] plus one. Zero
/// as long as nobody has given them one.
static GIVEN: AtomicU8 = AtomicU8::new(0);
/// The processors that go by it, a bit for each.
static FOLLOW: AtomicU64 = AtomicU64::new(0);

fn given() -> Option<Pace> {
    Pace::ALL.get(usize::from(GIVEN.load(Ordering::Acquire)).checked_sub(1)?).copied()
}

/// Gives all processors this pace, and those that are started later as well. Returns how many
/// go by it now. Interrupts must be enabled, and no spin lock may be held.
pub fn give(pace: Pace) -> usize {
    let place = Pace::ALL.iter().position(|&other| other == pace).unwrap_or(0);
    GIVEN.store(place as u8 + 1, Ordering::Release);
    smp::on_each(join);
    FOLLOW.load(Ordering::Relaxed).count_ones() as usize
}

/// Has this processor go by the pace that was given, if there was one. Interrupts must be
/// masked.
pub fn join() {
    let Some(pace) = given() else { return };
    let own = 1 << percpu::index();
    if follow(pace) {
        FOLLOW.fetch_or(own, Ordering::Relaxed);
    } else {
        FOLLOW.fetch_and(!own, Ordering::Relaxed);
    }
}

/// Tells this processor. Returns whether it takes it.
fn follow(pace: Pace) -> bool {
    #[cfg(feature = "crash-test")]
    if test_hooks::is_pretended() {
        return true;
    }
    let Some(hwp) = Hwp::of(|leaf, part| cpu::cpuid(leaf, part).into()) else { return false };
    // SAFETY: the processor says that it has these registers, and they change how fast it works
    // and nothing else. It is told first not to interrupt about it, which nobody listens to.
    let write = |register, value| unsafe { cpu::try_wrmsr(register, value) };
    if hwp.interrupts && !write(HWP_INTERRUPT, 0) {
        return false;
    }
    // What it can do it says only once it has been switched on.
    if !write(PM_ENABLE, 1) {
        return false;
    }
    let request = cpu::try_rdmsr(HWP_CAPABILITIES).and_then(|capabilities| hwp.request(capabilities, pace));
    let Some(request) = request else { return false };
    let is_taken = write(HWP_REQUEST, request);
    // The fields for the speeds are taken all the same if there is nothing to say what matters.
    is_taken && hwp.bias(pace).is_none_or(|bias| write(ENERGY_BIAS, bias))
}

/// For test builds: no emulator has a processor that chooses its speed.
#[cfg(feature = "crash-test")]
pub mod test_hooks {
    use core::sync::atomic::{AtomicBool, Ordering};

    static IS_PRETENDED: AtomicBool = AtomicBool::new(false);

    /// From now on all processors take every pace, and nothing is done about it.
    pub fn pretend() {
        IS_PRETENDED.store(true, Ordering::Relaxed);
    }

    pub(super) fn is_pretended() -> bool {
        IS_PRETENDED.load(Ordering::Relaxed)
    }
}
