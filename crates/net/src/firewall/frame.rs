//! Reads as much of a frame as the firewall goes by.

use super::{Kind, Why};
use crate::addr::Ipv4;
use crate::addr6::{IpAddress, Ipv6};
use crate::ndisc;

/// Bytes in front of what an Ethernet frame carries, and where the kind of that stands.
const ETHERNET: usize = 14;
const ETHERNET_KIND: usize = 12;
const IS_IPV4: u16 = 0x0800;
const IS_ARP: u16 = 0x0806;
const IS_IPV6: u16 = 0x86DD;
/// The least a header has: of an IPv4 packet, a datagram, a segment of a connection, a message about the network.
const IPV4: usize = 20;
/// The header of an IPv6 packet, which always has as many.
const IPV6: usize = 40;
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
    /// What IPv6 has for ARP, and what a router says of itself. It has not passed a router.
    Neighbour(Talk),
    Other,
}

/// What the machines on one cable tell each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Talk {
    IsRouter,
    AsksWhoHas,
    Has,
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
    let is_for_all = bytes[0] & 1 != 0;
    match kind {
        IS_ARP => return Ok(None),
        IS_IPV4 => {}
        IS_IPV6 => {
            // An address of four bytes can be written as one of sixteen, and is never on a cable like that.
            let is_short = |address: Ipv6| matches!(IpAddress::from(address).plain(), IpAddress::V4(_));
            let packet = Ipv6Packet::of(bytes).filter(|packet| !is_short(packet.from) && !is_short(packet.to)).ok_or(Why::Unreadable)?;
            return Ok(Some(Packet { from: packet.from.into(), to: packet.to.into(), is_for_all, content: packet.content()? }));
        }
        _ => return Err(Why::Useless),
    }
    let packet = Ipv4Packet::read(&bytes[ETHERNET..], true).ok_or(Why::Unreadable)?;
    if packet.is_piece {
        return Err(Why::Piece);
    }
    let content = packet.content().ok_or(Why::Unreadable)?;
    Ok(Some(Packet { from: packet.from, to: packet.to, is_for_all, content }))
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
        Some(match self.protocol {
            PROTOCOL_UDP | PROTOCOL_TCP => of_a_program(self.protocol, bytes)?,
            IS_ICMP if bytes.len() >= ICMP => match bytes[0] {
                0 | 8 => Content::Echo { number: number(bytes, 4)?, is_answer: bytes[0] == 0 },
                3 | 11 | 12 => Content::Trouble { about: about(&bytes[ICMP..]) },
                _ => Content::Other,
            },
            IS_ICMP => return None,
            _ => Content::Other,
        })
    }
}

/// A packet of IPv6.
///
/// Between its header and what it carries others can stand, as many as somebody likes. The stack reads one of them, in the
/// first place, and so nothing else gets to it: whatever comes with more than that is of no use here, and nobody has to
/// follow a row of headers that somebody has made up.
pub(crate) struct Ipv6Packet<'a> {
    pub from: Ipv6,
    pub to: Ipv6,
    /// So many more routers could have handed it on.
    pub hops: u8,
    /// What comes behind the header, and that.
    next: u8,
    payload: &'a [u8],
}

impl<'a> Ipv6Packet<'a> {
    pub const ICMP: u8 = 58;

    /// The packet in a frame, if there is all of it.
    pub fn of(frame: &'a [u8]) -> Option<Self> {
        if number(frame, ETHERNET_KIND)? != IS_IPV6 { None } else { Self::read(&frame[ETHERNET..], true) }
    }

    /// Reads the header. `is_whole` as for IPv4.
    fn read(bytes: &'a [u8], is_whole: bool) -> Option<Self> {
        let end = IPV6 + usize::from(number(bytes, 4)?);
        if bytes[0] >> 4 != 6 || is_whole && end > bytes.len() {
            return None;
        }
        let address = |at: usize| Some(Ipv6(*bytes.get(at..)?.first_chunk()?));
        Some(Self { from: address(8)?, to: address(24)?, hops: bytes[7], next: bytes[6], payload: bytes.get(IPV6..end.min(bytes.len()))? })
    }

    /// The message about the network in it, if that is what it carries, with nothing in front.
    pub fn message(&self) -> Option<&'a [u8]> {
        (self.next == Self::ICMP).then_some(self.payload)
    }

    /// Where in the frame the segment of a connection begins, if that is what it carries. All of its header without options is
    /// there then.
    pub fn segment_at(&self) -> Option<usize> {
        let (next, bytes) = if self.next == FOR_EACH_ROUTER { behind_options(self.payload).ok()? } else { (self.next, self.payload) };
        (next == PROTOCOL_TCP && bytes.len() >= TCP).then(|| ETHERNET + IPV6 + self.payload.len() - bytes.len())
    }

    fn content(&self) -> Result<Content, Why> {
        let (next, bytes) = if self.next == FOR_EACH_ROUTER { behind_options(self.payload)? } else { (self.next, self.payload) };
        match next {
            PROTOCOL_UDP | PROTOCOL_TCP => of_a_program(next, bytes).ok_or(Why::Unreadable),
            Self::ICMP => self.about_the_network(bytes),
            IS_A_PIECE => Err(Why::Piece),
            _ => Err(Why::Useless),
        }
    }

    fn about_the_network(&self, bytes: &[u8]) -> Result<Content, Why> {
        if bytes.len() < ICMP {
            return Err(Why::Unreadable);
        }
        let (kind, code) = (bytes[0], bytes[1]);
        Ok(match kind {
            // It could not be delivered, was too long, was under way for too long, or something in it was not understood.
            1..=4 => Content::Trouble { about: about_v6(&bytes[ICMP..]) },
            ECHO_REQUEST_V6 | ECHO_REPLY_V6 => Content::Echo { number: number(bytes, 4).ok_or(Why::Unreadable)?, is_answer: kind == ECHO_REPLY_V6 },
            ndisc::IS_ROUTER | ndisc::ASKS_WHO_HAS | ndisc::HAS => {
                let (talk, least) = match kind {
                    ndisc::IS_ROUTER => (Talk::IsRouter, 16),
                    ndisc::HAS => (Talk::Has, 24),
                    _ => (Talk::AsksWhoHas, 24),
                };
                // Somebody from elsewhere would have the computer believe that he is on this cable.
                if self.hops != ndisc::FROM_HERE || code != 0 || self.message().is_none() || bytes.len() < least {
                    return Err(Why::Unreadable);
                }
                Content::Neighbour(talk)
            }
            // Among them: that there is a better way than by the router. Anybody could say so.
            _ => Content::Other,
        })
    }
}

/// What the numbers behind the header of IPv6 stand for that are not those of what a packet carries.
const FOR_EACH_ROUTER: u8 = 0;
const IS_A_PIECE: u8 = 44;
const ECHO_REQUEST_V6: u8 = 128;
const ECHO_REPLY_V6: u8 = 129;

/// What is behind the options for each router on the way, and what it is. Only those are let through that fill up the header or
/// say that a router has to look at the packet: about any other the stack might have something to answer.
fn behind_options(bytes: &[u8]) -> Result<(u8, &[u8]), Why> {
    const FILLS_UP: u8 = 0;
    const FILLS_UP_MORE: u8 = 1;
    const IS_FOR_ROUTERS: u8 = 5;
    let next = *bytes.first().ok_or(Why::Unreadable)?;
    let length = 8 * (usize::from(*bytes.get(1).ok_or(Why::Unreadable)?) + 1);
    let (header, rest) = bytes.split_at_checked(length).ok_or(Why::Unreadable)?;
    let mut options = &header[2..];
    while let Some(kind) = options.first() {
        let length = match *kind {
            FILLS_UP => 1,
            FILLS_UP_MORE | IS_FOR_ROUTERS => 2 + usize::from(*options.get(1).ok_or(Why::Unreadable)?),
            _ => return Err(Why::Useless),
        };
        options = options.get(length..).ok_or(Why::Unreadable)?;
    }
    Ok((next, rest))
}

/// A datagram, or a segment of a connection.
fn of_a_program(protocol: u8, bytes: &[u8]) -> Option<Content> {
    if bytes.len() < if protocol == PROTOCOL_UDP { UDP } else { TCP } {
        return None;
    }
    let (from, to) = (number(bytes, 0)?, number(bytes, 2)?);
    if protocol == PROTOCOL_UDP {
        return Some(Content::Udp { from, to });
    }
    let has = |flag: u8| bytes[13] & flag != 0;
    Some(Content::Tcp { from, to, begins: has(SYN) && !has(ACK), cuts: has(RST), ends: has(FIN) })
}

const PROTOCOL_TCP: u8 = 6;
const PROTOCOL_UDP: u8 = 17;
const FIN: u8 = 1 << 0;
const SYN: u8 = 1 << 1;
const RST: u8 = 1 << 2;
const ACK: u8 = 1 << 4;

/// What a message about trouble quotes: the beginning of the packet that this computer has sent.
fn about(quoted: &[u8]) -> Option<(Kind, u16, IpAddress, u16)> {
    let packet = Ipv4Packet::read(quoted, false).filter(|packet| !packet.is_piece)?;
    let is_ping = packet.protocol == 1 && packet.payload.first() == Some(&8);
    sent(packet.protocol, is_ping, packet.to, packet.payload)
}

fn about_v6(quoted: &[u8]) -> Option<(Kind, u16, IpAddress, u16)> {
    let packet = Ipv6Packet::read(quoted, false)?;
    let is_ping = packet.message().is_some_and(|message| message.first() == Some(&ECHO_REQUEST_V6));
    sent(packet.next, is_ping, packet.to.into(), packet.payload)
}

fn sent(protocol: u8, is_ping: bool, to: IpAddress, payload: &[u8]) -> Option<(Kind, u16, IpAddress, u16)> {
    let payload = payload.get(..QUOTED)?;
    let (first, second) = (number(payload, 0)?, number(payload, 2)?);
    match protocol {
        PROTOCOL_TCP => Some((Kind::Tcp, first, to, second)),
        PROTOCOL_UDP => Some((Kind::Udp, first, to, second)),
        _ if is_ping => Some((Kind::Echo, number(payload, 4)?, to, 0)),
        _ => None,
    }
}
