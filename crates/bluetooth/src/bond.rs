//! What is remembered of a device that was paired.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::{self, Write};

use zeroize::Zeroizing;

use crate::address::Address;
use crate::class::Class;
use crate::name;
use crate::sdp::{MAX_DESCRIPTOR_BYTES, Record};

/// The key that a device and this computer have in common. The two adapters have
/// made it when they were paired, and each keeps it. Whoever has it is taken for
/// the device, and can read what it sends.
///
/// It has a place of its own on the heap: where a key is moved to, only its address
/// goes, so it is not left behind on a stack. When it is dropped, it is written over.
#[derive(PartialEq, Eq)]
pub struct LinkKey(Box<Zeroizing<[u8; 16]>>);

impl LinkKey {
    pub(crate) fn copy_of(bytes: &[u8; 16]) -> Self {
        let mut key = Self(Box::new(Zeroizing::new([0; 16])));
        key.0.copy_from_slice(bytes);
        key
    }

    pub(crate) fn bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl Clone for LinkKey {
    fn clone(&self) -> Self {
        Self::copy_of(self.bytes())
    }
}

/// Says nothing about the key, so that no log shows one.
impl fmt::Debug for LinkKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LinkKey(..)")
    }
}

/// How a key came about, and with that how far it can be trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    /// From a number that was typed on the device, or a fixed one, as devices do
    /// it that are older than Bluetooth 2.1. Whoever has listened while they were
    /// paired can find the key by trying all numbers.
    Code,
    /// Without anybody having compared or typed a number. Who listened knows
    /// nothing, but somebody could have stood between the two ends.
    Unconfirmed,
    /// A number was compared, or typed on the device.
    Confirmed,
}

/// The numbers an adapter has for kinds of keys.
mod kind {
    pub const COMBINATION: u8 = 0;
    pub const UNCONFIRMED: u8 = 4;
    pub const CONFIRMED: u8 = 5;
    /// The same two, made with a longer curve.
    pub const UNCONFIRMED_P256: u8 = 7;
    pub const CONFIRMED_P256: u8 = 8;
}

impl KeyKind {
    /// From the number an adapter gives. `None` for keys that are not used: those
    /// that a device has in common with everybody (1 and 2), and those made for
    /// looking for faults, whose secret stands in the specification (3).
    pub(crate) fn from_number(number: u8) -> Option<Self> {
        Some(match number {
            kind::COMBINATION => Self::Code,
            kind::UNCONFIRMED | kind::UNCONFIRMED_P256 => Self::Unconfirmed,
            kind::CONFIRMED | kind::CONFIRMED_P256 => Self::Confirmed,
            _ => return None,
        })
    }

    fn word(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Unconfirmed => "unconfirmed",
            Self::Confirmed => "confirmed",
        }
    }
}

/// A device that was paired: its key, and what is needed to use it again
/// without asking it anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bond {
    pub address: Address,
    pub name: Option<String>,
    pub class: Class,
    pub key: LinkKey,
    pub kind: KeyKind,
    pub record: Record,
}

/// How many bytes of a descriptor stand in one line.
const BYTES_IN_A_LINE: usize = 100;

impl Bond {
    /// As lines of text, to be kept as a list in the registry: 50 lines at most,
    /// of up to 256 bytes each. The key is in one of them, so the list is a
    /// secret.
    pub fn to_lines(&self) -> Vec<String> {
        let Record {
            descriptor,
            has_boot_protocol,
            calls_back,
            has_virtual_cable,
            lost_after,
        } = &self.record;
        let mut lines = Vec::from([
            format!("address {}", self.address),
            format!("class {:06x}", self.class.0 & 0xFF_FFFF),
            line(&["key", self.kind.word()], self.key.bytes()),
        ]);
        lines.extend(self.name.iter().map(|name| format!("name {name}")));
        let flags = [(has_boot_protocol, "boot-protocol"), (calls_back, "calls-back"), (has_virtual_cable, "virtual-cable")];
        lines.extend(flags.iter().filter(|(is_set, _)| **is_set).map(|(_, flag)| flag.to_string()));
        lines.extend(lost_after.iter().map(|slots| format!("lost-after {slots}")));
        lines.extend(descriptor.chunks(BYTES_IN_A_LINE).map(|bytes| line(&["reports"], bytes)));
        lines
    }

    /// Reads what [`Bond::to_lines`] has written. `None` if something in it is
    /// damaged. A line that begins with a word nobody knows is passed over: a
    /// later version may have written it.
    pub fn from_lines<'a>(lines: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        let (mut address, mut key, mut name, mut class) = (None, None, None, Class::default());
        let mut record = Record::default();
        for line in lines {
            let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
            match word {
                "address" => address = Some(Address::parse(rest)?),
                "class" => class = Class(u32::from_str_radix(rest, 16).ok()?),
                "key" => {
                    let (kind, bytes) = rest.split_once(' ')?;
                    let all = [KeyKind::Code, KeyKind::Unconfirmed, KeyKind::Confirmed];
                    let kind = all.into_iter().find(|known| known.word() == kind)?;
                    let bytes = Zeroizing::new(from_hex(bytes)?);
                    key = Some((kind, LinkKey::copy_of(bytes.as_slice().try_into().ok()?)));
                }
                "name" => name = name::clean(rest.as_bytes()),
                "boot-protocol" => record.has_boot_protocol = true,
                "calls-back" => record.calls_back = true,
                "virtual-cable" => record.has_virtual_cable = true,
                "lost-after" => record.lost_after = Some(rest.parse().ok()?),
                "reports" => record.descriptor.extend(from_hex(rest)?),
                _ => {}
            }
        }
        let (kind, key) = key?;
        (record.descriptor.len() <= MAX_DESCRIPTOR_BYTES).then_some(Self {
            address: address?,
            name,
            class,
            key,
            kind,
            record,
        })
    }
}

/// Words and behind them bytes in hexadecimal. There is room for all of it from the beginning:
/// a text that grows is moved, and what was in it before stays where it was.
fn line(words: &[&str], bytes: &[u8]) -> String {
    let length: usize = words.iter().map(|word| word.len() + 1).sum();
    let mut line = String::with_capacity(length + 2 * bytes.len());
    for word in words {
        line.push_str(word);
        line.push(' ');
    }
    for byte in bytes {
        // To write into a text does not fail.
        let _ = write!(line, "{byte:02x}");
    }
    line
}

pub(crate) fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digit = |byte: u8| char::from(byte).to_digit(16);
    let (pairs, rest) = text.as_bytes().as_chunks();
    // With room for all of it, as in `line`.
    let mut bytes = Vec::with_capacity(pairs.len());
    for &[high, low] in pairs {
        bytes.push((digit(high)? << 4 | digit(low)?) as u8);
    }
    rest.is_empty().then_some(bytes)
}
