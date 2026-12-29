//! The battery, the plug, the lid, the temperatures and the brightness of the screen: what
//! the tables of a laptop know about it and nobody else.
//!
//! The devices are found once, at the start ([`find`]). From then on the task `power` looks
//! after them ([`Devices::look`]): it asks the batteries twice a minute and the temperatures
//! as often as each wants it, and both at once when the firmware reports that something has
//! changed. What it finds is kept as a copy ([`info`], [`battery`]), so that nobody
//! who wants to know how full the battery is waits for a method of the firmware.
//!
//! What has to be done about it is done here as well. The user is told when a battery comes
//! to its end, and before it does the computer is shut down, as long as there is power for
//! writing what is open to the disk. It is shut down, too, when it gets too hot, and the
//! fans go as the tables want it.
//!
//! What the numbers in the tables mean, which of them can be believed and when a battery is
//! low is decided in `duffos_aml`, and what the user reads in [`duffos_power`].
//!
//! * `batteries` has the batteries and the plug,
//! * `heat` the temperatures and the fans,
//! * `screen` the brightness.
//!
//! What a touchpad on an I2C bus needs is in the tables as well, so [`find`] notes such devices
//! ([`Devices::inputs`]) and leaves the rest to [`crate::drivers::i2c`]. That way the tables are gone
//! through once.

mod batteries;
mod heat;
mod screen;

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use duffos_abi::{BatteryInfo, Error, PowerInfo, energy};
use duffos_aml::{Happened, Machine, NodeId, Role};
use duffos_kcore::settings::Pace;
use duffos_power::{Speed, Status};

use self::batteries::Batteries;
use self::heat::Heat;
use self::screen::Screen;
pub use self::screen::keep_brightness;
use super::events;
use super::firmware::{DeviceRef, is_reached, is_there};
use super::host::KernelHost;
use super::interpreter::{Firmware, ask};
use crate::gui::desktop;
use crate::klog::{log_info, log_ok};
use crate::sync::SpinLock;
use crate::time::{self, Deadline};
use crate::{economy, settings, task};

/// How long somebody waits for a wish of theirs to be fulfilled. The methods behind it are
/// done in a moment, unless one of them hangs.
const WISH_TIMEOUT_MS: u64 = 5_000;

/// What was read last, as programs are told it.
#[derive(PartialEq)]
struct Readings {
    info: PowerInfo,
    batteries: Vec<BatteryInfo>,
}

/// Nothing is locked while this is held, and no memory is asked for or given back.
static READINGS: SpinLock<Option<Arc<Readings>>> = SpinLock::new("power-readings", None);

/// How often the batteries were asked, and the temperatures.
static BATTERIES_READ: AtomicU64 = AtomicU64::new(0);
static TEMPERATURES_READ: AtomicU64 = AtomicU64::new(0);

/// What somebody else wants of the task.
struct Wishes {
    /// How many there were since the start.
    count: u32,
    /// The brightness, in per cent; and how many levels up or down from there.
    brightness: Option<u8>,
    steps: i32,
    /// Everything is to be read now.
    read: bool,
}

static WISHES: SpinLock<Wishes> = SpinLock::new("power-wishes", Wishes { count: 0, brightness: None, steps: 0, read: false });
/// The number of the last wish that was fulfilled.
static FULFILLED: AtomicU32 = AtomicU32::new(0);
/// Whether there is a task to fulfil one.
static IS_AT_WORK: AtomicBool = AtomicBool::new(false);

fn readings() -> Option<Arc<Readings>> {
    READINGS.lock().clone()
}

/// How things stand with the power. Never waits.
pub fn info() -> PowerInfo {
    let info = readings().map_or(PowerInfo::UNKNOWN, |readings| readings.info);
    // Not from the tables, and there without them.
    match economy::pace() {
        Some(pace) => PowerInfo { flags: info.flags | energy::HAS_SPEED, speed: speed_of(pace).number(), ..info },
        None => info,
    }
}

/// What programs are told of a pace.
fn speed_of(pace: Pace) -> Speed {
    match pace {
        Pace::Saving => Speed::Saving,
        Pace::Balanced => Speed::Balanced,
        Pace::Fast => Speed::Fast,
    }
}

/// The same in the terms that have words.
pub fn status() -> Status {
    Status::from(&info())
}

/// One battery, or the empty place for one, counted from 0.
pub fn battery(number: usize) -> Option<BatteryInfo> {
    readings()?.batteries.get(number).copied()
}

/// Tells the task what somebody wants. Returns the number of the wish.
fn wish(what: impl FnOnce(&mut Wishes)) -> u32 {
    let number = {
        let mut wishes = WISHES.lock();
        what(&mut wishes);
        wishes.count = wishes.count.wrapping_add(1);
        wishes.count
    };
    events::wake_the_task();
    number
}

/// Tells the task what somebody wants, and waits until it is done. Whoever asks
/// `is_given_up` at the same time does not wait: a program that is being ended.
fn have_done(what: impl FnOnce(&mut Wishes), is_given_up: &dyn Fn() -> bool) -> Result<(), Error> {
    if !IS_AT_WORK.load(Ordering::Acquire) {
        return Err(Error::NotOffered);
    }
    let number = wish(what);
    let deadline = Deadline::after_ms(WISH_TIMEOUT_MS);
    while (FULFILLED.load(Ordering::Acquire).wrapping_sub(number) as i32) < 0 {
        if is_given_up() {
            return Err(Error::Interrupted);
        }
        if deadline.expired() {
            return Err(Error::TimedOut);
        }
        task::sleep_ms(time::MS_PER_TICK);
    }
    Ok(())
}

/// Makes the screen so bright, in per cent of the brightest, and waits until it is.
/// [`Error::NotOffered`] if this computer cannot.
pub fn set_brightness(percent: u8, is_given_up: &dyn Fn() -> bool) -> Result<(), Error> {
    change_brightness(|wishes| (wishes.brightness, wishes.steps) = (Some(percent), 0), is_given_up)
}

/// Makes the screen a level brighter or darker, and waits until it is.
pub fn step_brightness(brighter: bool, is_given_up: &dyn Fn() -> bool) -> Result<(), Error> {
    change_brightness(|wishes| wishes.steps += if brighter { 1 } else { -1 }, is_given_up)
}

fn change_brightness(what: impl FnOnce(&mut Wishes), is_given_up: &dyn Fn() -> bool) -> Result<(), Error> {
    if !status().has_brightness {
        return Err(Error::NotOffered);
    }
    have_done(what, is_given_up)?;
    // It may have turned out just now that nothing hangs on it.
    if status().has_brightness { Ok(()) } else { Err(Error::NotOffered) }
}

/// A key for the brightness was pressed: the same without waiting.
pub fn brightness_key(brighter: bool) {
    if status().has_brightness {
        wish(|wishes| wishes.steps += if brighter { 1 } else { -1 });
    }
}

/// Has everything read now, and waits until it is. [`Error::NotOffered`] if there is
/// nobody who does.
pub fn read_now(is_given_up: &dyn Fn() -> bool) -> Result<(), Error> {
    have_done(|wishes| wishes.read = true, is_given_up)
}

/// A device that says whether the lid is closed.
struct Lid {
    device: NodeId,
    is_closed: bool,
}

/// What this computer has of all that.
#[derive(Default)]
pub struct Devices {
    batteries: Batteries,
    heat: Heat,
    screen: Option<Screen>,
    lids: Vec<Lid>,
    /// The tables have a device for the power button, which they report about; and whether
    /// the system hears of it when it is pressed, that way or another.
    has_button_device: bool,
    has_button: bool,
    /// Touchpads, keyboards and the like on I2C buses.
    pub inputs: Vec<DeviceRef>,
}

/// The name a device has in the tables, without the way to it.
fn name_of(machine: &Machine, device: NodeId) -> String {
    machine.path(device).segs.last().map(ToString::to_string).unwrap_or_default()
}

/// Whether a lid is closed. `None` if it does not know.
pub(super) fn is_closed(machine: &mut Machine, host: &mut KernelHost, lid: NodeId) -> Option<bool> {
    // It says whether it is open.
    let open = machine.evaluate_at(host, lid, "_LID", &[]).ok()??;
    open.integer().map(|open| open == 0)
}

/// Finds the devices, reads each of them once and says so in the log. There are none if
/// nobody runs the tables.
pub fn find() -> Devices {
    let found = ask(|Firmware { machine, host, .. }| {
        let mut devices = Devices::default();
        let all: Vec<NodeId> = machine.devices().collect();
        for device in all {
            match machine.role(host, device) {
                // The place is there when the battery is not.
                Role::Battery if is_reached(machine, host, device) => devices.batteries.add_battery(machine, host, device),
                Role::Adapter if is_there(machine, host, device) => devices.batteries.add_adapter(device),
                Role::Thermal => devices.heat.add(machine, host, device),
                Role::PowerButton => devices.has_button_device |= is_there(machine, host, device),
                Role::Lid if is_there(machine, host, device) => {
                    if let Some(is_closed) = is_closed(machine, host, device) {
                        devices.lids.push(Lid { device, is_closed });
                    }
                }
                // Some tables describe the graphics adapter twice, once without a screen.
                Role::Backlight if devices.screen.is_none() && is_there(machine, host, device) => {
                    devices.screen = Screen::find(machine, host, device);
                }
                Role::Input if is_there(machine, host, device) => devices.inputs.push(DeviceRef(device)),
                _ => {}
            }
        }
        devices.batteries.read_plug(machine, host);
        devices
    });
    let Some(mut devices) = found else { return Devices::default() };
    // The tables of a computer that stands on a desk may have a brightness, too, for a
    // screen of its own that was never built in.
    if devices.batteries.has_no_place() && devices.lids.is_empty() {
        devices.screen = None;
    }
    devices.batteries.start();
    devices.heat.start();
    if let Some(screen) = &devices.screen {
        screen.log();
    }
    if devices.lid_is_closed() {
        log_info!("The lid is closed");
    }
    devices.follow_settings();
    devices.tell();
    devices
}

/// Finds only what the user works the computer with on I2C buses: for a question that is asked
/// before the registry is there, which [`find`] needs. That one finds the same devices again.
pub fn find_inputs() -> Vec<DeviceRef> {
    let found = ask(|Firmware { machine, host, .. }| {
        let mut inputs: Vec<NodeId> = machine.devices().collect();
        inputs.retain(|device| machine.role(host, *device) == Role::Input && is_there(machine, host, *device));
        inputs
    });
    found.unwrap_or_default().into_iter().map(DeviceRef).collect()
}

impl Devices {
    /// Whether the lid is closed.
    pub fn lid_is_closed(&self) -> bool {
        self.lids.iter().any(|lid| lid.is_closed)
    }

    /// The system listens to the firmware: to an event of the power button itself, if there
    /// is one, and to the methods that report about a device.
    pub fn listened(&mut self, to_button: bool, to_methods: bool) {
        self.has_button = to_button || to_methods && self.has_button_device;
        self.tell();
    }

    /// The task is about to begin. What has changed since the devices were found was reported
    /// to nobody: the lid is asked once more, and the batteries are the first thing that the
    /// task looks at. This has to come before anybody listens, for some lids say that they
    /// have moved whenever they are asked.
    pub fn look_again(&mut self) {
        self.batteries.hurry();
        if self.lids.is_empty() {
            return;
        }
        let lids: Vec<NodeId> = self.lids.iter().map(|lid| lid.device).collect();
        let closed = ask(move |Firmware { machine, host, .. }| -> Vec<_> { lids.into_iter().map(|lid| is_closed(machine, host, lid)).collect() });
        for (lid, closed) in self.lids.iter_mut().zip(closed.unwrap_or_default()) {
            lid.is_closed = closed.unwrap_or(lid.is_closed);
        }
    }

    /// Whether there is something that has to be looked at again and again.
    pub fn need_looking_after(&self) -> bool {
        !self.batteries.has_no_place() || !self.heat.is_empty() || self.screen.is_some()
    }

    /// The firmware has reported something about a device. Returns whether that is one of
    /// those here; what has to be read again is read by the next [`Self::look`].
    pub fn hear(&mut self, what: Happened, device: NodeId) -> bool {
        match what {
            Happened::BatteryChanged | Happened::BatteryReplaced => self.batteries.changed(device, what == Happened::BatteryReplaced),
            Happened::AdapterChanged => self.batteries.plug_changed(device),
            Happened::ThermalChanged | Happened::ThermalLimitsChanged => self.heat.changed(device, what == Happened::ThermalLimitsChanged),
            Happened::BrighterKey | Happened::DarkerKey | Happened::BrightnessCycle => {
                let Some(screen) = &mut self.screen else { return false };
                match what {
                    Happened::BrighterKey => screen.step(1),
                    Happened::DarkerKey => screen.step(-1),
                    _ => screen.cycle(),
                }
                true
            }
            _ => false,
        }
    }

    /// The lid `device` has moved.
    pub fn lid_moved(&mut self, device: NodeId, is_closed: bool) {
        for lid in self.lids.iter_mut().filter(|lid| lid.device == device) {
            lid.is_closed = is_closed;
        }
        self.tell();
    }

    /// Does what somebody wants, reads what it is time for, and tells everybody what has
    /// changed.
    pub fn look(&mut self) {
        let (count, brightness, steps, read) = {
            let mut wishes = WISHES.lock();
            (wishes.count, wishes.brightness.take(), core::mem::take(&mut wishes.steps), core::mem::take(&mut wishes.read))
        };
        if read {
            self.batteries.hurry();
            self.heat.hurry();
        }
        self.follow_settings();
        if let Some(screen) = &mut self.screen {
            if let Some(percent) = brightness {
                screen.choose(percent);
            }
            screen.step(steps);
            if !screen.look() {
                self.screen = None;
            }
        }
        self.batteries.look();
        self.heat.look();
        self.tell();
        FULFILLED.store(count, Ordering::Release);
    }

    /// Makes the screen as bright as the registry says, if it says something else than
    /// before.
    fn follow_settings(&mut self) {
        if let Some(screen) = &mut self.screen
            && !screen.follow(settings::get().brightness)
        {
            self.screen = None;
        }
    }

    /// In how many milliseconds something has to be read again.
    pub fn due_in_ms(&self) -> u64 {
        let screen = self.screen.as_ref().and_then(Screen::due_ms);
        let due = [self.batteries.due_ms(), self.heat.due_ms(), screen].into_iter().flatten().min();
        due.map_or(u64::MAX, |due| due.saturating_sub(time::uptime_ms()))
    }

    /// Keeps what was read for everybody who asks. The sign in the taskbar is drawn anew if
    /// it is not what it was.
    fn tell(&self) {
        let screen = self.screen.as_ref();
        let (temperature, critical) = self.heat.warmest();
        let status = Status {
            lid_closed: (!self.lids.is_empty()).then(|| self.lid_is_closed()),
            has_button: self.has_button,
            has_brightness: screen.is_some(),
            brightness: screen.and_then(Screen::percent),
            temperature,
            critical,
            ..self.batteries.status()
        };
        economy::power_is(status.percent.filter(|_| status.has_battery && !status.is_plugged_in), self.heat.wants_less());
        let new = Readings { info: PowerInfo::from(&status), batteries: self.batteries.records() };
        if readings().as_deref() == Some(&new) {
            return;
        }
        let new = Arc::new(new);
        // The memory of the old ones is given back without the lock.
        let before = READINGS.lock().replace(new);
        drop(before);
        desktop::signs_changed();
    }
}

/// The task that looks after the devices begins to, or ends.
pub(super) fn set_at_work(is_at_work: bool) {
    IS_AT_WORK.store(is_at_work, Ordering::Release);
}

/// The settings of the system have changed: the brightness may be among them.
pub fn settings_changed() {
    if status().has_brightness {
        events::wake_the_task();
    }
}

/// The line of the log about the end. After the task.
pub fn log_stop() {
    let (batteries, temperatures) = (BATTERIES_READ.load(Ordering::Relaxed), TEMPERATURES_READ.load(Ordering::Relaxed));
    if batteries + temperatures > 0 {
        log_ok!("Stopped looking after the battery and the temperatures (read since boot: {batteries} and {temperatures} times)");
    }
}
