//! The embedded controller: the small computer on the board of most laptops that looks
//! after the battery, the fans, the lid and the keys for the brightness.
//!
//! How one talks to it is in [`duffos_kcore::ec`]. Here is where it is in this computer,
//! and its two registers. The tables of the firmware read and write its 256 bytes like
//! memory, by way of [`KernelHost`], which is all that a battery needs. And it has an
//! event of its own. When that is raised the controller is asked what has happened, and
//! answers with the number of a method ([`hear`]).
//!
//! It is found in one of two places: a table of its own, ECDT, says where it is before any
//! device has been started ([`connect_early`]); on most computers only the device in the
//! tables does ([`connect`]).
//!
//! # Its event and our own questions
//!
//! A controller raises its event not only when something has happened, but also when it
//! has taken a byte and when it has an answer. The system waits for those by looking, so
//! the event is not let through while a question is under way ([`events::hold`]).
//! Afterwards a look at the status says whether there was more to it.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use duffos_aml::{Error, Fault, Machine, NodeId, Resource, Role, Started, Value};
use duffos_kcore::acpi::{AddressSpace, GenericAddress, parse_ecdt};
use duffos_kcore::ec::{Asker, NoAnswer, Pause, Registers, Transaction};

use super::events;
use super::host::KernelHost;
use super::registers::Reached;
use crate::klog::log_warn;
use crate::{task, time};

/// The space of its 256 bytes, by its number in a table.
const SPACE: u8 = 3;
/// Bit of what a device says about itself (`_STA`): it is there.
const PRESENT: u32 = 1 << 0;
/// Why there is a controller and no driver for it.
const NOWHERE: &str = "the firmware does not say where its registers are";

/// Whether there is a controller that can be asked, how many times it has answered, and
/// how much of that was something that has happened.
static IS_THERE: AtomicBool = AtomicBool::new(false);
static ANSWERS: AtomicU64 = AtomicU64::new(0);
static NEWS: AtomicU64 = AtomicU64::new(0);

struct Ports {
    data: Reached,
    /// The status, when it is read.
    command: Reached,
}

impl Ports {
    /// The way to them. The tables may name only what does not belong to the kernel.
    fn reach(host: &KernelHost, place: &Place) -> Result<Self, String> {
        match (host.register(&place.data), host.register(&place.command)) {
            (Some(data), Some(command)) => Ok(Self { data, command }),
            _ => Err(format!("its registers at {:#x} and {:#x} belong to the system", place.data.address, place.command.address)),
        }
    }
}

impl Registers for Ports {
    fn status(&mut self) -> u8 {
        self.command.read() as u8
    }

    fn write_command(&mut self, command: u8) {
        self.command.write(command.into());
    }

    fn read_data(&mut self) -> u8 {
        self.data.read() as u8
    }

    fn write_data(&mut self, byte: u8) {
        self.data.write(byte.into());
    }

    fn now_us(&mut self) -> u64 {
        time::microseconds(time::stamp())
    }

    fn wait(&mut self, pause: Pause) {
        match pause {
            Pause::StallUs(us) => time::delay_us(us.into()),
            Pause::SleepMs(ms) => task::sleep_ms(ms.into()),
        }
    }
}

pub struct Controller {
    ports: Ports,
    asker: Asker,
    /// The general purpose event that it raises.
    event: Option<u16>,
    /// Its device in the tables, with the methods for what has happened.
    device: Option<NodeId>,
    /// The firmware talks to it, too, while the computer runs (`_GLK`): whoever does
    /// takes the lock that the two share.
    is_shared: bool,
}

/// What a method hears that has asked in vain.
fn fault(answer: NoAnswer) -> Fault {
    if answer.given_up_now {
        log_warn!("Embedded controller — it does not answer; what depends on it (battery, lid) is not used");
    }
    Fault::TimedOut
}

impl Controller {
    /// Carries out a transaction. After the third in a row without an answer the
    /// controller is given up, and every other one fails at once.
    pub(super) fn ask(&mut self, transaction: Transaction) -> Result<u8, Fault> {
        if let Some(event) = self.event {
            events::hold(event);
        }
        let answer = self.asker.carry_out(&mut self.ports, transaction);
        if let Some(event) = self.event {
            // First forgotten, then looked at: what happens in between raises it anew.
            events::forget(event);
            events::let_go(event, self.has_news());
        }
        if answer.is_ok() {
            ANSWERS.fetch_add(1, Ordering::Relaxed);
        }
        answer.map_err(fault)
    }

    /// The firmware has the lock and does not give it back.
    pub(super) fn cannot_be_asked(&mut self) -> Fault {
        fault(self.asker.no_answer())
    }

    /// Whether the lock has to be taken for a question.
    pub(super) fn needs_lock(&self) -> bool {
        self.is_shared && !self.asker.has_given_up()
    }

    fn has_news(&mut self) -> bool {
        self.asker.has_news(&mut self.ports)
    }
}

/// Where the controller is, for the log.
pub struct Place {
    data: GenericAddress,
    command: GenericAddress,
    event: Option<u16>,
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = if self.data.space == AddressSpace::Io { "ports" } else { "registers" };
        write!(f, "{what} {:#x} and {:#x}, ", self.data.address, self.command.address)?;
        match self.event {
            Some(event) => write!(f, "event {event:#x}"),
            None => f.write_str("no event"),
        }
    }
}

/// What has come of looking for the controller.
pub struct Found {
    /// Its device in the tables.
    pub path: String,
    /// `Err` with the reason if the system does not get at it.
    pub place: Result<Place, String>,
    /// What came of telling the devices that they can use it now.
    pub told: Started,
}

/// Where the table ECDT says that the controller is, and the path of its device.
fn early() -> Option<(Place, &'static str)> {
    let table = super::get()?.find(b"ECDT")?;
    let ecdt = parse_ecdt(table.bytes())?;
    Some((Place { data: ecdt.data, command: ecdt.control, event: Some(ecdt.event.into()) }, ecdt.path))
}

/// Uses the controller that the table ECDT tells of, if there is one, from the start on:
/// methods that get the devices ready can ask it then.
pub fn connect_early(machine: &mut Machine, host: &mut KernelHost) {
    if let Some((place, path)) = early()
        && let Ok(ports) = Ports::reach(host, &place)
    {
        host.controller = Some(Controller { ports, asker: Asker::new(), event: place.event, device: machine.find(path), is_shared: false });
        machine.connect_region(host, SPACE);
    }
}

/// Finds the device of the controller and what it says about itself. `None` if this
/// computer has none.
pub fn connect(machine: &mut Machine, host: &mut KernelHost) -> Option<Found> {
    let early = early().filter(|_| host.controller.is_some());
    let known = host.controller.as_ref().and_then(|controller| controller.device);
    let devices: Vec<NodeId> = machine.devices().collect();
    let is_it = |&device: &NodeId| machine.role(host, device) == Role::Controller && machine.status(host, device) & PRESENT != 0;
    let device = known.or_else(|| devices.into_iter().find(is_it));
    let path = match (device, &early) {
        (Some(device), _) => machine.path(device).to_string(),
        (None, Some((_, path))) => String::from(*path),
        (None, None) => return None,
    };
    Some(match set_up(machine, host, device, early.map(|(place, _)| place)) {
        Ok(place) => Found { path, place: Ok(place), told: machine.connect_region(host, SPACE) },
        Err(why) => Found { path, place: Err(why), told: Started::default() },
    })
}

/// Makes the driver for the controller, with what its device says about it.
fn set_up(machine: &mut Machine, host: &mut KernelHost, device: Option<NodeId>, early: Option<Place>) -> Result<Place, String> {
    let mut number = |name| match machine.evaluate_at(host, device?, name, &[]) {
        Ok(Some(Value::Integer(number))) => Some(number),
        _ => None,
    };
    // There are no more than 256 general purpose events.
    let event = number("_GPE").and_then(|event| u8::try_from(event).ok()).map(u16::from);
    let is_shared = number("_GLK") == Some(1);
    let place = match (early, device) {
        (Some(early), _) => Place { event: event.or(early.event), ..early },
        (None, Some(device)) => {
            let (data, command) = registers_of(machine, host, device)?;
            Place { data, command, event }
        }
        (None, None) => return Err(NOWHERE.into()),
    };
    let ports = Ports::reach(host, &place)?;
    // The one that was used so far may have been silent already.
    let asker = host.controller.take().map_or(Asker::new(), |controller| controller.asker);
    host.controller = Some(Controller { ports, asker, event: place.event, device, is_shared });
    IS_THERE.store(true, Ordering::Relaxed);
    Ok(place)
}

/// Where its device says that its two registers are: the first is that for data.
fn registers_of(machine: &mut Machine, host: &mut KernelHost, device: NodeId) -> Result<(GenericAddress, GenericAddress), String> {
    let resources = machine.resources(host, device).map_err(|error| error.to_string())?;
    let mut ports = resources.iter().filter_map(|resource| match resource {
        &Resource::Io { base, .. } => Some(GenericAddress { space: AddressSpace::Io, bit_width: 8, address: base.into() }),
        _ => None,
    });
    match (ports.next(), ports.next()) {
        (Some(data), Some(command)) => Ok((data, command)),
        _ => Err(NOWHERE.into()),
    }
}

/// The event of the controller, if it has one and answers.
pub fn event(host: &KernelHost) -> Option<u16> {
    host.controller.as_ref().filter(|controller| !controller.asker.has_given_up())?.event
}

/// Whether the controller has something to say.
pub fn has_news(host: &mut KernelHost) -> bool {
    host.controller.as_mut().is_some_and(Controller::has_news)
}

/// Something that the controller has said.
pub struct News {
    /// What has happened: the number of a method, `_Q1D` for 0x1d.
    pub number: u8,
    /// What came of that method, and whether the tables have it at all.
    pub outcome: Result<bool, Error>,
}

/// Asks the controller what has happened, and runs the method for that. `None` if nothing
/// has, or if it does not answer.
pub fn hear(machine: &mut Machine, host: &mut KernelHost) -> Option<News> {
    if !has_news(host) {
        return None;
    }
    let number = host.ask_controller(Transaction::query()).ok().filter(|&number| number != 0)?;
    NEWS.fetch_add(1, Ordering::Relaxed);
    let outcome = match host.controller.as_ref()?.device {
        Some(device) => machine.evaluate_at(host, device, &format!("_Q{number:02X}"), &[]).map(|answer| answer.is_some()),
        None => Ok(false),
    };
    Some(News { number, outcome })
}

/// How often the controller has answered, and how often it has said that something has
/// happened. `None` if there is none.
pub fn counts() -> Option<(u64, u64)> {
    IS_THERE.load(Ordering::Relaxed).then(|| (ANSWERS.load(Ordering::Relaxed), NEWS.load(Ordering::Relaxed)))
}
