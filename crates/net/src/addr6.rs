//! Addresses of sixteen bytes (IPv6), and addresses of either kind.
//!
//! An address of four bytes can be written as one of sixteen, `::ffff:192.168.1.1`. It is the same
//! machine, so an [`IpAddress`] that is read is always the one of four bytes then. Whoever compares addresses
//! that may have come in another way asks for [`IpAddress::plain`] first: a rule about `192.168.1.1` would
//! otherwise say nothing about the same machine under its other name.

use core::fmt;

use crate::addr::Ipv4;

/// The numbers of two bytes that an address is written with.
const GROUPS: usize = 8;

/// An IPv6 address.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ipv6(pub [u8; 16]);

impl Ipv6 {
    /// The address that stands for "none".
    pub const UNSPECIFIED: Ipv6 = Ipv6([0; 16]);

    pub const fn from_groups(groups: [u16; GROUPS]) -> Self {
        let (mut bytes, mut index) = ([0; 16], 0);
        while index < GROUPS {
            [bytes[2 * index], bytes[2 * index + 1]] = groups[index].to_be_bytes();
            index += 1;
        }
        Ipv6(bytes)
    }

    pub const fn groups(self) -> [u16; GROUPS] {
        let (mut groups, mut index) = ([0; GROUPS], 0);
        while index < GROUPS {
            groups[index] = u16::from_be_bytes([self.0[2 * index], self.0[2 * index + 1]]);
            index += 1;
        }
        groups
    }

    /// Reads an address as people write it: up to eight numbers in hexadecimal digits with colons between, `::` once
    /// for as many zeros as are missing, and the last four bytes as an IPv4 address if somebody likes.
    pub fn parse(text: &str) -> Option<Ipv6> {
        let (front, back) = match text.split_once("::") {
            Some((front, back)) => (front, Some(back)),
            None => (text, None),
        };
        let (mut groups, mut behind) = ([0; GROUPS], [0; GROUPS]);
        let count = read_groups(front, &mut groups, back.is_none())?;
        let Some(back) = back else {
            return (count == GROUPS).then_some(Ipv6::from_groups(groups));
        };
        let more = read_groups(back, &mut behind, true)?;
        // The two colons stand for one zero at least.
        if count + more >= GROUPS {
            return None;
        }
        groups[GROUPS - more..].copy_from_slice(&behind[..more]);
        Some(Ipv6::from_groups(groups))
    }

    /// The address as one number, its first part in the highest place.
    pub const fn to_bits(self) -> u128 {
        u128::from_be_bytes(self.0)
    }

    /// An address of a group of machines.
    pub const fn is_multicast(self) -> bool {
        self.0[0] == 0xFF
    }

    pub const fn is_unspecified(self) -> bool {
        self.to_bits() == 0
    }

    /// An address that is good on one cable only: `fe80::/10`.
    pub const fn is_link_local(self) -> bool {
        self.0[0] == 0xFE && self.0[1] >> 6 == 0b10
    }

    /// One that somebody gives out in a network of his own, as those of RFC 1918 are among the short ones: `fc00::/7`.
    pub const fn is_unique_local(self) -> bool {
        self.0[0] >> 1 == 0xFC >> 1
    }

    /// The address of four bytes in the last four of this one.
    pub const fn last_four(self) -> Ipv4 {
        Ipv4([self.0[12], self.0[13], self.0[14], self.0[15]])
    }
}

/// Reads numbers with colons between into `groups` and says how many there are. If `is_last`, an IPv4 address
/// may stand at the end.
fn read_groups(text: &str, groups: &mut [u16; GROUPS], is_last: bool) -> Option<usize> {
    if text.is_empty() {
        return Some(0);
    }
    let mut count = 0;
    let mut parts = text.split(':').peekable();
    while let Some(part) = parts.next() {
        if is_last && parts.peek().is_none() && part.contains('.') {
            let [a, b, c, d] = Ipv4::parse(part)?.0;
            for group in [u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d])] {
                *groups.get_mut(count)? = group;
                count += 1;
            }
            break;
        }
        if part.is_empty() || part.len() > 4 || !part.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        *groups.get_mut(count)? = u16::from_str_radix(part, 16).ok()?;
        count += 1;
    }
    Some(count)
}

/// As RFC 5952 has it: small letters, no zeros in front, and `::` for the longest row of zeros there is, the
/// first one of several, if it is longer than one.
impl fmt::Display for Ipv6 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0[..12] == MAPPED {
            return write!(f, "::ffff:{}", self.last_four());
        }
        let groups = self.groups();
        let (mut longest, mut from) = (0..0, 0);
        // Behind the last number a row ends as well.
        for (index, group) in groups.iter().chain(&[1]).enumerate() {
            if *group != 0 {
                if index - from > longest.len().max(1) {
                    longest = from..index;
                }
                from = index + 1;
            }
        }
        for (index, group) in groups.iter().enumerate() {
            if longest.contains(&index) {
                if index == longest.start {
                    f.write_str("::")?;
                }
                continue;
            }
            let follows = index > 0 && index != longest.end;
            write!(f, "{}{group:x}", if follows { ":" } else { "" })?;
        }
        Ok(())
    }
}

/// What an address of four bytes has in front of it as one of sixteen.
const MAPPED: [u8; 12] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF];

/// An address of either kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IpAddress {
    V4(Ipv4),
    V6(Ipv6),
}

impl IpAddress {
    /// Reads an address of either kind. One of four bytes that is written as one of sixteen is one of four.
    pub fn parse(text: &str) -> Option<IpAddress> {
        Ipv4::parse(text).map(IpAddress::V4).or_else(|| Ipv6::parse(text).map(|address| IpAddress::V6(address).plain()))
    }

    /// The sixteen bytes of it, which one of four bytes has too.
    pub fn to_mapped(self) -> [u8; 16] {
        match self {
            IpAddress::V4(Ipv4(four)) => {
                let mut bytes = [0; 16];
                bytes[..12].copy_from_slice(&MAPPED);
                bytes[12..].copy_from_slice(&four);
                bytes
            }
            IpAddress::V6(Ipv6(bytes)) => bytes,
        }
    }

    /// The address with these sixteen bytes.
    pub fn from_mapped(bytes: [u8; 16]) -> IpAddress {
        let address = Ipv6(bytes);
        if bytes[..12] == MAPPED { IpAddress::V4(address.last_four()) } else { IpAddress::V6(address) }
    }

    /// The one form of this address: that of four bytes, if there is one.
    pub fn plain(self) -> IpAddress {
        Self::from_mapped(self.to_mapped())
    }

    /// Whether several machines hear what is sent there, whatever network this is.
    pub fn is_for_many(self) -> bool {
        match self.plain() {
            IpAddress::V4(address) => address.is_multicast() || address.is_broadcast(),
            IpAddress::V6(address) => address.is_multicast(),
        }
    }
}

impl From<Ipv4> for IpAddress {
    fn from(address: Ipv4) -> Self {
        IpAddress::V4(address)
    }
}

impl From<Ipv6> for IpAddress {
    fn from(address: Ipv6) -> Self {
        IpAddress::V6(address)
    }
}

impl fmt::Display for IpAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IpAddress::V4(address) => write!(f, "{address}"),
            IpAddress::V6(address) => write!(f, "{address}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::string::ToString;

    use super::*;

    /// The examples of RFC 4291 and RFC 5952, and what is none.
    #[test]
    fn addresses_are_read_and_written_as_people_write_them() {
        for (text, written) in [
            ("2001:db8:0:0:8:800:200c:417a", "2001:db8::8:800:200c:417a"),
            ("2001:DB8::1", "2001:db8::1"),
            ("ff01:0:0:0:0:0:0:101", "ff01::101"),
            ("0:0:0:0:0:0:0:1", "::1"),
            ("::", "::"),
            ("0:0:0:0:0:0:0:0", "::"),
            ("fe80::", "fe80::"),
            ("2001:0db8:0000:0000:0001:0000:0000:0001", "2001:db8::1:0:0:1"),
            ("2001:db8:0:1:1:1:1:1", "2001:db8:0:1:1:1:1:1"),
            ("2001:0:0:1:0:0:0:1", "2001:0:0:1::1"),
            ("1:2:3:4:5:6:7::", "1:2:3:4:5:6:7:0"),
            ("::2:3:4:5:6:7:8", "0:2:3:4:5:6:7:8"),
            ("::ffff:192.168.1.1", "::ffff:192.168.1.1"),
            ("::FFFF:c0a8:0101", "::ffff:192.168.1.1"),
            ("64:ff9b::203.0.113.7", "64:ff9b::cb00:7107"),
        ] {
            let address = Ipv6::parse(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(address.to_string(), written, "{text}");
            assert_eq!(Ipv6::parse(written), Some(address));
        }
        for wrong in [
            "", ":", ":::", "1", "1:2:3:4:5:6:7", "1:2:3:4:5:6:7:8:9", "1::2::3", "12345::", "g::", "::1 ", " ::1", "1:2:3:4:5:6:7:8::",
            "::1:2:3:4:5:6:7:8", ":1:2:3:4:5:6:7:8", "1:2:3:4:5:6:7:8:", "::1.2.3", "::1.2.3.4:5", "1.2.3.4::", "::1.2.3.256", "fe80::1%2",
            "[::1]", "::+1", "1:2:3:4:5:6:7:1.2.3.4", "::0x1",
        ] {
            assert_eq!(Ipv6::parse(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn an_address_of_four_bytes_has_one_form() {
        let four = IpAddress::V4(Ipv4::new(192, 168, 1, 1));
        for text in ["192.168.1.1", "::ffff:192.168.1.1", "::ffff:c0a8:101", "0:0:0:0:0:ffff:192.168.1.1"] {
            assert_eq!(IpAddress::parse(text), Some(four), "{text}");
        }
        assert_eq!(IpAddress::V6(Ipv6(four.to_mapped())).plain(), four);
        assert_eq!(IpAddress::from_mapped(four.to_mapped()), four);
        assert_eq!(four.to_string(), "192.168.1.1");
        // Without the two bytes in front it is another address.
        assert!(matches!(IpAddress::parse("::192.168.1.1"), Some(IpAddress::V6(_))));
        assert_eq!(IpAddress::parse("192.168.1"), None);
    }

    #[test]
    fn every_address_is_read_as_it_was_written() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        for _ in 0..50_000 {
            let groups = core::array::from_fn(|_| {
                state = state.wrapping_mul(0xD134_2543_DE82_EF95).wrapping_add(1);
                let value = state >> 40;
                if value & 0x30000 == 0 { value as u16 } else { 0 }
            });
            let address = Ipv6::from_groups(groups);
            assert_eq!(Ipv6::parse(&address.to_string()), Some(address), "{address}");
        }
    }

    #[test]
    fn some_addresses_are_for_many() {
        for (text, expected) in [
            ("224.0.0.1", true), ("239.255.255.250", true), ("255.255.255.255", true), ("::ffff:224.0.0.1", true), ("ff02::1", true),
            ("240.0.0.1", false), ("192.168.1.255", false), ("fe80::1", false), ("0.0.0.0", false),
        ] {
            assert_eq!(IpAddress::parse(text).unwrap().is_for_many(), expected, "{text}");
        }
    }
}
