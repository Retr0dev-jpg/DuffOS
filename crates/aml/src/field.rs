//! The lists of fields in the description of a region, and which bits of an
//! access belong to a field. The accesses themselves are in `regions.rs`.

use alloc::vec::Vec;

use crate::code::{Reader, begins_name, op, skip};
use crate::error::Why;
use crate::name::Seg;
use crate::namespace::NodeId;

/// What happens to the bits beside a field that lie in the same access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Beside {
    /// They are read before, and written as they were.
    Stay,
    Ones,
    Zeros,
}

/// How the fields of a list are read and written, as the table says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Manner {
    /// The bytes of one access: 1, 2, 4 or 8.
    pub access: u8,
    /// Whether the lock is needed that the firmware shares with the system.
    pub locked: bool,
    pub beside: Beside,
}

impl Manner {
    pub fn from_flags(flags: u8) -> Result<Manner, Why> {
        let beside = match flags >> 5 & 3 {
            1 => Beside::Ones,
            2 => Beside::Zeros,
            // 3 means nothing, and this does the least harm.
            _ => Beside::Stay,
        };
        Ok(Manner { access: width(flags & 0xf)?, locked: flags & 0x10 != 0, beside })
    }
}

/// The bytes of an access of this kind.
fn width(kind: u8) -> Result<u8, Why> {
    match kind {
        // "Any" is one byte in other systems too. 5 is for the spaces that
        // take a whole buffer at once, and none of those is here.
        0 | 1 | 5 => Ok(1),
        2 => Ok(2),
        3 => Ok(4),
        4 => Ok(8),
        _ => Err(Why::BadValue("a field with a width of access that is not known")),
    }
}

/// What a field is a part of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Within {
    Region(NodeId),
    /// Registers that are reached through two others: the number of the one
    /// that is wanted goes into `index`, and then it is in `data`.
    Index { index: NodeId, data: NodeId },
    /// A region that shows something else for each `value` in `bank`.
    Bank { region: NodeId, bank: NodeId, value: u64 },
}

/// Some bits of a region.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Field {
    pub within: Within,
    /// The first bit, counted from the beginning of the region.
    pub bit: u32,
    pub bits: u32,
    pub manner: Manner,
    /// How many fields are behind each other until there is a region.
    pub behind: u8,
}

/// The part of a field that lies in one access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Piece {
    /// Where the access begins, in bytes from the beginning of the region.
    pub at: u64,
    /// The first of its bits that belongs to the field, and how many do.
    pub shift: u32,
    pub bits: u32,
    /// Which bit of the field that is.
    pub from: u32,
}

impl Field {
    /// The accesses that a field needs. Each begins at a multiple of its width.
    pub fn pieces(&self) -> impl Iterator<Item = Piece> + use<> {
        let unit = 8 * u64::from(self.manner.access);
        let (begin, end) = (u64::from(self.bit), u64::from(self.bit) + u64::from(self.bits));
        let accesses = if self.bits == 0 { 0..0 } else { begin / unit..end.div_ceil(unit) };
        accesses.map(move |number| {
            let (first, behind) = (begin.max(number * unit), end.min((number + 1) * unit));
            Piece { at: number * unit / 8, shift: (first - number * unit) as u32, bits: (behind - first) as u32, from: (first - begin) as u32 }
        })
    }
}

/// So many bits, all set.
pub(crate) fn ones(bits: u32) -> u64 {
    if bits >= 64 { u64::MAX } else { (1 << bits) - 1 }
}

/// Up to 64 bits out of a buffer from bit `from` on, the lowest first. What is
/// not there of them is 0.
pub(crate) fn bits_of(bytes: &[u8], from: u32, bits: u32) -> u64 {
    let mut window = [0; 16];
    for (to, &byte) in window.iter_mut().zip(bytes.get(from as usize / 8..).unwrap_or_default()) {
        *to = byte;
    }
    (u128::from_le_bytes(window) >> (from % 8)) as u64 & ones(bits)
}

/// A name in a list of fields, and what it stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Listed {
    pub seg: Seg,
    pub bit: u32,
    pub bits: u32,
    pub access: u8,
}

/// Goes through a list of fields.
struct List<'a> {
    table: &'a [u8],
    reader: Reader<'a>,
    depth: usize,
    /// The first bit that nobody has so far.
    bit: u32,
    access: u8,
    fields: Vec<Listed>,
}

/// The fields in a list, and whether it could be read to its end.
pub(crate) fn fields(table: &[u8], from: u32, end: u32, depth: usize, access: u8) -> (Vec<Listed>, Result<(), Why>) {
    let mut list = List { table, reader: Reader::new(table, from, end), depth, bit: 0, access, fields: Vec::new() };
    while let Some(first) = list.reader.peek() {
        if let Err(why) = list.one(first) {
            return (list.fields, Err(why));
        }
    }
    (list.fields, Ok(()))
}

impl List<'_> {
    fn one(&mut self, first: u8) -> Result<(), Why> {
        match first {
            // Bits that belong to nobody.
            0 => {
                self.reader.byte()?;
                self.pass()?;
            }
            // From here on, another width of access. What else is said is for
            // spaces that none of the fields here can be in.
            1 | 3 => {
                let said = self.reader.take(if first == 1 { 3 } else { 4 })?;
                self.access = width(said[1] & 0xf)?;
            }
            // From here on, over this connection: a name, or a buffer with the
            // description of a resource. Only the spaces that are not here
            // have some.
            2 => {
                self.reader.byte()?;
                if begins_name(self.reader.peek().ok_or(Why::CutOff)?) {
                    self.reader.name()?;
                } else if u16::from(self.reader.peek().ok_or(Why::CutOff)?) == op::BUFFER {
                    self.reader.at = skip(self.table, self.reader.at, self.reader.end(), self.depth, |_| 0).ok_or(Why::CutOff)?;
                } else {
                    return Err(Why::BadValue("a connection that is neither a name nor a buffer"));
                }
            }
            _ => {
                let letters = self.reader.take(4)?;
                let seg = Seg::from_table([letters[0], letters[1], letters[2], letters[3]]).0;
                let bit = self.bit;
                let bits = self.pass()?;
                self.fields.push(Listed { seg, bit, bits, access: self.access });
            }
        }
        Ok(())
    }

    /// Reads how many bits come next, and goes on behind them.
    fn pass(&mut self) -> Result<u32, Why> {
        let bits = self.reader.length()?;
        self.bit = self.bit.checked_add(bits).ok_or(Why::TooLarge)?;
        Ok(bits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(list: &[u8]) -> (Vec<Listed>, Result<(), Why>) {
        fields(list, 0, list.len() as u32, 10, 1)
    }

    fn listed(name: &[u8; 4], bit: u32, bits: u32, access: u8) -> Listed {
        Listed { seg: Seg(*name), bit, bits, access }
    }

    #[test]
    fn a_list_has_fields_among_other_things() {
        let list = b"\x00\x08AAAA\x08\x01\x02\x00BBBB\x41\x10\x02CONN\x03\x01\x0b\x02CCCC\x01\x02\x11\x04\x0a\x01\xffDDDD\x01";
        let (fields, whole) = read(list);
        assert_eq!(fields, [listed(b"AAAA", 8, 8, 1), listed(b"BBBB", 16, 0x101, 2), listed(b"CCCC", 0x111, 1, 1), listed(b"DDDD", 0x112, 1, 1)]);
        assert_eq!(whole, Ok(()));
    }

    #[test]
    fn what_stands_before_a_fault_is_kept() {
        let bad = [
            &b"AAAA\x08BB"[..],
            b"AAAA\x08\x01\x02",
            b"AAAA\x08\x02\x11\x7f",
            b"AAAA\x08\x02\x05",
            b"AAAA\x08BBBB\xc0",
            // A width nobody knows, and more bits than can be counted.
            b"AAAA\x08\x01\x06\x00",
            &[&b"AAAA\x08"[..], &b"\x00\xcf\xff\xff\xff".repeat(17)].concat(),
        ];
        for bad in bad {
            let (fields, whole) = read(bad);
            assert_eq!(fields, [listed(b"AAAA", 0, 8, 1)]);
            assert!(whole.is_err());
        }
    }

    #[test]
    fn the_manner_is_taken_out_of_one_byte() {
        let manner = |access, locked, beside| Ok(Manner { access, locked, beside });
        assert_eq!(Manner::from_flags(0x00), manner(1, false, Beside::Stay));
        assert_eq!(Manner::from_flags(0x13), manner(4, true, Beside::Stay));
        assert_eq!(Manner::from_flags(0x24), manner(8, false, Beside::Ones));
        assert_eq!(Manner::from_flags(0x42), manner(2, false, Beside::Zeros));
        assert_eq!(Manner::from_flags(0x65), manner(1, false, Beside::Stay));
        assert!(Manner::from_flags(0x06).is_err() && Manner::from_flags(0x0f).is_err());
    }

    #[test]
    fn a_field_is_cut_into_accesses() {
        let pieces = |bit, bits, access| -> Vec<Piece> {
            let manner = Manner { access, locked: false, beside: Beside::Stay };
            Field { within: Within::Region(crate::ROOT), bit, bits, manner, behind: 0 }.pieces().collect()
        };
        let piece = |at, shift, bits, from| Piece { at, shift, bits, from };
        assert_eq!(pieces(8, 8, 1), [piece(1, 0, 8, 0)]);
        assert_eq!(pieces(8, 8, 4), [piece(0, 8, 8, 0)]);
        assert_eq!(pieces(12, 40, 4), [piece(0, 12, 20, 0), piece(4, 0, 20, 20)]);
        assert_eq!(pieces(131, 7, 1), [piece(16, 3, 5, 0), piece(17, 0, 2, 5)]);
        assert_eq!(pieces(64, 128, 8), [piece(8, 0, 64, 0), piece(16, 0, 64, 64)]);
        assert_eq!(pieces(5, 0, 1), []);
        // Behind the last bit there is nothing, wherever that is.
        assert_eq!(pieces(u32::MAX - 1, 1, 8), [piece(0x1fff_fff8, 62, 1, 0)]);
        // Each start and each length: every bit is there once.
        for access in [1, 2, 4, 8] {
            for bit in 0..70 {
                for bits in 1..140 {
                    let mut next = 0;
                    for piece in pieces(bit, bits, access) {
                        assert_eq!((piece.from, piece.at % u64::from(access)), (next, 0));
                        assert_eq!(8 * piece.at + u64::from(piece.shift), u64::from(bit + piece.from));
                        assert!(piece.bits > 0 && piece.shift + piece.bits <= 8 * u32::from(access));
                        next += piece.bits;
                    }
                    assert_eq!(next, bits);
                }
            }
        }
    }

    #[test]
    fn bits_that_are_not_there_are_0() {
        let bytes = [0x21, 0x43, 0x65, 0x87, 0xa9, 0xcb, 0xed, 0x0f, 0x77];
        assert_eq!(bits_of(&bytes, 0, 64), 0x0fed_cba9_8765_4321);
        assert_eq!(bits_of(&bytes, 4, 64), 0x70fe_dcba_9876_5432);
        assert_eq!(bits_of(&bytes, 7, 9), 0x86);
        assert_eq!(bits_of(&bytes, 68, 20), 7);
        assert_eq!(bits_of(&bytes, 72, 8), 0);
        assert_eq!(bits_of(&bytes, u32::MAX, 64), 0);
        assert_eq!((ones(0), ones(1), ones(63), ones(64)), (0, 1, u64::MAX >> 1, u64::MAX));
    }
}
