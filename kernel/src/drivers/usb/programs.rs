//! Interfaces for programs: printers, cameras, and whatever else a program knows how to
//! drive and the system does not.
//!
//! Every device that could be set up is in a list here, with each of its interfaces and
//! who has it: a driver of the system, a program, or nobody. An interface that the system
//! looks after itself is never given to a program, also if it has no driver for it
//! ([`is_for_programs`]); in safe mode none is.
//!
//! A device that no driver has a use for has no configuration yet. It gets one when the first
//! program takes an interface of it. From then on it keeps it.
//!
//! What a program does with its interface goes through [`Taken`]. Everything there that waits
//! for the device ends when the time of the program is over, when it is called off, when
//! the interface is given back, and when the device is unplugged. So a program that is
//! ended leaves nothing behind that waits.
//!
//! An endpoint that sends at a steady pace, as that of a camera does, has a stream
//! ([`Taken::receive_packets`]). It begins with the first call about it and goes on between
//! the calls, for as long as the interface stays in its setting.
//!
//! Who looks through a camera is not only a matter between the program and the camera: whoever
//! sits in front of it has to see it. [`with_a_camera`] says which programs do, from before the
//! camera can be told anything until it has been told to stop.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use duffos_abi::{UsbRecord, usb as abi};
use duffos_kcore::usb::configuration::{self, Setting, check_configuration};
use duffos_kcore::usb::programs::{is_for_programs, may_send};
use duffos_kcore::usb::{ClassCode, Setup, Speed, class};

use crate::boot;
use crate::gui::desktop;
use crate::room::{self, NoMemory};
use crate::sync::{Mutex, WaitList};
use crate::task;
use crate::time;

use super::class::DeviceInfo;
use super::topology::{self, Place};
use super::xhci::limited::{self, Limit};
use super::xhci::stream::{Stream, StreamSpec};
pub use super::xhci::UsbError;
use super::xhci::{self, EndpointSpec};

/// How long a device gets to put an interface back into its first setting that a program
/// does not want any more. It has 50 ms for it (USB 2.0, section 9.2.6.4).
const GIVE_BACK_MS: u64 = 500;
/// Time a device gets for its configuration, and for another setting.
const CHANGE_MS: u64 = 5_000;
/// The packets of a stream that are under way at a time are for so many milliseconds: a program is
/// not always there the moment something arrives. If that is more than the driver takes, or needs
/// more memory than this, it is less.
const UNDER_WAY_MS: u32 = 240;
const PACKETS: core::ops::RangeInclusive<u32> = 8..=240;
const STREAM_BYTES: usize = 4 * 1024 * 1024;
/// How long somebody who waits for packets sleeps before he looks whether he still is to.
const WAIT_STEP_MS: u64 = 50;

/// Who has an interface.
enum Holder {
    Nobody,
    /// The system, with this driver. Without one if it is only of a kind that is not for
    /// programs.
    System(&'static str),
    /// A program: its number and its name.
    Program(u32, String),
}

struct Interface {
    number: u8,
    code: ClassCode,
    holder: Holder,
    /// Whether a program has had it before. What it left behind is cleared away then.
    was_used: bool,
}

/// Those who wait for a packet of a stream. There are seldom several streams, so all of them wait
/// here, and whoever is woken for nothing goes on waiting.
static PACKETS_COME: WaitList = WaitList::new();

/// What the list and those who have an interface of a device share.
struct Shared {
    info: Arc<DeviceInfo>,
    /// Whether the device has been given its configuration. Whoever holds it does that.
    has_configuration: Mutex<bool>,
    /// Set when it is unplugged.
    is_gone: AtomicBool,
}

/// A device in the list.
struct Device {
    /// The number programs know it by. No other device ever gets it.
    number: u32,
    shared: Arc<Shared>,
    interfaces: Vec<Interface>,
}

/// The devices that are connected and could be set up. The lock is let go of before one of them
/// is asked for anything.
static DEVICES: Mutex<Vec<Device>> = Mutex::new("usb-interfaces", Vec::new());
/// The number the next device gets.
static NEXT_NUMBER: AtomicU32 = AtomicU32::new(1);

/// The interfaces of a device. `taken` are those that the system drives, and as what.
fn interfaces_of(info: &DeviceInfo, taken: &[(u8, &'static str)]) -> impl Iterator<Item = Interface> {
    configuration::interfaces(&info.configuration).map(|Setting { header, .. }| Interface {
        number: header.number,
        code: header.code,
        holder: match taken.iter().find(|(number, _)| *number == header.number) {
            Some(&(_, driver)) => Holder::System(driver),
            None if boot::safe_mode() || !is_for_programs(&header.code) => Holder::System(""),
            None => Holder::Nobody,
        },
        was_used: false,
    })
}

/// Whether a device has an interface that a program can take.
pub fn have_a_use_for(info: &DeviceInfo, taken: &[(u8, &'static str)]) -> bool {
    interfaces_of(info, taken).any(|interface| matches!(interface.holder, Holder::Nobody))
}

/// Puts a device into the list. `taken` is as above. A device can say that it has very many interfaces: if there
/// is no memory for them, it is not in the list.
pub fn add(info: &Arc<DeviceInfo>, taken: &[(u8, &'static str)]) -> Result<(), NoMemory> {
    let interfaces = room::gather(interfaces_of(info, taken))?;
    room::push(&mut DEVICES.lock(), Device {
        number: NEXT_NUMBER.fetch_add(1, Ordering::Relaxed),
        shared: Arc::new(Shared {
            info: info.clone(),
            has_configuration: Mutex::new("usb-setup", !taken.is_empty()),
            is_gone: AtomicBool::new(false),
        }),
        interfaces,
    })
}

/// Takes the device at a place out of the list. Returns the programs that have an interface of
/// it, for the log. Their calls about it fail from here on.
pub fn remove(place: Place) -> Option<String> {
    let device = {
        let mut devices = DEVICES.lock();
        let index = devices.iter().position(|device| device.shared.info.place == place)?;
        devices.swap_remove(index)
    };
    device.shared.is_gone.store(true, Ordering::Release);
    if device.interfaces.iter().any(|interface| interface.code.class == class::VIDEO) {
        desktop::signs_changed();
    }
    let mut text = String::new();
    for interface in &device.interfaces {
        if let Holder::Program(number, name) = &interface.holder {
            let _ = write!(text, "{}{name} (program {number})", if text.is_empty() { "" } else { ", " });
        }
    }
    (!text.is_empty()).then_some(text)
}

/// The names of the programs that have a camera at this moment, each once.
pub fn with_a_camera() -> Vec<String> {
    let mut names = Vec::new();
    for interface in DEVICES.lock().iter().flat_map(|device| &device.interfaces) {
        if let Holder::Program(_, name) = &interface.holder
            && interface.code.class == class::VIDEO
            && !names.contains(name)
        {
            names.push(name.clone());
        }
    }
    names
}

/// Every interface of every device that is there, in the order of their numbers.
pub fn list() -> Result<Vec<UsbRecord>, NoMemory> {
    let mut records = Vec::new();
    for Device { number, shared, interfaces } in DEVICES.lock().iter() {
        let info = &shared.info;
        let name = info.name.as_ref().map_or("", |name| name.as_str());
        let place = info.place.to_string();
        for interface in interfaces {
            let mut record = UsbRecord {
                device: *number,
                vendor: info.vendor,
                product: info.product,
                interface: interface.number,
                class: interface.code.class,
                subclass: interface.code.subclass,
                protocol: interface.code.protocol,
                speed: match info.speed {
                    Speed::Low => abi::SPEED_LOW,
                    Speed::Full => abi::SPEED_FULL,
                    Speed::High => abi::SPEED_HIGH,
                    Speed::Super => abi::SPEED_SUPER,
                },
                state: match interface.holder {
                    Holder::Nobody => abi::FREE,
                    Holder::System(_) => abi::SYSTEM,
                    Holder::Program(..) => abi::PROGRAM,
                },
                ..UsbRecord::empty()
            };
            let driver = match &interface.holder {
                Holder::Nobody => "",
                Holder::System(driver) => driver,
                Holder::Program(_, name) => name,
            };
            record.set_texts(&place, name, driver);
            room::push(&mut records, record)?;
        }
    }
    records.sort_unstable_by_key(|record| (record.device, record.interface));
    Ok(records)
}

/// Why something with a device did not work.
pub enum Failure {
    /// There never was such a device, or it has no such interface.
    Unknown,
    /// The system or another program has the interface; or another thread of this program is
    /// in the middle of something with the same endpoint, or with any if it is to go into
    /// another setting.
    InUse,
    /// The interface has no such setting, or no endpoint like that in the one it is in.
    NoSuchThing,
    /// The request is about something that the program does not have.
    NotAllowed,
    Usb(UsbError),
}

impl From<UsbError> for Failure {
    fn from(error: UsbError) -> Self {
        Failure::Usb(error)
    }
}

/// An endpoint of an interface that a program has.
struct Pipe {
    spec: EndpointSpec,
    is_busy: bool,
    /// What comes over it at a steady pace, once somebody has asked for it.
    flow: Option<Flow>,
}

/// The stream of an endpoint.
struct Flow(Stream);

impl Flow {
    /// Has the device begin. If there is not enough memory for as much as would be good, there are
    /// fewer packets under way.
    fn begin(device: &DeviceInfo, spec: &EndpointSpec) -> Result<Self, UsbError> {
        let packet_bytes = spec.period_bytes();
        let most = (STREAM_BYTES / usize::from(packet_bytes).max(1).next_power_of_two()) as u32;
        let wanted = u64::from(spec.periods_per_second()) * u64::from(UNDER_WAY_MS) / 1000;
        let mut packets = (wanted as u32).min(most).clamp(*PACKETS.start(), *PACKETS.end());
        let mut stream = loop {
            let spec = StreamSpec { endpoint: spec.index(), packets: packets as u16, packet_bytes };
            match Stream::open(device.id, &spec, |_, _| PACKETS_COME.wake_all(), 0) {
                Err(UsbError::OutOfMemory) if packets / 2 >= *PACKETS.start() => packets /= 2,
                stream => break stream?,
            }
        };
        stream.start()?;
        Ok(Self(stream))
    }

    /// Writes the packets that have come into `room`, as [`duffos_abi::usb`] describes it, as many as
    /// it holds, and returns how many bytes that is. `packet_bytes` is what the largest has.
    fn read(&mut self, packet_bytes: usize, room: &mut [u8]) -> Result<usize, UsbError> {
        let mut done = 0;
        while let Some(rest) = room.get_mut(done..)
            && rest.len() >= abi::PACKET_HEAD + packet_bytes.next_multiple_of(4)
        {
            let (head, data) = rest.split_at_mut(abi::PACKET_HEAD);
            let (length, state) = match self.0.pop(&mut data[..packet_bytes])? {
                None => break,
                // The device had nothing to say in its turn.
                Some(Ok(0)) => continue,
                Some(Ok(length)) => (length, abi::PACKET_WHOLE),
                // It has not got through, or there was no place for it.
                Some(Err(_)) => (0, abi::PACKET_LOST),
            };
            head[..2].copy_from_slice(&(length as u16).to_le_bytes());
            head[2..].copy_from_slice(&state.to_le_bytes());
            data[length..length.next_multiple_of(4)].fill(0);
            done += abi::PACKET_HEAD + length.next_multiple_of(4);
        }
        Ok(done)
    }
}

/// The setting an interface is in.
struct Pipes {
    all: Vec<Pipe>,
    /// Set while it goes into another one.
    is_changing: bool,
    /// Whether the device may be in another one than the first. A device that has not answered, or was
    /// not waited for any longer, may have done what it was told nevertheless.
    may_be_elsewhere: bool,
}

/// An interface that a program has.
pub struct Taken {
    device: Arc<Shared>,
    number: u32,
    interface: u8,
    code: ClassCode,
    pipes: Mutex<Pipes>,
    /// Set when it is about to be given back: whoever waits for the device goes on.
    is_closing: AtomicBool,
    /// How many bytes were sent and received, for the log.
    sent: AtomicU64,
    received: AtomicU64,
}

/// Why there is no device with this number: it was pulled out, or there never was one.
fn missing(device: u32) -> Failure {
    let was_there = device != 0 && device < NEXT_NUMBER.load(Ordering::Relaxed);
    if was_there { UsbError::Removed.into() } else { Failure::Unknown }
}

/// The class that an interface of a device says it is of (USB class codes).
pub fn class_of(device: u32, interface: u8) -> Result<u8, Failure> {
    let devices = DEVICES.lock();
    let found = devices.iter().find(|found| found.number == device).ok_or_else(|| missing(device))?;
    let its_own = found.interfaces.iter().find(|its_own| its_own.number == interface).ok_or(Failure::Unknown)?;
    Ok(its_own.code.class)
}

/// Takes an interface for a program and puts it into its first setting. `stop` says whether the
/// program does not want it any more.
pub fn take(device: u32, interface: u8, program: u32, name: &str, stop: &dyn Fn() -> bool) -> Result<Taken, Failure> {
    let (shared, code, was_used) = {
        let mut devices = DEVICES.lock();
        let Some(found) = devices.iter_mut().find(|found| found.number == device) else {
            return Err(missing(device));
        };
        let its_own = found.interfaces.iter_mut().find(|its_own| its_own.number == interface).ok_or(Failure::Unknown)?;
        if !matches!(its_own.holder, Holder::Nobody) {
            return Err(Failure::InUse);
        }
        its_own.holder = Holder::Program(program, name.into());
        (found.shared.clone(), its_own.code, core::mem::replace(&mut its_own.was_used, true))
    };
    if code.class == class::VIDEO {
        desktop::signs_changed();
    }
    let taken = Taken {
        device: shared,
        number: device,
        interface,
        code,
        pipes: Mutex::new("usb-pipes", Pipes { all: Vec::new(), is_changing: false, may_be_elsewhere: false }),
        is_closing: AtomicBool::new(false),
        sent: AtomicU64::new(0),
        received: AtomicU64::new(0),
    };
    let limit = Limit::for_program(CHANGE_MS, stop);
    match taken.set_up(was_used, &limit) {
        Ok(()) => Ok(taken),
        Err(error) => {
            taken.make_free();
            Err(error)
        }
    }
}

impl Taken {
    pub fn info(&self) -> &DeviceInfo {
        &self.device.info
    }

    pub fn interface(&self) -> u8 {
        self.interface
    }

    /// The class that the interface is of (USB class codes).
    pub fn class(&self) -> u8 {
        self.code.class
    }

    /// How many bytes were sent to the device and received from it.
    pub fn moved(&self) -> (u64, u64) {
        (self.sent.load(Ordering::Relaxed), self.received.load(Ordering::Relaxed))
    }

    /// How the device describes itself: its configuration, as it sent it.
    pub fn configuration(&self) -> Result<&[u8], Failure> {
        if self.device.is_gone.load(Ordering::Acquire) {
            return Err(UsbError::Removed.into());
        }
        Ok(&self.device.info.configuration)
    }

    /// What a failure is about. The controller notices that nobody answers before the hub or the
    /// port says why.
    fn judged(&self, error: UsbError) -> UsbError {
        let info = &self.device.info;
        let may_be_gone = matches!(error, UsbError::Transfer(_) | UsbError::Endpoint);
        if may_be_gone && !topology::is_still_there(info.place, info.hub) { UsbError::Removed } else { error }
    }

    /// The settings of the interface.
    fn settings(&self) -> impl Iterator<Item = Setting<'_>> {
        configuration::settings(&self.device.info.configuration)
            .filter(|setting| setting.header.number == self.interface)
    }

    /// The endpoints that the interface has in a setting.
    fn endpoints_in(&self, setting: u8) -> Result<Vec<EndpointSpec>, Failure> {
        let setting = self.settings().find(|other| other.header.setting == setting).ok_or(Failure::NoSuchThing)?;
        let speed = self.device.info.speed;
        Ok(setting.endpoints().filter_map(|endpoint| EndpointSpec::new(speed, self.interface, &endpoint)).collect())
    }

    /// Gives the device its configuration, if it has none yet, and puts the interface into its
    /// first setting.
    fn set_up(&self, was_used: bool, limit: &Limit) -> Result<(), Failure> {
        let id = self.device.info.id;
        {
            let mut has_configuration = self.device.has_configuration.lock();
            if !*has_configuration {
                let header = check_configuration(&self.device.info.configuration).map_err(|_| Failure::NoSuchThing)?;
                xhci::control_within(id, Setup::set_configuration(header.value), &[], &mut [], limit)
                    .map_err(|error| self.judged(error))?;
                *has_configuration = true;
            }
        }
        if self.settings().nth(1).is_some() {
            return self.set_setting(0, limit);
        }
        // With one setting only a device may refuse to be put into it (USB 2.0, section 9.4.10),
        // and some do not take it well. So the endpoints begin anew one by one, unless they
        // never were in use.
        let specs = self.endpoints_in(0)?;
        xhci::change_endpoints(id, self.interface, &specs)?;
        self.pipes.lock().all = pipes_of(&specs);
        if was_used {
            for spec in &specs {
                match xhci::control_within(id, Setup::clear_endpoint_halt(spec.address()), &[], &mut [], limit) {
                    Ok(_) | Err(UsbError::Stall) => {}
                    Err(error) => return Err(self.judged(error).into()),
                }
            }
        }
        Ok(())
    }

    fn set_setting(&self, setting: u8, limit: &Limit) -> Result<(), Failure> {
        let specs = self.endpoints_in(setting)?;
        {
            let mut pipes = self.pipes.lock();
            if pipes.is_changing || pipes.all.iter().any(|pipe| pipe.is_busy) {
                return Err(Failure::InUse);
            }
            pipes.is_changing = true;
        }
        self.end_flows();
        let changed = xhci::set_interface_within(self.device.info.id, self.interface, setting, &specs, limit);
        let mut pipes = self.pipes.lock();
        pipes.is_changing = false;
        match changed {
            Ok(()) => (pipes.all, pipes.may_be_elsewhere) = (pipes_of(&specs), setting != 0),
            // Everything is as it was.
            Err(UsbError::Bandwidth) => {}
            Err(_) => {
                pipes.all.clear();
                pipes.may_be_elsewhere = true;
            }
        }
        drop(pipes);
        changed.map_err(|error| self.judged(error).into())
    }

    /// Ends the streams: an endpoint cannot be taken away from under one. Only for whoever knows that
    /// nobody is in the middle of something with them.
    fn end_flows(&self) {
        let flows: Vec<Flow> = self.pipes.lock().all.iter_mut().filter_map(|pipe| pipe.flow.take()).collect();
        // The controller is asked to stop, and the lock is free by then.
        drop(flows);
    }

    /// Whether nobody waits any more for what is to be done with the device.
    fn is_called_off(&self, stop: &dyn Fn() -> bool) -> bool {
        self.is_closing.load(Ordering::Acquire) || stop()
    }

    /// Puts the interface into the setting with this number.
    pub fn choose(&self, setting: u8, stop: &dyn Fn() -> bool) -> Result<(), Failure> {
        self.set_setting(setting, &Limit::for_program(CHANGE_MS, &|| self.is_called_off(stop)))
    }

    /// Carries out a request over the control endpoint, and returns how many bytes it has moved.
    /// `out` or `input` has room for as many as the request says.
    pub fn control(
        &self,
        setup: Setup,
        out: &[u8],
        input: &mut [u8],
        milliseconds: u64,
        stop: &dyn Fn() -> bool,
    ) -> Result<usize, Failure> {
        let is_allowed = {
            let pipes = self.pipes.lock();
            may_send(&setup, &self.code, self.interface, pipes.all.iter().map(|pipe| pipe.spec.address()))
        };
        if !is_allowed {
            return Err(Failure::NotAllowed);
        }
        let stop = || self.is_called_off(stop);
        let limit = Limit::for_program(milliseconds.min(CHANGE_MS), &stop);
        let moved = xhci::control_within(self.device.info.id, setup, out, input, &limit);
        moved.map_err(|error| self.judged(error).into())
    }

    /// Finds the endpoint with this address, of a kind that `fits`. Nobody else gets it until what
    /// is done with it is over.
    fn use_endpoint(&self, address: u8, fits: fn(&EndpointSpec) -> bool) -> Result<InUse<'_>, Failure> {
        let mut pipes = self.pipes.lock();
        if pipes.is_changing {
            return Err(Failure::InUse);
        }
        let pipe = pipes
            .all
            .iter_mut()
            .find(|pipe| pipe.spec.address() == address && fits(&pipe.spec))
            .ok_or(Failure::NoSuchThing)?;
        if core::mem::replace(&mut pipe.is_busy, true) {
            return Err(Failure::InUse);
        }
        Ok(InUse { taken: self, spec: pipe.spec, flow: pipe.flow.take() })
    }

    /// Has `work` move bytes over the endpoint with this address, and returns what it does.
    pub fn transfer<R>(
        &self,
        address: u8,
        milliseconds: u64,
        stop: &dyn Fn() -> bool,
        work: impl FnOnce(&Transfer) -> R,
    ) -> Result<R, Failure> {
        let endpoint = self.use_endpoint(address, EndpointSpec::is_for_transfers)?;
        let stop = || self.is_called_off(stop);
        let limit = Limit::for_program(milliseconds, &stop);
        Ok(work(&Transfer { endpoint: &endpoint, limit }))
    }

    /// Waits until something has come over the endpoint with this address, which sends at a steady
    /// pace, and writes as many packets as there are into `room`. The first call has the
    /// device begin. Returns how many bytes were written.
    pub fn receive_packets(
        &self,
        address: u8,
        room: &mut [u8],
        milliseconds: u64,
        stop: &dyn Fn() -> bool,
    ) -> Result<usize, Failure> {
        let mut endpoint = self.use_endpoint(address, EndpointSpec::is_for_streams)?;
        let packet_bytes = usize::from(endpoint.spec.period_bytes());
        if packet_bytes == 0 || room.len() < abi::PACKET_HEAD + packet_bytes.next_multiple_of(4) {
            return Err(Failure::NoSuchThing);
        }
        let mut flow = match endpoint.flow.take() {
            Some(flow) => flow,
            None => Flow::begin(&self.device.info, &endpoint.spec).map_err(|error| self.judged(error))?,
        };
        let stop = || self.is_called_off(stop);
        let limit = Limit::for_program(milliseconds, &stop);
        let result = loop {
            PACKETS_COME.enter();
            match flow.read(packet_bytes, room) {
                Ok(0) => {}
                done => break done,
            }
            if let Some(error) = limit.is_over() {
                break Err(error);
            }
            task::wait_timeout(WAIT_STEP_MS);
        };
        PACKETS_COME.leave();
        if let Ok(moved) = result {
            self.received.fetch_add(moved as u64, Ordering::Relaxed);
        }
        // It goes on until the next call. Not if something is wrong with it: then that one begins anew.
        if matches!(result, Ok(_) | Err(UsbError::Timeout | UsbError::CalledOff)) {
            endpoint.flow = Some(flow);
        }
        result.map_err(|error| self.judged(error).into())
    }

    /// Has the device stop sending, for a program that may not listen to it any more. If another thread
    /// is in the middle of something with it, that one is told the same the next time and comes here.
    pub fn silence(&self) {
        // If it does not work, nobody reads what the device sends.
        let _ = self.settle_down();
    }

    /// Puts the interface into its first setting. There a device with a steady pace has no endpoints, and
    /// sends nothing.
    fn settle_down(&self) -> Result<(), Failure> {
        if self.settings().nth(1).is_none() {
            return if self.code.class == class::VIDEO { self.end_bulk_pictures() } else { Ok(()) };
        }
        let is_there = {
            let pipes = self.pipes.lock();
            pipes.all.is_empty() && !pipes.may_be_elsewhere
        };
        if is_there { Ok(()) } else { self.set_setting(0, &Limit::of_ms(GIVE_BACK_MS)) }
    }

    /// Makes the interface free for others.
    fn make_free(self) {
        self.end_flows();
        // If the device is gone, there is nothing to put in order.
        if !self.device.is_gone.load(Ordering::Acquire) {
            // The next one finds out if the device or the controller did not do it.
            let _ = self.settle_down().and_then(|()| Ok(xhci::change_endpoints(self.device.info.id, self.interface, &[])?));
        }
        let mut devices = DEVICES.lock();
        let interfaces = devices.iter_mut().find(|device| device.number == self.number).map(|device| &mut device.interfaces);
        if let Some(interface) = interfaces.into_iter().flatten().find(|interface| interface.number == self.interface) {
            interface.holder = Holder::Nobody;
        }
        drop(devices);
        if self.code.class == class::VIDEO {
            desktop::signs_changed();
        }
    }

    /// Tells a camera with only one setting that nobody looks any more. The class has no request for
    /// that; what most cameras go by is that their endpoint is set back to its beginning, because that is
    /// what Windows does. After that the interface has no endpoints until it is put into a setting.
    fn end_bulk_pictures(&self) -> Result<(), Failure> {
        let addresses: Vec<u8> = {
            let mut pipes = self.pipes.lock();
            if pipes.is_changing || pipes.all.iter().any(|pipe| pipe.is_busy) {
                return Err(Failure::InUse);
            }
            if pipes.all.is_empty() {
                return Ok(());
            }
            pipes.is_changing = true;
            pipes.all.iter().map(|pipe| pipe.spec.address()).collect()
        };
        self.end_flows();
        // The controller begins anew as well, and has to be told first.
        let changed = xhci::change_endpoints(self.device.info.id, self.interface, &[]);
        for address in addresses {
            let limit = Limit::of_ms(GIVE_BACK_MS);
            // One that does not take it has stopped anyway: nobody reads.
            let _ = xhci::control_within(self.device.info.id, Setup::clear_endpoint_halt(address), &[], &mut [], &limit);
        }
        let mut pipes = self.pipes.lock();
        (pipes.all, pipes.is_changing) = (Vec::new(), false);
        Ok(changed?)
    }

    /// Gives the interface back, when nobody is in the middle of something with it any more. That
    /// is soon: whoever waits for the device is told not to.
    pub fn give_back(self: Arc<Self>) {
        self.is_closing.store(true, Ordering::Release);
        let mut taken = self;
        loop {
            match Arc::try_unwrap(taken) {
                Ok(taken) => return taken.make_free(),
                Err(still_in_use) => taken = still_in_use,
            }
            task::sleep_ms(time::MS_PER_TICK);
        }
    }
}

fn pipes_of(specs: &[EndpointSpec]) -> Vec<Pipe> {
    specs.iter().map(|&spec| Pipe { spec, is_busy: false, flow: None }).collect()
}

/// An endpoint while something is done with it.
struct InUse<'a> {
    taken: &'a Taken,
    spec: EndpointSpec,
    /// The stream it has, which goes back to it afterwards.
    flow: Option<Flow>,
}

impl Drop for InUse<'_> {
    fn drop(&mut self) {
        let mut pipes = self.taken.pipes.lock();
        if let Some(pipe) = pipes.all.iter_mut().find(|pipe| pipe.spec.address() == self.spec.address()) {
            pipe.is_busy = false;
            pipe.flow = self.flow.take();
        }
    }
}

/// A transfer that is made of pieces, for all of which together there is one time.
pub struct Transfer<'a> {
    endpoint: &'a InUse<'a>,
    limit: Limit<'a>,
}

impl Transfer<'_> {
    /// The largest packet of the endpoint, in bytes.
    pub fn packet_bytes(&self) -> usize {
        self.endpoint.spec.packet_bytes()
    }

    /// The most bytes of a piece: as many whole packets as [`limited`] moves in one go. A device
    /// takes a packet that is not full for the end.
    pub fn piece_bytes(&self) -> usize {
        limited::MAX_BYTES / self.packet_bytes() * self.packet_bytes()
    }

    /// Sends a piece. Returns how much of it the device has taken in time.
    pub fn send(&self, data: &[u8]) -> Result<usize, UsbError> {
        let InUse { taken, spec, .. } = self.endpoint;
        let moved = limited::send(taken.device.info.id, spec.index(), data, &self.limit).map_err(|error| taken.judged(error))?;
        taken.sent.fetch_add(moved as u64, Ordering::Relaxed);
        Ok(moved)
    }

    /// Receives a piece, of whole packets. Returns how much has come: if that is less, the
    /// device has nothing more to say, or the time is over.
    pub fn receive(&self, data: &mut [u8]) -> Result<usize, UsbError> {
        let InUse { taken, spec, .. } = self.endpoint;
        let moved = limited::receive(taken.device.info.id, spec.index(), data, &self.limit).map_err(|error| taken.judged(error))?;
        taken.received.fetch_add(moved as u64, Ordering::Relaxed);
        Ok(moved)
    }
}
