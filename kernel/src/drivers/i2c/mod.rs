//! What the user works a laptop with where that hangs on an I2C bus: the touchpad of nearly all
//! that were made since about 2015, and the keyboard or the screen of some.
//!
//! No such bus can say what is on it. The tables of the firmware know the devices, and the search
//! that finds the battery finds them as well ([`crate::acpi::devices`]). A computer that has none,
//! or whose tables are not run, has nothing of what is here, not even a task.
//!
//! [`start`] waits for nobody. The task "touchpad" asks the tables where each device is ([`hid`]),
//! gets the controllers ready that they hang on ([`bus`]), and then looks after the first device;
//! others get a task of their own with the same name, for each of them can be slow to answer. What
//! is there and cannot be used is said once, with the reason, and nothing else depends on it.
//!
//! What goes over the bus and what it means is in `duffos-kcore` (`designware`, `i2c_hid`) and
//! `duffos-hid`, where it is tested against a controller and a touchpad that are played. The
//! feature `played-i2c` puts the same two into a kernel for tests ([`played`]).

mod bus;
mod hid;
#[cfg(feature = "played-i2c")]
mod played;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_kcore::designware::Speed;

use self::bus::Bus;
use self::hid::Place;
use crate::acpi::firmware::DeviceRef;
use crate::klog::{log_info, log_warn};
use crate::sync::{Signal, SpinLock};
use crate::task::{self, Level, TaskId};

/// So many devices are used, and so many controllers. No computer has more: a touchpad, a keyboard, a
/// screen and a pen are four.
const MOST: usize = 8;
/// How long the shutdown waits for a task. The longest that one does without looking up is to
/// ask the tables something.
const STOP_TIMEOUT_MS: u64 = 2_000;

/// The computer is being switched off.
static STOP: AtomicBool = AtomicBool::new(false);
/// The tasks that look after the devices. The first is the one that starts the others.
static TASKS: SpinLock<Vec<TaskId>> = SpinLock::new("i2c-tasks", Vec::new());
/// The drivers that were in use to the end, one for each device and each thing that it is.
static STOPPED: SpinLock<Vec<&'static str>> = SpinLock::new("i2c-stopped", Vec::new());
/// What the task of a device waits for: its device has interrupted, or it is to end.
static WAKE: [Signal; MOST] = [const { Signal::new() }; MOST];

fn is_stopping() -> bool {
    STOP.load(Ordering::SeqCst)
}

/// Starts to look after the devices that the tables have, and returns how many that are. What
/// becomes of them the log says later.
pub fn start(devices: Vec<DeviceRef>) -> usize {
    let count = devices.len();
    if count == 0 {
        return 0;
    }
    match task::spawn_at("touchpad", Level::System, move || look_after(devices)) {
        Ok(task) => TASKS.lock().push(task),
        Err(error) => {
            log_warn!("I2C input devices — {error}; if one of them is the touchpad, a USB mouse is needed");
            return 0;
        }
    }
    count
}

/// Says that a device is not used, and why.
fn log_not_used(name: &str, why: impl fmt::Display) {
    log_warn!("I2C input device {name} — {why}; if it is the touchpad, a USB mouse is needed");
}

/// The first task: finds out where the devices are, gets their controllers ready, and looks after
/// the first device itself.
fn look_after(devices: Vec<DeviceRef>) {
    if devices.len() > MOST {
        log_info!("The tables of the firmware have {} input devices on I2C buses; the first {MOST} are used", devices.len());
    }
    let mut places: Vec<Place> = Vec::new();
    for device in devices.iter().take(MOST) {
        match Place::find(device) {
            Ok(place) => places.push(place),
            Err(trouble) => log_not_used(&device.name(), trouble),
        }
    }
    // A bus is as fast as the slowest of its devices can follow.
    let mut controllers: Vec<(DeviceRef, Speed)> = Vec::new();
    for place in &places {
        match controllers.iter_mut().find(|(controller, _)| *controller == place.controller) {
            Some((_, speed)) if place.speed == Speed::Standard => *speed = Speed::Standard,
            Some(_) => {}
            None => controllers.push((place.controller, place.speed)),
        }
    }
    let buses: Vec<(DeviceRef, Result<&'static Bus, String>)> =
        controllers.iter().enumerate().map(|(number, (controller, speed))| (*controller, bus::open(number, controller, *speed))).collect();
    let mut first = None;
    for (number, place) in places.into_iter().enumerate() {
        match buses.iter().find(|(controller, _)| *controller == place.controller) {
            Some((_, Ok(bus))) if first.is_none() => first = Some((number, place, *bus)),
            Some((_, Ok(bus))) => {
                let (bus, name) = (*bus, place.name.clone());
                match task::spawn_at("touchpad", Level::System, move || hid::run(number, &place, bus)) {
                    Ok(task) => TASKS.lock().push(task),
                    Err(error) => log_not_used(&name, error),
                }
            }
            Some((_, Err(why))) => log_not_used(&place.name, why),
            None => {}
        }
    }
    if let Some((number, place, bus)) = first {
        hid::run(number, &place, bus);
    }
}

/// Ends the tasks: they let go of what is held down and tell their devices to sleep. Returns the
/// drivers, and how many devices each had.
pub fn stop_input() -> Vec<(&'static str, usize)> {
    STOP.store(true, Ordering::SeqCst);
    WAKE.iter().for_each(Signal::raise);
    // Once the first is over there will be no more of them.
    loop {
        let task = {
            let mut tasks = TASKS.lock();
            if tasks.is_empty() { None } else { Some(tasks.remove(0)) }
        };
        let Some(task) = task else { break };
        if !task::join(task, STOP_TIMEOUT_MS) {
            log_warn!("I2C input devices — a task that looks after one does not end");
        }
    }
    let mut drivers: Vec<(&'static str, usize)> = Vec::new();
    for driver in core::mem::take(&mut *STOPPED.lock()) {
        match drivers.iter_mut().find(|(known, _)| *known == driver) {
            Some((_, count)) => *count += 1,
            None => drivers.push((driver, 1)),
        }
    }
    drivers
}

/// Stops the controllers. After [`stop_input`].
pub fn stop() {
    bus::stop_all();
}
