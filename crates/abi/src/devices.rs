//! Devices on the USB, for programs that drive one themselves: a printer, a camera,
//! something of one's own.

use crate::{Plain, SystemInfo};

/// Numbers of the calls about devices on the USB, [`crate::call::USB_LIST`] and those
/// behind it.
pub mod usb {
    /// Who has an interface, in a [`crate::UsbRecord`]: nobody, and a program can take it.
    pub const FREE: u8 = 0;
    /// The system: it drives the interface, or keeps things of this kind for itself.
    pub const SYSTEM: u8 = 1;
    /// A program.
    pub const PROGRAM: u8 = 2;

    /// How fast a device is connected: 1.5 Mbit/s.
    pub const SPEED_LOW: u8 = 1;
    /// 12 Mbit/s.
    pub const SPEED_FULL: u8 = 2;
    /// 480 Mbit/s.
    pub const SPEED_HIGH: u8 = 3;
    /// 5 Gbit/s or more.
    pub const SPEED_SUPER: u8 = 4;

    /// The most bytes one [`crate::call::USB_TRANSFER`] moves.
    pub const MAX_BYTES: usize = 1 << 20;
    /// How many interfaces a program can have at once.
    pub const MAX_OPEN: usize = 8;

    /// Each packet that [`crate::call::USB_STREAM`] writes begins with this many bytes: how many it
    /// has, and one of the two numbers below, each in two bytes with the lower one first. Behind that
    /// the packet itself comes, and as many zeros as make a multiple of four.
    pub const PACKET_HEAD: usize = 4;
    /// The packet is as the device has sent it.
    pub const PACKET_WHOLE: u16 = 0;
    /// Here something was lost, one packet or several. There are no bytes of it.
    pub const PACKET_LOST: u16 = 1;
}

/// An interface of a device on the USB, as [`crate::call::USB_LIST`] writes it. A device
/// can have several, and each is a thing of its own: a printer with a scanner has two.
///
/// The texts end where their field does, or before that at the first zero.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct UsbRecord {
    /// The number the calls know the device by. It has it until it is unplugged, and no
    /// other device ever gets it.
    pub device: u32,
    /// The maker and the product, in the numbers that USB gives out.
    pub vendor: u16,
    pub product: u16,
    /// The number of the interface, and what it is.
    pub interface: u8,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    /// [`usb::SPEED_LOW`] and those after it.
    pub speed: u8,
    /// [`usb::FREE`], [`usb::SYSTEM`] or [`usb::PROGRAM`].
    pub state: u8,
    pub reserved: [u8; 2],
    /// The port, and those of the hubs on the way there: `5-2`.
    pub place: [u8; 24],
    /// What the device calls itself. Empty if it does not say.
    pub name: [u8; 56],
    /// What the system does with the interface, or the name of the program that has it.
    /// Empty if nobody has it, and if it is of a kind that the system does not know how to
    /// drive.
    pub driver: [u8; 16],
}

// SAFETY: integers and arrays of them, one behind the other; the test
// `plain_structures_have_no_gaps` adds them up.
unsafe impl Plain for UsbRecord {}

impl UsbRecord {
    /// A record with nothing in it, for the kernel to fill.
    pub const fn empty() -> Self {
        Self {
            device: 0,
            vendor: 0,
            product: 0,
            interface: 0,
            class: 0,
            subclass: 0,
            protocol: 0,
            speed: 0,
            state: 0,
            reserved: [0; 2],
            place: [0; 24],
            name: [0; 56],
            driver: [0; 16],
        }
    }

    pub fn place(&self) -> &str {
        text(&self.place)
    }

    pub fn name(&self) -> &str {
        text(&self.name)
    }

    pub fn driver(&self) -> &str {
        text(&self.driver)
    }

    /// Puts the three texts into the record, each cut where its field ends.
    pub fn set_texts(&mut self, place: &str, name: &str, driver: &str) {
        SystemInfo::put_text(&mut self.place, place);
        SystemInfo::put_text(&mut self.name, name);
        SystemInfo::put_text(&mut self.driver, driver);
    }
}

/// The text in a field of a record.
fn text(field: &[u8]) -> &str {
    let len = field.iter().position(|&byte| byte == 0).unwrap_or(field.len());
    core::str::from_utf8(&field[..len]).unwrap_or("")
}
