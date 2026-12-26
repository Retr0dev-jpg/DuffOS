//! What devices do, and the drivers for it.
//!
//! A device has interfaces, and one of them or a few together do something of
//! their own: they are a keyboard, a mouse, a disk. A driver looks at what a
//! device says about them and takes those that it knows what to do with
//! ([`ClassDriver`]). What it makes of them is a [`Function`] of the device: it
//! is started when its turn has come, is looked after by the USB task, and ends
//! when the device is unplugged.
//!
//! [`CLASSES`] is the list of the drivers. A driver for another kind of device
//! is a file of its own and a line there; nothing else has to know of it.
//!
//! All of them work in safe mode as well, because it needs hubs, keyboards, mice and
//! disks. A driver for any other kind of device leaves its devices alone there: it
//! asks `boot::safe_mode()` in its `claim`.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use duffos_kcore::usb::configuration::{self, Group, Setting};
use duffos_kcore::usb::{ClassCode, Speed, UsbString};

use crate::klog::{log_fail, log_info, log_warn};

use super::hub::{self, Hub};
use super::topology::Place;
use super::xhci::{DeviceId, EndpointSpec};
use super::{audio, bluetooth, hid, storage, stream_test};

/// The drivers, in the order in which they are asked.
static CLASSES: &[&dyn ClassDriver] =
    &[&hub::Driver, &hid::Driver, &storage::Driver, &audio::Driver, &bluetooth::Driver, &stream_test::Driver];

/// A device, as its drivers get to know it.
pub struct DeviceInfo {
    /// What the controller driver knows it by.
    pub id: DeviceId,
    pub place: Place,
    /// The hub it is connected to; `None` for a port of the controller.
    pub hub: Option<DeviceId>,
    pub speed: Speed,
    /// What the device is as a whole. Mostly that says nothing, and what its interfaces
    /// are counts.
    pub code: ClassCode,
    pub vendor: u16,
    pub product: u16,
    pub name: Option<UsbString>,
    /// The configuration it is used in, as it sent it.
    pub configuration: Vec<u8>,
    /// Whether it was plugged in while the system ran.
    pub came_late: bool,
}

impl DeviceInfo {
    /// What the device is called and who made it: `Name [vendor:product]`.
    pub fn label(&self) -> String {
        let mut text = String::new();
        match &self.name {
            Some(name) if !name.as_str().is_empty() => text.push_str(name.as_str()),
            _ => text.push_str("device"),
        }
        let _ = write!(text, " [{:04x}:{:04x}]", self.vendor, self.product);
        text
    }

    /// What the device says about the interface with this number, in the
    /// setting it is in at first.
    pub fn interface(&self, number: u8) -> Option<Setting<'_>> {
        configuration::interfaces(&self.configuration).find(|setting| setting.header.number == number)
    }
}

/// What a driver takes of a device.
pub struct Claim {
    /// The numbers of the interfaces.
    pub interfaces: Vec<u8>,
    /// Their endpoints, which the controller has to know of before the device is
    /// given its configuration.
    pub endpoints: Vec<EndpointSpec>,
    pub function: Box<dyn Function>,
}

/// A driver for one kind of interfaces.
pub trait ClassDriver: Sync {
    /// Looks at some interfaces of a device that nobody has taken yet. `None`
    /// if the driver has no use for them. This only decides who looks after them:
    /// the device has no configuration yet and is not talked to here.
    fn claim(&self, device: &DeviceInfo, group: &Group) -> Option<Claim>;
}

/// When a function is started while the system starts. The devices are found
/// early on, because the disk with everything else on it may be one of them.
/// What a function does is only wanted later, together with others of its kind.
/// Those of a device that is plugged in while the system runs are started at
/// once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// At once: without a hub there is no way to what is behind it.
    Bus,
    /// Together with the disks.
    Storage,
    /// When the sound starts.
    Sound,
    /// Together with the keyboards and mice.
    Input,
}

/// Why a function was not started. The text is the end of a sentence in the
/// log.
pub enum StartError {
    /// Something went wrong.
    Failed(String),
    /// What the device says about itself makes no sense.
    Unusable(String),
    /// Nothing went wrong, but DuffOS has no use for the device.
    NotUsed(String),
}

impl StartError {
    /// Says it in the log, about the function `name` of the device at `place`.
    pub fn log(&self, name: &str, place: Place) {
        match self {
            StartError::Failed(reason) => log_fail!("USB {name} on port {place} — {reason}"),
            StartError::Unusable(reason) => log_warn!("USB {name} on port {place} — {reason}; not used"),
            StartError::NotUsed(reason) => log_info!("USB {name} on port {place} is not used: {reason}"),
        }
    }
}

/// Something that a device does.
pub trait Function: Send {
    /// What it is, in a line about its device.
    fn description(&self) -> &'static str;

    /// What it is, in a line about nothing else.
    fn name(&self) -> &'static str {
        self.description()
    }

    fn stage(&self) -> Stage;

    /// Begins to use it. The device has its configuration by now. The function
    /// says itself in the log what it has started. If it has to ask a device that came
    /// late for something that can take long, a task of its own does that: nobody but the
    /// USB task, which calls this, notices that the device was unplugged.
    fn start(&mut self, device: &DeviceInfo) -> Result<(), StartError>;

    /// The work that takes time. The USB task calls this when a report of the
    /// device needed it (see [`super::xhci::OnReport`]), and otherwise once a
    /// second; also for a function that was not started.
    fn service(&mut self, _device: &DeviceInfo) {}

    /// The function as a hub, if it is one, for whoever looks after the devices
    /// behind it.
    fn as_hub(&mut self) -> Option<&mut Hub> {
        None
    }

    /// The device was unplugged. Who waits for it is told right after this, so
    /// nobody who may do so can be waited for here. Also called for a function
    /// that was not started.
    fn removed(&mut self, device: &DeviceInfo);
}

/// Looks for drivers for the interfaces of a device. Returns what they take,
/// and what the interfaces are that are left over.
pub fn find_drivers(device: &DeviceInfo) -> (Vec<Claim>, Vec<ClassCode>) {
    let mut claims = Vec::new();
    let mut taken = Vec::new();
    for group in configuration::groups(&device.configuration) {
        if group.interfaces().any(|number| taken.contains(&number)) {
            continue;
        }
        // A device can say that it has very many. Those that there is no memory for have no driver.
        if claims.try_reserve(1).is_err() {
            break;
        }
        if let Some(claim) = CLASSES.iter().find_map(|class| class.claim(device, &group)) {
            taken.extend_from_slice(&claim.interfaces);
            claims.push(claim);
        }
    }
    let others = configuration::interfaces(&device.configuration)
        .filter(|setting| !taken.contains(&setting.header.number))
        .map(|setting| setting.header.code)
        .collect();
    (claims, others)
}

/// Starts a function of a device, and says in the log if that does not work.
pub fn start(function: &mut dyn Function, device: &DeviceInfo) {
    if let Err(error) = function.start(device) {
        error.log(function.name(), device.place);
    }
}
