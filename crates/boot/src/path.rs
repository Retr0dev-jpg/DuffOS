//! Device paths: how the firmware says where something is.
//!
//! A path is a row of nodes. Each has a type and a subtype of one byte, its
//! length in two, and then what it says: a device on the PCI bus, a port, a
//! partition, a file. The last node of a path is one that says "end".

use alloc::string::String;
use alloc::vec::Vec;

/// The types of nodes that are read or written here, each with its subtype.
pub mod kind {
    pub const PCI: (u8, u8) = (1, 1);
    pub const USB: (u8, u8) = (3, 5);
    pub const SATA: (u8, u8) = (3, 18);
    pub const NVME: (u8, u8) = (3, 23);
    pub const HARD_DRIVE: (u8, u8) = (4, 1);
    pub const CD: (u8, u8) = (4, 2);
    pub const FILE: (u8, u8) = (4, 4);
    pub const END: (u8, u8) = (0x7F, 0xFF);
    /// The type of all nodes that say "end": of the path, or of one of several
    /// that follow one another.
    pub const ENDS: u8 = 0x7F;
}

/// Bytes in front of what a node says.
const HEADER_BYTES: usize = 4;

/// One node of a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Node<'a> {
    pub kind: (u8, u8),
    /// What it says, without the four bytes in front.
    pub data: &'a [u8],
}

impl Node<'_> {
    /// `N` bytes of what the node says. `None` if it is too short for that.
    pub fn bytes<const N: usize>(&self, at: usize) -> Option<[u8; N]> {
        self.data.get(at..at.checked_add(N)?)?.try_into().ok()
    }

    pub fn u16(&self, at: usize) -> Option<u16> {
        self.bytes(at).map(u16::from_le_bytes)
    }

    pub fn u32(&self, at: usize) -> Option<u32> {
        self.bytes(at).map(u32::from_le_bytes)
    }

    pub fn u64(&self, at: usize) -> Option<u64> {
        self.bytes(at).map(u64::from_le_bytes)
    }
}

/// The nodes of the path that `path` begins with, without the one that says
/// "end". `None` if the bytes end before the path does: what comes before the
/// place where they stop making sense may be wrong as well.
pub fn nodes(path: &[u8]) -> Option<Vec<Node<'_>>> {
    let mut nodes = Vec::new();
    let mut rest = path;
    loop {
        let &[kind, subtype, low, high, ..] = rest else {
            return None;
        };
        if kind == kind::ENDS {
            return Some(nodes);
        }
        let length = usize::from(u16::from_le_bytes([low, high]));
        nodes.push(Node {
            kind: (kind, subtype),
            data: rest.get(HEADER_BYTES..length)?,
        });
        rest = &rest[length..];
    }
}

/// Adds a node to a path. What it says is shorter than 64 KiB: a partition,
/// or the name of a file of ours.
pub fn push(path: &mut Vec<u8>, kind: (u8, u8), data: &[u8]) {
    let length = (HEADER_BYTES + data.len()) as u16;
    path.extend_from_slice(&[kind.0, kind.1]);
    path.extend_from_slice(&length.to_le_bytes());
    path.extend_from_slice(data);
}

/// The letters of a text as the firmware has it: two bytes for each unit of
/// UTF-16. It ends with the first zero, or with the bytes. What is no text becomes
/// "�".
pub fn chars(bytes: &[u8]) -> impl Iterator<Item = char> {
    let units = bytes.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair));
    char::decode_utf16(units.take_while(|&unit| unit != 0)).map(|result| result.unwrap_or(char::REPLACEMENT_CHARACTER))
}

/// The text whose letters [`chars`] reads.
pub fn text(bytes: &[u8]) -> String {
    chars(bytes).collect()
}

/// The bytes [`text`] reads, with the zero at the end.
pub fn text_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Bytes as they are written down in dumps, with or without blanks.
    pub fn hex(text: &str) -> Vec<u8> {
        let digits: Vec<u8> = text.chars().filter_map(|ch| ch.to_digit(16)).map(|digit| digit as u8).collect();
        assert!(digits.len().is_multiple_of(2));
        digits.chunks(2).map(|pair| pair[0] << 4 | pair[1]).collect()
    }

    #[test]
    fn a_path_is_taken_apart() {
        let mut path = Vec::new();
        push(&mut path, kind::PCI, &[2, 0x1F]);
        push(&mut path, (9, 9), &[]);
        push(&mut path, kind::END, &[]);
        path.extend_from_slice(b"what comes after it");
        let nodes = nodes(&path).unwrap();
        assert_eq!(nodes.len(), 2);
        assert_eq!((nodes[0].kind, nodes[0].data), (kind::PCI, &[2, 0x1F][..]));
        assert_eq!((nodes[1].kind, nodes[1].data), ((9, 9), &[][..]));
        assert_eq!(nodes[0].u16(0), Some(0x1F02));
        assert_eq!(nodes[0].u16(1), None);
        assert_eq!(nodes[0].u16(usize::MAX), None);
        assert_eq!(nodes[0].u32(0), None);
    }

    #[test]
    fn a_path_that_does_not_end_is_none() {
        // Nothing, half a header, no end, a node longer than the bytes, and
        // nodes shorter than their own header.
        for path in ["", "7f", "0101 06", "0101 0600 021f", "0101 0700 021f 7fff0400", "0101 0000 7fff0400", "0101 0300 7fff0400"] {
            assert_eq!(nodes(&hex(path)), None, "{path}");
        }
        assert_eq!(nodes(&hex("7fff0400")), Some(Vec::new()));
        // The end of one of several paths is an end, too.
        assert_eq!(nodes(&hex("0101 0600 021f 7f01")), None);
        assert_eq!(nodes(&hex("0101 0600 021f 7f010400 ffff")).unwrap().len(), 1);
    }

    #[test]
    fn text_goes_there_and_back() {
        for original in ["", "DuffOS", "\\EFI\\DUFFOS\\bootmgr.efi", "è 🙂"] {
            assert_eq!(text(&text_bytes(original)), original);
        }
        assert_eq!(text_bytes("A"), [0x41, 0, 0, 0]);
        // Without a zero, with half a unit, and with half a character.
        assert_eq!(text(&[0x41, 0, 0x42]), "A");
        assert_eq!(text(&[0x41, 0, 0x00, 0xD8]), "A�");
    }
}
