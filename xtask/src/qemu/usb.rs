//! The USB controller of a virtual machine and the devices on its ports.
//!
//! QEMU chooses the port of a device if nothing else is said. A device that is to
//! be behind a hub has its place in its name, as QEMU writes it: `keyboard@1.2`
//! is on the second port of the hub on the first port of the controller.
//!
//! One device can be played by the runner itself, in its USB lab (see
//! `usblab/`).

use std::fmt;

use crate::Result;

use super::Need;

/// The USB ports of a machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Usb {
    /// The devices on the ports, by the names of [`DEVICES`], and with their
    /// places if they have one. `None` for a machine without a USB controller,
    /// which it has anyway if one of its disks is a USB disk.
    pub devices: Option<Vec<String>>,
    /// How its controller interrupts, by the names of [`INTERRUPTS`]. `None`
    /// is the first of them.
    pub interrupts: Option<String>,
    /// The port of this computer where the USB lab listens, if the machine has
    /// its device. The lab chooses it when it starts; until then it is zero.
    pub lab: Option<u16>,
}

/// What a machine needs that has the device of the USB lab. QEMU can be built
/// without the library that this takes.
pub static LAB: Need = Need {
    name: "usb-redir",
    what: "a USB device that the runner plays",
    arguments: &[
        "-device",
        "qemu-xhci,id=xhci",
        "-chardev",
        "null,id=usb-lab",
        "-device",
        "usb-redir,chardev=usb-lab,bus=xhci.0",
    ],
    takes_secure_boot: false,
};

/// The name QEMU knows the USB controller by. Its ports are the bus
/// `xhci.0`.
pub(super) const CONTROLLER: &str = "xhci";
/// What a script calls the disk when it is a USB disk.
pub const DISK: &str = "disk";
/// What a script calls a hub.
const HUB: &str = "hub";
/// What a script calls a loudspeaker.
pub const LOUDSPEAKER: &str = "loudspeaker";
/// The controller has four sockets. When the last one is about to be
/// taken, QEMU plugs a hub into it by itself and puts the device behind
/// that, which is not what a script that lists devices asks for.
pub const SOCKETS: usize = 4;

/// The ways a controller can interrupt, by the name scripts use, and the QEMU
/// device that does it so: by messages of a table, by the one message of an
/// older device, and by nothing but the line of the old PCI bus.
pub const INTERRUPTS: &[(&str, &str)] = &[
    ("msi-x", "qemu-xhci"),
    ("msi", "nec-usb-xhci,msi=on,msix=off"),
    ("line", "nec-usb-xhci,msi=off,msix=off"),
];

/// The USB devices a machine can have, by the name scripts use, and the
/// QEMU device each one stands for.
pub const DEVICES: &[(&str, &str)] = &[
    // Full speed, which is the most that keyboards and mice usually do.
    ("keyboard", "usb-kbd,usb_version=1"),
    ("mouse", "usb-mouse,usb_version=1"),
    // The same at high speed.
    ("fast-keyboard", "usb-kbd"),
    ("fast-mouse", "usb-mouse"),
    // A mouse that says where the pointer is and has no boot protocol.
    ("tablet", "usb-tablet"),
    // A device that says it is a mouse with the boot protocol and refuses
    // the request to use it.
    ("pen-tablet", "usb-wacom-tablet"),
    // Eight ports at full speed, and so is everything behind it.
    (HUB, "usb-hub"),
    // A device of a kind DuffOS has no driver for.
    ("network", "usb-net"),
    // The same with something at the other end, which the script names with `option
    // qemu`, and a loudspeaker, for a machine whose sound is written down (`option
    // sound`). Both work at full speed.
    ("adapter", "usb-net,netdev=usb-net"),
    (LOUDSPEAKER, "usb-audio,audiodev=sound"),
];

/// Most ports on the way to a device: one of the controller and one of each
/// hub, of which USB allows five in a row.
const MAX_PORTS: usize = 6;

/// A port that a script names: that of the controller, and behind it one for each
/// hub on the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Port {
    numbers: [u8; MAX_PORTS],
    count: usize,
}

impl Port {
    /// Reads `1.2.1`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut port = Self { numbers: [0; MAX_PORTS], count: 0 };
        for number in text.split('.') {
            *port.numbers.get_mut(port.count)? = number.parse().ok().filter(|&number| number > 0)?;
            port.count += 1;
        }
        Some(port)
    }

    fn numbers(&self) -> &[u8] {
        &self.numbers[..self.count]
    }

    pub(super) fn is_behind_a_hub(&self) -> bool {
        self.count > 1
    }

    /// The port of the hub that this one belongs to; `None` for a port of the
    /// controller.
    fn of_the_hub(&self) -> Option<Self> {
        self.is_behind_a_hub().then(|| {
            let mut hub = *self;
            hub.count -= 1;
            hub.numbers[hub.count] = 0;
            hub
        })
    }
}

impl fmt::Display for Port {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let numbers: Vec<String> = self.numbers().iter().map(u8::to_string).collect();
        f.write_str(&numbers.join("."))
    }
}

/// Takes the name a script uses apart: what it is, and the port if it says one.
/// `None` if what it says is no port.
pub fn name_and_port(name: &str) -> Option<(&str, Option<Port>)> {
    match name.split_once('@') {
        None => Some((name, None)),
        Some((what, port)) => Some((what, Some(Port::parse(port)?))),
    }
}

/// The name QEMU knows a USB device by, from the name a script uses.
pub fn device_id(name: &str) -> String {
    // QEMU does not take the sign in the name of a device.
    format!("usb-{}", name.replace('@', "-"))
}

/// The end of the description of a USB device for QEMU, which says where it is.
pub(super) fn on_port(port: Option<Port>) -> String {
    let port = port.map_or(String::new(), |port| format!(",port={port}"));
    format!("bus={CONTROLLER}.0{port}")
}

/// The description of a USB device for QEMU's `-device` option or its
/// `device_add` command, from the name a script uses.
pub fn device(name: &str) -> Option<String> {
    let (what, port) = name_and_port(name)?;
    let (_, device) = DEVICES.iter().find(|(known, _)| *known == what)?;
    Some(format!("{device},id={},{}", device_id(name), on_port(port)))
}

impl Usb {
    /// The ports of the devices that say theirs, with what is there.
    fn placed(&self) -> impl Iterator<Item = (Port, &str)> {
        self.devices.iter().flatten().filter_map(|name| {
            let (what, port) = name_and_port(name)?;
            Some((port?, what))
        })
    }

    /// QEMU's options for the controller, if the machine has one, and for the
    /// devices that say where they are: a disk may be behind one of them. `disks`
    /// are the ports of the disks, as far as they say them; with `old` the
    /// controller has no USB 3 ports.
    pub(super) fn controller(&self, disks: &[Option<Port>], old: bool) -> Result<Vec<String>> {
        if self.devices.is_none() && disks.is_empty() && self.lab.is_none() {
            return Ok(Vec::new());
        }
        let devices = self.devices.iter().flatten().map(|name| name_and_port(name).and_then(|(_, port)| port));
        let ports: Vec<Option<Port>> = devices.chain(disks.iter().copied()).collect();
        let hubs: Vec<Port> = self.placed().filter(|(_, what)| *what == HUB).map(|(port, _)| port).collect();
        for port in ports.iter().flatten() {
            if port.of_the_hub().is_some_and(|hub| !hubs.contains(&hub)) {
                return Err(format!("there is no hub that has the USB port {port}").into());
            }
        }
        // What is behind a hub takes none of the sockets.
        let taken = ports.iter().filter(|port| port.is_none_or(|port| port.of_the_hub().is_none())).count();
        let taken = taken + usize::from(self.lab.is_some());
        if taken >= SOCKETS {
            return Err(format!(
                "the USB controller takes {} devices and no more: QEMU would put a hub in between",
                SOCKETS - 1
            )
            .into());
        }
        let kind = self.interrupts.as_deref().unwrap_or(INTERRUPTS[0].0);
        let (_, model) = INTERRUPTS
            .iter()
            .find(|(name, _)| *name == kind)
            .ok_or_else(|| format!("no USB controller interrupts by {kind:?}"))?;
        // "p3" is the number of USB 3 ports.
        let usb3 = if old { ",p3=0" } else { "" };
        let mut arguments = vec!["-device".into(), format!("{model},id={CONTROLLER}{usb3}")];
        // A hub before what is behind it.
        let mut placed: Vec<&String> = self.devices.iter().flatten().filter(|name| name.contains('@')).collect();
        placed.sort_by_key(|name| name.matches('.').count());
        add_devices(&mut arguments, placed)?;
        Ok(arguments)
    }

    /// QEMU's options for the other devices, which get the ports that the disks
    /// leave free. The one of the lab is the last.
    pub(super) fn arguments(&self) -> Result<Vec<String>> {
        let mut arguments = Vec::new();
        add_devices(&mut arguments, self.devices.iter().flatten().filter(|name| !name.contains('@')))?;
        if let Some(port) = self.lab {
            arguments.extend([
                "-chardev".into(),
                format!("socket,id=usb-lab,host=127.0.0.1,port={port}"),
                "-device".into(),
                format!("usb-redir,chardev=usb-lab,id=usb-lab,{}", on_port(None)),
            ]);
        }
        Ok(arguments)
    }
}

fn add_devices<'a>(arguments: &mut Vec<String>, names: impl IntoIterator<Item = &'a String>) -> Result<()> {
    for name in names {
        let device = device(name).ok_or_else(|| format!("unknown USB device {name:?}"))?;
        arguments.extend(["-device".into(), device]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_device_has_a_name_of_its_own_on_the_controller() {
        for (name, _) in DEVICES {
            let device = device(name).unwrap();
            assert!(device.ends_with(&format!(",id=usb-{name},bus=xhci.0")), "{device}");
        }
        assert_eq!(device("keyboard").unwrap(), "usb-kbd,usb_version=1,id=usb-keyboard,bus=xhci.0");
        assert_eq!(device(DISK), None);
        assert_eq!(device_id(DISK), "usb-disk");
    }

    #[test]
    fn there_is_a_controller_where_something_needs_one() {
        let none = Usb::default();
        let disk = &[None][..];
        assert!(none.controller(&[], false).unwrap().is_empty());
        assert_eq!(none.controller(disk, false).unwrap(), ["-device", "qemu-xhci,id=xhci"]);
        assert_eq!(none.controller(disk, true).unwrap(), ["-device", "qemu-xhci,id=xhci,p3=0"]);
        let by = |interrupts: &str| Usb { interrupts: Some(interrupts.into()), ..Usb::default() };
        assert_eq!(by("msi-x").controller(disk, false).unwrap(), ["-device", "qemu-xhci,id=xhci"]);
        assert_eq!(by("msi").controller(disk, true).unwrap(), ["-device", "nec-usb-xhci,msi=on,msix=off,id=xhci,p3=0"]);
        assert_eq!(by("line").controller(disk, false).unwrap(), ["-device", "nec-usb-xhci,msi=off,msix=off,id=xhci"]);
        assert!(by("smoke").controller(disk, false).is_err());
        assert!(by("msi").controller(&[], false).unwrap().is_empty());
        let empty = Usb { devices: Some(Vec::new()), ..Usb::default() };
        assert_eq!(empty.controller(&[], false).unwrap(), ["-device", "qemu-xhci,id=xhci"]);
        assert!(empty.arguments().unwrap().is_empty());

        // Three devices, the disks among them.
        let two = Usb { devices: Some(vec!["keyboard".into(), "mouse".into()]), ..Usb::default() };
        assert!(two.controller(disk, false).is_ok());
        assert!(two.controller(&[None, None], false).is_err());
        assert_eq!(
            two.arguments().unwrap(),
            [
                "-device",
                "usb-kbd,usb_version=1,id=usb-keyboard,bus=xhci.0",
                "-device",
                "usb-mouse,usb_version=1,id=usb-mouse,bus=xhci.0"
            ]
        );
    }

    #[test]
    fn the_device_of_the_lab_is_one_like_the_others() {
        let usb = |devices: &[&str], lab| Usb {
            devices: Some(devices.iter().map(|name| name.to_string()).collect()),
            lab,
            ..Usb::default()
        };
        // It is the only one, and there is a controller for it.
        let alone = Usb { lab: Some(40000), ..Usb::default() };
        assert_eq!(alone.controller(&[], false).unwrap(), ["-device", "qemu-xhci,id=xhci"]);
        assert_eq!(
            usb(&["mouse"], Some(40000)).arguments().unwrap(),
            [
                "-device",
                "usb-mouse,usb_version=1,id=usb-mouse,bus=xhci.0",
                "-chardev",
                "socket,id=usb-lab,host=127.0.0.1,port=40000",
                "-device",
                "usb-redir,chardev=usb-lab,id=usb-lab,bus=xhci.0"
            ]
        );
        assert!(usb(&["mouse", "keyboard"], Some(0)).controller(&[], false).is_ok());
        assert!(usb(&["mouse", "keyboard"], Some(0)).controller(&[None], false).is_err());
    }

    #[test]
    fn a_device_can_be_behind_a_hub() {
        assert_eq!(device("hub@1").unwrap(), "usb-hub,id=usb-hub-1,bus=xhci.0,port=1");
        assert_eq!(device("mouse@1.8.2").unwrap(), "usb-mouse,usb_version=1,id=usb-mouse-1.8.2,bus=xhci.0,port=1.8.2");
        assert_eq!(device_id("mouse@1.8.2"), "usb-mouse-1.8.2");
        for wrong in ["hub@", "hub@0", "hub@1.", "hub@1.x", "hub@1.1.1.1.1.1.1", "hub@256", "@1", "disk@1"] {
            assert_eq!(device(wrong), None, "{wrong:?}");
        }

        let usb = |devices: &[&str]| Usb {
            devices: Some(devices.iter().map(|name| name.to_string()).collect()),
            ..Usb::default()
        };
        // The hubs come first, the outer ones before those behind them, and
        // what is behind one takes no socket of the controller.
        let deep = usb(&["keyboard@1.1.2", "tablet", "hub@1.1", "mouse@1.1.1", "hub@1", "network@1.2"]);
        assert_eq!(
            deep.controller(&[Port::parse("1.3")], false).unwrap(),
            [
                "-device",
                "qemu-xhci,id=xhci",
                "-device",
                "usb-hub,id=usb-hub-1,bus=xhci.0,port=1",
                "-device",
                "usb-hub,id=usb-hub-1.1,bus=xhci.0,port=1.1",
                "-device",
                "usb-net,id=usb-network-1.2,bus=xhci.0,port=1.2",
                "-device",
                "usb-kbd,usb_version=1,id=usb-keyboard-1.1.2,bus=xhci.0,port=1.1.2",
                "-device",
                "usb-mouse,usb_version=1,id=usb-mouse-1.1.1,bus=xhci.0,port=1.1.1"
            ]
        );
        assert_eq!(deep.arguments().unwrap(), ["-device", "usb-tablet,id=usb-tablet,bus=xhci.0"]);
        assert!(usb(&["hub@1", "hub@2", "mouse", "keyboard"]).controller(&[], false).is_err());

        // There has to be a hub, and it has to be the right one.
        for (devices, disk) in [
            (&["mouse@1.1"][..], None),
            (&["hub@2", "mouse@1.1"], None),
            (&["hub", "mouse@1.1"], None),
            (&["hub@1"], Port::parse("1.1.1")),
        ] {
            let error = usb(devices).controller(&[disk], false).unwrap_err().to_string();
            assert!(error.contains("no hub"), "{devices:?}: {error}");
        }
    }
}
