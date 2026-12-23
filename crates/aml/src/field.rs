//! The lists of fields in the description of a region.

use alloc::vec::Vec;

use crate::code::{Reader, begins_name, op, skip};
use crate::error::Why;
use crate::name::Seg;

/// The names in a list of fields, and whether it could be read to its end.
pub(crate) fn names(table: &[u8], from: u32, end: u32, depth: usize) -> (Vec<Seg>, Result<(), Why>) {
    let mut reader = Reader::new(table, from, end);
    let mut names = Vec::new();
    while let Some(first) = reader.peek() {
        if let Err(why) = one(table, &mut reader, first, depth, &mut names) {
            return (names, Err(why));
        }
    }
    (names, Ok(()))
}

fn one(table: &[u8], reader: &mut Reader<'_>, first: u8, depth: usize, names: &mut Vec<Seg>) -> Result<(), Why> {
    match first {
        // Bits that belong to nobody.
        0 => {
            reader.byte()?;
            reader.length()?;
        }
        // From here on, another width of access.
        1 => drop(reader.take(3)?),
        3 => drop(reader.take(4)?),
        // From here on, over this connection: a name, or a buffer with the
        // description of a resource.
        2 => {
            reader.byte()?;
            if begins_name(reader.peek().ok_or(Why::CutOff)?) {
                reader.name()?;
            } else if u16::from(reader.peek().ok_or(Why::CutOff)?) == op::BUFFER {
                reader.at = skip(table, reader.at, reader.end(), depth, |_| 0).ok_or(Why::CutOff)?;
            } else {
                return Err(Why::BadValue("a connection that is neither a name nor a buffer"));
            }
        }
        _ => {
            let letters = reader.take(4)?;
            reader.length()?;
            names.push(Seg::from_table([letters[0], letters[1], letters[2], letters[3]]).0);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(list: &[u8]) -> (Vec<Seg>, Result<(), Why>) {
        names(list, 0, list.len() as u32, 10)
    }

    #[test]
    fn a_list_has_names_among_other_things() {
        let list = b"\x00\x08AAAA\x08\x01\x02\x00BBBB\x41\x10\x02CONN\x03\x01\x0b\x02CCCC\x01\x02\x11\x04\x0a\x01\xffDDDD\x01";
        let (names, whole) = read(list);
        assert_eq!(names, [Seg(*b"AAAA"), Seg(*b"BBBB"), Seg(*b"CCCC"), Seg(*b"DDDD")]);
        assert_eq!(whole, Ok(()));
    }

    #[test]
    fn what_stands_before_a_fault_is_kept() {
        for bad in [&b"AAAA\x08BB"[..], b"AAAA\x08\x01\x02", b"AAAA\x08\x02\x11\x7f", b"AAAA\x08\x02\x05", b"AAAA\x08BBBB\xc0"] {
            let (names, whole) = read(bad);
            assert_eq!(names, [Seg(*b"AAAA")]);
            assert!(whole.is_err());
        }
    }
}
