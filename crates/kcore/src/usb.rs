//! USB: the parts of the protocol that do not depend on a host controller.
//!
//! These are the requests a host sends over the control endpoint of a
//! device, and the descriptors a device answers with: what it is, and which
//! interfaces and endpoints it has. Everything follows the USB 2.0
//! specification, chapter 9, and the USB 3.0 additions to it.

use core::fmt;

/// Types of descriptors, as they appear in the second byte of each.
pub mod descriptor {
    pub const DEVICE: u8 = 1;
    pub const CONFIGURATION: u8 = 2;
    pub const STRING: u8 = 3;
    pub const INTERFACE: u8 = 4;
    pub const ENDPOINT: u8 = 5;
    /// Follows the endpoint descriptor of a SuperSpeed device.
    pub const ENDPOINT_COMPANION: u8 = 0x30;
}

/// Class codes of devices and interfaces.
pub mod class {
    pub const HID: u8 = 0x03;
    pub const MASS_STORAGE: u8 = 0x08;
    pub const HUB: u8 = 0x09;
}

/// Length of a device descriptor.
pub const DEVICE_DESCRIPTOR_BYTES: usize = 18;
/// Length of the configuration descriptor proper, which is followed by the
/// descriptors of the interfaces and endpoints.
pub const CONFIGURATION_HEADER_BYTES: usize = 9;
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

    /// Whether the data stage, if there is one, goes from the device to the
    /// host.
    pub const fn is_in(&self) -> bool {
        self.request_type & DIRECTION_IN != 0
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

    /// For a high-speed interrupt endpoint: how many further packets it may
    /// send in the same microframe.
    pub fn extra_transactions(&self) -> u8 {
        ((self.max_packet_field >> 11) & 0x3) as u8
    }
}

/// What DuffOS can do with an interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// A keyboard that can be used with the boot protocol.
    Keyboard,
    /// A mouse that can be used with the boot protocol.
    Mouse,
    /// A mass-storage device that takes SCSI commands by the bulk-only
    /// transport.
    Storage,
    Hub,
    /// Anything else; DuffOS has no driver for it.
    Other,
}

/// Most endpoints kept of one interface. The devices DuffOS drives have one
/// or two; an interface with more is cut off.
pub const MAX_ENDPOINTS: usize = 4;
/// Most interfaces kept of one configuration.
pub const MAX_INTERFACES: usize = 8;

/// One interface of a configuration, in its default setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interface {
    pub number: u8,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    endpoints: [Option<Endpoint>; MAX_ENDPOINTS],
}

/// Subclass of HID interfaces that support the boot protocol.
const HID_SUBCLASS_BOOT: u8 = 1;
const HID_PROTOCOL_KEYBOARD: u8 = 1;
const HID_PROTOCOL_MOUSE: u8 = 2;
/// Subclass of mass-storage interfaces that take SCSI commands as they are.
const STORAGE_SUBCLASS_SCSI: u8 = 0x06;
/// Protocol of mass-storage interfaces: bulk-only transport.
const STORAGE_PROTOCOL_BULK_ONLY: u8 = 0x50;

impl Interface {
    /// The endpoints of the interface.
    pub fn endpoints(&self) -> impl Iterator<Item = &Endpoint> {
        self.endpoints.iter().flatten()
    }

    /// The first endpoint of the given kind and direction.
    pub fn find_endpoint(&self, kind: TransferType, to_host: bool) -> Option<Endpoint> {
        self.endpoints().find(|endpoint| endpoint.transfer_type() == kind && endpoint.is_in() == to_host).copied()
    }

    /// What the interface is to DuffOS.
    pub fn function(&self) -> Function {
        match (self.class, self.subclass, self.protocol) {
            (class::HID, HID_SUBCLASS_BOOT, HID_PROTOCOL_KEYBOARD) => Function::Keyboard,
            (class::HID, HID_SUBCLASS_BOOT, HID_PROTOCOL_MOUSE) => Function::Mouse,
            (class::MASS_STORAGE, STORAGE_SUBCLASS_SCSI, STORAGE_PROTOCOL_BULK_ONLY) => Function::Storage,
            (class::HUB, _, _) => Function::Hub,
            _ => Function::Other,
        }
    }

    /// A few words about what the interface is, for the log.
    pub fn description(&self) -> &'static str {
        match (self.function(), self.class) {
            (Function::Keyboard, _) => "keyboard",
            (Function::Mouse, _) => "mouse",
            (Function::Storage, _) => "mass storage",
            (Function::Hub, _) => "hub",
            (Function::Other, 0x01) => "audio",
            (Function::Other, 0x02 | 0x0A) => "communication",
            (Function::Other, class::HID) => "input device without the boot protocol",
            (Function::Other, 0x06) => "camera or scanner",
            (Function::Other, 0x07) => "printer",
            (Function::Other, class::MASS_STORAGE) => "mass storage of an unsupported kind",
            (Function::Other, 0x0B) => "smart card reader",
            (Function::Other, 0x0E) => "video",
            (Function::Other, 0xE0) => "wireless controller",
            (Function::Other, 0xFF) => "vendor-specific function",
            (Function::Other, _) => "function without a driver",
        }
    }
}

/// The configuration of a device: its interfaces and their endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Configuration {
    /// The value that selects this configuration.
    pub value: u8,
    interfaces: [Option<Interface>; MAX_INTERFACES],
    /// Interfaces that were left out because there are more than
    /// [`MAX_INTERFACES`].
    pub skipped_interfaces: usize,
}

impl Configuration {
    /// The interfaces of the configuration, each in its default setting.
    pub fn interfaces(&self) -> impl Iterator<Item = &Interface> {
        self.interfaces.iter().flatten()
    }
}

/// The length a configuration descriptor gives for itself and everything
/// that follows it, from its first [`CONFIGURATION_HEADER_BYTES`] bytes.
pub fn configuration_total_length(header: &[u8]) -> Result<u16, DescriptorError> {
    if header.len() < CONFIGURATION_HEADER_BYTES {
        return Err(DescriptorError::TooShort);
    }
    if header[1] != descriptor::CONFIGURATION {
        return Err(DescriptorError::WrongType(header[1]));
    }
    Ok(word(header, 2))
}

/// Reads a configuration descriptor with the interface and endpoint
/// descriptors behind it. Only the default setting of each interface is
/// kept. If `bytes` ends before the configuration does, what is there is
/// used.
pub fn parse_configuration(bytes: &[u8]) -> Result<Configuration, DescriptorError> {
    let total = (configuration_total_length(bytes)? as usize).max(CONFIGURATION_HEADER_BYTES);
    let bytes = &bytes[..total.min(bytes.len())];
    let mut configuration = Configuration {
        value: bytes[5],
        interfaces: [None; MAX_INTERFACES],
        skipped_interfaces: 0,
    };
    let mut count = 0;
    // The interface the endpoint descriptors that follow belong to, and the
    // endpoint a companion descriptor belongs to.
    let mut current: Option<usize> = None;
    let mut last_endpoint: Option<usize> = None;

    let mut offset = bytes[0] as usize;
    if offset < CONFIGURATION_HEADER_BYTES {
        return Err(DescriptorError::BadLength);
    }
    while offset + 2 <= bytes.len() {
        let length = bytes[offset] as usize;
        if length < 2 {
            return Err(DescriptorError::BadLength);
        }
        if offset + length > bytes.len() {
            // Cut off; the caller asked for less than the whole.
            break;
        }
        let body = &bytes[offset..offset + length];
        match body[1] {
            descriptor::INTERFACE if length >= 9 => {
                last_endpoint = None;
                current = None;
                // Alternate settings describe the same interface again.
                if body[3] == 0 {
                    if count < MAX_INTERFACES {
                        configuration.interfaces[count] = Some(Interface {
                            number: body[2],
                            class: body[5],
                            subclass: body[6],
                            protocol: body[7],
                            endpoints: [None; MAX_ENDPOINTS],
                        });
                        current = Some(count);
                        count += 1;
                    } else {
                        configuration.skipped_interfaces += 1;
                    }
                }
            }
            descriptor::ENDPOINT if length >= 7 => {
                last_endpoint = None;
                if let Some(interface) = current.and_then(|index| configuration.interfaces[index].as_mut())
                    && let Some(slot) = interface.endpoints.iter().position(Option::is_none)
                {
                    interface.endpoints[slot] = Some(Endpoint {
                        address: body[2],
                        attributes: body[3],
                        max_packet_field: word(body, 4),
                        interval: body[6],
                        max_burst: 0,
                    });
                    last_endpoint = Some(slot);
                }
            }
            descriptor::ENDPOINT_COMPANION if length >= 6 => {
                if let (Some(interface), Some(slot)) = (current, last_endpoint)
                    && let Some(endpoint) =
                        configuration.interfaces[interface].as_mut().and_then(|interface| interface.endpoints[slot].as_mut())
                {
                    endpoint.max_burst = body[2];
                }
            }
            // Class-specific descriptors and everything unknown.
            _ => {}
        }
        offset += length;
    }
    Ok(configuration)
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
    let length = (bytes[0] as usize).min(bytes.len());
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

    /// The configuration of a keyboard: one interface with a HID descriptor
    /// and one interrupt endpoint.
    const KEYBOARD_CONFIGURATION: [u8; 34] = [
        0x09, 0x02, 0x22, 0x00, 0x01, 0x01, 0x08, 0xA0, 0x32, // configuration
        0x09, 0x04, 0x00, 0x00, 0x01, 0x03, 0x01, 0x01, 0x00, // interface: HID, boot, keyboard
        0x09, 0x21, 0x11, 0x01, 0x00, 0x01, 0x22, 0x3F, 0x00, // HID
        0x07, 0x05, 0x81, 0x03, 0x08, 0x00, 0x07, // endpoint 1 IN, interrupt, 8 bytes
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
        // "Set protocol" of a HID interface and "get max LUN" of a storage one.
        let setup = Setup::class_interface(false, 0x0B, 0, 2, 0);
        assert_eq!(setup.to_u64().to_le_bytes(), [0x21, 0x0B, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00]);
        let setup = Setup::class_interface(true, 0xFE, 0, 0, 1);
        assert_eq!(setup.to_u64().to_le_bytes(), [0xA1, 0xFE, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00]);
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
    fn keyboard_configuration() {
        assert_eq!(configuration_total_length(&KEYBOARD_CONFIGURATION[..9]), Ok(34));
        let configuration = parse_configuration(&KEYBOARD_CONFIGURATION).unwrap();
        assert_eq!(configuration.value, 1);
        let interfaces: Vec<&Interface> = configuration.interfaces().collect();
        assert_eq!(interfaces.len(), 1);
        assert_eq!(interfaces[0].function(), Function::Keyboard);
        assert_eq!(interfaces[0].description(), "keyboard");
        let endpoint = interfaces[0].find_endpoint(TransferType::Interrupt, true).unwrap();
        assert_eq!((endpoint.number(), endpoint.is_in()), (1, true));
        assert_eq!(endpoint.packet_size(), 8);
        assert_eq!(endpoint.interval, 7);
        assert_eq!(endpoint.max_burst, 0);
        assert!(interfaces[0].find_endpoint(TransferType::Interrupt, false).is_none());
        assert!(interfaces[0].find_endpoint(TransferType::Bulk, true).is_none());
    }

    #[test]
    fn storage_configuration_with_companions_and_an_alternate_setting() {
        let bytes = [
            0x09, 0x02, 0x51, 0x00, 0x01, 0x01, 0x00, 0x80, 0x32, // configuration
            0x09, 0x04, 0x00, 0x00, 0x02, 0x08, 0x06, 0x50, 0x00, // interface 0: bulk-only storage
            0x07, 0x05, 0x81, 0x02, 0x00, 0x04, 0x00, // endpoint 1 IN, bulk, 1024 bytes
            0x06, 0x30, 0x0F, 0x00, 0x00, 0x00, // companion: bursts of 16
            0x07, 0x05, 0x02, 0x02, 0x00, 0x04, 0x00, // endpoint 2 OUT, bulk
            0x06, 0x30, 0x03, 0x00, 0x00, 0x00, // companion: bursts of 4
            0x09, 0x04, 0x00, 0x01, 0x04, 0x08, 0x06, 0x62, 0x00, // the same interface as UAS
            0x07, 0x05, 0x83, 0x02, 0x00, 0x04, 0x00, //
            0x07, 0x05, 0x04, 0x02, 0x00, 0x04, 0x00, //
            0x07, 0x05, 0x85, 0x02, 0x00, 0x04, 0x00, //
            0x07, 0x05, 0x06, 0x02, 0x00, 0x04, 0x00, //
        ];
        assert_eq!(bytes.len(), 0x51);
        let configuration = parse_configuration(&bytes).unwrap();
        let interfaces: Vec<&Interface> = configuration.interfaces().collect();
        assert_eq!(interfaces.len(), 1, "the alternate setting is not an interface of its own");
        assert_eq!(interfaces[0].function(), Function::Storage);
        assert_eq!(interfaces[0].endpoints().count(), 2, "the endpoints of the alternate setting are not taken");
        let to_host = interfaces[0].find_endpoint(TransferType::Bulk, true).unwrap();
        let to_device = interfaces[0].find_endpoint(TransferType::Bulk, false).unwrap();
        assert_eq!((to_host.address, to_host.packet_size(), to_host.max_burst), (0x81, 1024, 15));
        assert_eq!((to_device.address, to_device.packet_size(), to_device.max_burst), (0x02, 1024, 3));
    }

    #[test]
    fn several_interfaces_and_what_they_are() {
        let mut bytes = vec![0x09, 0x02, 0, 0, 0x03, 0x01, 0x00, 0xA0, 0x32];
        for (number, class, subclass, protocol) in [(0, 3, 1, 1), (1, 3, 1, 2), (2, 3, 0, 0), (3, 8, 6, 0x62), (4, 9, 0, 0)] {
            bytes.extend_from_slice(&[0x09, 0x04, number, 0x00, 0x01, class, subclass, protocol, 0x00]);
            bytes.extend_from_slice(&[0x07, 0x05, 0x81 + number, 0x03, 0x08, 0x08, 0x0A]);
        }
        let total = bytes.len() as u16;
        bytes[2..4].copy_from_slice(&total.to_le_bytes());
        let configuration = parse_configuration(&bytes).unwrap();
        let functions: Vec<Function> = configuration.interfaces().map(Interface::function).collect();
        assert_eq!(functions, [Function::Keyboard, Function::Mouse, Function::Other, Function::Other, Function::Hub]);
        let texts: Vec<&str> = configuration.interfaces().map(Interface::description).collect();
        assert_eq!(texts[2], "input device without the boot protocol");
        assert_eq!(texts[3], "mass storage of an unsupported kind");
        // Bits 11 and 12 of the packet size field are not part of the size.
        let endpoint = configuration.interfaces().next().unwrap().find_endpoint(TransferType::Interrupt, true).unwrap();
        assert_eq!((endpoint.packet_size(), endpoint.extra_transactions()), (8, 1));
    }

    #[test]
    fn more_interfaces_and_endpoints_than_are_kept() {
        let mut bytes = vec![0x09, 0x02, 0, 0, 0x0A, 0x01, 0x00, 0xA0, 0x32];
        for number in 0..10 {
            bytes.extend_from_slice(&[0x09, 0x04, number, 0x00, 0x06, 0xFF, 0x00, 0x00, 0x00]);
            for endpoint in 1..=6 {
                bytes.extend_from_slice(&[0x07, 0x05, endpoint, 0x02, 0x00, 0x02, 0x00]);
            }
        }
        let total = bytes.len() as u16;
        bytes[2..4].copy_from_slice(&total.to_le_bytes());
        let configuration = parse_configuration(&bytes).unwrap();
        assert_eq!(configuration.interfaces().count(), MAX_INTERFACES);
        assert_eq!(configuration.skipped_interfaces, 2);
        assert!(configuration.interfaces().all(|interface| interface.endpoints().count() == MAX_ENDPOINTS));
    }

    #[test]
    fn damaged_and_cut_off_configurations() {
        assert_eq!(parse_configuration(&KEYBOARD_CONFIGURATION[..8]), Err(DescriptorError::TooShort));
        let mut wrong = KEYBOARD_CONFIGURATION;
        wrong[1] = descriptor::DEVICE;
        assert_eq!(parse_configuration(&wrong), Err(DescriptorError::WrongType(1)));
        // A descriptor of length zero would never end.
        let mut endless = KEYBOARD_CONFIGURATION;
        endless[18] = 0;
        assert_eq!(parse_configuration(&endless), Err(DescriptorError::BadLength));
        let mut short_header = KEYBOARD_CONFIGURATION;
        short_header[0] = 4;
        assert_eq!(parse_configuration(&short_header), Err(DescriptorError::BadLength));
        // Cut off in the middle of the endpoint: the interface is there, the
        // endpoint is not.
        let cut = parse_configuration(&KEYBOARD_CONFIGURATION[..30]).unwrap();
        let interface = cut.interfaces().next().unwrap();
        assert_eq!(interface.function(), Function::Keyboard);
        assert_eq!(interface.endpoints().count(), 0);
        // An endpoint before any interface belongs to nothing.
        let stray = [0x09, 0x02, 0x10, 0x00, 0x00, 0x01, 0x00, 0x80, 0x32, 0x07, 0x05, 0x81, 0x03, 0x08, 0x00, 0x07];
        assert_eq!(parse_configuration(&stray).unwrap().interfaces().count(), 0);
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
