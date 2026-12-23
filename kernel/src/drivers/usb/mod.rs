//! USB: the host controllers, the devices on their ports, and the drivers
//! for the devices DuffOS uses.
//!
//! * [`xhci`]: the host controller driver,
//! * [`hid`]: keyboards and mice in the boot protocol,
//! * [`storage`]: disks and sticks (bulk-only transport, SCSI commands).
//!
//! This module finds out what is connected. Every port with a device is
//! reset, the device gets an address and is asked what it is, and the
//! interfaces DuffOS has a driver for are set up. That happens once while
//! the system starts, and again whenever a port reports a change: a task
//! of its own, the USB task, takes devices that were unplugged out of use
//! and sets up keyboards and mice that were plugged in.
//!
//! Only the ports of the controllers themselves are looked at. A hub is
//! reported and not used, and so is every device behind it.
//!
//! The controllers and the state of the keyboards and mice sit behind one
//! lock that masks interrupts ([`USB`]), because the controllers interrupt
//! and the system tick looks at them. It is never held across anything that
//! waits. What takes time (commands, transfers, setting a device up) runs in a
//! task, between short visits to that lock.

pub mod hid;
pub mod storage;
pub mod xhci;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use duffos_fs::block::{BlockDevice, SECTOR_SIZE};
use duffos_fs::disk::Place;
use duffos_kcore::usb::{
    self as layout, DescriptorError, Endpoint, Function, Setup, Speed, TransferType, UsbString, descriptor,
};
use duffos_kcore::xhci::{EndpointKind, LINK_COMPLIANCE, LINK_INACTIVE, PortStatus, interrupt_interval};

use crate::drivers::{disk, pci};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, TaskError, TaskId};
use crate::time::{self, Deadline};
use crate::util::Mib;

use self::xhci::{DeviceId, EndpointSpec, Handoff, Host, UsbError, XhciError};

/// Most controllers the driver takes over.
const MAX_HOSTS: usize = 8;
/// How long the driver waits at least for devices to show up after the
/// controllers were started, how long the ports have to be quiet before
/// it goes on, and how long it waits at most.
const SETTLE_MIN_MS: u64 = 150;
const SETTLE_QUIET_MS: u64 = 100;
const SETTLE_MAX_MS: u64 = 2_000;
/// Time a new connection has to last before the device is talked to.
const DEBOUNCE_MS: u64 = 100;
/// Time a port gets to finish a reset.
const PORT_RESET_TIMEOUT_MS: u64 = 1_000;
/// Time a device gets after the reset of its port before it is addressed.
const RESET_RECOVERY_MS: u64 = 20;
/// Time a device gets to settle at its new address before it is asked
/// what it is.
const ADDRESS_RECOVERY_MS: u64 = 10;
/// The USB task looks at the ports this often even if nothing was reported.
const SERVICE_PERIOD_MS: u64 = 1_000;
/// Time the USB task gets to finish what it is doing when the system
/// shuts down.
pub const TASK_STOP_TIMEOUT_MS: u64 = 15_000;
/// Link state of a USB 3 port that is still finding out what is connected.
const LINK_POLLING: u8 = 7;
/// Size of the buffer a configuration is read into. What DuffOS drives
/// describes itself in far less.
const CONFIGURATION_BYTES: usize = 1024;

/// The controllers, and the keyboards and mice on them.
struct Usb {
    hosts: Vec<Host>,
    hid: hid::State,
    /// Set when something came up that the USB task has to look at.
    attention: bool,
}

static USB: SpinLock<Usb> = SpinLock::new(
    "usb",
    Usb {
        hosts: Vec::new(),
        hid: hid::State::new(),
        attention: false,
    },
);
/// Whether there is a controller to look at. Read by the system tick.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Number of xHCI controllers the computer has; decides how ports are named.
static CONTROLLERS: AtomicUsize = AtomicUsize::new(0);
/// The USB task, once it runs.
static TASK: SpinLock<Option<TaskId>> = SpinLock::new("usb-task", None);
/// Tells the USB task to end.
static STOP: AtomicBool = AtomicBool::new(false);

/// What is done with a report: the device, the index of the endpoint, and the
/// report.
type OnReport<'a> = &'a mut dyn FnMut(DeviceId, u8, &[u8]);

/// Lets `look` act on what each controller has reported since the last time,
/// presses the keys that are held down, then runs `f` on the shared state.
/// Every access to that state goes through here. `look` returns whether the
/// USB task has to look at something.
fn visit<R>(mut look: impl FnMut(&mut Host, OnReport) -> bool, f: impl FnOnce(&mut Usb) -> R) -> R {
    let (result, attention) = {
        let mut usb = USB.lock();
        let Usb { hosts, hid, attention } = &mut *usb;
        for host in hosts.iter_mut() {
            *attention |= look(host, &mut |id, endpoint, report| hid.on_report(id, endpoint, report));
        }
        hid.repeat_keys(time::uptime_ms());
        *attention |= hid.take_attention();
        let result = f(&mut usb);
        (result, core::mem::take(&mut usb.attention))
    };
    if attention {
        request_attention();
    }
    result
}

/// Runs `f` on the shared state, after what the controllers have reported. So a
/// task that waits for a transfer notices its end also if no interrupt says so,
/// and keeps the reports of the keyboard flowing.
fn poll<R>(f: impl FnOnce(&mut Usb) -> R) -> R {
    visit(|host, on_report| host.process_events(on_report), f)
}

/// Called by the system tick, a hundred times a second, in interrupt
/// context: takes what the controllers have to report that do not interrupt.
/// Those that do are looked at once a second, for an interrupt can get lost,
/// and a controller can break down without a word.
pub fn on_tick() {
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let is_full_second = time::ticks().is_multiple_of(time::TICK_HZ);
    visit(
        |host, on_report| {
            (is_full_second || host.needs_a_look()) && (host.check_health() || host.process_events(on_report))
        },
        |_| (),
    );
}

/// Called when the controller with the number `index` interrupts. Returns
/// whether it was that one.
fn on_interrupt(index: usize) -> bool {
    let mut mine = false;
    visit(
        |host, on_report| {
            if host.index() as usize != index {
                return false;
            }
            let (interrupted, attention) = host.on_interrupt(on_report);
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

/// Names a port: the number of its controller and its number there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortName {
    host: u8,
    port: u8,
}

impl fmt::Display for PortName {
    /// The number of the port. If the computer has more than one xHCI
    /// controller, the number of the controller comes first: `1.3`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if CONTROLLERS.load(Ordering::Relaxed) > 1 {
            write!(f, "{}.{}", self.host, self.port)
        } else {
            write!(f, "{}", self.port)
        }
    }
}

fn port_status(name: PortName) -> Option<PortStatus> {
    poll(|usb| usb.hosts.get(name.host as usize).filter(|host| host.usable()).map(|host| host.port_status(name.port)))
}

fn port_write(name: PortName, bits: u32) {
    poll(|usb| {
        if let Some(host) = usb.hosts.get(name.host as usize).filter(|host| host.usable()) {
            host.port_write(name.port, bits);
        }
    });
}

/// Whether a device is connected to a port right now.
fn port_connected(name: PortName) -> bool {
    port_status(name).is_some_and(|status| status.connected())
}

/// Waits until the status of a port satisfies `done`.
fn wait_for_port(name: PortName, timeout_ms: u64, done: impl Fn(PortStatus) -> bool) -> Option<PortStatus> {
    let deadline = Deadline::after_ms(timeout_ms);
    loop {
        // The clock first: other tasks may run between the two.
        let late = deadline.expired();
        let status = port_status(name)?;
        if done(status) {
            return Some(status);
        }
        if late {
            return None;
        }
        xhci::rest_until_port_changes(name.host);
    }
}

/// An interface DuffOS has a driver for.
enum Bound {
    Input(hid::Interface),
    Storage {
        interface: storage::Interface,
        /// The number of the disk, once it is registered.
        disk: Option<usize>,
    },
}

/// A device that has an address and has said what it is.
struct Attached {
    id: DeviceId,
    speed: Speed,
    vendor: u16,
    product: u16,
    name: Option<UsbString>,
    functions: Vec<Bound>,
    /// Interfaces without a driver, and what the first of them is.
    others: usize,
    first_other: &'static str,
    hub: bool,
}

impl Attached {
    /// What the device is called and who made it: `Name [vendor:product]`.
    fn label(&self) -> String {
        let mut text = String::new();
        match &self.name {
            Some(name) if !name.as_str().is_empty() => text.push_str(name.as_str()),
            _ => text.push_str("device"),
        }
        let _ = write!(text, " [{:04x}:{:04x}]", self.vendor, self.product);
        text
    }

    /// What the device does, for the log: `keyboard, mouse`.
    fn functions_text(&self) -> String {
        let mut text = String::new();
        for function in &self.functions {
            if !text.is_empty() {
                text.push_str(", ");
            }
            text.push_str(match function {
                Bound::Input(interface) => interface.kind.name(),
                Bound::Storage { .. } => "mass storage",
            });
        }
        match self.others {
            0 => {}
            1 => text.push_str(" (and 1 interface without a driver)"),
            count => {
                let _ = write!(text, " (and {count} interfaces without a driver)");
            }
        }
        text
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
fn reset_port(name: PortName) -> Result<PortStatus, AttachError> {
    let usb3 = poll(|usb| usb.hosts.get(name.host as usize).and_then(|host| host.port_protocol(name.port)))
        .is_some_and(|protocol| protocol.major >= 3);
    // A USB 3 port needs a moment to find out what is connected to it.
    let status = wait_for_port(name, PORT_RESET_TIMEOUT_MS, |status| !usb3 || status.link_state() != LINK_POLLING)
        .or_else(|| port_status(name))
        .ok_or(AttachError::Gone)?;
    if !status.connected() {
        return Err(AttachError::Gone);
    }
    // A USB 3 link that broke down only comes back with a warm reset.
    let warm = usb3 && matches!(status.link_state(), LINK_INACTIVE | LINK_COMPLIANCE);
    port_write(name, if warm { PortStatus::WARM_RESET } else { PortStatus::RESET });
    let finished = wait_for_port(name, PORT_RESET_TIMEOUT_MS, |status| {
        !status.resetting() && status.changes() & PortStatus::RESET_CHANGE != 0
    });
    let Some(status) = finished else {
        return Err(if port_connected(name) { AttachError::PortReset } else { AttachError::Gone });
    };
    port_write(name, status.changes());
    task::sleep_ms(RESET_RECOVERY_MS);
    let status = port_status(name).ok_or(AttachError::Gone)?;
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

/// The packets beyond the first that an endpoint moves in one go, as the
/// controller wants to know it.
fn burst(speed: Speed, endpoint: &Endpoint) -> u8 {
    match (speed, endpoint.transfer_type()) {
        (Speed::Super, _) => endpoint.max_burst,
        (Speed::High, TransferType::Interrupt) => endpoint.extra_transactions(),
        _ => 0,
    }
}

/// Asks a device that has an address what it is, and sets up the
/// interfaces DuffOS has a driver for.
fn describe(id: DeviceId, speed: Speed) -> Result<Attached, AttachError> {
    const DEVICE: &str = "device descriptor";
    const CONFIGURATION: &str = "configuration descriptor";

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

    // The first configuration: its length first, then all of it.
    let mut data = [0u8; CONFIGURATION_BYTES];
    let bytes = read_descriptor(id, descriptor::CONFIGURATION, 0, 0, &mut data[..layout::CONFIGURATION_HEADER_BYTES])
        .map_err(|error| AttachError::Request(CONFIGURATION, error))?;
    let total = layout::configuration_total_length(&data[..bytes])
        .map_err(|error| AttachError::Descriptor(CONFIGURATION, error))? as usize;
    let wanted = total.clamp(layout::CONFIGURATION_HEADER_BYTES, CONFIGURATION_BYTES);
    let bytes = read_descriptor(id, descriptor::CONFIGURATION, 0, 0, &mut data[..wanted])
        .map_err(|error| AttachError::Request(CONFIGURATION, error))?;
    let configuration =
        layout::parse_configuration(&data[..bytes]).map_err(|error| AttachError::Descriptor(CONFIGURATION, error))?;

    let name = match device.product_string {
        0 => None,
        index => read_string(id, index),
    };
    let mut attached = Attached {
        id,
        speed,
        vendor: device.vendor_id,
        product: device.product_id,
        name,
        functions: Vec::new(),
        others: configuration.skipped_interfaces,
        first_other: "function without a driver",
        hub: false,
    };
    let mut specs = Vec::new();
    for interface in configuration.interfaces() {
        let interrupt = interface.find_endpoint(TransferType::Interrupt, true);
        let bulk_in = interface.find_endpoint(TransferType::Bulk, true);
        let bulk_out = interface.find_endpoint(TransferType::Bulk, false);
        let bulk = |endpoint: &Endpoint, kind| EndpointSpec {
            address: endpoint.address,
            kind,
            max_packet: endpoint.packet_size(),
            max_burst: burst(speed, endpoint),
            interval: 0,
            report_bytes: 0,
        };
        match (interface.function(), interrupt, bulk_in, bulk_out) {
            (function @ (Function::Keyboard | Function::Mouse), Some(endpoint), _, _) => {
                let spec = EndpointSpec {
                    address: endpoint.address,
                    kind: EndpointKind::InterruptIn,
                    max_packet: endpoint.packet_size(),
                    max_burst: burst(speed, &endpoint),
                    interval: interrupt_interval(speed, endpoint.interval),
                    // One packet holds a whole report of the boot protocol.
                    report_bytes: (endpoint.packet_size() as usize).clamp(1, xhci::MAX_REPORT_BYTES),
                };
                attached.functions.push(Bound::Input(hid::Interface {
                    kind: if function == Function::Keyboard { hid::Kind::Keyboard } else { hid::Kind::Mouse },
                    number: interface.number,
                    endpoint: spec.index(),
                }));
                specs.push(spec);
            }
            (Function::Storage, _, Some(to_host), Some(to_device)) => {
                let to_host = bulk(&to_host, EndpointKind::BulkIn);
                let to_device = bulk(&to_device, EndpointKind::BulkOut);
                attached.functions.push(Bound::Storage {
                    interface: storage::Interface {
                        number: interface.number,
                        bulk_in: storage::Pipe { index: to_host.index() },
                        bulk_out: storage::Pipe { index: to_device.index() },
                    },
                    disk: None,
                });
                specs.extend([to_host, to_device]);
            }
            (function, ..) => {
                if attached.others == 0 {
                    attached.first_other = interface.description();
                }
                attached.others += 1;
                attached.hub |= function == Function::Hub;
            }
        }
    }
    if !attached.functions.is_empty() {
        xhci::add_endpoints(id, &specs).map_err(AttachError::Endpoints)?;
        xhci::control(id, Setup::set_configuration(configuration.value), &[], &mut [])
            .map_err(AttachError::Configuration)?;
    }
    Ok(attached)
}

/// Sets up the device on a port.
fn attach(name: PortName) -> Result<Attached, AttachError> {
    let mut last = AttachError::Gone;
    // Some devices get it right the second time only.
    for _ in 0..2 {
        let status = reset_port(name)?;
        let speed = status.speed().ok_or(AttachError::Speed(status.speed_id()))?;
        let id = match xhci::open_device(name.host, name.port, status) {
            Ok(id) => id,
            Err(error) => {
                last = AttachError::Address(error);
                continue;
            }
        };
        task::sleep_ms(ADDRESS_RECOVERY_MS);
        match describe(id, speed) {
            Ok(attached) => return Ok(attached),
            Err(error) => {
                let _ = xhci::close_device(id);
                last = error;
            }
        }
        if matches!(last, AttachError::Request(_, UsbError::Controller) | AttachError::Address(UsbError::Controller)) {
            break;
        }
    }
    Err(if port_connected(name) { last } else { AttachError::Gone })
}

/// What is known about a port with something on it.
struct Record {
    name: PortName,
    /// The device, if it is in use. `None` for one that is not, which is
    /// left alone until it is unplugged.
    device: Option<Attached>,
}

/// The ports with a device. Only the task that sets devices up takes it:
/// the one that starts the system, and later the USB task.
static PORTS: Mutex<Vec<Record>> = Mutex::new("usb-ports", Vec::new());

/// Says in the log what was found on a port. Returns whether the device
/// is of use.
fn announce(name: PortName, device: &Attached) -> bool {
    let (label, speed) = (device.label(), device.speed.name());
    if !device.functions.is_empty() {
        log_ok!("Detected USB device on port {name}: {label}, {speed}, {}", device.functions_text());
        true
    } else if device.hub {
        log_warn!(
            "USB hub on port {name} ({label}, {speed}) — hubs are not supported; the devices behind it are not reached"
        );
        false
    } else {
        log_info!("USB device on port {name} is not used: {label}, {speed}, {}", device.first_other);
        false
    }
}

/// Starts the drivers for the keyboard and mouse interfaces of a device.
/// Returns how many keyboards and how many mice now run.
fn start_input_of(name: PortName, device: &Attached) -> (usize, usize) {
    let mut started = (0, 0);
    for function in &device.functions {
        let Bound::Input(interface) = function else {
            continue;
        };
        let kind = interface.kind.name();
        match hid::start(device.id, name, *interface) {
            Ok(()) => {
                log_ok!("Started USB {kind} driver for the device on port {name} (boot protocol, US layout)");
                match interface.kind {
                    hid::Kind::Keyboard => started.0 += 1,
                    hid::Kind::Mouse => started.1 += 1,
                }
            }
            Err(error) => log_fail!("USB {kind} on port {name} — {error}"),
        }
    }
    started
}

/// Takes a device that is gone out of use.
fn detach(name: PortName, device: Attached) {
    xhci::mark_removed(device.id);
    hid::remove(device.id);
    let disks = device.functions.iter().filter_map(|function| match function {
        Bound::Storage { disk, .. } => *disk,
        Bound::Input(_) => None,
    });
    disks.clone().for_each(disk::mark_gone);
    log_info!("USB device on port {name} was removed: {}, {}", device.label(), device.functions_text());
    for number in disks {
        log_warn!("Disk {number} — its USB device was removed; what was not written to it yet is lost");
    }
    if let Err(error) = xhci::close_device(device.id)
        && error != UsbError::Controller
    {
        log_warn!("USB port {name} — the controller did not let go of the removed device: {error}");
    }
}

/// Looks at one port and acts on what changed there: a device that is gone
/// is taken out of use, a new one is set up.
fn scan_port(name: PortName, records: &mut Vec<Record>, starting: bool) {
    let Some(status) = port_status(name) else {
        return;
    };
    let changes = status.changes();
    if changes != 0 {
        port_write(name, changes);
    }
    if let Some(position) = records.iter().position(|record| record.name == name) {
        // Still the device that is known, unless the port says that
        // something was plugged or unplugged since.
        if status.connected() && changes & PortStatus::CONNECT_CHANGE == 0 {
            return;
        }
        if let Some(device) = records.remove(position).device {
            detach(name, device);
        }
    }
    if !status.connected() {
        return;
    }
    if !starting {
        // A plug that is being pushed in makes and loses contact a few times.
        task::sleep_ms(DEBOUNCE_MS);
        if !port_connected(name) {
            return;
        }
    }
    let device = match attach(name) {
        Ok(device) if announce(name, &device) => Some(device),
        Ok(device) => {
            // Nothing to drive: the slot goes back to the controller.
            let _ = xhci::close_device(device.id);
            None
        }
        Err(AttachError::Gone) => return,
        Err(error) => {
            log_fail!("USB device on port {name} — {error}");
            None
        }
    };
    if !starting && let Some(device) = &device {
        start_input_of(name, device);
        if device.functions.iter().any(|function| matches!(function, Bound::Storage { .. })) {
            log_info!("USB storage device on port {name} is not used: disks are only looked for when the system starts");
        }
    }
    records.push(Record { name, device });
}

/// The controllers that run, as (number, ports) pairs.
fn running_hosts() -> Vec<(u8, u8)> {
    poll(|usb| {
        usb.hosts
            .iter()
            .enumerate()
            .filter(|(_, host)| host.usable())
            .map(|(index, host)| (index as u8, host.port_count()))
            .collect()
    })
}

/// Looks at every port of every controller.
fn scan(records: &mut Vec<Record>, starting: bool) {
    for (host, ports) in running_hosts() {
        for port in 1..=ports {
            scan_port(PortName { host, port }, records, starting);
        }
    }
}

/// Waits until the devices that are plugged in have shown up at the ports.
fn wait_for_devices() {
    let fingerprint = || {
        poll(|usb| {
            let mut sum = 0u64;
            let mut busy = false;
            for host in usb.hosts.iter().filter(|host| host.usable()) {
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

/// Starts the USB host controllers and finds the devices on their ports.
/// The drivers for those devices are started later, by
/// [`register_disks`] and [`start_input`].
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
        USB.lock().hosts.push(host);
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

    wait_for_devices();
    let mut records = PORTS.lock();
    scan(&mut records, true);
    let ports: usize = running_hosts().iter().map(|&(_, ports)| ports as usize).sum();
    let in_use = records.iter().filter(|record| record.device.is_some()).count();
    log_ok!(
        "Enumerated USB devices ({} connected, {in_use} in use, {ports} ports)",
        records.len()
    );
}

/// Whether a USB controller runs. Decides what the storage step says when
/// it finds no disk.
pub fn has_controller() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Where a disk on a port of a controller is connected.
fn place_of(name: PortName) -> Place {
    let location = poll(|usb| usb.hosts.get(name.host as usize).map(|host| host.location()));
    location.map_or(Place::Unknown, |location| Place::Usb {
        pci: disk::pci_path(location),
        ports: Vec::from([name.port]),
    })
}

/// Starts the driver for every USB storage device that was found and
/// registers its disk.
pub fn register_disks() {
    let mut records = PORTS.lock();
    for record in records.iter_mut() {
        let name = record.name;
        let Some(device) = record.device.as_mut() else {
            continue;
        };
        let id = device.id;
        for function in &mut device.functions {
            let Bound::Storage { interface, disk } = function else {
                continue;
            };
            let found = match storage::probe(id, name, *interface) {
                Ok(found) => found,
                Err(error) if error.is_failure() => {
                    log_fail!("USB storage device on port {name} — {error}");
                    continue;
                }
                Err(error) => {
                    log_info!("USB storage device on port {name} is not used: {error}");
                    continue;
                }
            };
            let info = *found.info();
            let title = format!("{} {} on USB port {name}", info.vendor, info.product);
            let registered = disk::register(title, place_of(name), Box::new(found));
            let number = registered.number();
            *disk = Some(number);
            log_ok!(
                "Detected USB disk on port {name} as disk {number} ({}, {}, {} sectors)",
                registered.about().model,
                Mib(registered.sector_count() * SECTOR_SIZE as u64),
                registered.sector_count()
            );
            log_info!(
                "Disk {number}: revision {}, {}{}",
                info.revision,
                if registered.about().removable { "removable medium" } else { "fixed medium" },
                if info.units > 1 { "; only the first of its logical units is used" } else { "" }
            );
        }
    }
}

/// Starts the drivers for the USB keyboards and mice that were found, and
/// the task that looks after the ports from now on. Returns how many
/// keyboards and how many mice run.
pub fn start_input() -> (usize, usize) {
    if !has_controller() {
        return (0, 0);
    }
    let mut running = (0, 0);
    {
        let records = PORTS.lock();
        for record in records.iter() {
            if let Some(device) = &record.device {
                let (keyboards, mice) = start_input_of(record.name, device);
                running.0 += keyboards;
                running.1 += mice;
            }
        }
    }
    match start_task() {
        Ok(()) => log_ok!("Started USB task (watches the ports for devices that are plugged in or removed)"),
        Err(error) => {
            log_fail!("USB task — {error}; devices that are plugged in or removed later go unnoticed");
        }
    }
    running
}

fn start_task() -> Result<(), TaskError> {
    let task = task::spawn("usb", task_main)?;
    *TASK.lock() = Some(task);
    Ok(())
}

/// The USB task: looks after the ports and the keyboards while the system
/// runs.
fn task_main() {
    // Controllers whose breakdown has been reported, a bit for each.
    let mut reported = 0u32;
    while !STOP.load(Ordering::Relaxed) {
        let mut records = PORTS.lock();
        report_failed_controllers(&mut reported, &mut records);
        scan(&mut records, false);
        drop(records);
        hid::service();
        if STOP.load(Ordering::Relaxed) {
            break;
        }
        task::wait_timeout(SERVICE_PERIOD_MS);
    }
}

/// Takes the devices of a controller that broke down out of use, and says
/// so once.
fn report_failed_controllers(reported: &mut u32, records: &mut Vec<Record>) {
    let failed: Vec<(u8, pci::Location)> = poll(|usb| {
        usb.hosts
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
        let mut index = 0;
        while index < records.len() {
            if records[index].name.host != host {
                index += 1;
                continue;
            }
            let record = records.remove(index);
            if let Some(device) = record.device {
                detach(record.name, device);
            }
        }
    }
}

/// Stops the drivers of the USB keyboards and mice. Returns how many of
/// each ran.
pub fn stop_input() -> (usize, usize) {
    hid::stop_all()
}

/// How stopping the USB controllers went.
pub struct Stopped {
    /// Whether the USB task ended in time; `None` if it never ran.
    pub task: Option<bool>,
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
    let hosts: Vec<(u8, pci::Location)> = poll(|usb| {
        usb.hosts
            .iter()
            .enumerate()
            .filter(|(_, host)| host.usable())
            .map(|(index, host)| (index as u8, host.location()))
            .collect()
    });
    let controllers = hosts.into_iter().map(|(host, location)| (location, xhci::stop(host))).collect();
    ACTIVE.store(false, Ordering::Relaxed);
    Stopped { task, controllers }
}
