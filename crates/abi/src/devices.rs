//! Devices on the USB, for programs that drive one themselves: a printer, a camera,
//! something of one's own. And those that are connected by Bluetooth, for the
//! Settings program.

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

/// Numbers of the calls about Bluetooth, [`crate::call::BLUETOOTH_INFO`] and those behind it.
pub mod bluetooth {
    /// How it stands with the adapter, in a [`crate::BluetoothInfo`]: there is none that DuffOS
    /// knows.
    pub const ADAPTER_NONE: u8 = 0;
    /// There is one, and Bluetooth is switched off.
    pub const ADAPTER_OFF: u8 = 1;
    /// It is being started.
    pub const ADAPTER_STARTING: u8 = 2;
    /// It works.
    pub const ADAPTER_ON: u8 = 3;
    /// It waits for its program, which its maker keeps in a file that DuffOS does not have.
    pub const ADAPTER_NEEDS_FILE: u8 = 4;
    /// It only knows Bluetooth Low Energy, which DuffOS does not speak.
    pub const ADAPTER_LOW_ENERGY: u8 = 5;
    /// It does not answer, or not as it should.
    pub const ADAPTER_FAILED: u8 = 6;
    /// The system was started in safe mode, without Bluetooth.
    pub const ADAPTER_SAFE_MODE: u8 = 7;

    /// How far the pairing is that somebody has begun: there was none yet.
    pub const PAIRING_NONE: u8 = 0;
    /// The device is being talked to.
    pub const PAIRING_BEGUN: u8 = 1;
    /// The user is to say whether the device shows the same number.
    pub const PAIRING_COMPARE: u8 = 2;
    /// The user is to type the number on the device, and Enter.
    pub const PAIRING_TYPE: u8 = 3;
    /// The device can type, and nobody can say whether it is the one the user means: it has
    /// neither shown a number nor had one typed on it. The user is to say whether he wants it all the
    /// same.
    pub const PAIRING_UNPROVEN: u8 = 4;
    /// The device is paired.
    pub const PAIRING_DONE: u8 = 5;
    /// It is not, and `why` says why.
    pub const PAIRING_FAILED: u8 = 6;

    /// What a device is, in a [`crate::BluetoothRecord`]: something else than those below.
    pub const KIND_OTHER: u8 = 0;
    pub const KIND_KEYBOARD: u8 = 1;
    pub const KIND_MOUSE: u8 = 2;
    /// A keyboard with something to point with.
    pub const KIND_BOTH: u8 = 3;
    /// Something else that is worked with the hands, such as a gamepad.
    pub const KIND_INPUT: u8 = 4;

    /// How it stands with a device: it was found nearby.
    pub const DEVICE_NEARBY: u8 = 0;
    /// It was found nearby, and only speaks Bluetooth Low Energy: it cannot be paired.
    pub const DEVICE_LOW_ENERGY: u8 = 1;
    /// It is paired, and not here at the moment.
    pub const DEVICE_AWAY: u8 = 2;
    /// It is paired, and called because somebody wants to have it connected now.
    pub const DEVICE_CONNECTING: u8 = 3;
    /// It is paired and connected.
    pub const DEVICE_CONNECTED: u8 = 4;

    /// Why something about a device has come to nothing: it has not.
    pub const WHY_NOTHING: u8 = 0;
    /// It does not answer.
    pub const WHY_NO_ANSWER: u8 = 1;
    /// The connection was lost.
    pub const WHY_LOST: u8 = 2;
    /// The device has ended it.
    pub const WHY_ENDED: u8 = 3;
    /// The device does not want to be paired.
    pub const WHY_DECLINED: u8 = 4;
    /// The number that was typed on it is another one.
    pub const WHY_WRONG_CODE: u8 = 5;
    /// It does not know this computer any more.
    pub const WHY_FORGOT_US: u8 = 6;
    /// It uses the address of a paired device and cannot prove that it is that one.
    pub const WHY_IMPOSTOR: u8 = 7;
    /// What it sends would not be protected from being listened to, or badly.
    pub const WHY_NOT_ENCRYPTED: u8 = 8;
    /// Neither a keyboard nor a mouse nor anything else to put something in with.
    pub const WHY_NO_INPUT_DEVICE: u8 = 9;
    /// It is one, and DuffOS does not understand what it sends.
    pub const WHY_NOT_USABLE: u8 = 10;
    /// The user wanted it so.
    pub const WHY_BY_USER: u8 = 11;
    /// Bluetooth was switched off, or the adapter was unplugged.
    pub const WHY_ADAPTER_OFF: u8 = 12;
    /// Another device is being paired.
    pub const WHY_BUSY: u8 = 13;
    /// It is paired already.
    pub const WHY_PAIRED_ALREADY: u8 = 14;
    /// There are as many paired devices as there can be.
    pub const WHY_TOO_MANY: u8 = 15;
    /// It only speaks Bluetooth Low Energy.
    pub const WHY_LOW_ENERGY: u8 = 16;
    /// Something else.
    pub const WHY_OTHER: u8 = 17;

    /// What [`crate::call::BLUETOOTH_CONTROL`] does: looks for devices for [`SCAN_MS`]
    /// milliseconds from now on. Whoever wants to look longer says it again. No address.
    pub const SCAN: u64 = 0;
    /// Looks for devices no longer. No address.
    pub const STOP_SCAN: u64 = 1;
    /// Pairs a device that was found.
    pub const PAIR: u64 = 2;
    /// What the user was asked about the device that is being paired is as it should be.
    pub const CONFIRM: u64 = 3;
    /// It is not, or the device is not to be paired any more.
    pub const REFUSE: u64 = 4;
    /// Calls a paired device.
    pub const CONNECT: u64 = 5;
    /// Ends the connection to a paired device, until it is to be connected again or calls itself.
    pub const DISCONNECT: u64 = 6;
    /// Ends the connection to a paired device and throws its key away.
    pub const FORGET: u64 = 7;

    /// How long one [`SCAN`] holds.
    pub const SCAN_MS: u64 = 15_000;
}

/// How it stands with Bluetooth, as [`crate::call::BLUETOOTH_INFO`] writes it.
///
/// The number of an address has its six bytes in the order in which it is written:
/// `34:88:5D:00:00:01` is `0x34885D000001`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct BluetoothInfo {
    /// The address of the adapter. Zero until it has said it.
    pub adapter: u64,
    /// The address of the device that is being paired, or was the last to be.
    pub pairing: u64,
    /// The number to compare or to type, of six digits.
    pub number: u32,
    /// [`bluetooth::ADAPTER_NONE`] and those after it.
    pub state: u8,
    /// 1 while devices are looked for.
    pub is_scanning: u8,
    /// [`bluetooth::PAIRING_NONE`] and those after it.
    pub step: u8,
    /// Why the pairing has come to nothing: [`bluetooth::WHY_NOTHING`] and those after it.
    pub why: u8,
    /// The port of the adapter, and those of the hubs on the way there: `5-2`.
    pub place: [u8; 24],
    /// What the adapter calls itself. Empty if it does not say.
    pub name: [u8; 64],
}

// SAFETY: integers and arrays of them, one behind the other; the test
// `plain_structures_have_no_gaps` adds them up.
unsafe impl Plain for BluetoothInfo {}

impl BluetoothInfo {
    /// A computer without Bluetooth.
    pub const fn empty() -> Self {
        Self {
            adapter: 0,
            pairing: 0,
            number: 0,
            state: bluetooth::ADAPTER_NONE,
            is_scanning: 0,
            step: bluetooth::PAIRING_NONE,
            why: bluetooth::WHY_NOTHING,
            place: [0; 24],
            name: [0; 64],
        }
    }

    pub fn place(&self) -> &str {
        text(&self.place)
    }

    pub fn name(&self) -> &str {
        text(&self.name)
    }

    /// Puts the two texts into the record, each cut where its field ends.
    pub fn set_texts(&mut self, place: &str, name: &str) {
        SystemInfo::put_text(&mut self.place, place);
        SystemInfo::put_text(&mut self.name, name);
    }
}

/// A device that is paired or was found nearby, as [`crate::call::BLUETOOTH_LIST`] writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct BluetoothRecord {
    /// Its address, as in [`BluetoothInfo`].
    pub address: u64,
    /// [`bluetooth::KIND_OTHER`] and those after it, as the device says.
    pub kind: u8,
    /// [`bluetooth::DEVICE_NEARBY`] and those after it.
    pub state: u8,
    /// Why a paired device was not used the last time it was here or was called:
    /// [`bluetooth::WHY_NOTHING`] and those after it.
    pub why: u8,
    /// How strongly it was heard, as the two's complement of a number that is nearly
    /// always below zero, in dBm. Zero if that is not known.
    pub strength: u8,
    pub reserved: [u8; 4],
    /// What the device calls itself. Empty as long as it has not said it. Anybody can give a
    /// device any name.
    pub name: [u8; 112],
}

// SAFETY: integers and arrays of them, one behind the other; the test
// `plain_structures_have_no_gaps` adds them up.
unsafe impl Plain for BluetoothRecord {}

impl BluetoothRecord {
    /// A record with nothing in it, for the kernel to fill.
    pub const fn empty() -> Self {
        Self { address: 0, kind: 0, state: 0, why: 0, strength: 0, reserved: [0; 4], name: [0; 112] }
    }

    pub fn name(&self) -> &str {
        text(&self.name)
    }

    /// Puts the name into the record, cut where its field ends.
    pub fn set_name(&mut self, name: &str) {
        SystemInfo::put_text(&mut self.name, name);
    }
}

/// The text in a field of a record.
fn text(field: &[u8]) -> &str {
    let len = field.iter().position(|&byte| byte == 0).unwrap_or(field.len());
    core::str::from_utf8(&field[..len]).unwrap_or("")
}
