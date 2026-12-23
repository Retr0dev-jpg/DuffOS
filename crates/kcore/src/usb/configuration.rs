//! What a device can do: its configurations.
//!
//! A device sends a configuration as one block of bytes: the header, and
//! behind it descriptors of every kind, each with its length and its type in
//! front. An interface is followed by what belongs to it: its endpoints, and
//! descriptors that only the class of the interface knows about. The same
//! interface can be described several times, once for each of its settings.
//!
//! The block is kept as it came, and the functions here find their way
//! through it, so a driver gets to see everything the device said about its
//! interface.
//!
//! Whoever builds a device decides what is in the block, and so does whoever
//! wants to break into a computer with one. Nothing here believes a length or a
//! number of it: what does not fit ends the search, and nothing is read outside
//! of the block.

use core::iter;

use super::{ClassCode, DescriptorError, Endpoint, TransferType, descriptor, word};

/// Length of the configuration descriptor proper, which is followed by the
/// descriptors of the interfaces and endpoints.
pub const CONFIGURATION_HEADER_BYTES: usize = 9;
/// The most that is read of a configuration. Those of keyboards and disks
/// have less than a hundred bytes, those of cameras a few thousand.
pub const MAX_CONFIGURATION_BYTES: usize = 16 * 1024;

/// What stands at the beginning of a configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigurationHeader {
    /// Length of the configuration with everything that belongs to it.
    pub total_bytes: usize,
    /// The value that selects this configuration.
    pub value: u8,
}

/// Reads the header of a configuration. How long the whole is, is what the
/// device says, but no less than the header.
pub fn parse_configuration_header(bytes: &[u8]) -> Result<ConfigurationHeader, DescriptorError> {
    if bytes.len() < CONFIGURATION_HEADER_BYTES {
        return Err(DescriptorError::TooShort);
    }
    if bytes[1] != descriptor::CONFIGURATION {
        return Err(DescriptorError::WrongType(bytes[1]));
    }
    Ok(ConfigurationHeader {
        total_bytes: (word(bytes, 2) as usize).max(CONFIGURATION_HEADER_BYTES),
        value: bytes[5],
    })
}

/// Looks whether a configuration can be used, before anything is taken from
/// it. The length in the answer is that of the part of `bytes` that belongs to
/// the configuration.
///
/// If `bytes` ends before the configuration does, what is there is used. But a
/// device that gives a descriptor a length that cannot be is not believed the
/// rest either.
pub fn check_configuration(bytes: &[u8]) -> Result<ConfigurationHeader, DescriptorError> {
    let mut header = parse_configuration_header(bytes)?;
    header.total_bytes = header.total_bytes.min(bytes.len());
    if (bytes[0] as usize) < CONFIGURATION_HEADER_BYTES {
        return Err(DescriptorError::BadLength);
    }
    let mut walk = descriptors(&bytes[..header.total_bytes]);
    while walk.next().is_some() {}
    match walk.rest {
        [0 | 1, _, ..] => Err(DescriptorError::BadLength),
        _ => Ok(header),
    }
}

/// A descriptor of any kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Descriptor<'a> {
    /// Its type, see [`descriptor`].
    pub kind: u8,
    /// All of it, with the length and the type in front.
    pub bytes: &'a [u8],
}

/// The descriptors of a block, see [`descriptors`].
#[derive(Debug, Clone)]
pub struct Descriptors<'a> {
    rest: &'a [u8],
}

/// The descriptors of a configuration or of a part of one, in the order the
/// device sent them. The first that has no possible length, or that is cut off,
/// ends the list.
pub fn descriptors(bytes: &[u8]) -> Descriptors<'_> {
    Descriptors { rest: bytes }
}

impl<'a> Iterator for Descriptors<'a> {
    type Item = Descriptor<'a>;

    fn next(&mut self) -> Option<Descriptor<'a>> {
        let &[length @ 2..=u8::MAX, kind, ..] = self.rest else {
            return None;
        };
        let (bytes, rest) = self.rest.split_at_checked(length as usize)?;
        self.rest = rest;
        Some(Descriptor { kind, bytes })
    }
}

/// The first descriptor of a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InterfaceHeader {
    pub number: u8,
    /// The number of this setting. An interface is in setting zero until it is
    /// told to be in another one.
    pub setting: u8,
    pub code: ClassCode,
}

impl InterfaceHeader {
    fn parse(descriptor: &Descriptor) -> Option<Self> {
        match *descriptor.bytes {
            [_, descriptor::INTERFACE, number, setting, _, class, subclass, protocol, _, ..] => Some(Self {
                number,
                setting,
                code: ClassCode { class, subclass, protocol },
            }),
            _ => None,
        }
    }
}

/// One setting of an interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setting<'a> {
    pub header: InterfaceHeader,
    /// The descriptors that belong to it, without the header.
    pub bytes: &'a [u8],
}

impl<'a> Setting<'a> {
    /// The endpoints the interface has in this setting.
    pub fn endpoints(&self) -> impl Iterator<Item = Endpoint> + use<'a> {
        let mut walk = descriptors(self.bytes);
        iter::from_fn(move || {
            let mut endpoint = walk.find_map(|descriptor| Endpoint::parse(&descriptor))?;
            let mut its_own = walk.clone().take_while(|descriptor| descriptor.kind != descriptor::ENDPOINT);
            if let Some(companion) = its_own.find_map(|descriptor| Companion::parse(&descriptor)) {
                companion.complete(&mut endpoint);
            }
            Some(endpoint)
        })
    }

    /// The first endpoint of the given kind and direction.
    pub fn find_endpoint(&self, kind: TransferType, to_host: bool) -> Option<Endpoint> {
        self.endpoints().find(|endpoint| endpoint.transfer_type() == kind && endpoint.is_in() == to_host)
    }
}

impl Endpoint {
    fn parse(descriptor: &Descriptor) -> Option<Self> {
        match *descriptor.bytes {
            [_, descriptor::ENDPOINT, address, attributes, size_low, size_high, interval, ..] => Some(Self {
                address,
                attributes,
                max_packet_field: u16::from_le_bytes([size_low, size_high]),
                interval,
                max_burst: 0,
                extra_bursts: 0,
                period_bytes: 0,
            }),
            _ => None,
        }
    }
}

/// What the companion that follows an endpoint of a SuperSpeed device adds to
/// it.
struct Companion {
    max_burst: u8,
    attributes: u8,
    period_bytes: u16,
}

impl Companion {
    fn parse(descriptor: &Descriptor) -> Option<Self> {
        match *descriptor.bytes {
            [_, descriptor::ENDPOINT_COMPANION, max_burst, attributes, bytes_low, bytes_high, ..] => Some(Self {
                max_burst,
                attributes,
                period_bytes: u16::from_le_bytes([bytes_low, bytes_high]),
            }),
            _ => None,
        }
    }

    fn complete(&self, endpoint: &mut Endpoint) {
        endpoint.max_burst = self.max_burst;
        endpoint.period_bytes = self.period_bytes;
        // The attributes of a bulk endpoint say something else.
        if endpoint.transfer_type() == TransferType::Isochronous {
            endpoint.extra_bursts = self.attributes & 0x3;
        }
    }
}

/// All settings of all interfaces of a configuration.
pub fn settings(configuration: &[u8]) -> impl Iterator<Item = Setting<'_>> {
    let mut walk = descriptors(configuration);
    iter::from_fn(move || {
        let header = walk.find_map(|descriptor| InterfaceHeader::parse(&descriptor))?;
        // Up to where something else begins.
        let bytes = walk.rest;
        let mut length = 0;
        while let Some(next) = walk.clone().next()
            && !matches!(next.kind, descriptor::INTERFACE | descriptor::INTERFACE_ASSOCIATION)
        {
            length += next.bytes.len();
            walk.next();
        }
        Some(Setting {
            header,
            bytes: &bytes[..length],
        })
    })
}

/// The interfaces of a configuration, each in the setting it is in at first.
/// Of two with the same number only the first counts: a request to the other
/// one could not be told from one to the first.
pub fn interfaces(configuration: &[u8]) -> impl Iterator<Item = Setting<'_>> {
    // A bit for each number there can be.
    let mut known = [0u32; 8];
    settings(configuration).filter(|setting| setting.header.setting == 0).filter(move |setting| {
        let number = setting.header.number as u32;
        let word = &mut known[number as usize / 32];
        let bit = 1 << (number % 32);
        let is_new = *word & bit == 0;
        *word |= bit;
        is_new
    })
}

/// Interfaces that one driver can look after, and what they are together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Group {
    /// The number of the first; the others follow it.
    first: u8,
    count: u8,
    pub code: ClassCode,
}

impl Group {
    /// The interface with this setting on its own.
    fn single(header: &InterfaceHeader) -> Self {
        Self {
            first: header.number,
            count: 1,
            code: header.code,
        }
    }

    /// Interfaces that belong together, as the device says. `None` for another
    /// descriptor, and for numbers that no interface can have.
    fn associated(descriptor: &Descriptor) -> Option<Self> {
        match *descriptor.bytes {
            [_, descriptor::INTERFACE_ASSOCIATION, first, count @ 1..=u8::MAX, class, subclass, protocol, _, ..] => {
                first.checked_add(count - 1)?;
                Some(Self {
                    first,
                    count,
                    code: ClassCode { class, subclass, protocol },
                })
            }
            _ => None,
        }
    }

    /// The numbers of the interfaces. The device need not have all of them.
    pub fn interfaces(&self) -> impl Iterator<Item = u8> + use<> {
        // A group never goes beyond the last number there can be.
        self.first..=self.first + (self.count - 1)
    }

    /// The number of the interface, if the group is a single one.
    pub fn only_interface(&self) -> Option<u8> {
        (self.count == 1).then_some(self.first)
    }
}

/// The interfaces of a configuration in groups, in the order in which a driver
/// is looked for: first those of which the device says that they belong
/// together, then each interface on its own. So a driver that knows what to do
/// with a whole group finds it whole, and one that wants a single interface
/// finds every one of them. Which of them have a driver already, the caller
/// knows.
pub fn groups(configuration: &[u8]) -> impl Iterator<Item = Group> {
    let associations = descriptors(configuration).filter_map(|descriptor| Group::associated(&descriptor));
    associations.chain(interfaces(configuration).map(|setting| Group::single(&setting.header)))
}

#[cfg(test)]
mod tests {
    use super::super::Kind;
    use super::*;

    /// A keyboard: one interface with a HID descriptor and one interrupt
    /// endpoint.
    const KEYBOARD: [u8; 34] = [
        0x09, 0x02, 0x22, 0x00, 0x01, 0x01, 0x08, 0xA0, 0x32, // configuration
        0x09, 0x04, 0x00, 0x00, 0x01, 0x03, 0x01, 0x01, 0x00, // interface: HID, boot, keyboard
        0x09, 0x21, 0x11, 0x01, 0x00, 0x01, 0x22, 0x3F, 0x00, // HID
        0x07, 0x05, 0x81, 0x03, 0x08, 0x00, 0x07, // endpoint 1 IN, interrupt, 8 bytes
    ];

    /// A SuperSpeed disk: one interface that can be used in two ways.
    const DISK: [u8; 0x51] = [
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

    /// A headset with a button: two interfaces for the sound that belong
    /// together, the second with a setting in which it is silent, and a third.
    const HEADSET: [u8; 86] = [
        0x09, 0x02, 0x56, 0x00, 0x03, 0x02, 0x00, 0x80, 0x32, // configuration
        0x08, 0x0B, 0x00, 0x02, 0x01, 0x00, 0x00, 0x00, // interfaces 0 and 1 are audio
        0x09, 0x04, 0x00, 0x00, 0x00, 0x01, 0x01, 0x00, 0x00, // interface 0: control
        0x09, 0x24, 0x01, 0x00, 0x01, 0x09, 0x00, 0x01, 0x01, // of the audio class
        0x09, 0x04, 0x01, 0x00, 0x00, 0x01, 0x02, 0x00, 0x00, // interface 1: silent
        0x09, 0x04, 0x01, 0x01, 0x01, 0x01, 0x02, 0x00, 0x00, // interface 1: playing
        0x09, 0x05, 0x01, 0x09, 0xC0, 0x00, 0x01, 0x00, 0x00, // endpoint 1 OUT, isochronous, 9 bytes long
        0x08, 0x0B, 0x02, 0x01, 0x03, 0x00, 0x00, 0x00, // interface 2 is alone
        0x09, 0x04, 0x02, 0x00, 0x01, 0x03, 0x00, 0x00, 0x00, // interface 2: HID
        0x07, 0x05, 0x82, 0x03, 0x04, 0x00, 0x0A, // endpoint 2 IN, interrupt
    ];

    /// The part of a camera of USB 3 that sends the pictures: silent at first, and
    /// with three bursts of sixteen packets in every period then.
    const CAMERA: [u8; 40] = [
        0x09, 0x02, 0x28, 0x00, 0x01, 0x01, 0x00, 0x80, 0x32, // configuration
        0x09, 0x04, 0x01, 0x00, 0x00, 0x0E, 0x02, 0x00, 0x00, // interface 1: silent
        0x09, 0x04, 0x01, 0x07, 0x01, 0x0E, 0x02, 0x00, 0x00, // interface 1: sending
        0x07, 0x05, 0x82, 0x05, 0x00, 0x04, 0x01, // endpoint 2 IN, isochronous, 1024 bytes
        0x06, 0x30, 0x0F, 0x02, 0x00, 0xC0, // companion: bursts of 16, three of them, 48 KiB
    ];

    /// A configuration with the right length in its header.
    fn configuration(descriptors: &[&[u8]]) -> Vec<u8> {
        let mut bytes = vec![0x09, 0x02, 0, 0, 0x01, 0x01, 0x00, 0xA0, 0x32];
        descriptors.iter().for_each(|descriptor| bytes.extend_from_slice(descriptor));
        let total = bytes.len() as u16;
        bytes[2..4].copy_from_slice(&total.to_le_bytes());
        bytes
    }

    /// An interface in setting zero.
    fn interface(number: u8, class: u8, subclass: u8, protocol: u8) -> [u8; 9] {
        [0x09, 0x04, number, 0x00, 0x01, class, subclass, protocol, 0x00]
    }

    fn numbers(groups: impl Iterator<Item = Group>) -> Vec<Vec<u8>> {
        groups.map(|group| group.interfaces().collect()).collect()
    }

    #[test]
    fn keyboard() {
        let header = parse_configuration_header(&KEYBOARD[..CONFIGURATION_HEADER_BYTES]).unwrap();
        assert_eq!(header, ConfigurationHeader { total_bytes: 34, value: 1 });
        assert_eq!(check_configuration(&KEYBOARD), Ok(header));

        let kinds: Vec<u8> = descriptors(&KEYBOARD).map(|descriptor| descriptor.kind).collect();
        assert_eq!(kinds, [descriptor::CONFIGURATION, descriptor::INTERFACE, 0x21, descriptor::ENDPOINT]);
        let interfaces: Vec<Setting> = interfaces(&KEYBOARD).collect();
        assert_eq!(interfaces.len(), 1);
        assert_eq!(interfaces[0].header.code.kind(), Kind::Keyboard);
        // What its class says about it is there for the driver.
        let hid = descriptors(interfaces[0].bytes).find(|descriptor| descriptor.kind == 0x21).unwrap();
        assert_eq!(hid.bytes, &KEYBOARD[18..27]);

        let endpoint = interfaces[0].find_endpoint(TransferType::Interrupt, true).unwrap();
        assert_eq!((endpoint.number(), endpoint.is_in()), (1, true));
        assert_eq!(endpoint.packet_size(), 8);
        assert_eq!(endpoint.interval, 7);
        assert_eq!(endpoint.max_burst, 0);
        assert!(interfaces[0].find_endpoint(TransferType::Interrupt, false).is_none());
        assert!(interfaces[0].find_endpoint(TransferType::Bulk, true).is_none());
    }

    #[test]
    fn disk_with_companions_and_an_alternate_setting() {
        let interfaces: Vec<Setting> = interfaces(&DISK).collect();
        assert_eq!(interfaces.len(), 1, "the alternate setting is not an interface of its own");
        assert_eq!(interfaces[0].header.code.kind(), Kind::Storage);
        assert_eq!(interfaces[0].endpoints().count(), 2, "the endpoints of the alternate setting are not taken");
        let to_host = interfaces[0].find_endpoint(TransferType::Bulk, true).unwrap();
        let to_device = interfaces[0].find_endpoint(TransferType::Bulk, false).unwrap();
        assert_eq!((to_host.address, to_host.packet_size(), to_host.max_burst), (0x81, 1024, 15));
        assert_eq!((to_device.address, to_device.packet_size(), to_device.max_burst), (0x02, 1024, 3));

        let settings: Vec<Setting> = settings(&DISK).collect();
        assert_eq!(settings.len(), 2);
        assert_eq!((settings[1].header.number, settings[1].header.setting), (0, 1));
        assert_eq!(settings[1].header.code.protocol, 0x62);
        // No companion here, and that of the other setting is not its own.
        assert!(settings[1].endpoints().all(|endpoint| endpoint.max_burst == 0));
        assert_eq!(settings[1].endpoints().count(), 4);
    }

    #[test]
    fn what_a_camera_needs_of_the_bus() {
        assert_eq!(check_configuration(&CAMERA), Ok(ConfigurationHeader { total_bytes: 40, value: 1 }));
        let settings: Vec<Setting> = settings(&CAMERA).collect();
        assert_eq!(settings[0].endpoints().count(), 0);
        let endpoint = settings[1].find_endpoint(TransferType::Isochronous, true).unwrap();
        assert_eq!((endpoint.max_burst, endpoint.extra_bursts, endpoint.period_bytes), (15, 2, 48 * 1024));
        // The same attributes mean something else after a bulk endpoint.
        let mut bulk = CAMERA;
        bulk[30] = 0x02;
        let bulk = super::settings(&bulk).nth(1).unwrap().endpoints().next().unwrap();
        assert_eq!((bulk.max_burst, bulk.extra_bursts), (15, 0));
    }

    #[test]
    fn several_interfaces_and_what_they_are() {
        let mut parts = Vec::new();
        for (number, class, subclass, protocol) in [(0, 3, 1, 1), (1, 3, 1, 2), (2, 3, 0, 0), (3, 8, 6, 0x62), (4, 9, 0, 0)] {
            parts.push(interface(number, class, subclass, protocol).to_vec());
            parts.push(vec![0x07, 0x05, 0x81 + number, 0x03, 0x08, 0x08, 0x0A]);
        }
        let parts: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
        let bytes = configuration(&parts);
        let kinds: Vec<Kind> = groups(&bytes).map(|group| group.code.kind()).collect();
        assert_eq!(kinds, [Kind::Keyboard, Kind::Mouse, Kind::Input, Kind::Other, Kind::Hub]);
        assert!(groups(&bytes).map(|group| group.only_interface()).eq((0..5).map(Some)));
        // Bits 11 and 12 of the packet size field are not part of the size.
        let endpoint = interfaces(&bytes).next().unwrap().find_endpoint(TransferType::Interrupt, true).unwrap();
        assert_eq!((endpoint.packet_size(), endpoint.extra_transactions()), (8, 1));
    }

    #[test]
    fn interfaces_that_belong_together_come_first_and_then_each_alone() {
        assert_eq!(check_configuration(&HEADSET), Ok(ConfigurationHeader { total_bytes: 86, value: 2 }));
        assert_eq!(numbers(groups(&HEADSET)), [vec![0, 1], vec![2], vec![0], vec![1], vec![2]]);
        let sound = groups(&HEADSET).next().unwrap();
        assert_eq!(sound.code, ClassCode { class: 1, subclass: 0, protocol: 0 });
        assert_eq!(sound.only_interface(), None);
        // An association belongs to none of the interfaces around it.
        let mut settings = settings(&HEADSET);
        assert_eq!(settings.next().unwrap().bytes, &HEADSET[26..35]);
        assert_eq!(settings.next().unwrap().bytes, []);
        let playing = settings.next().unwrap();
        assert_eq!((playing.header.number, playing.header.setting), (1, 1));
        assert_eq!(playing.bytes, &HEADSET[53..62]);
        let endpoint = playing.endpoints().next().unwrap();
        assert_eq!((endpoint.transfer_type(), endpoint.packet_size()), (TransferType::Isochronous, 192));
        assert_eq!(settings.next().unwrap().header.number, 2);
        assert_eq!(settings.next(), None);
    }

    #[test]
    fn associations_that_cannot_be() {
        let association = |first, count| [0x08, 0x0B, first, count, 0x01, 0x00, 0x00, 0x00];
        let one = interface(0, 3, 1, 1);
        let with = |association: &[u8]| numbers(groups(&configuration(&[association, &one])));
        // No interface at all, and more than there are numbers.
        assert_eq!(with(&association(0, 0)), [[0]]);
        assert_eq!(with(&association(255, 2)), [[0]]);
        assert_eq!(with(&association(1, 255))[0].len(), 255);
        assert_eq!(with(&association(255, 1)), [[255], [0]]);
        // Too short to be one.
        assert_eq!(with(&[0x04, 0x0B, 0x00, 0x02]), [[0]]);
    }

    #[test]
    fn what_the_header_says_about_the_interfaces_is_not_believed() {
        let second = interface(1, 3, 1, 2);
        let mut bytes = configuration(&[&interface(0, 3, 1, 1), &second]);
        for said in [0, 1, 2, 200] {
            bytes[4] = said;
            check_configuration(&bytes).unwrap();
            assert_eq!(interfaces(&bytes).count(), 2, "it says {said}");
        }
        // Two with the same number are one.
        let twice = configuration(&[&interface(1, 8, 6, 0x50), &second, &interface(255, 9, 0, 0)]);
        let found: Vec<Kind> = interfaces(&twice).map(|setting| setting.header.code.kind()).collect();
        assert_eq!(found, [Kind::Storage, Kind::Hub]);
        // One that never is in setting zero cannot be used as it is.
        let mut other = interface(0, 3, 1, 1);
        other[3] = 1;
        assert_eq!(interfaces(&configuration(&[&other])).count(), 0);
    }

    #[test]
    fn lengths_that_cannot_be() {
        assert_eq!(check_configuration(&[]), Err(DescriptorError::TooShort));
        assert_eq!(check_configuration(&KEYBOARD[..8]), Err(DescriptorError::TooShort));
        let mut wrong = KEYBOARD;
        wrong[1] = descriptor::DEVICE;
        assert_eq!(check_configuration(&wrong), Err(DescriptorError::WrongType(1)));
        // A descriptor of length zero would never end, and one of length one
        // has no type.
        for length in [0, 1] {
            let mut endless = KEYBOARD;
            endless[18] = length;
            assert_eq!(check_configuration(&endless), Err(DescriptorError::BadLength));
            assert_eq!(descriptors(&endless).count(), 2, "whoever looks all the same comes to an end");
        }
        let mut short_header = KEYBOARD;
        short_header[0] = 4;
        assert_eq!(check_configuration(&short_header), Err(DescriptorError::BadLength));
        // One that is longer than what is left of the block, and a header that is.
        for (offset, left) in [(18, 1), (0, 0)] {
            let mut long = KEYBOARD;
            long[offset] = 0xFF;
            assert_eq!(check_configuration(&long).unwrap().total_bytes, 34);
            assert_eq!(interfaces(&long).count(), left);
            assert_eq!(interfaces(&long).flat_map(|setting| setting.endpoints()).count(), 0);
        }
    }

    #[test]
    fn what_is_cut_off_or_belongs_to_nobody() {
        // Cut off in the middle of the endpoint: the interface is there, the
        // endpoint is not.
        assert_eq!(check_configuration(&KEYBOARD[..30]).unwrap().total_bytes, 30);
        let keyboard = interfaces(&KEYBOARD[..30]).next().unwrap();
        assert_eq!(keyboard.header.code.kind(), Kind::Keyboard);
        assert_eq!(keyboard.endpoints().count(), 0);
        // The device says how long it is, not the block it was read into.
        let mut longer = [&KEYBOARD[..], &[0; 8]].concat();
        assert_eq!(check_configuration(&longer).unwrap().total_bytes, 34);
        longer[2] = 0;
        assert_eq!(check_configuration(&longer).unwrap().total_bytes, CONFIGURATION_HEADER_BYTES);
        // An endpoint before any interface belongs to nothing, nor does one
        // behind an interface that is too short to be one.
        let endpoint = [0x07, 0x05, 0x81, 0x03, 0x08, 0x00, 0x07];
        assert_eq!(interfaces(&configuration(&[&endpoint])).count(), 0);
        let stump = configuration(&[&interface(0, 3, 1, 1), &[0x05, 0x04, 1, 0, 1], &endpoint]);
        assert_eq!(interfaces(&stump).count(), 1);
        assert_eq!(interfaces(&stump).flat_map(|setting| setting.endpoints()).count(), 0);
    }

    /// Goes through everything a driver may ask of a configuration. What comes
    /// out has to lie in the block, one thing behind the other.
    fn look_through(bytes: &[u8]) {
        let Ok(header) = check_configuration(bytes) else {
            // Nobody takes anything from it then, but it must not matter.
            groups(bytes).for_each(drop);
            return;
        };
        assert!(header.total_bytes <= bytes.len());
        let bytes = &bytes[..header.total_bytes];
        let all: usize = descriptors(bytes).map(|descriptor| descriptor.bytes.len()).sum();
        assert!(all <= bytes.len());
        let mut end = bytes.as_ptr();
        for setting in settings(bytes) {
            assert!(setting.bytes.as_ptr() > end, "a setting begins in the one before");
            end = setting.bytes.as_ptr_range().end;
            assert!(end <= bytes.as_ptr_range().end);
            assert!(setting.endpoints().count() <= setting.bytes.len() / 7);
        }
        assert!(interfaces(bytes).count() <= settings(bytes).count());
        for group in groups(bytes) {
            assert!(group.interfaces().count() >= 1);
        }
    }

    #[test]
    fn nothing_a_device_says_does_any_harm() {
        for sample in [&KEYBOARD[..], &DISK, &HEADSET] {
            for length in 0..=sample.len() {
                look_through(&sample[..length]);
            }
            // Every byte with every value.
            let mut bytes = sample.to_vec();
            for index in 0..bytes.len() {
                for value in 0..=u8::MAX {
                    bytes[index] = value;
                    look_through(&bytes);
                }
                bytes[index] = sample[index];
            }
        }
        // And several wrong ones at once, by numbers that look like chance and
        // are the same every time.
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) as usize
        };
        for round in 0..100_000 {
            let sample = [&KEYBOARD[..], &DISK, &HEADSET][round % 3];
            let mut bytes = sample.to_vec();
            for _ in 0..1 + next() % 6 {
                let index = next() % bytes.len();
                bytes[index] = next() as u8;
            }
            look_through(&bytes);
        }
    }
}
