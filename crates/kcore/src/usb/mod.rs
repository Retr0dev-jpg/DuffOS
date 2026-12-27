//! USB: the parts of the protocol that do not depend on a host controller.
//!
//! These are the requests a host sends over the control endpoint of a
//! device, and the descriptors a device answers with: what it is, and which
//! interfaces and endpoints it has ([`configuration`]). Where a device is
//! connected is a [`path::Path`], and what the hubs on the way there do and
//! say is in [`hub`]. What a program may do with a device is in [`programs`].
//! Everything follows the USB 2.0 specification, chapter 9,
//! and the USB 3.0 additions to it.

pub mod configuration;
pub mod hub;
pub mod path;
pub mod programs;

use core::fmt;

use crate::hid;

/// Types of descriptors, as they appear in the second byte of each.
pub mod descriptor {
    pub const DEVICE: u8 = 1;
    pub const CONFIGURATION: u8 = 2;
    pub const STRING: u8 = 3;
    pub const INTERFACE: u8 = 4;
    pub const ENDPOINT: u8 = 5;
    /// Says that some of the interfaces belong together.
    pub const INTERFACE_ASSOCIATION: u8 = 0x0B;
    /// Follows the endpoint descriptor of a SuperSpeed device.
    pub const ENDPOINT_COMPANION: u8 = 0x30;
}

/// Class codes of devices and interfaces.
pub mod class {
    pub const AUDIO: u8 = 0x01;
    /// Network adapters, modems, serial ports.
    pub const COMMUNICATION: u8 = 0x02;
    pub const HID: u8 = 0x03;
    pub const PRINTER: u8 = 0x07;
    pub const MASS_STORAGE: u8 = 0x08;
    pub const HUB: u8 = 0x09;
    /// The other half of what is [`COMMUNICATION`].
    pub const COMMUNICATION_DATA: u8 = 0x0A;
    /// Cameras, and boxes that make a picture for the computer out of that of another device.
    pub const VIDEO: u8 = 0x0E;
    /// Bluetooth, and some network adapters.
    pub const WIRELESS: u8 = 0xE0;
    /// What has no class of its own.
    pub const MISCELLANEOUS: u8 = 0xEF;
}

/// Length of a device descriptor.
pub const DEVICE_DESCRIPTOR_BYTES: usize = 18;
/// Language of the strings DuffOS asks a device for: English (United States).
pub const LANGUAGE_ENGLISH_US: u16 = 0x0409;

/// The speed a device is connected at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    /// 1.5 Mbit/s.
    Low,
    /// 12 Mbit/s.
    Full,
    /// 480 Mbit/s.
    High,
    /// 5 Gbit/s or more.
    Super,
}

impl Speed {
    /// The name the specification gives the speed, for the log.
    pub fn name(self) -> &'static str {
        match self {
            Speed::Low => "low-speed",
            Speed::Full => "full-speed",
            Speed::High => "high-speed",
            Speed::Super => "SuperSpeed",
        }
    }

    /// The largest packet of the control endpoint before the device has
    /// been asked. Low, high and SuperSpeed devices have no choice; a
    /// full-speed device may use 8, 16, 32 or 64 bytes, and 8 is what all of
    /// them can take.
    pub fn default_control_packet(self) -> u16 {
        match self {
            Speed::Low | Speed::Full => 8,
            Speed::High => 64,
            Speed::Super => 512,
        }
    }
}

/// The eight bytes that start every control transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setup {
    /// Direction, type and recipient of the request.
    pub request_type: u8,
    pub request: u8,
    pub value: u16,
    pub index: u16,
    /// Number of bytes of the data stage.
    pub length: u16,
}

/// `request_type`: the device answers with data.
const DIRECTION_IN: u8 = 0x80;
/// `request_type`: a request of the device's class, not a standard one.
const TYPE_CLASS: u8 = 0x20;
const RECIPIENT_INTERFACE: u8 = 0x01;
const RECIPIENT_ENDPOINT: u8 = 0x02;

const REQUEST_CLEAR_FEATURE: u8 = 1;
const REQUEST_GET_DESCRIPTOR: u8 = 6;
const REQUEST_SET_CONFIGURATION: u8 = 9;
const REQUEST_SET_INTERFACE: u8 = 11;
/// Feature selector of an endpoint: the endpoint is halted.
const FEATURE_ENDPOINT_HALT: u16 = 0;

impl Setup {
    /// Asks for `length` bytes of a descriptor. `index` selects one of
    /// several descriptors of the same kind; `language` is zero except for
    /// strings.
    pub const fn get_descriptor(kind: u8, index: u8, language: u16, length: u16) -> Self {
        Self {
            request_type: DIRECTION_IN,
            request: REQUEST_GET_DESCRIPTOR,
            value: (kind as u16) << 8 | index as u16,
            index: language,
            length,
        }
    }

    /// Asks for `length` bytes of a descriptor that belongs to an interface and
    /// is not part of the configuration.
    pub const fn get_interface_descriptor(kind: u8, interface: u8, length: u16) -> Self {
        Self {
            request_type: DIRECTION_IN | RECIPIENT_INTERFACE,
            request: REQUEST_GET_DESCRIPTOR,
            value: (kind as u16) << 8,
            index: interface as u16,
            length,
        }
    }

    /// Makes the configuration with the given value the active one.
    pub const fn set_configuration(value: u8) -> Self {
        Self {
            request_type: 0,
            request: REQUEST_SET_CONFIGURATION,
            value: value as u16,
            index: 0,
            length: 0,
        }
    }

    /// Puts an interface into one of its settings.
    pub const fn set_interface(interface: u8, setting: u8) -> Self {
        Self {
            request_type: RECIPIENT_INTERFACE,
            request: REQUEST_SET_INTERFACE,
            value: setting as u16,
            index: interface as u16,
            length: 0,
        }
    }

    /// Ends the halt of the endpoint with the given address, which a device
    /// enters when it answers with a stall.
    pub const fn clear_endpoint_halt(endpoint_address: u8) -> Self {
        Self {
            request_type: RECIPIENT_ENDPOINT,
            request: REQUEST_CLEAR_FEATURE,
            value: FEATURE_ENDPOINT_HALT,
            index: endpoint_address as u16,
            length: 0,
        }
    }

    /// A request of the class of an interface.
    pub const fn class_interface(to_host: bool, request: u8, value: u16, interface: u8, length: u16) -> Self {
        Self {
            request_type: if to_host { DIRECTION_IN } else { 0 } | TYPE_CLASS | RECIPIENT_INTERFACE,
            request,
            value,
            index: interface as u16,
            length,
        }
    }

    /// The same of the class for the endpoint with the given address.
    pub const fn class_endpoint(to_host: bool, request: u8, value: u16, endpoint_address: u8, length: u16) -> Self {
        Self {
            request_type: if to_host { DIRECTION_IN } else { 0 } | TYPE_CLASS | RECIPIENT_ENDPOINT,
            request,
            value,
            index: endpoint_address as u16,
            length,
        }
    }

    /// Whether the data stage, if there is one, goes from the device to the
    /// host.
    pub const fn is_in(&self) -> bool {
        self.request_type & DIRECTION_IN != 0
    }

    /// The request whose packet is this number, as [`Setup::to_u64`] makes it.
    pub const fn from_u64(packet: u64) -> Self {
        Self {
            request_type: packet as u8,
            request: (packet >> 8) as u8,
            value: (packet >> 16) as u16,
            index: (packet >> 32) as u16,
            length: (packet >> 48) as u16,
        }
    }

    /// The packet as it goes over the wire, in one little-endian number.
    pub const fn to_u64(&self) -> u64 {
        self.request_type as u64
            | (self.request as u64) << 8
            | (self.value as u64) << 16
            | (self.index as u64) << 32
            | (self.length as u64) << 48
    }
}

/// Why a descriptor could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DescriptorError {
    /// Fewer bytes than the descriptor needs.
    TooShort,
    /// The type byte is not the one that was asked for.
    WrongType(u8),
    /// A descriptor inside the configuration claims a length that cannot be.
    BadLength,
}

impl fmt::Display for DescriptorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DescriptorError::TooShort => f.write_str("the descriptor is too short"),
            DescriptorError::WrongType(kind) => write!(f, "the device answered with a descriptor of type {kind:#04x}"),
            DescriptorError::BadLength => f.write_str("a descriptor has an impossible length"),
        }
    }
}

fn word(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

/// What a device says about itself as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceDescriptor {
    /// Version of the USB specification, in binary coded decimal (0x0200).
    pub usb_version: u16,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    /// Largest packet of the control endpoint, in bytes.
    pub control_packet: u16,
    pub vendor_id: u16,
    pub product_id: u16,
    /// Index of the string that names the product; zero if there is none.
    pub product_string: u8,
    pub configurations: u8,
}

/// The largest packet of the control endpoint, from the first eight bytes of
/// the device descriptor, which every device can send in one packet.
pub fn control_packet_size(descriptor: &[u8]) -> Result<u16, DescriptorError> {
    if descriptor.len() < 8 {
        return Err(DescriptorError::TooShort);
    }
    if descriptor[1] != descriptor::DEVICE {
        return Err(DescriptorError::WrongType(descriptor[1]));
    }
    let usb_version = word(descriptor, 2);
    Ok(match descriptor[7] {
        // SuperSpeed devices give the size as a power of two.
        exponent @ 5..=15 if usb_version >= 0x0300 => 1 << exponent,
        size => size as u16,
    })
}

/// Reads a device descriptor.
pub fn parse_device_descriptor(bytes: &[u8]) -> Result<DeviceDescriptor, DescriptorError> {
    if bytes.len() < DEVICE_DESCRIPTOR_BYTES || (bytes[0] as usize) < DEVICE_DESCRIPTOR_BYTES {
        return Err(DescriptorError::TooShort);
    }
    Ok(DeviceDescriptor {
        control_packet: control_packet_size(bytes)?,
        usb_version: word(bytes, 2),
        class: bytes[4],
        subclass: bytes[5],
        protocol: bytes[6],
        vendor_id: word(bytes, 8),
        product_id: word(bytes, 10),
        product_string: bytes[15],
        configurations: bytes[17],
    })
}

/// How an endpoint moves its data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferType {
    Control,
    Isochronous,
    Bulk,
    Interrupt,
}

/// One endpoint of an interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    /// Number of the endpoint, with bit 7 set if it sends to the host.
    pub address: u8,
    pub attributes: u8,
    /// The `wMaxPacketSize` field as the device gives it.
    pub max_packet_field: u16,
    /// How often an interrupt endpoint wants to be asked; the unit depends
    /// on the speed.
    pub interval: u8,
    /// From the companion descriptor of a SuperSpeed endpoint: how many
    /// packets beyond the first it can take in one go.
    pub max_burst: u8,
    /// From the same: how many such bursts beyond the first an isochronous
    /// endpoint has in each period (see [`Endpoint::extra_bursts`]).
    pub extra_bursts: u8,
    /// From the same: the most bytes an endpoint with periods moves in one.
    /// Zero without a companion, or if it does not say.
    pub period_bytes: u16,
}

impl Endpoint {
    /// The number of the endpoint, 1 to 15.
    pub fn number(&self) -> u8 {
        self.address & 0x0F
    }

    /// Whether the endpoint sends to the host.
    pub fn is_in(&self) -> bool {
        self.address & 0x80 != 0
    }

    pub fn transfer_type(&self) -> TransferType {
        match self.attributes & 0x3 {
            0 => TransferType::Control,
            1 => TransferType::Isochronous,
            2 => TransferType::Bulk,
            _ => TransferType::Interrupt,
        }
    }

    /// Largest packet in bytes.
    pub fn packet_size(&self) -> u16 {
        self.max_packet_field & 0x07FF
    }

    /// For a high-speed interrupt or isochronous endpoint: how many further
    /// packets it may send in the same microframe.
    pub fn extra_transactions(&self) -> u8 {
        ((self.max_packet_field >> 11) & 0x3) as u8
    }

    /// The packets beyond the first that the endpoint moves in one go at this
    /// speed, as an xHCI controller wants to know it.
    pub fn burst(&self, speed: Speed) -> u8 {
        match (speed, self.transfer_type()) {
            (Speed::Super, _) => self.max_burst,
            (Speed::High, TransferType::Interrupt | TransferType::Isochronous) => self.extra_transactions(),
            _ => 0,
        }
    }

    /// How many bursts beyond the first the endpoint has in a period at this
    /// speed. Only USB 3 knows any, whatever a slower device says.
    pub fn extra_bursts(&self, speed: Speed) -> u8 {
        if speed == Speed::Super { self.extra_bursts } else { 0 }
    }

    /// The most bytes an interrupt or isochronous endpoint moves in one of its
    /// periods at this speed.
    pub fn period_bytes(&self, speed: Speed) -> u16 {
        if speed == Speed::Super && self.period_bytes != 0 {
            return self.period_bytes;
        }
        let bursts = self.extra_bursts(speed) as u32 + 1;
        let bytes = self.packet_size() as u32 * (self.burst(speed) as u32 + 1) * bursts;
        bytes.min(u16::MAX as u32) as u16
    }
}

/// What a device or one of its interfaces is, in the numbers that USB gives out
/// for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClassCode {
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
}

/// What DuffOS can do with an interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A keyboard that can be used with the boot protocol.
    Keyboard,
    /// A mouse that can be used with the boot protocol.
    Mouse,
    /// A keyboard, a mouse or something of that sort without the boot protocol.
    /// What it is stands in what it says about its reports.
    Input,
    /// A mass-storage device that takes SCSI commands by the bulk-only
    /// transport.
    Storage,
    Hub,
    /// Anything else; DuffOS has no driver for it.
    Other,
}

/// Subclass of mass-storage interfaces that take SCSI commands as they are.
const STORAGE_SUBCLASS_SCSI: u8 = 0x06;
/// Protocol of mass-storage interfaces: bulk-only transport.
const STORAGE_PROTOCOL_BULK_ONLY: u8 = 0x50;

impl ClassCode {
    /// What the interface is to DuffOS.
    pub fn kind(&self) -> Kind {
        match (self.class, self.subclass, self.protocol) {
            (class::HID, hid::SUBCLASS_BOOT, hid::PROTOCOL_KEYBOARD) => Kind::Keyboard,
            (class::HID, hid::SUBCLASS_BOOT, hid::PROTOCOL_MOUSE) => Kind::Mouse,
            (class::HID, _, _) => Kind::Input,
            (class::MASS_STORAGE, STORAGE_SUBCLASS_SCSI, STORAGE_PROTOCOL_BULK_ONLY) => Kind::Storage,
            (class::HUB, _, _) => Kind::Hub,
            _ => Kind::Other,
        }
    }

    /// A few words about what the interface is, for the log.
    pub fn description(&self) -> &'static str {
        match (self.kind(), self.class) {
            (Kind::Keyboard, _) => "keyboard",
            (Kind::Mouse, _) => "mouse",
            (Kind::Storage, _) => "mass storage",
            (Kind::Hub, _) => "hub",
            (Kind::Other, class::AUDIO) => "audio",
            (Kind::Other, class::COMMUNICATION | class::COMMUNICATION_DATA) => "communication",
            (Kind::Input, _) => "input device",
            (Kind::Other, 0x06) => "camera or scanner",
            (Kind::Other, class::PRINTER) => "printer",
            (Kind::Other, class::MASS_STORAGE) => "mass storage of an unsupported kind",
            (Kind::Other, 0x0B) => "smart card reader",
            (Kind::Other, class::VIDEO) => "video",
            (Kind::Other, class::WIRELESS) => "wireless controller",
            (Kind::Other, 0xFF) => "vendor-specific function",
            (Kind::Other, _) => "function without a driver",
        }
    }
}

/// Longest text taken from a string descriptor.
pub const MAX_STRING: usize = 48;

/// The text of a string descriptor.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct UsbString {
    bytes: [u8; MAX_STRING],
    len: usize,
}

impl UsbString {
    /// The text. Characters outside of printable ASCII read as `?`.
    pub fn as_str(&self) -> &str {
        // Only printable ASCII is ever stored.
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl fmt::Debug for UsbString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl fmt::Display for UsbString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Reads a string descriptor: UTF-16 text, of which the printable ASCII
/// characters are kept. Blanks at both ends are dropped. Returns `None` for
/// something that is not a string descriptor or holds no text.
pub fn parse_string(bytes: &[u8]) -> Option<UsbString> {
    if bytes.len() < 2 || bytes[1] != descriptor::STRING {
        return None;
    }
    // A device may say that its descriptor is shorter than the front of one.
    let length = (bytes[0] as usize).clamp(2, bytes.len());
    let mut text = UsbString {
        bytes: [0; MAX_STRING],
        len: 0,
    };
    for unit in bytes[2..length].as_chunks::<2>().0 {
        let unit = u16::from_le_bytes(*unit);
        let byte = match unit {
            0 => break,
            0x20..=0x7E => unit as u8,
            _ => b'?',
        };
        // Leading blanks are not stored.
        if text.len < MAX_STRING && !(text.len == 0 && byte == b' ') {
            text.bytes[text.len] = byte;
            text.len += 1;
        }
    }
    while text.len > 0 && text.bytes[text.len - 1] == b' ' {
        text.len -= 1;
    }
    (text.len > 0).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The device descriptor of a keyboard.
    const KEYBOARD_DEVICE: [u8; 18] = [
        0x12, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x40, 0x27, 0x06, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x0B, 0x01,
    ];

    #[test]
    fn setup_packets_are_encoded_as_the_specification_says() {
        let setup = Setup::get_descriptor(descriptor::DEVICE, 0, 0, 18);
        assert_eq!(setup.to_u64().to_le_bytes(), [0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x12, 0x00]);
        assert!(setup.is_in());
        let setup = Setup::get_descriptor(descriptor::STRING, 2, LANGUAGE_ENGLISH_US, 255);
        assert_eq!(setup.to_u64().to_le_bytes(), [0x80, 0x06, 0x02, 0x03, 0x09, 0x04, 0xFF, 0x00]);
        let setup = Setup::set_configuration(1);
        assert_eq!(setup.to_u64().to_le_bytes(), [0x00, 0x09, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00]);
        assert!(!setup.is_in());
        let setup = Setup::clear_endpoint_halt(0x81);
        assert_eq!(setup.to_u64().to_le_bytes(), [0x02, 0x01, 0x00, 0x00, 0x81, 0x00, 0x00, 0x00]);
        let setup = Setup::set_interface(2, 1);
        assert_eq!(setup.to_u64().to_le_bytes(), [0x01, 0x0B, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00]);
        // "Set protocol" of a HID interface and "get max LUN" of a storage one.
        let setup = Setup::class_interface(false, 0x0B, 0, 2, 0);
        assert_eq!(setup.to_u64().to_le_bytes(), [0x21, 0x0B, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00]);
        let setup = Setup::class_interface(true, 0xFE, 0, 0, 1);
        assert_eq!(setup.to_u64().to_le_bytes(), [0xA1, 0xFE, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00]);
        assert_eq!(Setup::from_u64(setup.to_u64()), setup);
        assert_eq!(Setup::from_u64(0x0807_0605_0403_0201).to_u64(), 0x0807_0605_0403_0201);
    }

    #[test]
    fn device_descriptor() {
        let device = parse_device_descriptor(&KEYBOARD_DEVICE).unwrap();
        assert_eq!(device.usb_version, 0x0200);
        assert_eq!((device.vendor_id, device.product_id), (0x0627, 0x0001));
        assert_eq!(device.control_packet, 64);
        assert_eq!(device.product_string, 4);
        assert_eq!(device.configurations, 1);
        assert_eq!(control_packet_size(&KEYBOARD_DEVICE[..8]), Ok(64));

        assert_eq!(parse_device_descriptor(&KEYBOARD_DEVICE[..17]), Err(DescriptorError::TooShort));
        assert_eq!(control_packet_size(&KEYBOARD_DEVICE[..7]), Err(DescriptorError::TooShort));
        let mut wrong = KEYBOARD_DEVICE;
        wrong[1] = descriptor::CONFIGURATION;
        assert_eq!(parse_device_descriptor(&wrong), Err(DescriptorError::WrongType(2)));
    }

    #[test]
    fn superspeed_devices_give_the_control_packet_as_an_exponent() {
        let mut device = KEYBOARD_DEVICE;
        device[2..4].copy_from_slice(&0x0300u16.to_le_bytes());
        device[7] = 9;
        assert_eq!(control_packet_size(&device), Ok(512));
        // The same byte from a USB 2.0 device is a size.
        device[2..4].copy_from_slice(&0x0200u16.to_le_bytes());
        device[7] = 8;
        assert_eq!(control_packet_size(&device), Ok(8));
    }

    #[test]
    fn what_an_interface_is() {
        let code = |class, subclass, protocol| ClassCode { class, subclass, protocol };
        for (code, kind, description) in [
            (code(3, 1, 1), Kind::Keyboard, "keyboard"),
            (code(3, 1, 2), Kind::Mouse, "mouse"),
            (code(3, 0, 0), Kind::Input, "input device"),
            (code(3, 0, 1), Kind::Input, "input device"),
            (code(8, 6, 0x50), Kind::Storage, "mass storage"),
            (code(8, 6, 0x62), Kind::Other, "mass storage of an unsupported kind"),
            (code(9, 0, 0), Kind::Hub, "hub"),
            (code(2, 2, 0xFF), Kind::Other, "communication"),
            (code(0xFF, 1, 1), Kind::Other, "vendor-specific function"),
            (code(0x77, 1, 1), Kind::Other, "function without a driver"),
        ] {
            assert_eq!((code.kind(), code.description()), (kind, description), "{code:?}");
        }
    }

    #[test]
    fn bursts() {
        let mut endpoint = Endpoint {
            address: 0x81,
            attributes: 3,
            // Two further packets of 1024 bytes in the same microframe.
            max_packet_field: 2 << 11 | 1024,
            interval: 1,
            max_burst: 7,
            extra_bursts: 2,
            period_bytes: 0,
        };
        assert_eq!((endpoint.packet_size(), endpoint.extra_transactions()), (1024, 2));
        assert_eq!(endpoint.burst(Speed::Super), 7);
        assert_eq!(endpoint.burst(Speed::High), 2);
        assert_eq!(endpoint.burst(Speed::Full), 0);
        // A high-speed bulk endpoint sends one packet at a time.
        endpoint.attributes = 2;
        assert_eq!(endpoint.burst(Speed::High), 0);
        assert_eq!(endpoint.burst(Speed::Super), 7);
        // An isochronous one sends as many as an interrupt endpoint.
        endpoint.attributes = 0b0101;
        assert_eq!(endpoint.burst(Speed::High), 2);
        assert_eq!(endpoint.burst(Speed::Full), 0);
    }

    #[test]
    fn bytes_in_a_period() {
        let endpoint = Endpoint {
            address: 0x81,
            attributes: 1,
            max_packet_field: 2 << 11 | 1024,
            interval: 1,
            max_burst: 15,
            extra_bursts: 2,
            period_bytes: 40_000,
        };
        assert_eq!(endpoint.period_bytes(Speed::High), 3072);
        // A slower device that has a companion all the same.
        assert_eq!((endpoint.extra_bursts(Speed::High), endpoint.extra_bursts(Speed::Super)), (0, 2));
        // What the device says itself, and without that all it could do.
        assert_eq!(endpoint.period_bytes(Speed::Super), 40_000);
        assert_eq!(Endpoint { period_bytes: 0, ..endpoint }.period_bytes(Speed::Super), 48 * 1024);
        // The largest packet there is at full speed.
        let endpoint = Endpoint { max_packet_field: 1023, ..endpoint };
        assert_eq!(endpoint.period_bytes(Speed::Full), 1023);
        // Numbers that no device can mean do not overflow.
        let endpoint = Endpoint { max_packet_field: u16::MAX, max_burst: u8::MAX, extra_bursts: u8::MAX, period_bytes: 0, ..endpoint };
        assert_eq!(endpoint.period_bytes(Speed::Super), u16::MAX);
    }

    #[test]
    fn strings() {
        let mut bytes = vec![0, descriptor::STRING];
        for unit in "  QEMU USB Keyboard \u{e9}\u{4e2d} ".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes[0] = bytes.len() as u8;
        assert_eq!(parse_string(&bytes).unwrap().as_str(), "QEMU USB Keyboard ??");
        // The length byte counts, not the buffer.
        bytes[0] = 2 + 2 * 6;
        assert_eq!(parse_string(&bytes).unwrap().as_str(), "QEMU");
        assert_eq!(parse_string(&[2, descriptor::STRING]), None);
        assert_eq!(parse_string(&[0, descriptor::STRING, b'a', 0]), None);
        assert_eq!(parse_string(&[4, descriptor::DEVICE, b'a', 0]), None);
        assert_eq!(parse_string(&[4, descriptor::STRING, b' ', 0]), None);
        // An odd byte at the end and an overlong text are cut off.
        assert_eq!(parse_string(&[5, descriptor::STRING, b'a', 0, b'b']).unwrap().as_str(), "a");
        let mut long = vec![0xFF, descriptor::STRING];
        long.extend(core::iter::repeat_n([b'x', 0], 126).flatten());
        assert_eq!(parse_string(&long).unwrap().as_str().len(), MAX_STRING);
    }

    #[test]
    fn speeds() {
        assert_eq!(Speed::Low.default_control_packet(), 8);
        assert_eq!(Speed::Full.default_control_packet(), 8);
        assert_eq!(Speed::High.default_control_packet(), 64);
        assert_eq!(Speed::Super.default_control_packet(), 512);
        assert_eq!(Speed::Super.name(), "SuperSpeed");
    }
}
