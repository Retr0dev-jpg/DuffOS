//! What is connected where: the ports, the devices on them, and how a device
//! comes and goes.
//!
//! Every port with a device is reset, the device gets an address and is asked
//! what it is, and the drivers take what they know ([`class::find_drivers`]).
//! That happens once while the system starts, and again whenever a port reports
//! a change ([`scan`]). What there is on the ports is kept in [`PORTS`].
//!
//! There are ports of the controllers and ports of hubs. The first are
//! registers, and this file knows what to do with them; for the others there is
//! [`super::hub`], which says when a device came or went. From there on it is
//! the same for both. The controllers come first, then the hubs on their ports,
//! then the hubs behind those. If a hub goes, everything behind it goes too.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt::{self, Write};
use core::sync::atomic::Ordering;

use duffos_fs::disk;
use duffos_kcore::usb::configuration::{self, CONFIGURATION_HEADER_BYTES, MAX_CONFIGURATION_BYTES};
use duffos_kcore::usb::hub::PortFault;
use duffos_kcore::usb::path::{MAX_HUBS, Path};
use duffos_kcore::usb::{self as layout, ClassCode, DescriptorError, Kind, Setup, Speed, UsbString, descriptor};
use duffos_kcore::xhci::{LINK_COMPLIANCE, LINK_INACTIVE, PortStatus, speed_id};

use crate::drivers::disk::pci_path;
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::room;
use crate::sync::Mutex;
use crate::task;
use crate::time::{self, Deadline};

use super::class::{self, DeviceInfo, Function, Stage};
use super::hub::{self, Hub, News};
use super::programs;
use super::xhci::{self, Connection, DeviceId, EndpointSpec, UsbError};
use super::{CONTROLLERS, poll};

/// How long the driver waits at least for devices to show up after the
/// controllers were started, how long the ports have to be quiet before
/// it goes on, and how long it waits at most.
const SETTLE_MIN_MS: u64 = 150;
const SETTLE_QUIET_MS: u64 = 100;
const SETTLE_MAX_MS: u64 = 2_000;
/// The same for the ports of hubs: how long nothing must have come up on them,
/// and how much longer it may take for each hub in a row. A device has a tenth of
/// a second to show up after its port got power (USB 2.0, section 7.1.7.3). But a
/// stick is a small computer that has to start, a slow one takes longer, and if it
/// is the disk with the system, everything depends on it.
const HUB_QUIET_MS: u64 = 500;
const HUB_SETTLE_MAX_MS: u64 = 1_000;
/// Time a new connection has to last before the device is talked to.
const DEBOUNCE_MS: u64 = 100;
/// Time a port gets to finish a reset.
const PORT_RESET_TIMEOUT_MS: u64 = 1_000;
/// Time a device gets after the reset of its port before it is addressed.
const RESET_RECOVERY_MS: u64 = 20;
/// Time a device gets to settle at its new address before it is asked
/// what it is.
const ADDRESS_RECOVERY_MS: u64 = 10;
/// Link state of a USB 3 port that is still finding out what is connected.
const LINK_POLLING: u8 = 7;
/// Most configurations of a device that are looked at. Hardly any device has
/// more than two.
const MAX_CONFIGURATIONS: u8 = 8;

/// Where a device is connected: a controller, and the way from there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub host: u8,
    pub path: Path,
}

impl Place {
    /// The same place, as the list of the disks has it.
    pub fn for_disk(&self) -> disk::Place {
        let location = poll(|hosts| hosts.get(self.host as usize).map(|host| host.location()));
        location.map_or(disk::Place::Unknown, |location| disk::Place::Usb {
            pci: pci_path(location),
            ports: self.path.ports().to_vec(),
        })
    }
}

impl fmt::Display for Place {
    /// The number of the port, and those of the hubs on the way if there are
    /// any. If the computer has more than one xHCI controller, the number of
    /// the controller comes first: `1.3`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if CONTROLLERS.load(Ordering::Relaxed) > 1 {
            write!(f, "{}.", self.host)?;
        }
        write!(f, "{}", self.path)
    }
}

/// The status of the port of the controller that leads to a place.
fn port_status(place: Place) -> Option<PortStatus> {
    poll(|hosts| {
        let host = hosts.get(place.host as usize).filter(|host| host.usable())?;
        Some(host.port_status(place.path.root_port()))
    })
}

fn port_write(place: Place, bits: u32) {
    poll(|hosts| {
        if let Some(host) = hosts.get(place.host as usize).filter(|host| host.usable()) {
            host.port_write(place.path.root_port(), bits);
        }
    });
}

/// Whether a device is connected right now to the port of the controller that
/// leads to a place.
fn port_connected(place: Place) -> bool {
    port_status(place).is_some_and(|status| status.connected())
}

/// Whether the device that was found at a place is there still, and no other one:
/// if not, it is taken out of use when its port is looked at next. `hub` is the
/// hub it is connected to; without one it is the port of the controller that is
/// asked.
pub fn is_still_there(place: Place, hub: Option<DeviceId>) -> bool {
    match (hub, place.path.ports()) {
        (Some(hub), &[.., port]) => hub::still_connected(hub, port),
        _ => port_status(place)
            .is_some_and(|status| status.connected() && status.changes() & PortStatus::CONNECT_CHANGE == 0),
    }
}

/// Waits until the status of a port satisfies `done`.
fn wait_for_port(place: Place, timeout_ms: u64, done: impl Fn(PortStatus) -> bool) -> Option<PortStatus> {
    let deadline = Deadline::after_ms(timeout_ms);
    loop {
        // The clock first: other tasks may run between the two.
        let late = deadline.expired();
        let status = port_status(place)?;
        if done(status) {
            return Some(status);
        }
        if late {
            return None;
        }
        xhci::rest_until_port_changes(place.host);
    }
}

/// Waits until the devices that are plugged in have shown up at the ports.
pub fn wait_for_devices() {
    let fingerprint = || {
        poll(|hosts| {
            let mut sum = 0u64;
            let mut busy = false;
            for host in hosts.iter().filter(|host| host.usable()) {
                for port in 1..=host.port_count() {
                    let status = host.port_status(port);
                    sum = sum.wrapping_mul(31).wrapping_add(status.connected() as u64 + 1);
                    let usb3 = host.port_protocol(port).is_some_and(|protocol| protocol.major >= 3);
                    busy |= usb3 && status.link_state() == LINK_POLLING;
                }
            }
            (sum, busy)
        })
    };
    let least = Deadline::after_ms(SETTLE_MIN_MS);
    let most = Deadline::after_ms(SETTLE_MAX_MS);
    let mut quiet = Deadline::after_ms(SETTLE_QUIET_MS);
    let mut last = fingerprint();
    while !most.expired() {
        if least.expired() && quiet.expired() && !last.1 {
            break;
        }
        task::sleep_ms(time::MS_PER_TICK);
        let now = fingerprint();
        if now.0 != last.0 {
            quiet = Deadline::after_ms(SETTLE_QUIET_MS);
        }
        last = now;
    }
}

/// Why a device on a port could not be set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttachError {
    /// The device went away before it was set up. Not a failure.
    Gone,
    PortReset,
    PortNotEnabled,
    Speed(u8),
    Address(UsbError),
    Request(&'static str, UsbError),
    Descriptor(&'static str, DescriptorError),
    ControlPacket(u16),
    NoConfiguration,
    Endpoints(UsbError),
    Configuration(UsbError),
}

impl fmt::Display for AttachError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AttachError::Gone => f.write_str("it was unplugged while it was being set up"),
            AttachError::PortReset => f.write_str("its port did not finish the reset"),
            AttachError::PortNotEnabled => f.write_str("its port is not enabled after the reset"),
            AttachError::Speed(id) => write!(f, "its port reports a speed the driver does not know (number {id})"),
            AttachError::Address(error) => write!(f, "it could not be given an address: {error}"),
            AttachError::Request(what, error) => write!(f, "its {what} could not be read: {error}"),
            AttachError::Descriptor(what, error) => write!(f, "its {what} cannot be used: {error}"),
            AttachError::ControlPacket(bytes) => {
                write!(f, "it gives {bytes} bytes as the size of its control packets, which cannot be")
            }
            AttachError::NoConfiguration => f.write_str("it has no configuration"),
            AttachError::Endpoints(error) => write!(f, "its endpoints could not be set up: {error}"),
            AttachError::Configuration(error) => write!(f, "it did not take its configuration: {error}"),
        }
    }
}

/// Resets the port of a device, which makes the device ready to be given
/// an address, and returns the status of the port afterwards.
fn reset_port(place: Place) -> Result<PortStatus, AttachError> {
    let protocol = poll(|hosts| hosts.get(place.host as usize)?.port_protocol(place.path.root_port()));
    let usb3 = protocol.is_some_and(|protocol| protocol.major >= 3);
    // A USB 3 port needs a moment to find out what is connected to it.
    let status = wait_for_port(place, PORT_RESET_TIMEOUT_MS, |status| !usb3 || status.link_state() != LINK_POLLING)
        .or_else(|| port_status(place))
        .ok_or(AttachError::Gone)?;
    if !status.connected() {
        return Err(AttachError::Gone);
    }
    // A USB 3 link that broke down only comes back with a warm reset.
    let warm = usb3 && matches!(status.link_state(), LINK_INACTIVE | LINK_COMPLIANCE);
    port_write(place, if warm { PortStatus::WARM_RESET } else { PortStatus::RESET });
    let finished = wait_for_port(place, PORT_RESET_TIMEOUT_MS, |status| {
        !status.resetting() && status.changes() & PortStatus::RESET_CHANGE != 0
    });
    let Some(status) = finished else {
        return Err(if port_connected(place) { AttachError::PortReset } else { AttachError::Gone });
    };
    port_write(place, status.changes());
    task::sleep_ms(RESET_RECOVERY_MS);
    let status = port_status(place).ok_or(AttachError::Gone)?;
    if !status.connected() {
        return Err(AttachError::Gone);
    }
    if !status.enabled() {
        return Err(AttachError::PortNotEnabled);
    }
    if status.speed().is_none() {
        return Err(AttachError::Speed(status.speed_id()));
    }
    Ok(status)
}

fn read_descriptor(id: DeviceId, kind: u8, index: u8, language: u16, buffer: &mut [u8]) -> Result<usize, UsbError> {
    xhci::control(id, Setup::get_descriptor(kind, index, language, buffer.len() as u16), &[], buffer)
}

/// Reads a string of a device in US English. A device that does not give
/// it is none the worse for it.
fn read_string(id: DeviceId, index: u8) -> Option<UsbString> {
    let mut buffer = [0u8; 255];
    let bytes = read_descriptor(id, descriptor::STRING, index, layout::LANGUAGE_ENGLISH_US, &mut buffer).ok()?;
    layout::parse_string(&buffer[..bytes])
}

/// Reads the configuration with the given index, whole and as the device sends
/// it: its length first, then all of it. Returns the value that selects it, and
/// its bytes.
fn read_configuration(id: DeviceId, index: u8) -> Result<(u8, Vec<u8>), AttachError> {
    const CONFIGURATION: &str = "configuration descriptor";
    let refused = |error| AttachError::Request(CONFIGURATION, error);
    let damaged = |error| AttachError::Descriptor(CONFIGURATION, error);

    let mut start = [0u8; CONFIGURATION_HEADER_BYTES];
    let bytes = read_descriptor(id, descriptor::CONFIGURATION, index, 0, &mut start).map_err(refused)?;
    let header = configuration::parse_configuration_header(&start[..bytes]).map_err(damaged)?;
    let mut data = room::zeros(header.total_bytes.min(MAX_CONFIGURATION_BYTES)).map_err(|_| refused(UsbError::OutOfMemory))?;
    let bytes = read_descriptor(id, descriptor::CONFIGURATION, index, 0, &mut data).map_err(refused)?;
    data.truncate(bytes);
    let header = configuration::check_configuration(&data).map_err(damaged)?;
    data.truncate(header.total_bytes);
    Ok((header.value, data))
}

/// A device that has an address and has said what it is.
struct Attached {
    info: Arc<DeviceInfo>,
    functions: Vec<Box<dyn Function>>,
    /// The interfaces that the functions have, and what each of those is.
    taken: Vec<(u8, &'static str)>,
    /// What the interfaces are that have no driver.
    others: Vec<ClassCode>,
}

impl Attached {
    /// What the device does, for the log: `keyboard, mouse`.
    fn functions_text(&self) -> String {
        let mut text = String::new();
        for function in &self.functions {
            if !text.is_empty() {
                text.push_str(", ");
            }
            text.push_str(function.description());
        }
        match self.others.len() {
            0 => {}
            1 => text.push_str(" (and 1 interface without a driver)"),
            count => {
                let _ = write!(text, " (and {count} interfaces without a driver)");
            }
        }
        text
    }

    /// Whether DuffOS can do something with the device.
    fn is_of_use(&self) -> bool {
        !self.functions.is_empty()
    }

    /// Whether it is kept ready, because DuffOS or a program can do something with it.
    fn stays(&self) -> bool {
        self.is_of_use() || programs::have_a_use_for(&self.info, &self.taken)
    }

    /// Whether it has a camera that a program can take.
    fn has_a_camera(&self) -> bool {
        self.others.iter().any(|code| code.class == layout::class::VIDEO) && programs::have_a_use_for(&self.info, &self.taken)
    }

    /// Says in the log what was found.
    fn announce(&self) {
        let (label, speed, place) = (self.info.label(), self.info.speed.name(), self.info.place);
        if self.has_a_camera() {
            log_ok!("Found a camera on USB port {place}: {label}, {speed}");
            if !self.is_of_use() {
                return;
            }
        }
        if self.is_of_use() {
            log_ok!("Detected USB device on port {place}: {label}, {speed}, {}", self.functions_text());
        } else if self.others.iter().any(|code| code.kind() == Kind::Hub) {
            let reason = if hub::is_last_in_a_row(&place.path) {
                "more than five hubs in a row"
            } else {
                "it has no way to report changes on its ports"
            };
            log_warn!("USB hub on port {place} ({label}, {speed}) — {reason}; the devices behind it are not reached");
        } else {
            let what = self.others.first().map_or("function without a driver", |code| code.description());
            log_info!("USB device on port {place} is not used: {label}, {speed}, {what}");
        }
    }

    /// Says in the log that the device is gone, and has its functions end. One that is not of
    /// use is worth a line only if a program thinks otherwise.
    fn say_removed(&mut self) {
        let place = self.info.place;
        let programs = programs::remove(place);
        if self.is_of_use() {
            log_info!("USB device on port {place} was removed: {}, {}", self.info.label(), self.functions_text());
        }
        if let Some(programs) = programs {
            log_info!("USB device on port {place} was removed while in use: {}, {programs}", self.info.label());
        }
        for function in &mut self.functions {
            function.removed(&self.info);
        }
    }

    /// Gives what the controller keeps for the device back.
    fn close(self) {
        let place = self.info.place;
        if let Err(error) = xhci::close_device(self.info.id)
            && error != UsbError::Controller
        {
            log_warn!("USB port {place} — the controller did not let go of the removed device: {error}");
        }
    }

    /// Its function as a hub, if it is one.
    fn as_hub(&mut self) -> Option<&mut Hub> {
        self.functions.iter_mut().find_map(|function| function.as_hub())
    }
}

/// Takes devices that are gone out of use, all at once: a hub, and everything
/// that was behind it.
fn detach(records: impl Iterator<Item = Record>) {
    let mut devices: Vec<Attached> = records
        .filter_map(|Record { place, device }| {
            if device.is_none() {
                programs::remove(place);
            }
            device
        })
        .collect();
    // In the order of their ports: a hub, and right after it what was behind it.
    devices.sort_by(|one, other| one.info.place.path.ports().cmp(other.info.place.path.ports()));
    devices.iter_mut().for_each(Attached::say_removed);
    // Now whoever still waits for one of them is let go. Not before: on another
    // processor they may be quicker to say in the log what has failed than this
    // one is to say why.
    devices.iter().for_each(|device| xhci::mark_removed(device.info.id));
    // The other way round, so that no device is left behind a hub that the
    // controller has forgotten.
    devices.into_iter().rev().for_each(Attached::close);
}

/// Asks a device that has an address what it is, and sets up the
/// interfaces DuffOS has a driver for.
fn describe(id: DeviceId, connection: &Connection, came_late: bool) -> Result<Attached, AttachError> {
    const DEVICE: &str = "device descriptor";
    let &Connection { place, hub, speed, .. } = connection;

    let mut device = [0u8; layout::DEVICE_DESCRIPTOR_BYTES];
    if speed == Speed::Full {
        // A full-speed device says how large the packets of its control
        // endpoint are in the first eight bytes of its descriptor, which
        // fit into the smallest packet there is.
        let bytes = read_descriptor(id, descriptor::DEVICE, 0, 0, &mut device[..8])
            .map_err(|error| AttachError::Request(DEVICE, error))?;
        let size = layout::control_packet_size(&device[..bytes])
            .map_err(|error| AttachError::Descriptor(DEVICE, error))?;
        if !matches!(size, 8 | 16 | 32 | 64) {
            return Err(AttachError::ControlPacket(size));
        }
        if size != speed.default_control_packet() {
            xhci::set_control_packet(id, size).map_err(AttachError::Endpoints)?;
        }
    }
    let bytes = read_descriptor(id, descriptor::DEVICE, 0, 0, &mut device)
        .map_err(|error| AttachError::Request(DEVICE, error))?;
    let device = layout::parse_device_descriptor(&device[..bytes])
        .map_err(|error| AttachError::Descriptor(DEVICE, error))?;
    if device.configurations == 0 {
        return Err(AttachError::NoConfiguration);
    }

    let (mut value, configuration) = read_configuration(id, 0)?;
    let name = match device.product_string {
        0 => None,
        index => read_string(id, index),
    };
    let mut info = DeviceInfo {
        id,
        place,
        hub,
        speed,
        code: ClassCode { class: device.class, subclass: device.subclass, protocol: device.protocol },
        vendor: device.vendor_id,
        product: device.product_id,
        name,
        configuration,
        came_late,
    };
    let (mut claims, mut others) = class::find_drivers(&info);
    // Some devices put what everybody can use into another configuration and
    // begin with one for the driver of their maker. If nobody wants any, the
    // first one says what the device is; what is wrong with the others does not
    // matter then.
    let mut further = 1..device.configurations.min(MAX_CONFIGURATIONS);
    while claims.is_empty()
        && let Some(index) = further.next()
        && let Ok((its_value, configuration)) = read_configuration(id, index)
    {
        let before = core::mem::replace(&mut info.configuration, configuration);
        let found = class::find_drivers(&info);
        if found.0.is_empty() {
            info.configuration = before;
        } else {
            value = its_value;
            (claims, others) = found;
        }
    }

    let taken = claims
        .iter()
        .flat_map(|claim| claim.interfaces.iter().map(|&number| (number, claim.function.description())))
        .collect();
    if !claims.is_empty() {
        let endpoints: Vec<EndpointSpec> = claims.iter().flat_map(|claim| claim.endpoints.iter().copied()).collect();
        xhci::add_endpoints(id, &endpoints).map_err(AttachError::Endpoints)?;
        xhci::control(id, Setup::set_configuration(value), &[], &mut []).map_err(AttachError::Configuration)?;
    }
    Ok(Attached {
        info: Arc::new(info),
        functions: claims.into_iter().map(|claim| claim.function).collect(),
        taken,
        others,
    })
}

/// Gives a device whose port was just reset an address, and asks it what it is.
fn set_up(connection: &Connection, came_late: bool) -> Result<Attached, AttachError> {
    let id = xhci::open_device(connection).map_err(AttachError::Address)?;
    task::sleep_ms(ADDRESS_RECOVERY_MS);
    describe(id, connection, came_late).inspect_err(|_| {
        let _ = xhci::close_device(id);
    })
}

/// Sets up the device on a port of the controller.
fn attach(place: Place, came_late: bool) -> Result<Attached, AttachError> {
    let mut last = AttachError::Gone;
    // Some devices get it right the second time only.
    for _ in 0..2 {
        let status = reset_port(place)?;
        let speed_id = status.speed_id();
        let speed = status.speed().ok_or(AttachError::Speed(speed_id))?;
        match set_up(&Connection { place, hub: None, speed, speed_id }, came_late) {
            Ok(attached) => return Ok(attached),
            Err(error) => last = error,
        }
        if matches!(last, AttachError::Request(_, UsbError::Controller) | AttachError::Address(UsbError::Controller)) {
            break;
        }
    }
    Err(if port_connected(place) { last } else { AttachError::Gone })
}

/// What is known about a place with something on it.
pub struct Record {
    place: Place,
    /// The device, if it is in use or a program can use it. `None` for any other, which
    /// is left alone until it is unplugged.
    device: Option<Attached>,
}

impl Record {
    /// The hub at this place, if there is one in use.
    fn as_hub(&mut self) -> Option<&mut Hub> {
        self.device.as_mut()?.as_hub()
    }
}

/// The places with a device. Only the task that sets devices up takes it:
/// the one that starts the system, and later the USB task.
pub static PORTS: Mutex<Vec<Record>> = Mutex::new("usb-ports", Vec::new());

/// The controllers that run, as (number, ports) pairs.
fn running_hosts() -> Vec<(u8, u8)> {
    poll(|hosts| {
        hosts
            .iter()
            .enumerate()
            .filter(|(_, host)| host.usable())
            .map(|(index, host)| (index as u8, host.port_count()))
            .collect()
    })
}

/// How many ports there are, how many have a device, and how many of those are
/// in use.
pub fn count(records: &[Record]) -> (usize, usize, usize) {
    let ports = running_hosts().iter().map(|&(_, ports)| ports as usize).sum();
    let is_of_use = |record: &&Record| record.device.as_ref().is_some_and(Attached::is_of_use);
    (ports, records.len(), records.iter().filter(is_of_use).count())
}

/// Looks at every port of every controller, and at those of the hubs that have
/// something to report. `starting` says that the system starts; the functions of
/// the devices are started later then, see [`start_functions`].
pub fn scan(records: &mut Vec<Record>, starting: bool) {
    for (host, ports) in running_hosts() {
        for port in 1..=ports {
            let path = Path::root(port);
            scan_port(Place { host, path }, records, starting);
        }
    }
    // The hubs next to a controller first. Those behind them may be new.
    for above in 0..MAX_HUBS {
        for place in hubs_in_use(records).into_iter().filter(|place| place.path.hubs() == above) {
            scan_hub(place, records, starting);
        }
    }
}

/// Where the hubs are that are in use.
fn hubs_in_use(records: &mut [Record]) -> Vec<Place> {
    records.iter_mut().filter_map(|record| record.as_hub().is_some().then_some(record.place)).collect()
}

/// While the system starts: goes on looking behind the hubs until nothing new
/// has come up there for a moment. The disk with the system may be there, and
/// the hub has only just got to know that it is wanted.
pub fn wait_for_hubs(records: &mut Vec<Record>) {
    let began = time::uptime_ms();
    let mut quiet = Deadline::after_ms(HUB_QUIET_MS);
    while let Some(above) = hubs_in_use(records).iter().map(|place| place.path.hubs()).max() {
        let longest = SETTLE_MAX_MS + HUB_SETTLE_MAX_MS * (above as u64 + 1);
        if quiet.expired() || time::uptime_ms() - began >= longest {
            return;
        }
        if hub::has_news() {
            scan(records, true);
            quiet = Deadline::after_ms(HUB_QUIET_MS);
        } else {
            task::sleep_ms(time::MS_PER_TICK);
        }
    }
}

/// Takes a device at a place out of use, and everything that is behind it.
fn detach_from(place: Place, records: &mut Vec<Record>) {
    detach(records.extract_if(.., |record| record.place.host == place.host && place.path.leads_to(&record.place.path)));
}

/// Puts a device to use that was set up, or says why that did not work.
fn take_in(place: Place, result: Result<Attached, AttachError>, records: &mut Vec<Record>, starting: bool) {
    let device = match result {
        Ok(mut device) => {
            device.announce();
            if programs::add(&device.info, &device.taken).is_err() {
                log_warn!("USB device on port {place} — no program can use it: {}", UsbError::OutOfMemory);
            }
            if !device.stays() {
                // Nothing to drive: the slot goes back to the controller.
                let _ = xhci::close_device(device.info.id);
                None
            } else {
                let Attached { info, functions, .. } = &mut device;
                for function in functions.iter_mut().filter(|function| !starting || function.stage() == Stage::Bus) {
                    class::start(function.as_mut(), info);
                }
                Some(device)
            }
        }
        Err(AttachError::Gone) => return,
        Err(error) => {
            log_fail!("USB device on port {place} — {error}");
            None
        }
    };
    records.push(Record { place, device });
}

/// Looks at the ports of the hub at a place that have changed, and acts on it.
fn scan_hub(place: Place, records: &mut Vec<Record>, starting: bool) {
    /// The hub, as long as it is there.
    fn at(place: Place, records: &mut [Record]) -> Option<&mut Hub> {
        records.iter_mut().find(|record| record.place == place)?.as_hub()
    }
    if let Some(hub) = at(place, records) {
        hub.begin_round();
    }
    // Why the device could not be set up that was tried last.
    let mut last = AttachError::Gone;
    while let Some(hub) = at(place, records)
        && let Some((port, news)) = hub.next_news()
    {
        let id = hub.id();
        let Some(path) = place.path.child(port) else {
            // A hub that has nothing behind it is not in use.
            return;
        };
        let its_place = Place { path, ..place };
        match news {
            News::Detach => detach_from(its_place, records),
            News::Attach(speed) => {
                let connection = Connection {
                    place: its_place,
                    hub: Some(id),
                    speed,
                    speed_id: speed_id(speed),
                };
                match set_up(&connection, !starting) {
                    Ok(device) => {
                        if device.stays() {
                            hub.set_up_done(port);
                        } else {
                            hub.leave_alone(port);
                        }
                        take_in(its_place, Ok(device), records, starting);
                    }
                    Err(error) => {
                        last = error;
                        hub.set_up_failed(port);
                    }
                }
            }
            News::GiveUp(fault) => {
                let error = match fault {
                    PortFault::Reset => AttachError::PortReset,
                    PortFault::NotEnabled => AttachError::PortNotEnabled,
                    PortFault::Device => last,
                };
                take_in(its_place, Err(error), records, starting);
            }
        }
    }
}

/// Looks at one port and acts on what changed there: a device that is gone
/// is taken out of use, a new one is set up.
fn scan_port(place: Place, records: &mut Vec<Record>, starting: bool) {
    let Some(status) = port_status(place) else {
        return;
    };
    let changes = status.changes();
    if changes != 0 {
        port_write(place, changes);
    }
    if records.iter().any(|record| record.place == place) {
        // Still the device that is known, unless the port says that
        // something was plugged or unplugged since.
        if status.connected() && changes & PortStatus::CONNECT_CHANGE == 0 {
            return;
        }
        detach_from(place, records);
    }
    if !status.connected() {
        return;
    }
    if !starting {
        // A plug that is being pushed in makes and loses contact a few times.
        task::sleep_ms(DEBOUNCE_MS);
        if !port_connected(place) {
            return;
        }
    }
    take_in(place, attach(place, !starting), records, starting);
}

/// Starts those functions of the devices whose turn it is while the system
/// starts.
pub fn start_functions(stage: Stage) {
    let mut records = PORTS.lock();
    for Attached { info, functions, .. } in records.iter_mut().filter_map(|record| record.device.as_mut()) {
        for function in functions.iter_mut().filter(|function| function.stage() == stage) {
            class::start(function.as_mut(), info);
        }
    }
}

/// Lets every function of every device do its work.
pub fn service(records: &mut [Record]) {
    for Attached { info, functions, .. } in records.iter_mut().filter_map(|record| record.device.as_mut()) {
        for function in functions {
            function.service(info);
        }
    }
}

/// Takes all devices of a controller that is of no more use out of use.
pub fn detach_all(host: u8, records: &mut Vec<Record>) {
    detach(records.extract_if(.., |record| record.place.host == host));
}
