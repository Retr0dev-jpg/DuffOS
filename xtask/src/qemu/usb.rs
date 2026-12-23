//! The USB controller of a virtual machine and the devices on its ports.

use crate::Result;

/// The USB ports of a machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Usb {
    /// The devices on the ports, by the names of [`DEVICES`]. `None` for a
    /// machine without a USB controller, which it has anyway if one of its
    /// disks is a USB disk.
    pub devices: Option<Vec<String>>,
    /// How its controller interrupts, by the names of [`INTERRUPTS`]. `None`
    /// is the first of them.
    pub interrupts: Option<String>,
}

/// The name QEMU knows the USB controller by. Its ports are the bus
/// `xhci.0`.
pub(super) const CONTROLLER: &str = "xhci";
/// What a script calls the disk when it is a USB disk.
pub const DISK: &str = "disk";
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
    // A pointing device that reports positions and has no boot protocol.
    ("tablet", "usb-tablet"),
    // A device that says it is a mouse with the boot protocol and refuses
    // the request to use it.
    ("pen-tablet", "usb-wacom-tablet"),
    ("hub", "usb-hub"),
    // A device of a kind DuffOS has no driver for.
    ("network", "usb-net"),
];

/// The name QEMU knows a USB device by, from the name a script uses.
pub fn device_id(name: &str) -> String {
    format!("usb-{name}")
}

/// The description of a USB device for QEMU's `-device` option or its
/// `device_add` command, from the name a script uses.
pub fn device(name: &str) -> Option<String> {
    let (_, device) = DEVICES.iter().find(|(known, _)| *known == name)?;
    Some(format!("{device},id={},bus={CONTROLLER}.0", device_id(name)))
}

impl Usb {
    /// QEMU's options for the controller, if the machine has one. `disks`
    /// is how many disks are on its ports; with `old` it has no USB 3
    /// ports.
    pub(super) fn controller(&self, disks: usize, old: bool) -> Result<Vec<String>> {
        if self.devices.is_none() && disks == 0 {
            return Ok(Vec::new());
        }
        if self.devices.as_ref().map_or(0, Vec::len) + disks >= SOCKETS {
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
        let ports = if old { ",p3=0" } else { "" };
        Ok(vec!["-device".into(), format!("{model},id={CONTROLLER}{ports}")])
    }

    /// QEMU's options for the devices, which get the ports that the disks
    /// leave free.
    pub(super) fn arguments(&self) -> Result<Vec<String>> {
        let mut arguments = Vec::new();
        for name in self.devices.iter().flatten() {
            let device = device(name).ok_or_else(|| format!("unknown USB device {name:?}"))?;
            arguments.extend(["-device".into(), device]);
        }
        Ok(arguments)
    }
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
        assert!(none.controller(0, false).unwrap().is_empty());
        assert_eq!(none.controller(1, false).unwrap(), ["-device", "qemu-xhci,id=xhci"]);
        assert_eq!(none.controller(1, true).unwrap(), ["-device", "qemu-xhci,id=xhci,p3=0"]);
        let by = |interrupts: &str| Usb { interrupts: Some(interrupts.into()), ..Usb::default() };
        assert_eq!(by("msi-x").controller(1, false).unwrap(), ["-device", "qemu-xhci,id=xhci"]);
        assert_eq!(by("msi").controller(1, true).unwrap(), ["-device", "nec-usb-xhci,msi=on,msix=off,id=xhci,p3=0"]);
        assert_eq!(by("line").controller(1, false).unwrap(), ["-device", "nec-usb-xhci,msi=off,msix=off,id=xhci"]);
        assert!(by("smoke").controller(1, false).is_err());
        assert!(by("msi").controller(0, false).unwrap().is_empty());
        let empty = Usb { devices: Some(Vec::new()), ..Usb::default() };
        assert_eq!(empty.controller(0, false).unwrap(), ["-device", "qemu-xhci,id=xhci"]);
        assert!(empty.arguments().unwrap().is_empty());

        // Three devices, the disks among them.
        let two = Usb { devices: Some(vec!["keyboard".into(), "mouse".into()]), ..Usb::default() };
        assert!(two.controller(1, false).is_ok());
        assert!(two.controller(2, false).is_err());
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
}
