//! How a USB device that a program has gets into a virtual machine: the
//! protocol "usbredir", version 0.7, as far as it is needed here.
//!
//! QEMU's device `usb-redir` hands over what its machine asks of the device,
//! and gets back what the device says. Both ends send packets, one after the
//! other: the kind, the length and a number, then what belongs to that kind.
//! An answer has the number of what it answers. All numbers go with their
//! lowest byte first.
//!
//! The first packet of each end says what it can do beyond the first version
//! of the protocol. The numbers of the packets have four bytes in it and eight
//! in all that follow, since both ends say that they can do that.
//!
//! This is the end with the device: it reads a [`Request`] and writes a
//! [`Reply`]. What an interrupt endpoint takes has none: to the machine it was taken when QEMU
//! has sent it here.

use crate::Result;

use super::descriptors::{Answer, Setup, Tables};

/// The kinds of packets.
mod kind {
    pub const HELLO: u32 = 0;
    pub const CONNECT: u32 = 1;
    pub const DISCONNECT: u32 = 2;
    pub const RESET: u32 = 3;
    pub const INTERFACES: u32 = 4;
    pub const ENDPOINTS: u32 = 5;
    pub const SET_CONFIGURATION: u32 = 6;
    pub const GET_CONFIGURATION: u32 = 7;
    pub const CONFIGURATION: u32 = 8;
    pub const SET_SETTING: u32 = 9;
    pub const GET_SETTING: u32 = 10;
    pub const SETTING: u32 = 11;
    pub const START_STREAM: u32 = 12;
    pub const STOP_STREAM: u32 = 13;
    pub const STREAM: u32 = 14;
    pub const ASK_FOR_REPORTS: u32 = 15;
    pub const ASK_NO_MORE: u32 = 16;
    pub const ASKED_FOR_REPORTS: u32 = 17;
    pub const CANCEL: u32 = 21;
    pub const REJECT: u32 = 22;
    pub const GONE: u32 = 24;
    pub const CONTROL: u32 = 100;
    pub const BULK: u32 = 101;
    pub const PACKET: u32 = 102;
    pub const INTERRUPT: u32 = 103;
}

/// What this end can do, a bit for each: the packet about a new device has the
/// device's version in it; it understands that a device is refused, and that one
/// that was pulled out is gone, which QEMU says to nobody else; the packet about
/// the endpoints has the size of their packets, the numbers of packets have eight
/// bytes, and the length of a bulk transfer has four. QEMU takes no device on an
/// xHCI controller from an end that lacks one of the last three.
const ABILITIES: u32 = 1 << 1 | 1 << 2 | 1 << 3 | 1 << 4 | 1 << 5 | 1 << 6;
/// The name an end gives itself has this many bytes, whatever is in them.
const NAME_BYTES: usize = 64;
/// How a request ended.
const SUCCESS: u8 = 0;
const CALLED_OFF: u8 = 1;
const LOST: u8 = 3;
const STALL: u8 = 4;
/// The speeds of the devices: 12 Mbit/s, which is the most that keyboards and touchpads
/// usually do, and 480.
const FULL_SPEED: u8 = 1;
const HIGH_SPEED: u8 = 2;
/// The packet with the interfaces has room for this many.
const MOST_INTERFACES: usize = 32;
/// The kind, the length and the number of a packet, with four and with eight
/// bytes for the number.
const SHORT_HEADER: usize = 12;
const HEADER: usize = 16;
/// No packet is longer: the longest has the data of a control transfer.
const LONGEST: usize = 70_000;

/// What QEMU asks of the device, or tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// QEMU is there, and can do all that this end can.
    Hello,
    /// The port was reset, and the device with it.
    Reset,
    SetConfiguration(u8),
    GetConfiguration,
    SetSetting {
        interface: u8,
        setting: u8,
    },
    GetSetting(u8),
    /// The machine wants to have the reports of this endpoint from now on.
    AskForReports(u8),
    /// It does not want them any more.
    AskNoMore(u8),
    Control(Setup, Vec<u8>),
    /// Bytes over a bulk endpoint: these for the device, or up to `length` from it.
    Bulk {
        endpoint: u8,
        length: usize,
        data: Vec<u8>,
    },
    /// Bytes for the device over an interrupt endpoint.
    Interrupt {
        endpoint: u8,
        data: Vec<u8>,
    },
    /// Packets go over this isochronous endpoint from now on. In which portions QEMU wants to
    /// have them is of no use here.
    StartStream(u8),
    StopStream(u8),
    /// One of them, for the device.
    Packet {
        endpoint: u8,
        data: Vec<u8>,
    },
    /// The request with the number of this one is not waited for any longer.
    Cancel,
    /// QEMU does not take the device.
    Reject,
    /// QEMU has heard that the device was pulled out. Whatever came before this
    /// was for that device, and whatever comes after it is for the next one.
    Gone,
}

/// What the device answers, or says by itself.
#[derive(Debug)]
pub enum Reply<'a> {
    Hello,
    /// The device was plugged in. The bytes are its device descriptor; and whether it works at
    /// 480 Mbit/s.
    Connect(&'a [u8], bool),
    Disconnect,
    /// The interfaces of the configuration, and their endpoints.
    Interfaces(&'a Tables),
    Endpoints(&'a Tables),
    /// The configuration that is in use now, and whether the request for it was
    /// taken.
    Configuration {
        taken: bool,
        value: u8,
    },
    Setting {
        taken: bool,
        interface: u8,
        setting: u8,
    },
    /// The machine gets the reports of this endpoint.
    AskedForReports(u8),
    /// An [`Answer::Nothing`] says that the device has heard that it is not waited for.
    Control(Setup, &'a Answer),
    /// The same for a bulk endpoint, and how many bytes were for the device.
    Bulk(u8, usize, &'a Answer),
    /// A report, from this endpoint.
    Report(u8, &'a [u8]),
    /// Packets can go over this isochronous endpoint, or do no longer.
    Stream(u8),
    /// One of them, from the device.
    Packet(u8, &'a [u8]),
    /// One of them was lost on the way.
    LostPacket(u8),
}

/// Takes the packets of QEMU apart.
#[derive(Default)]
pub struct Reader {
    /// What has come and is not a whole packet yet.
    pending: Vec<u8>,
    /// Whether QEMU has said what it can do: from then on the numbers of the
    /// packets have eight bytes.
    greeted: bool,
}

impl Reader {
    pub fn push(&mut self, bytes: &[u8]) {
        self.pending.extend_from_slice(bytes);
    }

    /// The next packet with its number, if all of it is there.
    pub fn next(&mut self) -> Result<Option<(u64, Request)>> {
        let header = if self.greeted { HEADER } else { SHORT_HEADER };
        let Some(start) = self.pending.get(..header) else {
            return Ok(None);
        };
        let word = |at: usize| u32::from_le_bytes([start[at], start[at + 1], start[at + 2], start[at + 3]]);
        let (kind, length) = (word(0), word(4) as usize);
        let number = if self.greeted { u64::from(word(12)) << 32 | u64::from(word(8)) } else { word(8).into() };
        if length > LONGEST {
            return Err(format!("QEMU sent a packet of {length} bytes").into());
        }
        let Some(body) = self.pending.get(header..header + length) else {
            return Ok(None);
        };
        let request = read(kind, body)?;
        self.pending.drain(..header + length);
        self.greeted |= request == Request::Hello;
        Ok(Some((number, request)))
    }
}

fn read(kind: u32, body: &[u8]) -> Result<Request> {
    Ok(match (kind, body) {
        (kind::HELLO, body) => {
            let able = body.get(NAME_BYTES..NAME_BYTES + 4).map(|able| u32::from_le_bytes([able[0], able[1], able[2], able[3]]));
            if able.is_none_or(|able| able & ABILITIES != ABILITIES) {
                return Err("this QEMU speaks an older version of the protocol for USB devices".into());
            }
            Request::Hello
        }
        (kind::RESET, _) => Request::Reset,
        (kind::SET_CONFIGURATION, &[value]) => Request::SetConfiguration(value),
        (kind::GET_CONFIGURATION, _) => Request::GetConfiguration,
        (kind::SET_SETTING, &[interface, setting]) => Request::SetSetting { interface, setting },
        (kind::GET_SETTING, &[interface]) => Request::GetSetting(interface),
        (kind::ASK_FOR_REPORTS, &[endpoint]) => Request::AskForReports(endpoint),
        (kind::ASK_NO_MORE, &[endpoint]) => Request::AskNoMore(endpoint),
        (kind::START_STREAM, &[endpoint, ..]) => Request::StartStream(endpoint),
        (kind::STOP_STREAM, &[endpoint]) => Request::StopStream(endpoint),
        (kind::PACKET, &[endpoint, _, _, _, ref data @ ..]) => Request::Packet { endpoint, data: data.to_vec() },
        (kind::CANCEL, _) => Request::Cancel,
        (kind::REJECT, _) => Request::Reject,
        (kind::GONE, _) => Request::Gone,
        (kind::CONTROL, &[_, request, request_type, _, v0, v1, i0, i1, l0, l1, ref data @ ..]) => {
            let setup = Setup {
                request_type,
                request,
                value: u16::from_le_bytes([v0, v1]),
                index: u16::from_le_bytes([i0, i1]),
                length: u16::from_le_bytes([l0, l1]),
            };
            Request::Control(setup, data.to_vec())
        }
        (kind::BULK, &[endpoint, _, l0, l1, _, _, _, _, l2, l3, ref data @ ..]) => {
            Request::Bulk { endpoint, length: u32::from_le_bytes([l0, l1, l2, l3]) as usize, data: data.to_vec() }
        }
        (kind::INTERRUPT, &[endpoint, _, _, _, ref data @ ..]) => Request::Interrupt { endpoint, data: data.to_vec() },
        (kind, body) => return Err(format!("QEMU sent a packet of kind {kind} with {} bytes, which means nothing here", body.len()).into()),
    })
}

/// How a request has ended, and what comes with that.
fn parts(answer: &Answer) -> (u8, &[u8]) {
    match answer {
        Answer::Data(data) => (SUCCESS, data),
        Answer::Stall => (STALL, &[]),
        Answer::Nothing => (CALLED_OFF, &[]),
    }
}

impl Reply<'_> {
    /// Appends the packet with this number to `out`.
    pub fn write(&self, number: u64, out: &mut Vec<u8>) {
        let (kind, body) = self.body();
        out.extend(kind.to_le_bytes());
        out.extend((body.len() as u32).to_le_bytes());
        match self {
            // QEMU does not know yet that the numbers could be longer.
            Reply::Hello => out.extend((number as u32).to_le_bytes()),
            _ => out.extend(number.to_le_bytes()),
        }
        out.extend(body);
    }

    fn body(&self) -> (u32, Vec<u8>) {
        let status = |taken: bool| if taken { SUCCESS } else { STALL };
        match *self {
            Reply::Hello => {
                let mut body = b"DuffOS USB lab".to_vec();
                body.resize(NAME_BYTES, 0);
                body.extend(ABILITIES.to_le_bytes());
                (kind::HELLO, body)
            }
            Reply::Connect(device, is_fast) => {
                // Class, subclass and protocol; then maker, product and version.
                let mut body = vec![if is_fast { HIGH_SPEED } else { FULL_SPEED }];
                body.extend(&device[4..7]);
                body.extend(&device[8..14]);
                (kind::CONNECT, body)
            }
            Reply::Disconnect => (kind::DISCONNECT, Vec::new()),
            Reply::Interfaces(tables) => {
                let count = tables.interfaces.len().min(MOST_INTERFACES);
                let mut body = (count as u32).to_le_bytes().to_vec();
                // The numbers of all, then the classes of all, and so on.
                for part in 0..4 {
                    let mut row = [0; MOST_INTERFACES];
                    row.iter_mut().zip(&tables.interfaces).for_each(|(byte, interface)| *byte = interface[part]);
                    body.extend(row);
                }
                (kind::INTERFACES, body)
            }
            Reply::Endpoints(tables) => {
                let endpoints = &tables.endpoints;
                let mut body: Vec<u8> = endpoints.iter().map(|endpoint| endpoint.kind).collect();
                body.extend(endpoints.iter().map(|endpoint| endpoint.interval));
                body.extend(endpoints.iter().map(|endpoint| endpoint.interface));
                body.extend(endpoints.iter().flat_map(|endpoint| endpoint.packet.to_le_bytes()));
                (kind::ENDPOINTS, body)
            }
            Reply::Configuration { taken, value } => (kind::CONFIGURATION, vec![status(taken), value]),
            Reply::Setting { taken, interface, setting } => (kind::SETTING, vec![status(taken), interface, setting]),
            Reply::AskedForReports(endpoint) => (kind::ASKED_FOR_REPORTS, vec![SUCCESS, endpoint]),
            Reply::Control(setup, answer) => {
                let (status, data) = parts(answer);
                // The length is that of what comes with the packet, or of what
                // the device has taken.
                let length = if setup.is_in() { data.len() as u16 } else { setup.length };
                let mut body = vec![setup.request_type & 0x80, setup.request, setup.request_type, status];
                body.extend([setup.value, setup.index, length].iter().flat_map(|number| number.to_le_bytes()));
                body.extend(data);
                (kind::CONTROL, body)
            }
            Reply::Bulk(endpoint, taken, answer) => {
                let (status, data) = parts(answer);
                let length = match status {
                    SUCCESS if endpoint & 0x80 == 0 => taken,
                    _ => data.len(),
                };
                let [l0, l1, l2, l3] = (length as u32).to_le_bytes();
                let mut body = vec![endpoint, status, l0, l1, 0, 0, 0, 0, l2, l3];
                body.extend(data);
                (kind::BULK, body)
            }
            Reply::Report(endpoint, data) | Reply::Packet(endpoint, data) => {
                let mut body = vec![endpoint, SUCCESS];
                body.extend((data.len() as u16).to_le_bytes());
                body.extend(data);
                (if matches!(self, Reply::Report(..)) { kind::INTERRUPT } else { kind::PACKET }, body)
            }
            Reply::LostPacket(endpoint) => (kind::PACKET, vec![endpoint, LOST, 0, 0]),
            Reply::Stream(endpoint) => (kind::STREAM, vec![SUCCESS, endpoint]),
        }
    }
}
