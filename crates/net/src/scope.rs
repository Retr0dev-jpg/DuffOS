//! Where an address is: in the own network, or on the Internet.
//!
//! The firewall makes this difference. Whoever is allowed all of the Internet is not allowed the printer and the
//! router at home, and the other way round. [`Scope::Internet`] is what is known to be a public address;
//! **everything else is local**: the addresses that networks at home give out, those of the own network
//! whatever they look like, those for many machines at once, this computer itself, and what is given out to nobody.
//! So there is no address that a program reaches without a word about it, and about what looks odd the user is
//! asked as about a device at home.
//!
//! For somebody who comes in it is the other way round ([`scope_of_guest`]): at home is who is known to be there, and
//! everybody else comes from the Internet.

use alloc::format;
use alloc::string::String;

use crate::addr::{Ipv4, network_of};
use crate::addr6::{IpAddress, Ipv6};

/// Where an address is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Internet,
    Local,
}

/// A network that the computer is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subnet {
    /// The address that the computer has there.
    pub address: IpAddress,
    /// How many bits of it are those of the network.
    pub prefix: u8,
}

/// A network with fewer bits is none that somebody is in. A router can say so all the same, and "the own
/// network" would be half of the Internet.
const LEAST_PREFIX: u8 = 8;

/// Whether the first `prefix` bits of two numbers of `size` bits are the same.
const fn begins_alike(a: u128, b: u128, prefix: u8, size: u8) -> bool {
    prefix >= size && a == b || prefix < size && (a ^ b) >> (size - prefix) == 0
}

impl Subnet {
    /// Whether an address is in this network.
    pub fn has(&self, address: IpAddress) -> bool {
        if self.prefix < LEAST_PREFIX {
            return false;
        }
        match (self.address.plain(), address.plain()) {
            (IpAddress::V4(own), IpAddress::V4(other)) => {
                begins_alike(own.to_bits() as u128, other.to_bits() as u128, self.prefix, 32)
            }
            (IpAddress::V6(own), IpAddress::V6(other)) => begins_alike(own.to_bits(), other.to_bits(), self.prefix, 128),
            _ => false,
        }
    }

    /// The first address of this network, as people write it: `192.168.1.0/24`.
    pub fn shown(&self) -> String {
        match self.address.plain() {
            IpAddress::V4(address) => format!("{}/{}", network_of(address, self.prefix), self.prefix),
            IpAddress::V6(address) => {
                let mask = u128::MAX.checked_shl(128 - u32::from(self.prefix.min(128))).unwrap_or(0);
                format!("{}/{}", Ipv6((address.to_bits() & mask).to_be_bytes()), self.prefix)
            }
        }
    }

    /// Whether every machine of this network hears what is sent to this address.
    pub fn is_for_all(&self, address: IpAddress) -> bool {
        match address.plain() {
            IpAddress::V4(address) => {
                (1..=30).contains(&self.prefix) && self.has(address.into()) && address.to_bits().trailing_ones() >= 32 - u32::from(self.prefix)
            }
            IpAddress::V6(_) => false,
        }
    }
}

/// The networks of four bytes that are not on the Internet, by RFC 6890 and the ones after it, each with how many bits
/// it has. The three that are there for examples in books (`192.0.2.0` and its like) are nobody's, so they
/// are left with the public ones.
const LOCAL_V4: [(Ipv4, u8); 12] = [
    (Ipv4::new(0, 0, 0, 0), 8),
    (Ipv4::new(10, 0, 0, 0), 8),
    // Between a provider and its customers, and in private networks that span several places.
    (Ipv4::new(100, 64, 0, 0), 10),
    (Ipv4::new(127, 0, 0, 0), 8),
    (Ipv4::new(169, 254, 0, 0), 16),
    (Ipv4::new(172, 16, 0, 0), 12),
    (Ipv4::new(192, 0, 0, 0), 24),
    (Ipv4::new(192, 168, 0, 0), 16),
    (Ipv4::new(198, 18, 0, 0), 15),
    // Groups, and what was kept back for later. The address for everybody is the last one of those.
    (Ipv4::new(224, 0, 0, 0), 4),
    (Ipv4::new(240, 0, 0, 0), 4),
    (Ipv4::BROADCAST, 32),
];

fn is_in(address: Ipv4, networks: &[(Ipv4, u8)]) -> bool {
    networks.iter().any(|(network, prefix)| begins_alike(network.to_bits() as u128, address.to_bits() as u128, *prefix, 32))
}

fn is_public_v4(address: Ipv4) -> bool {
    !is_in(address, &LOCAL_V4)
}

/// All public addresses of sixteen bytes begin with the bits 001. In two kinds of them there is one of four bytes,
/// and a gateway hands on to that what is sent there: `2002:c0a8:101::` is `192.168.1.1` by another
/// name, and so is `64:ff9b::c0a8:101`.
fn is_public_v6(address: Ipv6) -> bool {
    let groups = address.groups();
    let four = |high: u16, low: u16| Ipv4::from_bits(u32::from(high) << 16 | u32::from(low));
    match groups {
        [0x64, 0xff9b, 0, 0, 0, 0, high, low] => is_public_v4(four(high, low)),
        [0x2002, high, low, ..] => is_public_v4(four(high, low)),
        _ => groups[0] >> 13 == 0b001,
    }
}

/// Where an address is for a computer that is in these networks.
pub fn scope_of(address: IpAddress, own: &[Subnet]) -> Scope {
    let is_public = match address.plain() {
        IpAddress::V4(address) => is_public_v4(address),
        IpAddress::V6(address) => is_public_v6(address),
    };
    if is_public && !own.iter().any(|subnet| subnet.has(address)) { Scope::Internet } else { Scope::Local }
}

/// The networks that people have at home and at work, of which nothing comes over the Internet: those of RFC 1918, and
/// what computers call themselves where nobody gives out addresses.
const HOMES_V4: [(Ipv4, u8); 4] =
    [(Ipv4::new(10, 0, 0, 0), 8), (Ipv4::new(169, 254, 0, 0), 16), (Ipv4::new(172, 16, 0, 0), 12), (Ipv4::new(192, 168, 0, 0), 16)];

/// Where somebody is who wants to come in. The other customers of a provider can have an address of `100.64.0.0/10`:
/// that is no public one, and they are not at home all the same.
pub fn scope_of_guest(address: IpAddress, own: &[Subnet]) -> Scope {
    let is_of_a_home = match address.plain() {
        IpAddress::V4(address) => is_in(address, &HOMES_V4),
        IpAddress::V6(address) => address.is_unique_local() || address.is_link_local(),
    };
    if is_of_a_home || own.iter().any(|subnet| subnet.has(address)) { Scope::Local } else { Scope::Internet }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> IpAddress {
        IpAddress::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    fn subnet(text: &str, prefix: u8) -> Subnet {
        Subnet { address: at(text), prefix }
    }

    #[test]
    fn a_guest_is_at_home_if_that_is_known() {
        let own = [subnet("192.168.1.10", 24), subnet("203.0.113.130", 25), subnet("2001:db8:77::5", 64)];
        for (text, expected) in [
            ("192.168.1.1", Scope::Local),
            ("192.168.77.1", Scope::Local),
            ("10.255.0.1", Scope::Local),
            ("172.31.255.255", Scope::Local),
            ("172.32.0.0", Scope::Internet),
            ("169.254.7.7", Scope::Local),
            ("::ffff:192.168.1.1", Scope::Local),
            // Of the own network, whatever they look like.
            ("203.0.113.200", Scope::Local),
            ("2001:db8:77::1", Scope::Local),
            ("fe80::1", Scope::Local),
            ("febf::1", Scope::Local),
            ("fd00::1", Scope::Local),
            ("fec0::1", Scope::Internet),
            ("203.0.113.7", Scope::Internet),
            ("8.8.8.8", Scope::Internet),
            ("::ffff:8.8.8.8", Scope::Internet),
            ("2606:4700::1111", Scope::Internet),
            // Neither public nor at home: somebody else's customer, a test of a provider, a home by another name.
            ("100.64.0.1", Scope::Internet),
            ("100.127.255.255", Scope::Internet),
            ("198.18.0.1", Scope::Internet),
            ("192.0.0.8", Scope::Internet),
            ("0.1.2.3", Scope::Internet),
            ("240.0.0.1", Scope::Internet),
            ("2002:c0a8:101::1", Scope::Internet),
            ("64:ff9b::192.168.1.1", Scope::Internet),
        ] {
            assert_eq!(scope_of_guest(at(text), &own), expected, "{text}");
        }
        // Whose provider has put the computer itself there has the others of that network beside it.
        assert_eq!(scope_of_guest(at("100.64.3.9"), &[subnet("100.64.3.7", 24)]), Scope::Local);
        assert_eq!(scope_of_guest(at("100.64.4.9"), &[subnet("100.64.3.7", 24)]), Scope::Internet);
    }

    #[test]
    fn what_is_not_known_to_be_public_is_local() {
        let own = [subnet("192.168.1.10", 24), subnet("203.0.113.130", 25), subnet("2001:db8:77::5", 64)];
        for (text, expected) in [
            ("8.8.8.8", Scope::Internet),
            ("203.0.113.7", Scope::Internet),
            ("198.51.100.1", Scope::Internet),
            ("100.63.255.255", Scope::Internet),
            ("100.128.0.0", Scope::Internet),
            ("172.15.255.255", Scope::Internet),
            ("172.32.0.0", Scope::Internet),
            ("223.255.255.255", Scope::Internet),
            // Public by itself, and the own network here.
            ("203.0.113.200", Scope::Local),
            ("192.168.1.1", Scope::Local),
            ("192.168.77.1", Scope::Local),
            ("10.255.0.1", Scope::Local),
            ("172.31.255.255", Scope::Local),
            ("100.64.0.1", Scope::Local),
            ("169.254.169.254", Scope::Local),
            ("127.0.0.1", Scope::Local),
            ("0.0.0.0", Scope::Local),
            ("0.1.2.3", Scope::Local),
            ("192.0.0.8", Scope::Local),
            ("198.19.0.1", Scope::Local),
            ("224.0.0.251", Scope::Local),
            ("239.255.255.250", Scope::Local),
            ("240.0.0.1", Scope::Local),
            ("255.255.255.255", Scope::Local),
            ("::ffff:192.168.1.1", Scope::Local),
            ("::ffff:8.8.8.8", Scope::Internet),
            ("2606:4700::1111", Scope::Internet),
            ("2001:db8:78::1", Scope::Internet),
            ("2001:db8:77::1", Scope::Local),
            ("::1", Scope::Local),
            ("::", Scope::Local),
            ("fe80::1", Scope::Local),
            ("fd00::1", Scope::Local),
            ("fec0::1", Scope::Local),
            ("ff02::1", Scope::Local),
            ("ff0e::1", Scope::Local),
            // The router at home under names that a gateway takes for it.
            ("64:ff9b::192.168.1.1", Scope::Local),
            ("64:ff9b::8.8.8.8", Scope::Internet),
            ("64:ff9b:1::8.8.8.8", Scope::Local),
            ("2002:c0a8:101::1", Scope::Local),
            ("2002:808:808::1", Scope::Internet),
            ("::192.168.1.1", Scope::Local),
            ("::8.8.8.8", Scope::Local),
            ("4000::1", Scope::Local),
        ] {
            assert_eq!(scope_of(at(text), &own), expected, "{text}");
        }
        // Without an address of its own the computer knows of no neighbours but the usual ones.
        assert_eq!(scope_of(at("203.0.113.200"), &[]), Scope::Internet);
    }

    #[test]
    fn no_router_makes_the_internet_its_own() {
        for prefix in 0..8 {
            assert_eq!(scope_of(at("8.8.8.8"), &[subnet("9.0.0.1", prefix)]), Scope::Internet, "{prefix}");
            assert_eq!(scope_of(at("2606:4700::1"), &[subnet("2606:4700::2", prefix)]), Scope::Internet, "{prefix}");
        }
        assert_eq!(scope_of(at("9.255.0.1"), &[subnet("9.0.0.1", 8)]), Scope::Local);
    }

    #[test]
    fn a_network_ends_where_it_says() {
        for (own, prefix, inside, outside) in [
            ("192.168.1.10", 24, "192.168.1.255", "192.168.2.0"),
            ("10.0.2.15", 32, "10.0.2.15", "10.0.2.14"),
            ("10.0.2.15", 31, "10.0.2.14", "10.0.2.13"),
            ("10.0.2.15", 255, "10.0.2.15", "10.0.2.14"),
            ("2001:db8::1", 64, "2001:db8::ffff", "2001:db8:0:1::"),
            ("2001:db8::1", 128, "2001:db8::1", "2001:db8::"),
        ] {
            let subnet = subnet(own, prefix);
            assert!(subnet.has(at(inside)), "{inside} in {own}/{prefix}");
            assert!(!subnet.has(at(outside)), "{outside} in {own}/{prefix}");
        }
        assert!(!subnet("192.168.1.10", 24).has(at("2001:db8::1")));
    }

    #[test]
    fn a_network_is_written_with_its_first_address() {
        for (own, prefix, expected) in [
            ("192.168.1.10", 24, "192.168.1.0/24"),
            ("2001:db8:77:0:91a2:33ff:fe01:2", 64, "2001:db8:77::/64"),
            ("2001:db8:77::5", 128, "2001:db8:77::5/128"),
            ("2001:db8:77::5", 0, "::/0"),
        ] {
            assert_eq!(subnet(own, prefix).shown(), expected);
        }
    }

    #[test]
    fn the_last_address_of_a_network_is_for_all_of_it() {
        let own = subnet("192.168.1.10", 24);
        for (text, expected) in [("192.168.1.255", true), ("192.168.1.254", false), ("192.168.2.255", false), ("2001:db8::ffff", false)] {
            assert_eq!(own.is_for_all(at(text)), expected, "{text}");
        }
        assert!(subnet("10.1.2.3", 8).is_for_all(at("10.255.255.255")));
        // Between two machines alone both addresses are theirs.
        assert!(!subnet("10.1.2.2", 31).is_for_all(at("10.1.2.3")));
        assert!(!subnet("10.1.2.3", 32).is_for_all(at("10.1.2.3")));
    }
}
