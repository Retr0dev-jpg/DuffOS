//! What the processors do to save power: how deep they rest while there is nothing to do, and
//! what matters more to them while there is.
//!
//! How they rest the firmware knows, and it is asked once, at the end of the start
//! ([`start`]), and again when it says that something else holds now ([`rests_have_changed`]):
//! many laptops allow the deepest rest only while they run from their battery.
//!
//! How fast they are to be the user says (`system/power/processor`), where the processors can
//! be told at all. With a battery that is nearly empty, and where it gets hot, they save power
//! whatever he has said, for as long as that holds. The task `kernel` looks after that
//! ([`look`]), and is woken when one of these has changed.
//!
//! And while nobody works at all, the clock does not tick ([`crate::time`]).
//!
//! In safe mode, and where the programs in the tables are not to be run, all of it is left as
//! the firmware has set it up: somebody is looking for what is wrong.

use alloc::format;
use alloc::string::String;
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use duffos_kcore::idle::{Enter, Rest};
use duffos_kcore::settings::Pace;
use duffos_kcore::speed::{self as rules, Why};

use crate::acpi::{self, processors};
use crate::arch::{idle, speed};
use crate::klog::{log_info, log_ok, log_warn};
use crate::settings;
use crate::sync::Mutex;
use crate::task::{self, TaskId};
use crate::time;

/// Below so many per cent a battery that nobody charges is to last for as long as it can.
const LOW_PERCENT: u8 = 20;

/// How the processors rest, in words. Whoever asks the firmware holds this until they do: one at
/// a time.
static RESTS: Mutex<String> = Mutex::new("processor-rests", String::new());

/// The pace that the processors go by, as its place in [`Pace::ALL`] plus one. Zero while they
/// go by nothing that they were told.
static IN_USE: AtomicU8 = AtomicU8::new(0);
/// The battery is nearly empty; and it is hot.
static BATTERY_IS_LOW: AtomicBool = AtomicBool::new(false);
static IS_HOT: AtomicBool = AtomicBool::new(false);
/// All this is looked after in this start.
static IS_STARTED: AtomicBool = AtomicBool::new(false);

/// The pace that the processors go by, if they can be told one.
pub fn pace() -> Option<Pace> {
    Pace::ALL.get(usize::from(IN_USE.load(Ordering::Relaxed)).checked_sub(1)?).copied()
}

/// Has the processors rest as deep as they can, and work at the pace that the user has
/// chosen. After the desktop, for asking the firmware can take a moment.
pub fn start() {
    if let Some(reason) = acpi::why_left_out() {
        log_info!("Processor power management: C1 by HLT, the clock ticks on, and the speed is as the firmware has set it: {reason}");
        return;
    }
    // What the firmware says from now on is heard.
    IS_STARTED.store(true, Ordering::Relaxed);
    let rests = {
        let mut rests = RESTS.lock();
        *rests = find_rests(true);
        rests.clone()
    };
    let told = give_pace(wanted().0);
    let speed = match (pace(), told) {
        (Some(pace), 1) => format!("speed by HWP, {}", pace.name()),
        (Some(pace), count) => format!("speed by HWP on {count} processors, {}", pace.name()),
        (None, _) => String::from("speed as the firmware has set it"),
    };
    let tick = match time::let_the_tick_stop() {
        Ok(()) => String::from("no tick while idle"),
        Err(reason) => format!("the clock ticks on: {reason}"),
    };
    log_ok!("Started processor power management ({rests}; {speed}; {tick})");
}

/// Asks the firmware how the processors can rest, and has them do it. The first time it is
/// told before what the system knows how to use. Says in words how they rest now, and why not
/// deeper, if they do not. With [`RESTS`] held.
fn find_rests(is_first: bool) -> String {
    let abilities = idle::abilities();
    let named = processors::ask_for_rests(abilities.mwait, is_first);
    if let Some(fault) = named.as_ref().and_then(|named| named.fault.as_ref()) {
        log_warn!("Processors of the firmware — {fault}; what it does not say about their rest is not used");
    }
    if let Some(named) = named.as_ref().filter(|named| named.processors > 0) {
        idle::offer(&named.rests);
    }
    let mut told = String::new();
    let mut is_deep = false;
    for rest in idle::used() {
        is_deep |= !rest.is_light();
        let _ = write!(told, "{}{}", if told.is_empty() { "" } else { ", " }, describe(&rest));
    }
    if !is_deep {
        told.push_str(match &named {
            _ if !abilities.mwait => ": the processor has no MWAIT",
            None | Some(processors::Named { processors: 0, .. }) => ": the firmware names nothing deeper",
            Some(named) if named.rests.iter().any(|rest| !rest.is_light()) => {
                if abilities.time_goes_on() { ": the processor does not know the deeper ones" } else { ": the timer stops in the deeper ones" }
            }
            Some(named) if named.some_need_a_port => ": the deeper ones need a port",
            Some(_) => ": the firmware names nothing deeper",
        });
    }
    told
}

fn describe(rest: &Rest) -> String {
    let depth = rest.depth;
    match rest.enter {
        Enter::Halt => format!("C{depth} by HLT"),
        Enter::Mwait(number) if rest.is_light() => format!("C{depth} by MWAIT {number:#04x}"),
        Enter::Mwait(number) => format!("C{depth} by MWAIT {number:#04x} with {} us to wake", rest.latency_us),
    }
}

/// The firmware says that the processors can rest in other ways now, which is not always so. For
/// the task that listens to it.
pub fn rests_have_changed() {
    if !IS_STARTED.load(Ordering::Relaxed) {
        return;
    }
    let mut rests = RESTS.lock();
    let now = find_rests(false);
    if *rests != now {
        log_info!("The firmware has other ways to rest for the processors now: {now}");
        *rests = now;
    }
}

/// The pace for now, and why it is not what the user has chosen, if it is not.
fn wanted() -> (Pace, Option<Why>) {
    rules::for_now(settings::get().pace, BATTERY_IS_LOW.load(Ordering::Relaxed), IS_HOT.load(Ordering::Relaxed))
}

/// Tells the processors. Returns how many go by it.
fn give_pace(pace: Pace) -> usize {
    let count = speed::give(pace);
    // One that refuses is left to itself, and the others are not.
    let place = Pace::ALL.iter().position(|&other| other == pace).unwrap_or(0);
    IN_USE.store(if count == 0 { 0 } else { place as u8 + 1 }, Ordering::Relaxed);
    count
}

/// Whether the processors are to go by another pace than they do.
fn is_due() -> bool {
    pace().is_some_and(|pace| pace != wanted().0)
}

/// Has the processors go by what is wanted now, if that is something else than before. For the
/// task `kernel` alone.
pub fn look() {
    if !is_due() {
        return;
    }
    let (pace, why) = wanted();
    give_pace(pace);
    match why {
        None => log_info!("Processor speed: {}", pace.name()),
        Some(why) => log_info!(
            "Processor speed: {} for now, for {} ({} was chosen)",
            pace.name(),
            match why {
                Why::Battery => "the battery is nearly empty",
                Why::Heat => "it is hot",
            },
            settings::get().pace.name()
        ),
    }
}

/// How things stand with the power: how full the battery is, if the computer runs from one;
/// and whether the firmware wants the processors to do less, because it is hot.
pub fn power_is(battery: Option<u8>, is_hot: bool) {
    BATTERY_IS_LOW.store(battery.is_some_and(|percent| percent < LOW_PERCENT), Ordering::Relaxed);
    IS_HOT.store(is_hot, Ordering::Relaxed);
    settings_changed();
}

/// The settings of the system have changed: the pace may be among them.
pub fn settings_changed() {
    if is_due() {
        task::wake_soon(TaskId::KERNEL);
    }
}

/// The line of the log about the end. After the other processors have stopped.
pub fn log_stop() {
    if !IS_STARTED.load(Ordering::Relaxed) {
        return;
    }
    let mut told = String::new();
    for (depth, milliseconds) in idle::rested() {
        let seconds = milliseconds / 1000;
        let _ = write!(told, "{}{seconds} s in C{depth}", if told.is_empty() { "" } else { ", " });
    }
    let _ = write!(told, "; their timers have interrupted {} times", time::interrupt_count());
    if let Some(hz) = time::exact_hz() {
        let _ = write!(told, "; the clock went by a counter of {}.{:03} MHz", hz / 1_000_000, hz / 1000 % 1000);
    }
    log_ok!("Stopped processor power management (since boot all processors together have rested {told})");
}

/// For test builds: no emulator has a processor that chooses its speed.
#[cfg(feature = "crash-test")]
pub mod test_hooks {
    use super::*;

    /// From now on it is as if the processors could be told a pace.
    pub fn pretend_speed() {
        speed::test_hooks::pretend();
        let count = give_pace(wanted().0);
        log_warn!("Processor speed: it is pretended that {count} can be told");
    }
}
