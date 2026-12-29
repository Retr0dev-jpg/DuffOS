//! USB: the host controllers, the devices on their ports, and the drivers
//! for the devices DuffOS uses.
//!
//! * [`xhci`]: the host controller driver,
//! * [`topology`]: what is connected where, and what happens when that changes,
//! * [`class`]: the list of the drivers for devices, and what a driver is,
//! * [`hub`]: hubs, and the ports they add,
//! * [`hid`]: keyboards, mice, tablets and touch screens,
//! * [`storage`]: disks and sticks (bulk-only transport, SCSI commands),
//! * [`audio`]: headsets and loudspeakers,
//! * [`bluetooth`]: adapters for Bluetooth,
//! * [`programs`]: interfaces that no driver has taken, for the programs that know what to do
//!   with them,
//! * [`stream_test`]: for test builds, what plays sound and asks a network adapter.
//!
//! This module holds them together: it starts and stops them all, and has the
//! USB task, which takes devices that were unplugged out of use, sets up those
//! that were plugged in, and does what the drivers cannot do while a controller
//! interrupts.
//!
//! The controllers sit behind one lock that masks interrupts ([`HOSTS`]),
//! because they interrupt and the system tick looks at them. It is never held
//! across anything that waits. What takes time (commands, transfers, setting a
//! device up) runs in a task, between short visits to that lock.

mod audio;
pub mod bluetooth;
mod class;
pub mod hid;
mod hub;
pub mod programs;
mod storage;
mod stream_test;
mod topology;
mod xhci;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;
use core::mem;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use crate::drivers::pci;
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, Level, TaskError, TaskId};
use crate::time;

use self::class::Stage;
use self::topology::Record;
use self::xhci::{Handoff, Host, XhciError};

/// Most controllers the driver takes over.
const MAX_HOSTS: usize = 8;
/// The USB task looks at the ports this often even if nothing was reported.
const SERVICE_PERIOD_MS: u64 = 1_000;
/// Time the USB task gets to finish what it is doing when the system
/// shuts down.
pub const TASK_STOP_TIMEOUT_MS: u64 = 15_000;
/// And how long at the shutdown is waited for those of [`run_aside`]. One that opens a volume can
/// be at it for minutes, and has nothing to write by then.
const ASIDE_STOP_TIMEOUT_MS: u64 = 2_000;

/// The controllers that were started, by their numbers.
static HOSTS: SpinLock<Vec<Host>> = SpinLock::new("usb", Vec::new());
/// Whether there is a controller to look at. Read by the system tick.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Number of xHCI controllers the computer has; decides how ports are named.
static CONTROLLERS: AtomicUsize = AtomicUsize::new(0);
/// The USB task, once it runs.
static TASK: SpinLock<Option<TaskId>> = SpinLock::new("usb-task", None);
/// Tells the USB task to end.
static STOP: AtomicBool = AtomicBool::new(false);
/// The tasks of [`run_aside`] that nobody has cleaned up after yet.
static ASIDE: Mutex<Vec<TaskId>> = Mutex::new("usb-aside", Vec::new());

/// Lets `look` act on what each controller has reported since the last time,
/// then runs `f` on the controllers. Every access to them goes through here.
/// `look` returns whether the USB task has to look at something.
fn visit<R>(mut look: impl FnMut(&mut Host) -> bool, f: impl FnOnce(&mut Vec<Host>) -> R) -> R {
    let mut attention = false;
    let result = {
        let mut hosts = HOSTS.lock();
        for host in hosts.iter_mut() {
            attention |= look(host);
        }
        f(&mut hosts)
    };
    if attention {
        request_attention();
    }
    result
}

/// Runs `f` on the controllers, after what they have reported. So a task that
/// waits for a transfer notices its end also if no interrupt says so, and keeps
/// the reports of the keyboard flowing.
fn poll<R>(f: impl FnOnce(&mut Vec<Host>) -> R) -> R {
    visit(Host::process_events, f)
}

/// Called by the system tick, a hundred times a second, in interrupt
/// context: takes what the controllers have to report that do not interrupt.
/// Those that do are looked at once a second, for an interrupt can get lost,
/// and a controller can break down without a word. And presses the keys that
/// are held down.
pub fn on_tick() {
    /// The next tick that is for a look at all of them. There may be none exactly a second
    /// after the last: the clock can rest.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let now = time::ticks();
    let is_time = now >= NEXT.load(Ordering::Relaxed);
    if is_time {
        NEXT.store(now + time::TICK_HZ, Ordering::Relaxed);
    }
    visit(
        |host| match host.needs_a_look() {
            true => host.check_health() || host.process_events(),
            false => is_time && (host.check_health() || host.process_late_events()),
        },
        |_| (),
    );
    hid::repeat_keys();
}

/// Whether [`on_tick`] has to be called with every tick: a controller does not interrupt, or a
/// key is held down.
pub fn wants_the_tick() -> bool {
    ACTIVE.load(Ordering::Relaxed) && (HOSTS.lock().iter().any(Host::needs_a_look) || hid::wants_the_tick())
}

/// Called when the controller with the number `index` interrupts. Returns
/// whether it was that one.
fn on_interrupt(index: usize) -> bool {
    let mut mine = false;
    visit(
        |host| {
            if host.index() as usize != index {
                return false;
            }
            let (interrupted, attention) = host.on_interrupt();
            mine = interrupted;
            attention
        },
        |_| (),
    );
    mine
}

/// Wakes the USB task.
fn request_attention() {
    let task = *TASK.lock();
    if let Some(task) = task {
        task::wake(task);
    }
}

/// Starts the USB host controllers and finds the devices on their ports.
/// The drivers for those devices are started later, by
/// [`register_disks`], [`start_sound`] and [`start_input`].
pub fn start() {
    let found = pci::devices().iter().filter(|device| device.is_xhci()).count();
    CONTROLLERS.store(found, Ordering::Relaxed);
    let mut started = 0;
    for device in pci::devices().iter().filter(|device| device.is_usb_controller()) {
        let location = device.location;
        if !device.is_xhci() {
            log_info!("{} at {location} is not used: only xHCI controllers are supported", device.class_name());
            continue;
        }
        if started == MAX_HOSTS {
            log_warn!("USB controller at {location} — not used: no more than {MAX_HOSTS} controllers are supported");
            continue;
        }
        let (host, info) = match xhci::init(device, started as u8) {
            Ok(done) => done,
            Err(error) => {
                log_fail!("USB controller at {location} — {error}");
                continue;
            }
        };
        HOSTS.lock().push(host);
        ACTIVE.store(true, Ordering::Relaxed);
        let mut number = String::new();
        if found > 1 {
            let _ = write!(number, " {started}");
        }
        log_ok!(
            "Initialized USB controller{number} at {location} (xHCI {}, {} ports, {} of {} device slots, {}-bit addresses, {}-byte contexts{})",
            info.version,
            info.ports,
            info.slots_enabled,
            info.slots,
            if info.wide_addresses { 64 } else { 32 },
            info.context_bytes,
            match info.handoff {
                Handoff::NotOwned => "",
                Handoff::Released | Handoff::Taken => ", taken over from the firmware",
            }
        );
        if info.handoff == Handoff::Taken {
            log_warn!("USB controller at {location} — the firmware did not let go of it when asked; it was taken anyway");
        }
        if info.scratchpad_pages != 0 {
            log_info!(
                "USB controller at {location}: gave it the {} pages of memory it asked for",
                info.scratchpad_pages
            );
        }
        xhci::let_interrupt(started as u8, device);
        started += 1;
    }
    if found == 0 {
        log_info!("No xHCI USB controller found; USB devices are not used");
        return;
    }
    if started == 0 {
        return;
    }

    topology::wait_for_devices();
    let mut records = topology::PORTS.lock();
    topology::scan(&mut records, true);
    topology::wait_for_hubs(&mut records);
    let (ports, connected, in_use) = topology::count(&records);
    let hubs = match hub::count() {
        0 => String::new(),
        1 => ", 1 hub".into(),
        count => format!(", {count} hubs"),
    };
    log_ok!("Enumerated USB devices ({connected} connected, {in_use} in use, {ports} ports{hubs})");
}

/// Whether a USB controller runs. Decides what the storage step says when
/// it finds no disk.
pub fn has_controller() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Starts the driver for every USB storage device that was found and
/// registers its disk.
pub fn register_disks() {
    topology::start_functions(Stage::Storage);
}

/// Starts the driver for every device for sound that was found. What can play is handed to
/// [`crate::audio::add`].
pub fn start_sound() {
    topology::start_functions(Stage::Sound);
}

/// Starts the drivers for the USB keyboards, mice and the like that were found,
/// and the task that looks after the ports from now on. Returns how many
/// keyboards run and how many devices that move the pointer.
pub fn start_input() -> (usize, usize) {
    if !has_controller() {
        return (0, 0);
    }
    topology::start_functions(Stage::Input);
    let running = hid::count();
    match start_task() {
        Ok(()) => log_ok!("Started USB task (watches the ports for devices that are plugged in or removed)"),
        Err(error) => {
            log_fail!("USB task — {error}; devices that are plugged in or removed later go unnoticed");
        }
    }
    running
}

fn start_task() -> Result<(), TaskError> {
    let task = task::spawn_at("usb", Level::System, task_main)?;
    *TASK.lock() = Some(task);
    Ok(())
}

/// Runs what a driver has to do for a device that was plugged in and that takes long, in a
/// task of its own: the USB task looks after the other ports meanwhile, and after this one,
/// for the device may be pulled out again.
fn run_aside(name: &str, work: impl FnOnce() + Send + 'static) -> Result<(), TaskError> {
    run_aside_at(name, Level::Normal, work)
}

/// The same for a task that is as urgent as this.
fn run_aside_at(name: &str, level: Level, work: impl FnOnce() + Send + 'static) -> Result<(), TaskError> {
    let task = task::spawn_at(name, level, work)?;
    ASIDE.lock().push(task);
    Ok(())
}

/// Frees what those tasks had that are over. The others wake the USB task, which calls this,
/// when they are.
fn clean_up() {
    let tasks = mem::take(&mut *ASIDE.lock());
    let still_at_work: Vec<_> = tasks.into_iter().filter(|&task| !task::join(task, 0)).collect();
    ASIDE.lock().extend(still_at_work);
}

/// Has those tasks end that look after a device for as long as it is there, and waits a moment for
/// them: the controllers are stopped next, and nobody is to be in the middle of asking for something.
fn end_asides() {
    let tasks = mem::take(&mut *ASIDE.lock());
    tasks.iter().for_each(|&task| task::wake(task));
    let end = time::uptime_ms() + ASIDE_STOP_TIMEOUT_MS;
    for task in tasks {
        task::join(task, end.saturating_sub(time::uptime_ms()));
    }
}

/// Whether the USB task is to end. Whatever it does that takes long looks at
/// this now and then.
fn is_stopping() -> bool {
    STOP.load(Ordering::Relaxed)
}

/// The USB task: looks after the ports and the devices while the system runs.
fn task_main() {
    // Controllers whose breakdown has been reported, a bit for each.
    let mut reported = 0u32;
    while !is_stopping() {
        let mut records = topology::PORTS.lock();
        report_failed_controllers(&mut reported, &mut records);
        look_at_silent_controllers();
        topology::scan(&mut records, false);
        topology::service(&mut records);
        drop(records);
        clean_up();
        if is_stopping() {
            break;
        }
        task::wait_timeout(SERVICE_PERIOD_MS);
    }
}

/// Takes the devices of a controller that broke down out of use, and says
/// so once.
fn report_failed_controllers(reported: &mut u32, records: &mut Vec<Record>) {
    let failed: Vec<(u8, pci::Location)> = poll(|hosts| {
        hosts
            .iter()
            .enumerate()
            .filter(|(_, host)| host.failed())
            .map(|(index, host)| (index as u8, host.location()))
            .collect()
    });
    for (host, location) in failed {
        if *reported & (1 << host) != 0 {
            continue;
        }
        *reported |= 1 << host;
        log_fail!("USB controller at {location} — it stopped working; its devices cannot be reached any more");
        topology::detach_all(host, records);
    }
}

/// Has the system tick look at those controllers whose interrupts do not arrive any more.
fn look_at_silent_controllers() {
    let silent: Vec<(u8, pci::Location)> = poll(|hosts| {
        hosts.iter().filter(|host| host.has_fallen_silent()).map(|host| (host.index(), host.location())).collect()
    });
    for (host, location) in silent {
        xhci::do_without_interrupts(host, location);
    }
}

/// Stops the drivers of the USB keyboards, mice and the like. Returns their names,
/// and how many devices each had.
pub fn stop_input() -> Vec<(&'static str, usize)> {
    hid::stop_all()
}

/// How stopping the USB controllers went.
pub struct Stopped {
    /// Whether the USB task ended in time; `None` if it never ran.
    pub task: Option<bool>,
    /// How many hubs were in use.
    pub hubs: usize,
    /// The controllers, and whether each one stopped.
    pub controllers: Vec<(pci::Location, Result<(), XhciError>)>,
}

/// Ends the USB task and stops the controllers. The disks on them have to
/// be stopped before.
pub fn stop() -> Stopped {
    STOP.store(true, Ordering::Relaxed);
    let task = TASK.lock().take();
    let task = task.map(|task| {
        task::wake(task);
        task::join(task, TASK_STOP_TIMEOUT_MS)
    });
    end_asides();
    let hubs = hub::stop_all();
    let hosts: Vec<(u8, pci::Location)> = poll(|hosts| {
        hosts
            .iter()
            .enumerate()
            .filter(|(_, host)| host.usable())
            .map(|(index, host)| (index as u8, host.location()))
            .collect()
    });
    let controllers = hosts.into_iter().map(|(host, location)| (location, xhci::stop(host))).collect();
    ACTIVE.store(false, Ordering::Relaxed);
    Stopped { task, hubs, controllers }
}
