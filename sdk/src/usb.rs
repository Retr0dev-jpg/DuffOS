//! Devices on the USB that a program drives itself: a printer, a camera, something of one's
//! own.
//!
//! [`list`] tells what is connected. A device has interfaces, and each is a thing of its own; a
//! program takes one of them, has it for itself, and gives it back when the [`Interface`] is
//! dropped, or when the program ends. The system keeps what it looks after itself: keyboards,
//! mice, disks, hubs, network adapters, sound. Everybody can ask for the list. Taking one needs a
//! permission, `printer`, `camera` or `usb`, and the user can take it back at any moment: then every
//! call about the interface is [`Error::NotAllowed`].
//!
//! ```ignore
//! let device = usb::list()?.into_iter().find(|device| device.class.class == 7 && device.is_free());
//! let printer = usb::Interface::open(&device.ok_or(Error::NoSuchDevice)?)?;
//! let to_it = printer.endpoint(TransferType::Bulk, false).ok_or(Error::Unsupported)?;
//! let mut sent = 0;
//! while sent < page.len() {
//!     sent += printer.write(to_it.address, &page[sent..], 30_000)?;
//! }
//! ```
//!
//! A device is not to be trusted to answer. So everything that waits for it has a time, and
//! ends with [`Error::Interrupted`] if the user wants the program to stop, and with
//! [`Error::DeviceGone`] if the device is unplugged.
//!
//! A camera or a microphone sends at a steady pace, whether anybody listens or not. Its packets are
//! taken with [`Interface::stream`], many at a time.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::usb as abi;
use duffos_abi::usb::PACKET_WHOLE;
pub use duffos_abi::usb::{MAX_BYTES, MAX_OPEN, PACKET_HEAD};
use duffos_abi::{Error, UsbRecord, call, from_bytes};
pub use duffos_kcore::usb::{ClassCode, Endpoint, Setup, Speed, TransferType, configuration};
use duffos_kcore::usb::{DEVICE_DESCRIPTOR_BYTES, LANGUAGE_ENGLISH_US, descriptor, parse_string};

use crate::sys;

/// Who has an interface of a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holder {
    /// Nobody: a program can take it.
    Nobody,
    /// The system, and what it does with it. Empty if it is of a kind that the system keeps for
    /// itself without knowing how to drive it.
    System(String),
    /// A program, with this name.
    Program(String),
}

/// An interface of a device that is connected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// The number of the device. No other one ever gets it, not even the same one when it
    /// is plugged in again.
    pub device: u32,
    pub vendor: u16,
    pub product: u16,
    /// The number of the interface.
    pub interface: u8,
    /// What the interface is.
    pub class: ClassCode,
    pub speed: Speed,
    pub holder: Holder,
    /// The port, and those of the hubs on the way there: `5-2`.
    pub place: String,
    /// What the device calls itself. Empty if it does not say.
    pub name: String,
}

impl Device {
    /// Whether a program can take it.
    pub fn is_free(&self) -> bool {
        self.holder == Holder::Nobody
    }
}

impl From<UsbRecord> for Device {
    fn from(record: UsbRecord) -> Self {
        Self {
            device: record.device,
            vendor: record.vendor,
            product: record.product,
            interface: record.interface,
            class: ClassCode { class: record.class, subclass: record.subclass, protocol: record.protocol },
            speed: match record.speed {
                abi::SPEED_LOW => Speed::Low,
                abi::SPEED_FULL => Speed::Full,
                abi::SPEED_HIGH => Speed::High,
                _ => Speed::Super,
            },
            holder: match record.state {
                abi::FREE => Holder::Nobody,
                abi::PROGRAM => Holder::Program(record.driver().into()),
                _ => Holder::System(record.driver().into()),
            },
            place: record.place().into(),
            name: record.name().into(),
        }
    }
}

/// How long a device may take to say something about itself.
const DESCRIPTOR_MS: u64 = 2000;
/// Where in the descriptor of a device the number of the text is that is its serial number.
const SERIAL_AT: usize = 16;

/// Every interface of every device that is connected, in the order in which they were plugged
/// in.
pub fn list() -> Result<Vec<Device>, Error> {
    const RECORD: usize = core::mem::size_of::<UsbRecord>();
    let mut buffer = alloc::vec![0u8; 16 * RECORD];
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer, which is
        // this function's.
        let needed = unsafe { sys::ask(call::USB_LIST, [buffer_at, buffer_len, 0, 0, 0, 0]) }? as usize;
        if needed <= buffer.len() {
            let records = buffer[..needed].as_chunks::<RECORD>().0;
            return Ok(records.iter().filter_map(|record| from_bytes::<UsbRecord>(record)).map(Device::from).collect());
        }
        buffer.resize(needed, 0);
    }
}

/// An interface that this program has for itself. It goes back when this is dropped.
///
/// Several threads can use it, each another endpoint: a second call about an endpoint that is
/// in use is [`Error::InUse`].
#[derive(Debug)]
pub struct Interface {
    handle: u64,
    number: u8,
    setting: u8,
    /// How the device describes itself.
    descriptors: Vec<u8>,
}

impl Interface {
    /// Takes the interface, which is in its first setting then. [`Error::InUse`] if the system
    /// or another program has it; [`Error::TooManyOpen`] if this program has [`MAX_OPEN`] already.
    pub fn open(device: &Device) -> Result<Self, Error> {
        let handle = sys::ask_plain(call::USB_OPEN, [device.device as u64, device.interface as u64, 0, 0, 0, 0])?;
        let mut taken = Self { handle, number: device.interface, setting: 0, descriptors: Vec::new() };
        taken.descriptors = taken.read_descriptors()?;
        Ok(taken)
    }

    fn read_descriptors(&self) -> Result<Vec<u8>, Error> {
        let mut buffer = alloc::vec![0u8; 512];
        loop {
            let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
            // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer, which is
            // this function's.
            let needed = unsafe { sys::ask(call::USB_DESCRIPTORS, [self.handle, buffer_at, buffer_len, 0, 0, 0]) }? as usize;
            let is_enough = needed <= buffer.len();
            buffer.resize(needed, 0);
            if is_enough {
                return Ok(buffer);
            }
        }
    }

    /// How the device describes itself: its configuration, as it sent it. What is in it is
    /// found with [`configuration`].
    pub fn descriptors(&self) -> &[u8] {
        &self.descriptors
    }

    /// The serial number that the device gives itself. Many have none, and some makers give the
    /// same to all.
    pub fn serial(&self) -> Option<String> {
        let mut device = [0; DEVICE_DESCRIPTOR_BYTES];
        let about_it = Setup::get_descriptor(descriptor::DEVICE, 0, 0, device.len() as u16);
        if self.ask(about_it, &mut device, DESCRIPTOR_MS).ok()? < device.len() || device[SERIAL_AT] == 0 {
            return None;
        }
        let mut text = [0; 255];
        let serial = Setup::get_descriptor(descriptor::STRING, device[SERIAL_AT], LANGUAGE_ENGLISH_US, text.len() as u16);
        let count = self.ask(serial, &mut text, DESCRIPTOR_MS).ok()?;
        parse_string(text.get(..count)?).map(|text| text.as_str().into())
    }

    /// The settings that the interface has.
    pub fn settings(&self) -> impl Iterator<Item = configuration::Setting<'_>> {
        configuration::settings(&self.descriptors).filter(|setting| setting.header.number == self.number)
    }

    /// The first endpoint of this kind in the setting the interface is in: one that sends to
    /// this program, with `to_here`, or one that receives from it.
    pub fn endpoint(&self, kind: TransferType, to_here: bool) -> Option<Endpoint> {
        self.settings().find(|setting| setting.header.setting == self.setting)?.find_endpoint(kind, to_here)
    }

    /// Puts the interface into one of its settings. All its endpoints begin anew.
    pub fn choose(&mut self, setting: u8) -> Result<(), Error> {
        sys::ask_plain(call::USB_SETTING, [self.handle, setting as u64, 0, 0, 0, 0])?;
        self.setting = setting;
        Ok(())
    }

    /// Sends a request to the interface that comes without bytes or with these, of which the
    /// request says how many they are. A device gets five seconds at most.
    pub fn control(&self, setup: Setup, data: &[u8], milliseconds: u64) -> Result<usize, Error> {
        if setup.is_in() {
            return Err(Error::BadArgument);
        }
        let (data_at, data_len) = sys::span(data);
        // SAFETY: the request sends something, so the kernel only reads the data.
        unsafe { sys::ask(call::USB_CONTROL, [self.handle, setup.to_u64(), data_at, data_len, milliseconds, 0]) }
            .map(|bytes| bytes as usize)
    }

    /// Asks the interface for something, or for a descriptor of the device. Returns how many
    /// bytes have come; `buffer` has room for as many as the request says.
    pub fn ask(&self, setup: Setup, buffer: &mut [u8], milliseconds: u64) -> Result<usize, Error> {
        if !setup.is_in() {
            return Err(Error::BadArgument);
        }
        let (buffer_at, buffer_len) = sys::span_mut(buffer);
        // SAFETY: the kernel writes no more than `buffer_len` bytes to the buffer, which is
        // borrowed for this.
        unsafe { sys::ask(call::USB_CONTROL, [self.handle, setup.to_u64(), buffer_at, buffer_len, milliseconds, 0]) }
            .map(|bytes| bytes as usize)
    }

    /// Reads from the endpoint with this address: [`MAX_BYTES`] at most, and whole packets.
    /// Returns how many bytes have come. It is over when a packet was not full, and when the
    /// time is ([`Error::TimedOut`] if nothing has come by then).
    pub fn read(&self, endpoint: u8, buffer: &mut [u8], milliseconds: u64) -> Result<usize, Error> {
        if endpoint & 0x80 == 0 {
            return Err(Error::BadArgument);
        }
        let (buffer_at, buffer_len) = sys::span_mut(buffer);
        // SAFETY: the kernel writes no more than `buffer_len` bytes to the buffer, which is
        // borrowed for this.
        unsafe { sys::ask(call::USB_TRANSFER, [self.handle, endpoint as u64, buffer_at, buffer_len, milliseconds, 0]) }
            .map(|bytes| bytes as usize)
    }

    /// Takes what the device sends over the endpoint with this address, one with a steady pace. The
    /// first call has it begin, and it goes on until [`Interface::choose`] or until this is dropped.
    /// The system keeps what comes for a fifth of a second at most, and a fast device fills that in 30
    /// milliseconds. So a thread that does little else should do this.
    ///
    /// Waits until something has come, so long at most, and returns the packets that have.
    /// `buffer` has room for [`PACKET_HEAD`] bytes and the largest packet at least,
    /// `endpoint.period_bytes(speed)`; 64 KB are always enough, and more are not used.
    pub fn stream<'a>(&self, endpoint: u8, buffer: &'a mut [u8], milliseconds: u64) -> Result<Packets<'a>, Error> {
        let (buffer_at, buffer_len) = sys::span_mut(buffer);
        // SAFETY: the kernel writes no more than `buffer_len` bytes to the buffer, which is
        // borrowed for this.
        let done = unsafe { sys::ask(call::USB_STREAM, [self.handle, endpoint as u64, buffer_at, buffer_len, milliseconds, 0]) }?;
        Ok(Packets { rest: &buffer[..done as usize] })
    }

    /// Writes to the endpoint with this address, [`MAX_BYTES`] at most. Returns how many bytes the
    /// device has taken in that time, which can be fewer than there are: it goes on from
    /// there. [`Error::TimedOut`] if it has taken none.
    pub fn write(&self, endpoint: u8, data: &[u8], milliseconds: u64) -> Result<usize, Error> {
        if endpoint & 0x80 != 0 {
            return Err(Error::BadArgument);
        }
        let data = &data[..data.len().min(MAX_BYTES)];
        let (data_at, data_len) = sys::span(data);
        // SAFETY: the endpoint is one that receives, so the kernel only reads the data.
        unsafe { sys::ask(call::USB_TRANSFER, [self.handle, endpoint as u64, data_at, data_len, milliseconds, 0]) }
            .map(|bytes| bytes as usize)
    }
}

/// The packets that [`Interface::stream`] has taken, in the order in which they came. `None` stands
/// where something was lost, one packet or several.
#[derive(Clone, Debug)]
pub struct Packets<'a> {
    rest: &'a [u8],
}

impl<'a> Iterator for Packets<'a> {
    type Item = Option<&'a [u8]>;

    fn next(&mut self) -> Option<Self::Item> {
        let (&[low, high, state, state_high], rest) = self.rest.split_first_chunk::<PACKET_HEAD>()?;
        let length = usize::from(u16::from_le_bytes([low, high]));
        let packet = rest.get(..length)?;
        self.rest = rest.get(length.next_multiple_of(4)..).unwrap_or_default();
        Some((u16::from_le_bytes([state, state_high]) == PACKET_WHOLE).then_some(packet))
    }
}

impl Drop for Interface {
    fn drop(&mut self) {
        let _ = sys::ask_plain(call::USB_CLOSE, [self.handle, 0, 0, 0, 0, 0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_interface_as_the_system_tells_of_it() {
        let mut record = UsbRecord { device: 7, vendor: 0x1209, product: 4, interface: 1, class: 7, subclass: 1, protocol: 2, speed: abi::SPEED_HIGH, ..UsbRecord::empty() };
        record.set_texts("5-2", "Lab Printer", "");
        let device = Device::from(record);
        assert_eq!((device.device, device.vendor, device.product, device.interface), (7, 0x1209, 4, 1));
        assert_eq!((device.place.as_str(), device.name.as_str(), device.speed), ("5-2", "Lab Printer", Speed::High));
        assert_eq!(device.class, ClassCode { class: 7, subclass: 1, protocol: 2 });
        assert!(device.is_free());
        record.set_texts("5-2", "Lab Printer", "Print");
        record.state = abi::PROGRAM;
        assert_eq!(Device::from(record).holder, Holder::Program("Print".into()));
        // What this program does not know belongs to the system.
        for state in [abi::SYSTEM, 77] {
            record.state = state;
            assert_eq!(Device::from(record).holder, Holder::System("Print".into()));
            assert!(!Device::from(record).is_free());
        }
    }

    #[test]
    fn packets_as_the_system_writes_them() {
        let packets = |bytes| Packets { rest: bytes }.collect::<Vec<_>>();
        let bytes = [3, 0, 0, 0, 1, 2, 3, 0, 0, 0, 1, 0, 4, 0, 0, 0, 5, 6, 7, 8];
        let [first, second]: [&[u8]; 2] = [&[1, 2, 3], &[5, 6, 7, 8]];
        assert_eq!(packets(&bytes), [Some(first), None, Some(second)]);
        // One that is cut off is none, and there is an end.
        for length in 0..bytes.len() {
            let whole = [0, 7, 12].iter().filter(|&&end| end != 0 && end <= length).count();
            assert_eq!(packets(&bytes[..length]).len(), whole, "of {length} bytes");
        }
    }

    #[test]
    fn endpoints_are_those_of_the_setting() {
        let mut interface = Interface {
            handle: 0,
            number: 1,
            setting: 0,
            descriptors: alloc::vec![
                9, 2, 9 + 9 + 7 + 9 + 7 + 9 + 7, 0, 2, 1, 0, 0x80, 50, // configuration
                9, 4, 0, 0, 1, 0xFF, 0, 0, 0, 7, 5, 0x81, 2, 64, 0, 0, // interface 0
                9, 4, 1, 0, 1, 0xFF, 0, 0, 0, 7, 5, 0x82, 2, 64, 0, 0, // interface 1
                9, 4, 1, 1, 1, 0xFF, 0, 0, 0, 7, 5, 0x83, 2, 32, 0, 0, // the same in another setting
            ],
        };
        let address = |interface: &Interface| interface.endpoint(TransferType::Bulk, true).map(|endpoint| endpoint.address);
        assert_eq!((interface.settings().count(), address(&interface)), (2, Some(0x82)));
        interface.setting = 1;
        assert_eq!((address(&interface), interface.endpoint(TransferType::Bulk, false)), (Some(0x83), None));
        // There is nothing to give back.
        core::mem::forget(interface);
    }
}
