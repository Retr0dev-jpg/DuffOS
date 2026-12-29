//! What the machines on one cable tell each other so that IPv6 works there (RFC 4861): who has which address, which
//! IPv4 has ARP for, who the router is, and which addresses this network has.
//!
//! The messages come from the cable, so from anybody. Each of them says that it was not handed on by a router: its hop
//! limit is still the highest there is. One that does not say so, or in which something is not as it has to be, is none
//! ([`read`]). An option says itself how long it is, and one that says "nothing" would be read for ever: a message with
//! such an option is none either.
//!
//! What is made of them is in [`crate::slaac`].

use crate::addr::Mac;
use crate::addr6::Ipv6;
use crate::firewall::frame::Ipv6Packet;

/// The groups of all machines on the cable, and of all routers there.
pub const ALL_NODES: Ipv6 = Ipv6::from_groups([0xff02, 0, 0, 0, 0, 0, 0, 1]);
pub const ALL_ROUTERS: Ipv6 = Ipv6::from_groups([0xff02, 0, 0, 0, 0, 0, 0, 2]);

/// The hop limit of a message that has not passed a router.
pub(crate) const FROM_HERE: u8 = 255;
/// The kinds of messages.
pub(crate) const ASKS_FOR_ROUTERS: u8 = 133;
pub(crate) const IS_ROUTER: u8 = 134;
pub(crate) const ASKS_WHO_HAS: u8 = 135;
pub(crate) const HAS: u8 = 136;
/// The kinds of options.
const MAC_OF_SENDER: u8 = 1;
const MAC_OF_TARGET: u8 = 2;
const PREFIX: u8 = 3;
const NAME_SERVERS: u8 = 25;

/// Bytes in front of a message: the header of the frame and that of the packet.
const HEADERS: usize = 14 + 40;
/// The longest message that is written here: about one address, with that of an adapter behind it.
const LONGEST: usize = HEADERS + 24 + 8;

/// A message of a machine on the cable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard<'a> {
    /// The adapter it came from, and the address. Whoever is about to take one has none yet.
    pub mac: Mac,
    pub from: Ipv6,
    pub message: Message<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message<'a> {
    Router(Advert<'a>),
    /// Somebody asks who has this address. `wants_it` if he does so before he takes it himself.
    WhoHas { address: Ipv6, wants_it: bool },
    /// Somebody has this address.
    Has { address: Ipv6 },
}

/// What a router says of itself and of the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Advert<'a> {
    pub router: Ipv6,
    /// So many seconds it hands on what goes out of this network. With zero it does not, or not any more.
    pub lifetime: u16,
    /// It has a DHCP server give out addresses.
    pub is_managed: bool,
    /// Only whole ones.
    options: &'a [u8],
}

/// Something that a router has for this network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer<'a> {
    Prefix(Prefix),
    /// Name servers, for so many seconds.
    NameServers { servers: &'a [[u8; 16]], seconds: u32 },
}

/// What the addresses of this network begin with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefix {
    pub network: Ipv6,
    pub bits: u8,
    /// Whoever has such an address is on this cable.
    pub is_on_link: bool,
    /// Each machine may make an address of its own with it.
    pub is_for_addresses: bool,
    /// So many seconds such an address is good, and so many of these for something new too. [`FOR_EVER`] has no end.
    pub valid: u32,
    pub preferred: u32,
}

pub const FOR_EVER: u32 = u32::MAX;

fn address(bytes: &[u8], at: usize) -> Option<Ipv6> {
    Some(Ipv6(*bytes.get(at..)?.first_chunk()?))
}

fn seconds(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(*bytes.get(at..)?.first_chunk()?))
}

/// The first option: its kind, all of its bytes, and what is behind it.
fn first_option(bytes: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let length = usize::from(*bytes.get(1)?) * 8;
    let (option, rest) = bytes.split_at_checked(length).filter(|_| length > 0)?;
    Some((option[0], option, rest))
}

fn options(mut bytes: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    core::iter::from_fn(move || {
        let (kind, option, rest) = first_option(bytes)?;
        bytes = rest;
        Some((kind, option))
    })
}

/// Whether there is nothing but whole options in there.
fn are_whole(bytes: &[u8]) -> bool {
    options(bytes).map(|(_, option)| option.len()).sum::<usize>() == bytes.len()
}

impl<'a> Advert<'a> {
    pub fn offers(&self) -> impl Iterator<Item = Offer<'a>> + use<'a> {
        options(self.options).filter_map(|(kind, option)| match kind {
            PREFIX if option.len() == 32 => Some(Offer::Prefix(Prefix {
                bits: option[2],
                is_on_link: option[3] & 0x80 != 0,
                is_for_addresses: option[3] & 0x40 != 0,
                valid: seconds(option, 4)?,
                preferred: seconds(option, 8)?,
                network: address(option, 16)?,
            })),
            NAME_SERVERS => Some(Offer::NameServers { servers: option.get(8..)?.as_chunks().0, seconds: seconds(option, 4)? }),
            _ => None,
        })
    }
}

/// Reads a frame. `None` if there is no such message in it, or one that is not as it has to be.
pub fn read(frame: &[u8]) -> Option<Heard<'_>> {
    let mac = Mac(*frame.get(6..)?.first_chunk()?);
    let packet = Ipv6Packet::of(frame)?;
    let bytes = packet.message().filter(|bytes| bytes.len() >= 8 && packet.hops == FROM_HERE && bytes[1] == 0)?;
    if !mac.is_unicast() || packet.from.is_multicast() || checksum(packet.from, packet.to, bytes) != 0 {
        return None;
    }
    let message = match bytes[0] {
        IS_ROUTER => {
            let options = bytes.get(16..).filter(|options| packet.from.is_link_local() && are_whole(options))?;
            let lifetime = u16::from_be_bytes([bytes[6], bytes[7]]);
            Message::Router(Advert { router: packet.from, lifetime, is_managed: bytes[5] & 0x80 != 0, options })
        }
        kind @ (ASKS_WHO_HAS | HAS) => {
            let target = address(bytes, 8).filter(|target| !target.is_multicast() && !target.is_unspecified())?;
            let options = bytes.get(24..).filter(|options| are_whole(options))?;
            let wants_it = packet.from.is_unspecified();
            if kind == HAS {
                (!wants_it).then_some(Message::Has { address: target })?
            } else {
                // He has no address yet, so he does not say which adapter it belongs to.
                let is_odd = wants_it && (packet.to != group_of(target) || options_have_a_mac(options));
                (!is_odd).then_some(Message::WhoHas { address: target, wants_it })?
            }
        }
        _ => return None,
    };
    Some(Heard { mac, from: packet.from, message })
}

fn options_have_a_mac(bytes: &[u8]) -> bool {
    options(bytes).any(|(kind, _)| kind == MAC_OF_SENDER)
}

/// The group that whoever has this address listens to, so that not everybody has to look at each question.
pub fn group_of(address: Ipv6) -> Ipv6 {
    let [.., a, b, c] = address.0;
    Ipv6([0xFF, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0xFF, a, b, c])
}

/// The checksum of a message, which is about the addresses as well. That of one with its checksum in it is zero.
fn checksum(from: Ipv6, to: Ipv6, message: &[u8]) -> u16 {
    let pair = |pair: &[u8]| u32::from(pair[0]) << 8 | pair.get(1).map_or(0, |second| u32::from(*second));
    let sum_of = |bytes: &[u8]| bytes.chunks(2).map(pair).sum::<u32>();
    let mut sum = sum_of(&from.0) + sum_of(&to.0) + message.len() as u32 + u32::from(Ipv6Packet::ICMP) + sum_of(message);
    while sum > 0xFFFF {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// A frame to send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    bytes: [u8; LONGEST],
    length: usize,
}

impl Frame {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    /// A message from this adapter to a group.
    fn new(mac: Mac, from: Ipv6, to: Ipv6, parts: [&[u8]; 3]) -> Self {
        let mut bytes = [0; LONGEST];
        let mut length = HEADERS;
        for part in parts {
            bytes[length..length + part.len()].copy_from_slice(part);
            length += part.len();
        }
        let [.., a, b, c, d] = to.0;
        bytes[..6].copy_from_slice(&[0x33, 0x33, a, b, c, d]);
        bytes[6..12].copy_from_slice(&mac.0);
        bytes[12..15].copy_from_slice(&[0x86, 0xDD, 0x60]);
        bytes[18..20].copy_from_slice(&((length - HEADERS) as u16).to_be_bytes());
        bytes[20..22].copy_from_slice(&[Ipv6Packet::ICMP, FROM_HERE]);
        bytes[22..38].copy_from_slice(&from.0);
        bytes[38..54].copy_from_slice(&to.0);
        let sum = checksum(from, to, &bytes[HEADERS..length]);
        bytes[HEADERS + 2..HEADERS + 4].copy_from_slice(&sum.to_be_bytes());
        Self { bytes, length }
    }
}

/// The option that says which adapter an address belongs to.
fn mac_option(kind: u8, mac: Mac) -> [u8; 8] {
    let [a, b, c, d, e, f] = mac.0;
    [kind, 1, a, b, c, d, e, f]
}

/// Asks the routers on the cable to say what they have. `from` is the address of this computer, if it has one already.
pub fn ask_for_routers(mac: Mac, from: Option<Ipv6>) -> Frame {
    let option = mac_option(MAC_OF_SENDER, mac);
    let option = if from.is_some() { &option[..] } else { &[] };
    Frame::new(mac, from.unwrap_or_default(), ALL_ROUTERS, [&[ASKS_FOR_ROUTERS, 0, 0, 0, 0, 0, 0, 0], option, &[]])
}

/// Asks whether somebody has an address that this computer wants to take.
pub fn ask_before_taking(mac: Mac, address: Ipv6) -> Frame {
    Frame::new(mac, Ipv6::UNSPECIFIED, group_of(address), [&[ASKS_WHO_HAS, 0, 0, 0, 0, 0, 0, 0], &address.0, &[]])
}

/// Tells everybody that this computer has an address: somebody else was about to take it.
pub fn say_who_has(mac: Mac, address: Ipv6) -> Frame {
    // Whoever has another adapter written down for it is to forget that one.
    const COUNTS_FROM_NOW_ON: u8 = 0x20;
    let head = [HAS, 0, 0, 0, COUNTS_FROM_NOW_ON, 0, 0, 0];
    Frame::new(mac, address, ALL_NODES, [&head, &address.0, &mac_option(MAC_OF_TARGET, mac)])
}

#[cfg(test)]
pub(crate) mod tests {
    use std::vec::Vec;

    use super::*;

    pub(crate) const OWN: Mac = Mac([0x52, 0x55, 0, 0, 0, 1]);
    pub(crate) const OTHER: Mac = Mac([0x02, 0x4C, 0x41, 0x42, 0, 1]);

    pub(crate) fn at(text: &str) -> Ipv6 {
        Ipv6::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    /// A message of ICMPv6 in a frame, with its checksum.
    pub(crate) fn message(from: &str, to: &str, hops: u8, bytes: &[u8]) -> Vec<u8> {
        let (from, to) = (at(from), at(to));
        let mut bytes = bytes.to_vec();
        bytes[2..4].fill(0);
        let sum = checksum(from, to, &bytes);
        bytes[2..4].copy_from_slice(&sum.to_be_bytes());
        let mut frame = [&[0x33, 0x33, 0, 0, 0, 1][..], &OTHER.0, &[0x86, 0xDD, 0x60, 0, 0, 0]].concat();
        frame.extend((bytes.len() as u16).to_be_bytes());
        frame.extend([58, hops]);
        frame.extend(from.0);
        frame.extend(to.0);
        frame.extend(bytes);
        frame
    }

    /// What a router says, without its options.
    pub(crate) fn router(lifetime: u16, flags: u8) -> Vec<u8> {
        let [high, low] = lifetime.to_be_bytes();
        Vec::from([IS_ROUTER, 0, 0, 0, 64, flags, high, low, 0, 0, 0, 0, 0, 0, 0, 0])
    }

    pub(crate) fn prefix(network: &str, bits: u8, flags: u8, valid: u32, preferred: u32) -> Vec<u8> {
        [&[PREFIX, 4, bits, flags][..], &valid.to_be_bytes(), &preferred.to_be_bytes(), &[0; 4], &at(network).0].concat()
    }

    pub(crate) fn name_servers(seconds: u32, servers: &[&str]) -> Vec<u8> {
        let mut option = Vec::from([NAME_SERVERS, 1 + 2 * servers.len() as u8, 0, 0]);
        option.extend(seconds.to_be_bytes());
        servers.iter().for_each(|server| option.extend(at(server).0));
        option
    }

    #[test]
    fn a_router_says_what_it_has() {
        let options = [
            Vec::from(mac_option(MAC_OF_SENDER, OTHER)),
            // Another kind of option: how long a packet can be.
            Vec::from([5, 1, 0, 0, 0, 0, 5, 220]),
            prefix("2001:db8:77::", 64, 0xC0, 7200, 1800),
            name_servers(600, &["2001:db8:77::1", "fe80::1"]),
        ];
        let frame = message("fe80::1", "ff02::1", 255, &[router(1800, 0x80), options.concat()].concat());
        let heard = read(&frame).unwrap();
        let Message::Router(advert) = heard.message else { panic!("{heard:?}") };
        assert_eq!((heard.mac, advert.router, advert.lifetime, advert.is_managed), (OTHER, at("fe80::1"), 1800, true));
        let network = Prefix { network: at("2001:db8:77::"), bits: 64, is_on_link: true, is_for_addresses: true, valid: 7200, preferred: 1800 };
        let servers = [at("2001:db8:77::1").0, at("fe80::1").0];
        assert_eq!(advert.offers().collect::<Vec<_>>(), [Offer::Prefix(network), Offer::NameServers { servers: &servers, seconds: 600 }]);
        // Whatever fills the frame up behind the packet is not read.
        assert_eq!(read(&[&frame[..], &[PREFIX; 9]].concat()), Some(heard));
    }

    #[test]
    fn what_is_not_as_it_has_to_be_is_no_message() {
        let good = [router(1800, 0), prefix("2001:db8:77::", 64, 0xC0, 7200, 1800)].concat();
        assert!(read(&message("fe80::1", "ff02::1", 255, &good)).is_some());
        for hops in [0, 1, 64, 254] {
            assert_eq!(read(&message("fe80::1", "ff02::1", hops, &good)), None, "a router has handed it on: {hops}");
        }
        for from in ["2001:db8:77::1", "::", "ff02::1", "fec0::1"] {
            assert_eq!(read(&message(from, "ff02::1", 255, &good)), None, "{from}");
        }
        // Behind good options: one that is nothing long, one that is longer than there is, and half of one.
        for option in [&[5, 0, 0, 0, 0, 0, 0, 0][..], &[5, 2, 0, 0, 0, 0, 0, 0], &[5, 1, 0, 0], &[5]] {
            assert_eq!(read(&message("fe80::1", "ff02::1", 255, &[&good, option].concat())), None, "{option:?}");
        }
        for index in 54..54 + good.len() {
            let mut frame = message("fe80::1", "ff02::1", 255, &good);
            frame[index] ^= 1;
            assert_eq!(read(&frame), None, "another bit at {index}");
        }
        let frame = message("fe80::1", "ff02::1", 255, &good);
        for length in 0..frame.len() {
            assert_eq!(read(&frame[..length]), None, "only {length} bytes of it");
        }
    }

    #[test]
    fn neighbours_ask_and_answer() {
        let (own, group) = ("2001:db8:77::5:6", "ff02::1:ff05:6");
        assert_eq!(group_of(at(own)), at(group));
        let about = |kind, target: &str, option: &[u8]| [&[kind, 0, 0, 0, 0, 0, 0, 0], &at(target).0[..], option].concat();
        let sender = mac_option(MAC_OF_SENDER, OTHER);
        let asks = |wants_it| Some(Message::WhoHas { address: at(own), wants_it });
        let has = Some(Message::Has { address: at(own) });
        for (from, to, bytes, expected) in [
            ("fe80::9", group, about(ASKS_WHO_HAS, own, &sender), asks(false)),
            ("::", group, about(ASKS_WHO_HAS, own, &[]), asks(true)),
            // Who has no address does not say whose the adapter is, and asks the group.
            ("::", group, about(ASKS_WHO_HAS, own, &sender), None),
            ("::", "ff02::1", about(ASKS_WHO_HAS, own, &[]), None),
            ("::", own, about(ASKS_WHO_HAS, own, &[]), None),
            (own, "ff02::1", about(HAS, own, &sender), has),
            ("fe80::9", "ff02::1", about(HAS, own, &[]), has),
            ("::", "ff02::1", about(HAS, own, &[]), None),
            ("fe80::9", "ff02::1", about(HAS, "ff02::1", &[]), None),
            ("fe80::9", group, about(ASKS_WHO_HAS, "::", &[]), None),
            // Somebody who looks for routers, and one who knows a better one: neither is for this computer.
            ("fe80::9", "ff02::2", about(ASKS_FOR_ROUTERS, own, &[]), None),
            ("fe80::1", own, [about(137, own, &[]), Vec::from(at(own).0)].concat(), None),
        ] {
            let frame = message(from, to, 255, &bytes);
            assert_eq!(read(&frame).map(|heard| heard.message), expected, "{from} to {to}: {bytes:?}");
        }
    }

    #[test]
    fn what_is_written_can_be_read() {
        let own = at("fe80::1:2:3:4");
        for (frame, from, message) in [
            (ask_before_taking(OWN, own), Ipv6::UNSPECIFIED, Message::WhoHas { address: own, wants_it: true }),
            (say_who_has(OWN, own), own, Message::Has { address: own }),
        ] {
            assert_eq!(read(frame.bytes()), Some(Heard { mac: OWN, from, message }));
        }
        assert_eq!(ask_before_taking(OWN, own).bytes()[..6], [0x33, 0x33, 0xFF, 3, 0, 4]);
        for (from, length) in [(None, 62), (Some(own), 70)] {
            let frame = ask_for_routers(OWN, from);
            let packet = Ipv6Packet::of(frame.bytes()).unwrap();
            assert_eq!((frame.bytes().len(), packet.from, packet.to), (length, from.unwrap_or_default(), ALL_ROUTERS));
            assert_eq!(checksum(packet.from, packet.to, packet.message().unwrap()), 0);
        }
    }
}
