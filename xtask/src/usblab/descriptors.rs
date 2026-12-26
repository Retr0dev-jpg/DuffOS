//! What a device of the lab says about itself, and the requests that every USB
//! device answers (USB 2.0, chapter 9).
//!
//! The descriptors are kept as the bytes that go over the wire, so that a
//! device can also say what is not true. The functions below put together what
//! an honest one says.

/// Types of descriptors.
const DEVICE: u8 = 1;
const CONFIGURATION: u8 = 2;
const STRING: u8 = 3;
const INTERFACE: u8 = 4;
const ENDPOINT: u8 = 5;
const HID: u8 = 0x21;
const REPORT: u8 = 0x22;

/// The class of keyboards, mice and touchpads.
pub const CLASS_HID: u8 = 3;
/// What an endpoint is that moves something at every turn of the bus, and never again if it is
/// lost.
const ISOCHRONOUS: u8 = 1;
/// What an endpoint is that moves much, whenever there is time for it.
pub const BULK: u8 = 2;
/// What an endpoint is that is asked for something new every few milliseconds.
pub const INTERRUPT: u8 = 3;
/// The endpoint that the reports of every device here come from.
pub const REPORTS: u8 = 0x81;

/// The request that an endpoint is to forget that it has refused something.
pub const FORGET_HALT: (u8, u8) = (0x02, 1);

/// The product number of a device; the maker is pid.codes, which gives numbers to
/// those who have none, and has set some aside for tests.
const MAKER: u16 = 0x1209;
/// In the device descriptor: the string with the name of the product.
const PRODUCT: u8 = 2;
/// American English, the only language the strings are in.
const LANGUAGE: [u8; 2] = [0x09, 0x04];

/// The eight bytes that begin a request over the control endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setup {
    /// Which way the data goes, and who is meant.
    pub request_type: u8,
    pub request: u8,
    pub value: u16,
    pub index: u16,
    /// How much data there is at most.
    pub length: u16,
}

impl Setup {
    /// Whether the data comes from the device.
    pub fn is_in(&self) -> bool {
        self.request_type & 0x80 != 0
    }

    /// What is asked, by which it is told from other requests.
    pub fn what(&self) -> (u8, u8) {
        (self.request_type, self.request)
    }
}

/// What a device answers to a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// It has done what was asked, and this is the data; nothing if the data
    /// came with the request.
    Data(Vec<u8>),
    /// It does not know the request, or does not want to.
    Stall,
    /// It says nothing, or nothing yet. The machine waits until it has had enough of that.
    Nothing,
}

impl Answer {
    /// The answer to a request that asks for no data.
    pub const DONE: Self = Self::Data(Vec::new());
}

/// Everything a device says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Descriptors {
    pub device: Vec<u8>,
    pub configurations: Vec<Vec<u8>>,
    /// The name of the product.
    pub product: &'static str,
    /// Other texts, by their numbers in the descriptors, as the bytes that go over the wire.
    pub texts: Vec<(u8, Vec<u8>)>,
    /// What the reports mean. `None` for a device that does not say it.
    pub report: Option<Vec<u8>>,
}

impl Descriptors {
    /// The descriptors of a device with one interface, over which it sends
    /// reports.
    pub fn of_input_device(number: u16, product: &'static str, report: Vec<u8>) -> Self {
        let interface = [interface(0, 0, 0, 1), hid(report.len() as u16), endpoint(REPORTS, INTERRUPT, 64, 4)].concat();
        Self {
            device: device(number, 1),
            configurations: vec![configuration(1, 1, &interface)],
            product,
            texts: Vec::new(),
            report: Some(report),
        }
    }

    /// The configuration that a request selects with this value.
    pub fn configuration(&self, value: u8) -> Option<&[u8]> {
        self.configurations.iter().map(Vec::as_slice).find(|configuration| configuration.get(5) == Some(&value))
    }

    /// Answers the requests that are the same for all devices. `None` for any
    /// other.
    pub fn answer(&self, setup: Setup) -> Option<Answer> {
        let [index, kind] = setup.value.to_le_bytes();
        let found = match (setup.what(), kind) {
            ((0x80, 6), DEVICE) => Some(self.device.clone()),
            ((0x80, 6), CONFIGURATION) => self.configurations.get(usize::from(index)).cloned(),
            ((0x80, 6), STRING) => self.string(index),
            ((0x81, 6), REPORT) => self.report.clone(),
            // A device, an interface or an endpoint is asked how it is: fine.
            ((0x80..=0x82, 0), _) => Some(vec![0, 0]),
            // An endpoint is to forget that it has refused something.
            (FORGET_HALT, 0) => Some(Vec::new()),
            _ => return None,
        };
        let Some(mut data) = found else {
            return Some(Answer::Stall);
        };
        data.truncate(setup.length.into());
        Some(Answer::Data(data))
    }

    fn string(&self, index: u8) -> Option<Vec<u8>> {
        match index {
            0 => Some([&[4, STRING], &LANGUAGE[..]].concat()),
            PRODUCT => Some(text(self.product)),
            index => self.texts.iter().find(|(number, _)| *number == index).map(|(_, text)| text.clone()),
        }
    }
}

/// A text as it goes over the wire: how long it is, what it is, and its letters.
pub fn text(text: &str) -> Vec<u8> {
    let letters: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    [&[letters.len() as u8 + 2, STRING], &letters[..]].concat()
}

/// A device descriptor.
pub fn device(number: u16, configurations: u8) -> Vec<u8> {
    let ([m0, m1], [n0, n1]) = (MAKER.to_le_bytes(), number.to_le_bytes());
    // USB 2.0, a class for each interface, 64 bytes a packet; version 1.0, and
    // the product is the only one of the three strings there is.
    vec![18, DEVICE, 0, 2, 0, 0, 0, 64, m0, m1, n0, n1, 0, 1, 0, PRODUCT, 0, configurations]
}

/// A configuration with what is in it, selected by `value`.
pub fn configuration(value: u8, interfaces: u8, body: &[u8]) -> Vec<u8> {
    let [low, high] = (9 + body.len() as u16).to_le_bytes();
    // It gets its power over the cable, 100 mA, and can wake the computer.
    let mut bytes = vec![9, CONFIGURATION, low, high, interfaces, value, 0, 0xA0, 50];
    bytes.extend(body);
    bytes
}

/// An interface of a device that sends reports. A keyboard with the boot
/// protocol has the subclass and the protocol 1, a mouse has 1 and 2.
pub fn interface(number: u8, subclass: u8, protocol: u8, endpoints: u8) -> Vec<u8> {
    vec![9, INTERFACE, number, 0, endpoints, CLASS_HID, subclass, protocol, 0]
}

/// An interface of any class, in one of its settings.
pub fn interface_of(class: u8, number: u8, setting: u8, endpoints: u8) -> Vec<u8> {
    vec![9, INTERFACE, number, setting, endpoints, class, 0, 0, 0]
}

/// What stands behind such an interface: how long its report descriptor is.
pub fn hid(report_bytes: u16) -> Vec<u8> {
    let [low, high] = report_bytes.to_le_bytes();
    vec![9, HID, 0x11, 1, 0, 1, REPORT, low, high]
}

pub fn endpoint(address: u8, kind: u8, packet: u16, interval: u8) -> Vec<u8> {
    let [low, high] = packet.to_le_bytes();
    vec![7, ENDPOINT, address, kind, low, high, interval]
}

/// An endpoint, as QEMU is told of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndpointInfo {
    pub kind: u8,
    pub interval: u8,
    pub interface: u8,
    pub packet: u16,
}

/// The kind of an endpoint that is not there.
const NONE: u8 = 255;

/// The interfaces and endpoints of a configuration, as QEMU is told of them. It
/// does not look into the descriptors itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tables {
    /// Number, class, subclass and protocol of each.
    pub interfaces: Vec<[u8; 4]>,
    /// First the 16 that take something, then the 16 that send something.
    pub endpoints: [EndpointInfo; 32],
}

impl Tables {
    /// Reads them out of a configuration, as far as it makes sense. `settings` has the
    /// interfaces that are in another setting than the first, and in which.
    pub fn of(configuration: &[u8], settings: &[(u8, u8)]) -> Self {
        let none = EndpointInfo { kind: NONE, interval: 0, interface: 0, packet: 0 };
        let control = EndpointInfo { kind: 0, packet: 64, ..none };
        let mut tables = Self { interfaces: Vec::new(), endpoints: [none; 32] };
        (tables.endpoints[0], tables.endpoints[16]) = (control, control);
        let mut current = None;
        let mut rest = configuration;
        while let &[length, kind, ..] = rest
            && length >= 2
        {
            let (one, others) = rest.split_at(usize::from(length).min(rest.len()));
            match (kind, one) {
                (INTERFACE, &[_, _, number, setting, _, class, subclass, protocol, ..]) => {
                    let chosen = settings.iter().find(|(interface, _)| *interface == number).map_or(0, |(_, setting)| *setting);
                    current = (setting == chosen).then_some(number);
                    if setting == chosen && !tables.interfaces.iter().any(|known| known[0] == number) {
                        tables.interfaces.push([number, class, subclass, protocol]);
                    }
                }
                (ENDPOINT, &[_, _, address, attributes, low, high, interval, ..]) => {
                    let index = usize::from(address >> 3 & 0x10 | address & 0x0F);
                    if let Some(interface) = current
                        && tables.endpoints[index].kind == NONE
                    {
                        // QEMU takes no device with an interval of zero. That of an
                        // isochronous endpoint says how often two is taken by itself.
                        let interval = match attributes & 3 {
                            ISOCHRONOUS => 1 << (interval.clamp(1, 8) - 1),
                            _ => interval.max(1),
                        };
                        tables.endpoints[index] = EndpointInfo {
                            kind: attributes & 3,
                            interval,
                            interface,
                            packet: u16::from_le_bytes([low, high]) & 0x07FF,
                        };
                    }
                }
                _ => {}
            }
            rest = others;
        }
        tables
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(descriptors: &Descriptors, request_type: u8, value: u16, length: u16) -> Option<Answer> {
        descriptors.answer(Setup { request_type, request: 6, value, index: 0, length })
    }

    #[test]
    fn a_device_says_what_it_is() {
        let descriptors = Descriptors::of_input_device(7, "Lab", vec![1, 2, 3]);
        let data = |bytes: &[u8]| Some(Answer::Data(bytes.to_vec()));
        let device = [18, 1, 0, 2, 0, 0, 0, 64, 0x09, 0x12, 7, 0, 0, 1, 0, 2, 0, 1];
        assert_eq!(asked(&descriptors, 0x80, 0x0100, 18), data(&device));
        assert_eq!(asked(&descriptors, 0x80, 0x0100, 8), data(&device[..8]));
        assert_eq!(asked(&descriptors, 0x80, 0x0300, 255), data(&[4, 3, 9, 4]));
        assert_eq!(asked(&descriptors, 0x80, 0x0302, 255), data(&[8, 3, b'L', 0, b'a', 0, b'b', 0]));
        assert_eq!(asked(&descriptors, 0x81, 0x2200, 64), data(&[1, 2, 3]));
        #[rustfmt::skip]
        let configuration = [
            9, 2, 34, 0, 1, 1, 0, 0xA0, 50,
            9, 4, 0, 0, 1, 3, 0, 0, 0,
            9, 0x21, 0x11, 1, 0, 1, 0x22, 3, 0,
            7, 5, 0x81, 3, 64, 0, 4,
        ];
        assert_eq!(asked(&descriptors, 0x80, 0x0200, 255), data(&configuration));
        // What there is not: a second configuration, a third string, a binary
        // object store.
        assert_eq!(asked(&descriptors, 0x80, 0x0201, 255), Some(Answer::Stall));
        assert_eq!(asked(&descriptors, 0x80, 0x0303, 255), Some(Answer::Stall));
        assert_eq!(asked(&descriptors, 0x80, 0x0F00, 5), None);
        let silent = Descriptors { report: None, ..descriptors.clone() };
        assert_eq!(asked(&silent, 0x81, 0x2200, 64), Some(Answer::Stall));
        assert_eq!(descriptors.configuration(1), Some(&configuration[..]));
        assert_eq!(descriptors.configuration(0), None);
    }

    #[test]
    fn what_qemu_is_told_comes_from_the_configuration() {
        let two = [
            interface(0, 1, 1, 1),
            hid(63),
            endpoint(0x81, INTERRUPT, 8, 10),
            interface(1, 0, 0, 2),
            // One that takes something, and a second setting that counts for
            // nothing until it is chosen.
            endpoint(0x02, 2, 512, 0),
            vec![9, INTERFACE, 1, 1, 1, CLASS_HID, 0, 0, 0],
            endpoint(0x83, INTERRUPT, 64, 1),
        ]
        .concat();
        let tables = Tables::of(&configuration(1, 2, &two), &[]);
        assert_eq!(tables.interfaces, [[0, 3, 1, 1], [1, 3, 0, 0]]);
        let there: Vec<usize> = (0..32).filter(|&index| tables.endpoints[index].kind != NONE).collect();
        assert_eq!(there, [0, 2, 16, 17]);
        assert_eq!(tables.endpoints[17], EndpointInfo { kind: 3, interval: 10, interface: 0, packet: 8 });
        assert_eq!(tables.endpoints[2], EndpointInfo { kind: 2, interval: 1, interface: 1, packet: 512 });
        // Damaged ones are read as far as they go, and never beyond.
        let whole = configuration(1, 2, &two);
        for length in 0..whole.len() {
            assert!(Tables::of(&whole[..length], &[]).interfaces.len() <= 2);
        }
        assert!(Tables::of(&[0; 40], &[]).interfaces.is_empty());
        assert_eq!(Tables::of(&[&whole[..34], &[0, 0], &whole[34..]].concat(), &[]).interfaces.len(), 1);
        // One whose turn comes every eighth time.
        let stream = [interface(0, 0, 0, 1), endpoint(0x83, 0x11, 4, 4)].concat();
        let stream = Tables::of(&configuration(1, 1, &stream), &[]).endpoints[19];
        assert_eq!((stream.kind, stream.interval), (ISOCHRONOUS, 8));
        // The second interface in its other setting.
        let tables = Tables::of(&whole, &[(1, 1)]);
        let there: Vec<usize> = (0..32).filter(|&index| tables.endpoints[index].kind != NONE).collect();
        assert_eq!((tables.interfaces.len(), there), (2, vec![0, 16, 17, 19]));
    }
}
