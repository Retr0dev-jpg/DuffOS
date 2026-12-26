//! What drivers ask the tables of the firmware: which devices there are that no bus
//! can list, what each of them takes up, how it is switched on, and which interrupt
//! line a PCI device pulls.
//!
//! ```text
//! // `touchpad` is a [`DeviceRef`] that [`super::devices::find`] has come across.
//! touchpad.power_on()?;
//! let resources = touchpad.resources()?;                    // its place on the I2C bus, its interrupt
//! let register = touchpad.dsm(&hid_over_i2c, 1, 1, ...)?;   // where its descriptor is
//! ```
//!
//! All of it can be asked from any task as soon as `start_acpi` is over, and from no
//! interrupt: a method may sleep. On a computer without such tables, and in a start that
//! leaves them out, there are no devices, no lines, and the rest is [`Error::NotRunning`].

pub use devices::{DeviceRef, Error};
#[cfg(feature = "crash-test")]
pub use devices::{find, of_pci};
pub use duffos_aml::Line;

use alloc::vec::Vec;

use duffos_aml::{Error as TableError, Kind, Machine, NodeId, PciRoot, Value};

use super::host::KernelHost;
use super::interpreter::{Firmware, ask};
use crate::drivers::pci;
use crate::klog::log_warn;

impl Firmware {
    /// The way to a function of a PCI device as the tables count it: the root it is
    /// behind, and the device and the function of each bridge from there on, with its
    /// own at the end. `None` if the tables have no such root.
    fn way_to(&self, location: pci::Location) -> Option<(PciRoot, Vec<(u8, u8)>)> {
        let mut way = Vec::from([(location.device, location.function)]);
        let mut bus = location.bus;
        for bridge in pci::bridges_before(location) {
            way.push((bridge.location.device, bridge.location.function));
            bus = bridge.location.bus;
        }
        way.reverse();
        // The kernel knows the buses of the first segment alone.
        let root = self.roots.iter().find(|root| root.segment == 0 && root.bus == bus)?;
        Some((*root, way))
    }

    /// What has to be switched on for a device to work (`_PR0`), in this order.
    fn needs(&mut self, device: NodeId) -> Result<Vec<NodeId>, TableError> {
        let needed = self.machine.evaluate_at(&mut self.host, device, "_PR0", &[])?;
        let Some(Value::Package(needed)) = needed else {
            return Ok(Vec::new());
        };
        let nodes = needed.iter().filter_map(|resource| match resource {
            Value::Name(node) => Some(*node),
            _ => None,
        });
        Ok(nodes.collect())
    }

    /// Switches a device on: first what it needs for that, then itself.
    pub(super) fn switch_on(&mut self, device: NodeId) -> Result<(), TableError> {
        for resource in self.needs(device)? {
            // It is on if somebody else needs it, and doing it again can be a reset.
            if !self.users.iter().any(|&(used, _)| used == resource) {
                self.machine.evaluate_at(&mut self.host, resource, "_ON", &[])?;
            }
            self.users.insert((resource, device));
        }
        self.machine.evaluate_at(&mut self.host, device, "_PS0", &[]).map(|_| ())
    }

    /// Switches a device off, and then what it needed, unless somebody else needs it still.
    /// What nobody has switched on by [`Self::switch_on`] stays on: nobody knows then who
    /// uses it.
    pub(super) fn switch_off(&mut self, device: NodeId) -> Result<(), TableError> {
        self.machine.evaluate_at(&mut self.host, device, "_PS3", &[])?;
        for resource in self.needs(device)?.into_iter().rev() {
            let was_used = self.users.remove(&(resource, device));
            if was_used && !self.users.iter().any(|&(used, _)| used == resource) {
                self.machine.evaluate_at(&mut self.host, resource, "_OFF", &[])?;
            }
        }
        Ok(())
    }
}

/// Whether a driver may use the registers of a device that the tables say are at `address`: they are
/// neither memory of the system nor anything that belongs to somebody else.
pub fn may_use(address: u64, bytes: u64) -> bool {
    ask(move |firmware| firmware.host.may_use(address, bytes)).unwrap_or(false)
}

/// The interrupt line that a function of a PCI device pulls with its pin `pin`, 1 for
/// `INTA#` to 4. `None` if the tables do not say.
pub fn pci_interrupt(location: pci::Location, pin: u8) -> Option<Line> {
    let line = ask(move |firmware| {
        let (root, way) = firmware.way_to(location)?;
        Some(firmware.machine.pci_line(&mut firmware.host, &root, &way, pin))
    })??;
    line.unwrap_or_else(|error| {
        log_warn!("Interrupt line of the device at {location} — {error}");
        None
    })
}

/// Bits of what a device says about itself (`_STA`): it is there; it works, so that
/// what is behind it does.
const PRESENT: u32 = 1 << 0;
const WORKS: u32 = 1 << 3;

/// Whether a device is there, with all it is behind.
pub(super) fn is_there(machine: &mut Machine, host: &mut KernelHost, device: NodeId) -> bool {
    machine.status(host, device) & PRESENT != 0 && is_reached(machine, host, device)
}

/// Whether all that a device is behind works.
pub(super) fn is_reached(machine: &mut Machine, host: &mut KernelHost, device: NodeId) -> bool {
    let mut next = machine.parent(device);
    while let Some(node) = next {
        if machine.kind(node) == Some(Kind::Device) && machine.status(host, node) & (PRESENT | WORKS) == 0 {
            return false;
        }
        next = machine.parent(node);
    }
    true
}

/// The devices that the tables describe. What no driver asks them so far is only in the builds
/// whose tests do (`crash acpi`); the first driver that wants it takes the condition away.
mod devices {
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;
    use core::fmt;

    #[cfg(feature = "crash-test")]
    use duffos_aml::Kind;
    use duffos_aml::{NodeId, Path, Resource, Uuid, Value};

    #[cfg(feature = "crash-test")]
    use super::is_there;
    use super::{Firmware, ask, pci};

    /// Why there is no answer.
    #[derive(Debug, Clone)]
    pub enum Error {
        /// Nobody runs the tables of this computer.
        NotRunning,
        /// The tables are wrong, or want something that is not for them.
        Table(duffos_aml::Error),
    }

    impl From<duffos_aml::Error> for Error {
        fn from(error: duffos_aml::Error) -> Self {
            Self::Table(error)
        }
    }

    impl fmt::Display for Error {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Error::NotRunning => f.write_str("the tables of the firmware are not run"),
                Error::Table(error) => write!(f, "{error}"),
            }
        }
    }

    /// A device that the tables describe.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct DeviceRef(pub(in crate::acpi) NodeId);

    /// The devices that go by the name `id`, their own or one of those they can be used
    /// as (`PNP0C50`), and are there.
    #[cfg(feature = "crash-test")]
    pub fn find(id: &str) -> Vec<DeviceRef> {
        let id = String::from(id);
        ask(move |Firmware { machine, host, .. }| {
            let all: Vec<NodeId> = machine.devices().collect();
            let found = all.into_iter().filter(|&device| machine.ids(host, device).has(&id) && is_there(machine, host, device));
            found.map(DeviceRef).collect()
        })
        .unwrap_or_default()
    }

    /// What the tables say about a function of a PCI device, if they know it.
    pub fn of_pci(location: pci::Location) -> Option<DeviceRef> {
        ask(move |firmware| {
            let (root, way) = firmware.way_to(location)?;
            firmware.machine.pci_node(&mut firmware.host, &root, &way).map(DeviceRef)
        })?
    }

    impl DeviceRef {
        /// Where it is in the tables, for the log.
        pub fn path(&self) -> String {
            let node = self.0;
            ask(move |firmware| firmware.machine.path(node).to_string()).unwrap_or_default()
        }

        /// The name of what it is: its own (`_HID`), or where it is in the tables if it has none.
        pub fn name(&self) -> String {
            let node = self.0;
            let own = ask(move |Firmware { machine, host, .. }| machine.ids(host, node).own);
            own.flatten().unwrap_or_else(|| self.path())
        }

        /// The device that goes by a name that this one uses, as that of the controller
        /// it hangs on.
        pub fn named(&self, path: &Path) -> Option<DeviceRef> {
            let (node, path) = (self.0, path.clone());
            ask(move |firmware| firmware.machine.find_from(node, &path).map(DeviceRef))?
        }

        /// The function of a PCI device that it is, if it is one. The tables say which device
        /// and which function that is on its bus (`_ADR`), and the way there.
        pub fn pci_function(&self) -> Option<&'static pci::Device> {
            let address = self.evaluate("_ADR", &[]).ok()??.integer()?;
            let is_called_so = |location: pci::Location| u64::from(location.device) << 16 | u64::from(location.function) == address;
            pci::devices().iter().find(|function| is_called_so(function.location) && of_pci(function.location) == Some(*self))
        }

        /// The devices behind this one that are there.
        #[cfg(feature = "crash-test")]
        pub fn children(&self) -> Vec<DeviceRef> {
            let node = self.0;
            ask(move |Firmware { machine, host, .. }| {
                let below: Vec<NodeId> = machine.children(node).filter(|&child| machine.kind(child) == Some(Kind::Device)).collect();
                below.into_iter().filter(|&child| is_there(machine, host, child)).map(DeviceRef).collect()
            })
            .unwrap_or_default()
        }

        /// Whether it goes by the name `id`.
        #[cfg(feature = "crash-test")]
        pub fn has_id(&self, id: &str) -> bool {
            let (node, id) = (self.0, String::from(id));
            ask(move |Firmware { machine, host, .. }| machine.ids(host, node).has(&id)).unwrap_or(false)
        }

        /// What it takes up: addresses, interrupts, places on other buses.
        pub fn resources(&self) -> Result<Vec<Resource>, Error> {
            let node = self.0;
            Ok(ask(move |Firmware { machine, host, .. }| machine.resources(host, node)).ok_or(Error::NotRunning)??)
        }

        /// Asks it something that is not in the specification of the tables but in that of
        /// its maker, who has given it the number `uuid`. `None` if it answers no such
        /// question at all.
        pub fn dsm(&self, uuid: &Uuid, revision: u64, function: u64, argument: Value) -> Result<Option<Value>, Error> {
            let (node, uuid) = (self.0, *uuid);
            Ok(ask(move |Firmware { machine, host, .. }| machine.dsm(host, node, &uuid, revision, function, argument))
                .ok_or(Error::NotRunning)??)
        }

        /// The value of something directly below it, or what a method there answers.
        /// `None` if there is no such thing.
        pub fn evaluate(&self, name: &str, arguments: &[Value]) -> Result<Option<Value>, Error> {
            let (node, name, arguments) = (self.0, String::from(name), arguments.to_vec());
            Ok(ask(move |Firmware { machine, host, .. }| machine.evaluate_at(host, node, &name, &arguments))
                .ok_or(Error::NotRunning)??)
        }

        /// Switches it on, with what it needs for that. That is for a driver to do before it
        /// touches the device, whatever the firmware has left on.
        pub fn power_on(&self) -> Result<(), Error> {
            let node = self.0;
            Ok(ask(move |firmware| firmware.switch_on(node)).ok_or(Error::NotRunning)??)
        }

        /// Switches it off, and what it needed ([`Firmware::switch_off`]).
        #[cfg(feature = "crash-test")]
        pub fn power_off(&self) -> Result<(), Error> {
            let node = self.0;
            Ok(ask(move |firmware| firmware.switch_off(node)).ok_or(Error::NotRunning)??)
        }
    }
}

/// Test builds only: what `crash acpi` asks.
#[cfg(feature = "crash-test")]
pub mod test_hooks {
    use alloc::string::ToString;

    use duffos_aml::{Uuid, Value};

    use super::{DeviceRef, Error, find, of_pci, pci, pci_interrupt};
    use crate::klog::log_info;

    /// A HID device on an I2C bus, as touchpads are, and the question where its
    /// descriptor is: revision 1, function 1.
    const HID_OVER_I2C: &str = "PNP0C50";
    const HID_DESCRIPTOR: &str = "3CDFF6F7-4267-4555-AD05-B30A3D8938DE";

    /// Writes to the log what the devices with the name `name` use. A name like
    /// `00:1f.2` is a function of a PCI device, and the words `on` and `off` before
    /// a name switch the devices on or off. Says how many devices that were.
    pub fn report(name: &str) -> Result<u64, Error> {
        if let Some(device) = pci::devices().iter().find(|device| device.location.to_string() == name) {
            describe_pci(device.location);
            return Ok(1);
        }
        let (word, name) = match name.split_once(' ') {
            Some((word @ ("on" | "off"), name)) => (word, name),
            _ => ("", name),
        };
        let devices = find(name);
        for device in &devices {
            match word {
                "on" => switch_on(device)?,
                "off" => switch_off(device)?,
                _ => describe(device)?,
            }
        }
        Ok(devices.len() as u64)
    }

    fn switch_on(device: &DeviceRef) -> Result<(), Error> {
        device.power_on()?;
        log_info!("Device {} is switched on", device.path());
        Ok(())
    }

    fn switch_off(device: &DeviceRef) -> Result<(), Error> {
        device.power_off()?;
        log_info!("Device {} is switched off", device.path());
        Ok(())
    }

    fn describe(device: &DeviceRef) -> Result<(), Error> {
        let path = device.path();
        for resource in device.resources()? {
            log_info!("Device {path} uses {resource}");
        }
        if let Some(status) = device.evaluate("_STA", &[])? {
            log_info!("Device {path} says that its status is {status}");
        }
        if device.has_id(HID_OVER_I2C)
            && let Some(uuid) = Uuid::parse(HID_DESCRIPTOR)
            && let Some(register) = device.dsm(&uuid, 1, 1, Value::Package([].into()))?
        {
            log_info!("Device {path} has its HID descriptor at register {register}");
        }
        for child in device.children() {
            log_info!("Device {path} has {} behind it", child.path());
        }
        Ok(())
    }

    fn describe_pci(location: pci::Location) {
        match of_pci(location) {
            Some(device) => log_info!("PCI device {location} is {}", device.path()),
            None => log_info!("PCI device {location} is not in the tables of the firmware"),
        }
        for pin in 1..=4u8 {
            if let Some(line) = pci_interrupt(location, pin) {
                log_info!(
                    "PCI device {location} interrupts by line {} with INT{}# ({}, active {})",
                    line.gsi,
                    char::from(b'A' + pin - 1),
                    if line.level { "level" } else { "edge" },
                    if line.active_low { "low" } else { "high" }
                );
            }
        }
    }
}
