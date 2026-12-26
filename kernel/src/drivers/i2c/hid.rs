//! The devices on the buses: what the tables say about each, how it is started, and how its
//! reports are fetched.
//!
//! A device has a line that it pulls when it has something to say. If the tables have an interrupt
//! for it, that is waited for. In most laptops the line ends at a pin of another chip, though, for
//! which there is no driver, and the device is asked again and again instead, as often as it is
//! worth it ([`Pace`]). A line that does not arrive, or that is pulled without anything to say, is
//! given up in favour of that.
//!
//! A device may begin anew at any time, because of a spark or a fault, and a touchpad plays a mouse then.
//! With a line it says so by an empty report. Without one that cannot be told from no news, and it shows
//! when the mouse speaks ([`Device::remind`]).
//!
//! Each device has its task, and nobody else touches what is kept about it. So the task also repeats
//! a key that is held down and ends a click, for which it wakes every hundredth of a second as long
//! as there is one.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_aml::{Resource, Uuid, Value};
use duffos_hid::{ContactMap, Features, FieldKind, MAX_BYTES, Role};
use duffos_kcore::designware::{Fault, Speed};
use duffos_kcore::i2c_hid::{self, Answer, Descriptor, HID_DESCRIPTOR, Kind, LENGTH_BYTES, Occasion, Pace, Trust, Verdict, answer};

use super::bus::{Bus, Interrupting, Line};
use super::{STOPPED, WAKE, is_stopping, log_not_used};
use crate::acpi::devices;
use crate::acpi::firmware::{DeviceRef, Error};
use crate::drivers::usb::hid::elsewhere::Input;
use crate::irq::{self, Irq, Mode};
use crate::klog::{log_info, log_ok};
use crate::room::{self, NoMemory};
use crate::time::{self, Deadline};

/// How often a device is looked at that has a line, for an interrupt can get lost.
const LOOK_AGAIN_MS: u64 = 1_000;
/// So often in a row the line of a device may say something else than the device, before it is given up.
/// That it says nothing is noticed sooner: every hundredth of a second, as long as there is news.
const MOST_SILENT: u32 = 10;
const MOST_IDLE: u32 = 50;
/// So often a device is told to begin anew whose report descriptor comes damaged, or empty.
const DESCRIBE_TRIES: usize = 3;
/// A touchpad that sends the reports of a mouse is asked this often at most whether it still is one.
const DOUBT_MS: u64 = 1_000;
/// The longest report there can be, with its length.
const MOST_INPUT: usize = duffos_hid::MAX_REPORT_BYTES + LENGTH_BYTES;

/// Why a device is not used.
pub enum Trouble {
    /// The tables are wrong.
    Table(Error),
    /// They do not say on which bus it is, or not at which address.
    NoPlace,
    TenBits,
    /// They have no object of this name.
    NoController(String),
    /// They do not say where its descriptor is.
    NoDescriptor,
    /// It does not do what it should.
    Device(i2c_hid::Trouble),
    /// The same, after it was switched on without success.
    Dark(i2c_hid::Trouble, Error),
    Damaged(duffos_hid::DescriptorError),
    Unknown,
    /// It is a touchpad that did not take that it is to be one, and it does not play a mouse either.
    Touchpad(i2c_hid::Trouble),
    NoMemory,
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Trouble::Table(error) => write!(f, "the tables of the firmware do not say where it is: {error}"),
            Trouble::NoPlace => f.write_str("the tables of the firmware do not say on which bus it is"),
            Trouble::TenBits => f.write_str("it has an address of ten bits, which is not supported"),
            Trouble::NoController(path) => write!(f, "its I2C controller could not be found ({path})"),
            Trouble::NoDescriptor => f.write_str("the tables of the firmware do not say where its descriptor is"),
            Trouble::Device(trouble) => trouble.fmt(f),
            Trouble::Dark(trouble, error) => write!(f, "{trouble}, and the tables of the firmware could not switch it on: {error}"),
            Trouble::Damaged(error) => write!(f, "its report descriptor is damaged ({error})"),
            Trouble::Unknown => f.write_str("it is an input device of an unknown kind"),
            Trouble::Touchpad(trouble) => write!(f, "it is a touchpad that cannot be told to say where the fingers are: {trouble}"),
            Trouble::NoMemory => f.write_str("there is no memory for its reports"),
        }
    }
}

impl From<Error> for Trouble {
    fn from(error: Error) -> Self {
        Trouble::Table(error)
    }
}

impl From<i2c_hid::Trouble> for Trouble {
    fn from(trouble: i2c_hid::Trouble) -> Self {
        Trouble::Device(trouble)
    }
}

impl From<NoMemory> for Trouble {
    fn from(_: NoMemory) -> Self {
        Trouble::NoMemory
    }
}

/// What the tables say about a device.
pub struct Place {
    device: DeviceRef,
    /// The name of its kind, which is that of the maker with a number: `ELAN0670`.
    pub name: String,
    pub controller: DeviceRef,
    pub speed: Speed,
    address: u16,
    line: Option<Line>,
    /// The register that has its descriptor.
    register: u16,
}

impl Place {
    pub fn find(device: &DeviceRef) -> Result<Self, Trouble> {
        let resources = device.resources()?;
        let on_bus = resources.iter().find_map(|resource| match resource {
            Resource::I2c { address, speed_hz, ten_bit, controller } => Some((*address, *speed_hz, *ten_bit, controller)),
            _ => None,
        });
        let (address, speed_hz, ten_bit, path) = on_bus.ok_or(Trouble::NoPlace)?;
        if ten_bit {
            return Err(Trouble::TenBits);
        }
        let controller = device.named(path).ok_or_else(|| Trouble::NoController(format!("{path}")))?;
        let (uuid, revision, question) = HID_DESCRIPTOR;
        let uuid = Uuid::parse(uuid).ok_or(Trouble::NoDescriptor)?;
        let register = device.dsm(&uuid, revision, question, Value::Package([].into()))?;
        let register = register.and_then(|register| u16::try_from(register.integer()?).ok()).ok_or(Trouble::NoDescriptor)?;
        Ok(Self {
            device: *device,
            name: device.name(),
            controller,
            speed: Speed::for_device(speed_hz),
            address,
            line: Line::among(&resources),
            register,
        })
    }
}

/// The way to a device: the bus, its address, and what wakes its task.
struct Way {
    bus: &'static Bus,
    address: u16,
    number: usize,
}

impl i2c_hid::Bus for Way {
    fn exchange(&mut self, write: &[u8], read: &mut [u8]) -> Result<(), Fault> {
        self.bus.exchange(self.address, write, read)
    }

    fn rest(&mut self, ms: u64) -> bool {
        let end = Deadline::after_ms(ms);
        while !is_stopping() && !end.expired() {
            WAKE[self.number].wait(ms);
        }
        !is_stopping()
    }
}

/// How a touchpad is set up.
struct Settings<'a> {
    way: &'a mut Way,
    hid: &'a Descriptor,
    room: &'a mut [u8],
}

impl Features for Settings<'_> {
    type Error = i2c_hid::Trouble;

    fn get(&mut self, number: u8, report: &mut [u8]) -> Result<usize, Self::Error> {
        let answer = self.hid.get_feature(self.way, number, report.len(), self.room)?;
        report[..answer.len()].copy_from_slice(answer);
        Ok(answer.len())
    }

    fn set(&mut self, number: u8, report: &[u8]) -> Result<(), Self::Error> {
        self.hid.send(self.way, Kind::Feature, number, report, self.room)
    }
}

/// How the work with a device has ended.
enum End {
    Stopped,
    /// It has worked and does not any more, so it is worth another start.
    Anew(i2c_hid::Trouble),
    Broken(i2c_hid::Trouble),
}

/// Looks after a device until the computer is switched off or the device is of no use any more.
/// `number` is its own among those here.
pub fn run(number: usize, place: &Place, bus: &'static Bus) {
    // Before the first word to it, whatever the firmware has left on. If it does not work it may be on
    // all the same, and if it is not, this is why.
    let switched_on = place.device.power_on();
    let mut way = Way { bus, address: place.address, number };
    let mut trust = Trust::default();
    loop {
        let mut device = match Device::start(&mut way, place) {
            Ok(device) => device,
            Err(Trouble::Device(i2c_hid::Trouble::Stopped)) => return,
            Err(trouble) => {
                return log_not_used(&place.name, match (trouble, switched_on) {
                    (Trouble::Device(trouble @ i2c_hid::Trouble::Bus(Fault::NobodyAnswers(_))), Err(error)) => Trouble::Dark(trouble, error),
                    (trouble, _) => trouble,
                });
            }
        };
        let end = device.work(&mut way, place, &mut trust);
        device.input.release_all();
        if let Some(irq) = device.line.take() {
            irq::detach(irq);
        }
        match end {
            End::Stopped => {
                STOPPED.lock().extend(device.input.drivers().map(|(driver, _)| driver));
                // It may be the one that needs the most power of all that are left on.
                let _ = bus.exchange(place.address, device.hid.set_power(false).as_slice(), &mut []);
                return;
            }
            End::Anew(why) => log_info!("The I2C input device {} does not work any more: {why}. It is started anew", place.name),
            End::Broken(why) => return log_not_used(&place.name, why),
        }
    }
}

/// A device that is in use.
struct Device {
    hid: Descriptor,
    input: Input,
    /// Its interrupt, if it has one that works.
    line: Option<Irq>,
    /// Room for its longest report, and for what is sent to it.
    report: Vec<u8>,
    room: Vec<u8>,
    /// If it is a touchpad that says whether it still is one.
    reminder: Option<Reminder>,
}

/// What is needed to tell a touchpad once more to be one.
struct Reminder {
    described: duffos_hid::Descriptor,
    map: ContactMap,
    /// When it was asked last whether it still is one.
    asked_ms: u64,
    /// The log has a line about it already.
    was_said: bool,
}

/// Has a device begin anew and reads what it says about its reports. If that makes no sense, or there is
/// nothing in it, it was asked too early or has not heard well: all of it is done once more.
fn describe(hid: &Descriptor, way: &mut Way, room: &mut [u8]) -> Result<duffos_hid::Descriptor, Trouble> {
    let longest = usize::from(hid.longest_input).min(MOST_INPUT);
    let mut again = 1..DESCRIBE_TRIES;
    loop {
        hid.start(way, &mut room[..longest])?;
        let described = duffos_hid::parse(hid.read_report_descriptor(way, room)?);
        if described.as_ref().is_ok_and(|described| !described.fields.is_empty()) || again.next().is_none() {
            return described.map_err(Trouble::Damaged);
        }
    }
}

impl Device {
    /// Gets a device to report, and says in the log what it is.
    fn start(way: &mut Way, place: &Place) -> Result<Self, Trouble> {
        let hid = Descriptor::read(way, place.register)?;
        let mut room = room::zeros(MAX_BYTES)?;
        let described = describe(&hid, way, &mut room)?;
        // The standard has the host read as much as the device says that its longest report has.
        let report = room::zeros(hid.input_bytes(described.longest(FieldKind::Input), MOST_INPUT))?;

        let roles = duffos_hid::roles(&described);
        let mut settings = Settings { way, hid: &hid, room: &mut room };
        for role in &roles {
            if let Role::TouchScreen(map) = role {
                // One that does not take it is listened to all the same.
                let _ = duffos_hid::set_up_screen(&described, map, &mut settings);
            }
        }
        let (mut input, map) = Input::new(roles);
        let mut reminder = None;
        if let Some(map) = map {
            match duffos_hid::set_up(&described, &map, &mut settings) {
                Ok(facts) => {
                    input.use_touchpad(map.clone(), &facts);
                    // One that denies it already now would be told for ever.
                    if duffos_hid::is_set_up(&described, &map, &mut settings) {
                        reminder = Some(Reminder { described, map, asked_ms: time::uptime_ms(), was_said: false });
                    }
                }
                Err(trouble) if input.moves_the_pointer() => {
                    log_info!("I2C touchpad {} stays a mouse: it cannot be told to say where the fingers are ({trouble})", place.name);
                }
                Err(trouble) => return Err(Trouble::Touchpad(trouble)),
            }
        }
        if input.is_unknown() {
            return Err(Trouble::Unknown);
        }
        let mut device = Self { hid, input, line: None, report, room, reminder };
        device.line = place.line.and_then(|line| listen(way.number, line, &place.name));
        for (driver, how) in device.input.drivers() {
            match &device.line {
                Some(irq) => log_ok!("Started {driver} for {} on I2C ({how}, {})", place.name, Interrupting(irq.mode())),
                None => log_ok!("Started {driver} for {} on I2C ({how}, read {} times a second)", place.name, 1_000 / Pace::QUICK_MS),
            }
        }
        Ok(device)
    }

    /// Asks the device for a report and does what it says. Returns whether there was one; an error
    /// is what it has done instead.
    fn look(&mut self, way: &Way) -> Result<bool, i2c_hid::Trouble> {
        way.bus.exchange(way.address, &[], &mut self.report)?;
        match answer(&self.report) {
            Answer::Nothing => Ok(false),
            Answer::Report(report) => {
                self.input.report(report);
                Ok(true)
            }
            Answer::Rubbish(length) => Err(i2c_hid::Trouble::Rubbish(length)),
        }
    }

    /// Asks a touchpad that may have begun anew by itself whether it still is one, and tells it again
    /// if it is not.
    fn remind(&mut self, way: &mut Way, name: &str) {
        let now = time::uptime_ms();
        let Some(reminder) = self.reminder.as_mut().filter(|reminder| now.saturating_sub(reminder.asked_ms) >= DOUBT_MS) else {
            return;
        };
        reminder.asked_ms = now;
        let Reminder { described, map, was_said, .. } = reminder;
        let mut settings = Settings { way, hid: &self.hid, room: &mut self.room };
        if duffos_hid::is_set_up(described, map, &mut settings) {
            return;
        }
        // What was held down is said by nobody any more.
        self.input.release_all();
        let told = duffos_hid::set_up(described, map, &mut settings);
        if core::mem::replace(was_said, true) {
            return;
        }
        match told {
            Ok(_) => log_info!("The I2C touchpad {name} has begun anew by itself and was told once more to be one"),
            Err(trouble) => log_info!("The I2C touchpad {name} has begun anew by itself and plays a mouse now: {trouble}"),
        }
    }

    /// Whether the last report is none of the touchpad, as far as it is one.
    fn is_of_another(&self) -> bool {
        let report = if let Answer::Report(report) = answer(&self.report) { Some(report) } else { None };
        self.reminder.as_ref().zip(report).is_some_and(|(reminder, report)| !reminder.map.is_report(report))
    }

    /// The device has done something else than to answer. Returns how the work with it ends, if it
    /// is not worth going on.
    fn judge(&self, way: &mut Way, register: u16, trust: &mut Trust, has_interrupted: bool, trouble: i2c_hid::Trouble) -> Option<End> {
        let occasion = match self.line {
            Some(_) if has_interrupted => Occasion::Called,
            Some(_) => Occasion::InCase,
            None => Occasion::NoLine,
        };
        let (verdict, why) = match trust.wrong(occasion, &trouble) {
            // Its descriptor it has to have ready whether there is news or not.
            Verdict::Ask => match Descriptor::read(way, register) {
                Ok(_) => {
                    trust.right(false);
                    return None;
                }
                Err(i2c_hid::Trouble::Stopped) => return Some(End::Stopped),
                Err(why) => (trust.is_gone(), why),
            },
            verdict => (verdict, trouble),
        };
        match verdict {
            Verdict::GoOn | Verdict::Ask => None,
            Verdict::StartAnew => Some(End::Anew(why)),
            Verdict::GiveUp => Some(End::Broken(why)),
        }
    }

    /// Fetches the reports as long as there is somebody who wants them.
    fn work(&mut self, way: &mut Way, place: &Place, trust: &mut Trust) -> End {
        let name = place.name.as_str();
        let mut pace = Pace::new(time::uptime_ms());
        // So many times in a row there was news without an interrupt, and an interrupt without news.
        let (mut silent, mut idle) = (0, 0);
        let mut is_news = false;
        let mut looked_ms = 0;
        loop {
            let now = time::uptime_ms();
            self.input.tick(now);
            self.show_lights(way, name);
            let ms = match self.line {
                _ if self.input.waits() => Pace::QUICK_MS,
                // The next one may come before the line has been let through.
                Some(_) if is_news => Pace::QUICK_MS,
                Some(_) => LOOK_AGAIN_MS,
                None => pace.next_ms(now, saves_power()),
            };
            // How often it is asked counts from one time to the next. Where the controller does not interrupt
            // the asking itself takes a hundredth of a second.
            let ms = if self.line.is_some() { ms } else { ms.saturating_sub(now - looked_ms) };
            let has_interrupted = ms > 0 && WAKE[way.number].wait(ms);
            if is_stopping() {
                return End::Stopped;
            }
            looked_ms = time::uptime_ms();
            let looked = self.look(way);
            if let Some(irq) = &self.line {
                // Now that the device was asked it has let go of the line, unless there is more.
                irq::let_through(irq);
            }
            is_news = matches!(looked, Ok(true));
            if has_interrupted && matches!(looked, Ok(false)) || is_news && self.is_of_another() {
                self.remind(way, name);
            }
            match looked {
                Ok(is_report) => trust.right(is_report),
                Err(trouble) => {
                    if let Some(end) = self.judge(way, place.register, trust, has_interrupted, trouble) {
                        return end;
                    }
                }
            }
            if is_news {
                pace.heard(time::uptime_ms());
            }
            match (has_interrupted, is_news) {
                (true, true) => (silent, idle) = (0, 0),
                (true, false) => idle += 1,
                (false, true) => silent += 1,
                (false, false) => {}
            }
            if (silent >= MOST_SILENT || idle >= MOST_IDLE)
                && let Some(irq) = self.line.take()
            {
                let what = if silent >= MOST_SILENT { "does not arrive" } else { "comes without anything to report" };
                log_info!("The interrupt of the I2C input device {name} ({}) {what}; it is read again and again instead", irq.mode());
                irq::detach(irq);
            }
        }
    }

    /// Has the lights of a keyboard follow its lock keys.
    fn show_lights(&mut self, way: &mut Way, name: &str) {
        let Some(lights) = self.input.lights_to_send() else {
            return;
        };
        if let Err(trouble) = self.hid.send(way, Kind::Output, lights.number, &lights.bytes, &mut self.room) {
            log_info!("The lights of the lock keys of the I2C keyboard {name} cannot be set: {trouble}");
        }
    }
}

/// Whether the computer runs on its battery.
fn saves_power() -> bool {
    let status = devices::status();
    status.has_battery && !status.is_plugged_in
}

/// What the handler of a line is given: the number of the device, and above it the input at which the
/// line ends, or none if it interrupts by changing.
const INPUT_SHIFT: u32 = 8;
const NO_INPUT: usize = 0xFF_FFFF;

/// Has the line of a device wake its task.
fn listen(number: usize, line: Line, name: &str) -> Option<Irq> {
    let Line { number: gsi, level, active_low } = line;
    let input = if level { irq::input_of(gsi, level, active_low) as usize } else { NO_INPUT };
    let irq = irq::attach_line("I2C input device", gsi, level, active_low, on_line, number | input << INPUT_SHIFT)
        .inspect_err(|error| log_info!("The interrupt of the I2C input device {name} (line {gsi}) cannot be used: {error}"))
        .ok()?;
    if irq.mode() == Mode::Polled {
        irq::detach(irq);
        return None;
    }
    Some(irq)
}

/// A line was pulled. Only the bus can say what for, which takes far too long for a handler, and the
/// device goes on pulling it until it was asked. So the line has to wait until the task has.
fn on_line(context: usize) -> bool {
    let input = context >> INPUT_SHIFT;
    if input != NO_INPUT {
        irq::hold_back(input as u32);
    }
    WAKE[context & ((1 << INPUT_SHIFT) - 1)].raise();
    true
}
