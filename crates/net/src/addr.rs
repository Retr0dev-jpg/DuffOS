//! Addresses: of a machine on the network (IPv4), of an adapter (MAC), and
//! the names a machine can have.

use alloc::format;
use alloc::string::String;
use core::fmt;

use duffos_lang::{Say, Speaker, say};

/// An IPv4 address.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ipv4(pub [u8; 4]);

impl Ipv4 {
    /// The address that stands for "none".
    pub const UNSPECIFIED: Ipv4 = Ipv4([0; 4]);
    /// The address that everybody on the cable hears.
    pub const BROADCAST: Ipv4 = Ipv4([255; 4]);

    pub const fn new(a: u8, b: u8, c: u8, d: u8) -> Self {
        Ipv4([a, b, c, d])
    }

    /// Reads an address as people write it: four numbers from 0 to 255
    /// with dots between. A number with a zero in front (`010`) is not
    /// taken: some systems read it as eight, some as ten.
    pub fn parse(text: &str) -> Option<Ipv4> {
        let mut bytes = [0u8; 4];
        let mut parts = text.split('.');
        for byte in &mut bytes {
            let part = parts.next()?;
            let plain = !part.is_empty() && part.len() <= 3 && part.bytes().all(|digit| digit.is_ascii_digit());
            if !plain || (part.len() > 1 && part.starts_with('0')) {
                return None;
            }
            *byte = part.parse().ok()?;
        }
        parts.next().is_none().then_some(Ipv4(bytes))
    }

    /// The address as one number, its first part in the highest byte.
    pub const fn to_bits(self) -> u32 {
        u32::from_be_bytes(self.0)
    }

    pub const fn from_bits(bits: u32) -> Self {
        Ipv4(bits.to_be_bytes())
    }

    pub const fn is_unspecified(self) -> bool {
        self.to_bits() == 0
    }

    pub const fn is_broadcast(self) -> bool {
        self.to_bits() == u32::MAX
    }

    /// An address of a group of machines.
    pub const fn is_multicast(self) -> bool {
        self.0[0] >= 224 && self.0[0] <= 239
    }

    /// An address a machine has for talking to itself.
    pub const fn is_loopback(self) -> bool {
        self.0[0] == 127
    }

    /// Whether one machine can have this address: not "none", not one that
    /// many hear, not the machine's own inner one, not of the ranges that
    /// are kept back.
    pub const fn is_host(self) -> bool {
        self.0[0] != 0 && self.0[0] < 224 && !self.is_loopback()
    }
}

impl fmt::Display for Ipv4 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d] = self.0;
        write!(f, "{a}.{b}.{c}.{d}")
    }
}

/// The mask that leaves the first `prefix` bits of an address standing.
/// More than 32 counts as 32.
pub const fn mask_of(prefix: u8) -> Ipv4 {
    match prefix {
        0 => Ipv4::UNSPECIFIED,
        1..=31 => Ipv4::from_bits(u32::MAX << (32 - prefix as u32)),
        _ => Ipv4::BROADCAST,
    }
}

/// How many bits a mask leaves standing; `None` for a mask with holes
/// (`255.0.255.0`), which is none.
pub const fn prefix_of(mask: Ipv4) -> Option<u8> {
    let bits = mask.to_bits();
    let ones = bits.leading_ones();
    if bits.count_ones() == ones { Some(ones as u8) } else { None }
}

/// The address of the network an address is in.
pub const fn network_of(address: Ipv4, prefix: u8) -> Ipv4 {
    Ipv4::from_bits(address.to_bits() & mask_of(prefix).to_bits())
}

/// The address that every machine of that network hears.
pub const fn broadcast_of(address: Ipv4, prefix: u8) -> Ipv4 {
    Ipv4::from_bits(address.to_bits() | !mask_of(prefix).to_bits())
}

/// Whether two addresses are in the same network of this size.
pub const fn same_network(a: Ipv4, b: Ipv4, prefix: u8) -> bool {
    network_of(a, prefix).to_bits() == network_of(b, prefix).to_bits()
}

/// The address of a network adapter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mac(pub [u8; 6]);

impl Mac {
    /// The address that every adapter on the cable hears.
    pub const BROADCAST: Mac = Mac([0xFF; 6]);

    /// Whether this can be the address of one adapter: not all zeros, and
    /// not an address of a group.
    pub const fn is_unicast(self) -> bool {
        let [a, b, c, d, e, f] = self.0;
        a & 1 == 0 && (a | b | c | d | e | f) != 0
    }
}

impl fmt::Display for Mac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{g:02x}")
    }
}

/// What holds when no name was given to the computer.
pub const DEFAULT_COMPUTER_NAME: &str = "duffos";
/// The longest name a computer can have.
pub const MAX_COMPUTER_NAME: usize = 63;

/// Whether a text can be the name of a computer: letters, digits and `-`,
/// neither first nor last a `-`, 63 at most.
pub fn computer_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_COMPUTER_NAME
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

/// A name for the computer of somebody who is called `person`: "anna-duffos" for Anna.
/// Accents go, and so does what no name of a computer can have. `None` if nothing is left.
pub fn computer_name_of(person: &str) -> Option<String> {
    const BEHIND: &str = "-duffos";
    let mut name = String::new();
    for letter in person.chars().flat_map(char::to_lowercase) {
        if letter.is_ascii_alphanumeric() {
            name.push(letter);
        } else if letter.is_whitespace() || matches!(letter, '-' | '_' | '.') {
            // One between two words, and none before the first.
            if !name.is_empty() && !name.ends_with('-') {
                name.push('-');
            }
        } else {
            name.push_str(without_accent(letter));
        }
    }
    name.truncate(MAX_COMPUTER_NAME - BEHIND.len());
    let name = name.trim_end_matches('-');
    (!name.is_empty()).then(|| format!("{name}{BEHIND}"))
}

/// The plain letters for one with something above, below or through it, as the languages of
/// Europe write them in names; nothing for any other character.
fn without_accent(letter: char) -> &'static str {
    match letter {
        'à'..='å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ð' | 'ď' | 'đ' => "d",
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'þ' => "th",
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => "",
    }
}

/// The longest name the name service is asked for.
pub const MAX_NAME: usize = 253;

/// Whether a text can be the name of a machine on the network
/// (`files.example.org`): parts of letters, digits, `-` and `_` with dots
/// between, each of 63 at most, 253 in all. A dot at the end is allowed.
pub fn name_ok(name: &str) -> bool {
    let name = name.strip_suffix('.').unwrap_or(name);
    !name.is_empty()
        && name.len() <= MAX_NAME
        && name.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        })
}

/// An address that was set by hand, with what goes with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manual {
    pub address: Ipv4,
    /// The mask, as the number of bits it leaves standing.
    pub prefix: u8,
    pub gateway: Option<Ipv4>,
    pub dns: Option<Ipv4>,
}

/// Why an address that was set by hand cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManualError {
    /// The address is none that one machine can have.
    Address,
    /// The mask has holes, or leaves no room for a machine.
    Mask,
    /// The address is the one of the whole network, or the one all hear.
    NotAMachine,
    /// The gateway is none that one machine can have.
    Gateway,
    /// The gateway is not in the network of the address.
    GatewayOutside,
    /// The gateway is the address itself.
    GatewayIsSelf,
    /// The name server is none that one machine can have.
    Dns,
}

impl Say for ManualError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            ManualError::Address => say!(to, "the address is not one a computer can have"),
            ManualError::Mask => say!(to, "the mask is not one (255.255.255.0 is)"),
            ManualError::NotAMachine => {
                say!(to, "with this mask the address stands for the whole network, not for one computer")
            }
            ManualError::Gateway => say!(to, "the gateway is not an address a computer can have"),
            ManualError::GatewayOutside => say!(to, "the gateway is not in the network of the address"),
            ManualError::GatewayIsSelf => say!(to, "the gateway is the address of this computer itself"),
            ManualError::Dns => say!(to, "the DNS server is not an address a computer can have"),
        }
    }
}

impl fmt::Display for ManualError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl Manual {
    /// Puts an address, a mask, a gateway and a name server together, if
    /// they make sense together.
    pub fn check(address: Ipv4, mask: Ipv4, gateway: Option<Ipv4>, dns: Option<Ipv4>) -> Result<Manual, ManualError> {
        if !address.is_host() {
            return Err(ManualError::Address);
        }
        let prefix = match prefix_of(mask) {
            Some(prefix @ 1..=30) => prefix,
            _ => return Err(ManualError::Mask),
        };
        if address == network_of(address, prefix) || address == broadcast_of(address, prefix) {
            return Err(ManualError::NotAMachine);
        }
        if let Some(gateway) = gateway {
            if !gateway.is_host() {
                return Err(ManualError::Gateway);
            }
            if gateway == address {
                return Err(ManualError::GatewayIsSelf);
            }
            if !same_network(address, gateway, prefix) {
                return Err(ManualError::GatewayOutside);
            }
        }
        if dns.is_some_and(|dns| !dns.is_host()) {
            return Err(ManualError::Dns);
        }
        Ok(Manual {
            address,
            prefix,
            gateway,
            dns,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_as_people_write_them() {
        assert_eq!(Ipv4::parse("10.0.2.15"), Some(Ipv4::new(10, 0, 2, 15)));
        assert_eq!(Ipv4::parse("0.0.0.0"), Some(Ipv4::UNSPECIFIED));
        assert_eq!(Ipv4::parse("255.255.255.255"), Some(Ipv4::BROADCAST));
        for wrong in [
            "", "10", "10.0.2", "10.0.2.15.1", "10.0.2.256", "10.0.2.", ".10.0.2", "10..2.15", "10.0.2.x", " 10.0.2.15",
            "10.0.2.15 ", "+1.0.2.15", "010.0.2.15", "10.0.2.0015", "1e1.0.0.1", "10,0,2,15",
        ] {
            assert_eq!(Ipv4::parse(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn an_address_is_written_as_it_was_read() {
        for text in ["10.0.2.15", "192.168.1.1", "0.0.0.0", "255.255.255.255", "1.2.3.4"] {
            assert_eq!(Ipv4::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(Ipv4::from_bits(0x0A00_020F), Ipv4::new(10, 0, 2, 15));
        assert_eq!(Ipv4::new(10, 0, 2, 15).to_bits(), 0x0A00_020F);
    }

    #[test]
    fn kinds_of_addresses() {
        assert!(Ipv4::new(10, 0, 2, 15).is_host());
        assert!(Ipv4::new(223, 255, 255, 1).is_host());
        assert!(!Ipv4::UNSPECIFIED.is_host());
        assert!(!Ipv4::new(0, 1, 2, 3).is_host());
        assert!(!Ipv4::new(127, 0, 0, 1).is_host());
        assert!(!Ipv4::new(224, 0, 0, 1).is_host());
        assert!(!Ipv4::new(240, 0, 0, 1).is_host());
        assert!(!Ipv4::BROADCAST.is_host());
        assert!(Ipv4::new(239, 1, 1, 1).is_multicast());
        assert!(!Ipv4::new(240, 1, 1, 1).is_multicast());
    }

    #[test]
    fn masks_and_the_bits_they_leave() {
        assert_eq!(mask_of(0), Ipv4::UNSPECIFIED);
        assert_eq!(mask_of(8), Ipv4::new(255, 0, 0, 0));
        assert_eq!(mask_of(24), Ipv4::new(255, 255, 255, 0));
        assert_eq!(mask_of(25), Ipv4::new(255, 255, 255, 128));
        assert_eq!(mask_of(32), Ipv4::BROADCAST);
        assert_eq!(mask_of(40), Ipv4::BROADCAST);
        for prefix in 0..=32 {
            assert_eq!(prefix_of(mask_of(prefix)), Some(prefix));
        }
        assert_eq!(prefix_of(Ipv4::new(255, 0, 255, 0)), None);
        assert_eq!(prefix_of(Ipv4::new(0, 255, 255, 255)), None);
        assert_eq!(prefix_of(Ipv4::new(255, 255, 255, 1)), None);
    }

    #[test]
    fn networks() {
        let address = Ipv4::new(192, 168, 1, 50);
        assert_eq!(network_of(address, 24), Ipv4::new(192, 168, 1, 0));
        assert_eq!(broadcast_of(address, 24), Ipv4::new(192, 168, 1, 255));
        assert_eq!(network_of(address, 16), Ipv4::new(192, 168, 0, 0));
        assert!(same_network(address, Ipv4::new(192, 168, 1, 1), 24));
        assert!(!same_network(address, Ipv4::new(192, 168, 2, 1), 24));
        assert!(same_network(address, Ipv4::new(192, 168, 2, 1), 16));
        assert!(same_network(address, Ipv4::new(8, 8, 8, 8), 0));
    }

    #[test]
    fn the_address_of_an_adapter() {
        let mac = Mac([0x52, 0x54, 0x00, 0x12, 0x34, 0x56]);
        assert_eq!(mac.to_string(), "52:54:00:12:34:56");
        assert!(mac.is_unicast());
        assert!(!Mac::BROADCAST.is_unicast());
        assert!(!Mac([0; 6]).is_unicast());
        assert!(!Mac([0x01, 0, 0x5E, 0, 0, 1]).is_unicast());
        assert_eq!(Mac([0xAB, 0xCD, 0xEF, 0x01, 0x02, 0x03]).to_string(), "ab:cd:ef:01:02:03");
    }

    #[test]
    fn names_of_computers() {
        for good in ["duffos", "PC-7", "a", "x1", &"a".repeat(63)] {
            assert!(computer_name_ok(good), "{good:?}");
        }
        for bad in ["", "-pc", "pc-", "my pc", "pc.home", "pc_1", "caff\u{e9}", &"a".repeat(64)] {
            assert!(!computer_name_ok(bad), "{bad:?}");
        }
        assert!(computer_name_ok(DEFAULT_COMPUTER_NAME));
    }

    #[test]
    fn a_computer_is_called_after_its_user() {
        for (person, computer) in [
            ("Anna", "anna-duffos"),
            ("Anna Maria", "anna-maria-duffos"),
            ("  Eve -- 2nd ", "eve-2nd-duffos"),
            ("Zoë", "zoe-duffos"),
            ("Łukasz Groß", "lukasz-gross-duffos"),
            ("Nicolò D'Àngelo", "nicolo-dangelo-duffos"),
            ("B.J.", "b-j-duffos"),
            ("İnci", "inci-duffos"),
        ] {
            assert_eq!(computer_name_of(person).as_deref(), Some(computer), "{person}");
        }
        for nobody in ["", "  ", "---", "\u{6f22}\u{5b57}", "!?"] {
            assert_eq!(computer_name_of(nobody), None, "{nobody}");
        }
        for length in 1..100 {
            for person in ["x".repeat(length), "x ".repeat(length), "ß".repeat(length)] {
                assert!(computer_name_of(&person).is_some_and(|name| computer_name_ok(&name)), "{person}");
            }
        }
    }

    #[test]
    fn names_on_the_network() {
        for good in ["localhost", "files.lab", "pool.ntp.org", "a-b.c_d.e", "example.org.", "xn--caf-dma.example"] {
            assert!(name_ok(good), "{good:?}");
        }
        let long_part = "a".repeat(64);
        let long_name = ["abcdefgh"; 32].join(".");
        for bad in ["", ".", "a..b", ".a", "a b", "caf\u{e9}.example", "a/b", long_part.as_str(), long_name.as_str()] {
            assert!(!name_ok(bad), "{bad:?}");
        }
    }

    #[test]
    fn an_address_by_hand_has_to_make_sense() {
        let address = Ipv4::new(192, 168, 1, 50);
        let mask = mask_of(24);
        let gateway = Some(Ipv4::new(192, 168, 1, 1));
        let dns = Some(Ipv4::new(8, 8, 8, 8));
        assert_eq!(
            Manual::check(address, mask, gateway, dns),
            Ok(Manual {
                address,
                prefix: 24,
                gateway,
                dns
            })
        );
        // Neither a gateway nor a name server is needed.
        assert!(Manual::check(address, mask, None, None).is_ok());
        assert_eq!(Manual::check(Ipv4::UNSPECIFIED, mask, None, None), Err(ManualError::Address));
        assert_eq!(Manual::check(Ipv4::new(224, 0, 0, 5), mask, None, None), Err(ManualError::Address));
        assert_eq!(Manual::check(address, Ipv4::new(255, 0, 255, 0), None, None), Err(ManualError::Mask));
        assert_eq!(Manual::check(address, Ipv4::UNSPECIFIED, None, None), Err(ManualError::Mask));
        assert_eq!(Manual::check(address, Ipv4::BROADCAST, None, None), Err(ManualError::Mask));
        assert_eq!(Manual::check(Ipv4::new(192, 168, 1, 0), mask, None, None), Err(ManualError::NotAMachine));
        assert_eq!(Manual::check(Ipv4::new(192, 168, 1, 255), mask, None, None), Err(ManualError::NotAMachine));
        assert_eq!(Manual::check(address, mask, Some(Ipv4::UNSPECIFIED), None), Err(ManualError::Gateway));
        assert_eq!(Manual::check(address, mask, Some(address), None), Err(ManualError::GatewayIsSelf));
        assert_eq!(
            Manual::check(address, mask, Some(Ipv4::new(192, 168, 2, 1)), None),
            Err(ManualError::GatewayOutside)
        );
        assert_eq!(Manual::check(address, mask, gateway, Some(Ipv4::BROADCAST)), Err(ManualError::Dns));
        // Every reason has its own words.
        let all = [
            ManualError::Address,
            ManualError::Mask,
            ManualError::NotAMachine,
            ManualError::Gateway,
            ManualError::GatewayOutside,
            ManualError::GatewayIsSelf,
            ManualError::Dns,
        ];
        for (index, one) in all.iter().enumerate() {
            for other in &all[index + 1..] {
                assert_ne!(one.to_string(), other.to_string());
            }
        }
    }
}
