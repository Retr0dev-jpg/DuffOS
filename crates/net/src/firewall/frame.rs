//! Reads as much of a frame as the firewall goes by.

use super::{Kind, Why};
use crate::addr::Ipv4;
use crate::addr6::IpAddress;

/// Bytes in front of what an Ethernet frame carries, and where the kind of that stands.
const ETHERNET: usize = 14;
const ETHERNET_KIND: usize = 12;
const IS_IPV4: u16 = 0x0800;
const IS_ARP: u16 = 0x0806;
/// The least a header has: of an IPv4 packet, a datagram, a segment of a connection, a message about the network.
const IPV4: usize = 20;
const UDP: usize = 8;
const TCP: usize = 20;
const ICMP: usize = 8;
/// So much of the packet that a message is about stands in the message.
const QUOTED: usize = 8;
/// What a packet says to be a piece by: that more pieces follow, or where in the whole it belongs.
const IS_PIECE: u16 = 0x2000 | 0x1FFF;

/// What a packet carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Content {
    Udp { from: u16, to: u16 },
    /// `begins` a connection, `cuts` it, `ends` it in good order: SYN without ACK, RST, FIN.
    Tcp { from: u16, to: u16, begins: bool, cuts: bool, ends: bool },
    Echo { number: u16, is_answer: bool },
    /// Something sent could not be delivered: what it was, from which port here to whom.
    Trouble { about: Option<(Kind, u16, IpAddress, u16)> },
    Other,
}

/// A packet, as far as it matters who sends what to whom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Packet {
    pub from: IpAddress,
    pub to: IpAddress,
    /// The frame was for every machine on the cable, or for a group of them.
    pub is_for_all: bool,
    pub content: Content,
}

fn number(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn address(bytes: &[u8], at: usize) -> Option<IpAddress> {
    Some(Ipv4(*bytes.get(at..)?.first_chunk()?).into())
}

/// Reads a frame. `Ok(None)` for one that passes in any case.
pub(super) fn read(bytes: &[u8]) -> Result<Option<Packet>, Why> {
    let kind = number(bytes, ETHERNET_KIND).ok_or(Why::Unreadable)?;
    match kind {
        IS_ARP => return Ok(None),
        IS_IPV4 => {}
        _ => return Err(Why::Useless),
    }
    let packet = Ipv4Packet::read(&bytes[ETHERNET..], true).ok_or(Why::Unreadable)?;
    if packet.is_piece {
        return Err(Why::Piece);
    }
    let content = packet.content().ok_or(Why::Unreadable)?;
    Ok(Some(Packet { from: packet.from, to: packet.to, is_for_all: bytes[0] & 1 != 0, content }))
}

struct Ipv4Packet<'a> {
    from: IpAddress,
    to: IpAddress,
    protocol: u8,
    is_piece: bool,
    payload: &'a [u8],
}

impl<'a> Ipv4Packet<'a> {
    /// Reads the header. If `is_whole`, all of the packet has to be there; behind it can be anything, for a frame
    /// is filled up when it is too short.
    fn read(bytes: &'a [u8], is_whole: bool) -> Option<Self> {
        let first = *bytes.first()?;
        let header = usize::from(first & 0xF) * 4;
        let length = usize::from(number(bytes, 2)?);
        if first >> 4 != 4 || header < IPV4 || length < header || is_whole && length > bytes.len() {
            return None;
        }
        Some(Self {
            from: address(bytes, 12)?,
            to: address(bytes, 16)?,
            protocol: *bytes.get(9)?,
            is_piece: number(bytes, 6)? & IS_PIECE != 0,
            payload: bytes.get(header..length.min(bytes.len()))?,
        })
    }

    fn content(&self) -> Option<Content> {
        const IS_ICMP: u8 = 1;
        let bytes = self.payload;
        let ports = || Some((number(bytes, 0)?, number(bytes, 2)?));
        Some(match self.protocol {
            PROTOCOL_UDP if bytes.len() >= UDP => {
                let (from, to) = ports()?;
                Content::Udp { from, to }
            }
            PROTOCOL_TCP if bytes.len() >= TCP => {
                let ((from, to), flags) = (ports()?, bytes[13]);
                let has = |flag: u8| flags & flag != 0;
                Content::Tcp { from, to, begins: has(SYN) && !has(ACK), cuts: has(RST), ends: has(FIN) }
            }
            IS_ICMP if bytes.len() >= ICMP => match bytes[0] {
                0 | 8 => Content::Echo { number: number(bytes, 4)?, is_answer: bytes[0] == 0 },
                3 | 11 | 12 => Content::Trouble { about: about(&bytes[ICMP..]) },
                _ => Content::Other,
            },
            PROTOCOL_UDP | PROTOCOL_TCP | IS_ICMP => return None,
            _ => Content::Other,
        })
    }
}

const PROTOCOL_TCP: u8 = 6;
const PROTOCOL_UDP: u8 = 17;
const FIN: u8 = 1 << 0;
const SYN: u8 = 1 << 1;
const RST: u8 = 1 << 2;
const ACK: u8 = 1 << 4;

/// What a message about trouble quotes: the beginning of the packet that this computer has sent.
fn about(quoted: &[u8]) -> Option<(Kind, u16, IpAddress, u16)> {
    let packet = Ipv4Packet::read(quoted, false).filter(|packet| !packet.is_piece && packet.payload.len() >= QUOTED)?;
    let (first, second) = (number(packet.payload, 0)?, number(packet.payload, 2)?);
    match packet.protocol {
        PROTOCOL_TCP => Some((Kind::Tcp, first, packet.to, second)),
        PROTOCOL_UDP => Some((Kind::Udp, first, packet.to, second)),
        1 if packet.payload[0] == 8 => Some((Kind::Echo, number(packet.payload, 4)?, packet.to, 0)),
        _ => None,
    }
}
