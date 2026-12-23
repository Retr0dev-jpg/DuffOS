//! A small assembler: tables for the tests, written in Rust. Each function
//! gives the bytes of one thing, so they are put into each other as in the
//! language itself.

use alloc::vec::Vec;

use crate::name::{Path, Seg, Start};

pub type Bytes = Vec<u8>;

pub const ZERO: &[u8] = &[0x00];
pub const ONE: &[u8] = &[0x01];
pub const ONES: &[u8] = &[0xff];
/// No target.
pub const NOWHERE: &[u8] = &[0x00];
pub const DEBUG: &[u8] = &[0x5b, 0x31];
pub const NOOP: &[u8] = &[0xa3];
pub const BREAK: &[u8] = &[0xa5];
pub const CONTINUE: &[u8] = &[0x9f];
pub const TIMER: &[u8] = &[0x5b, 0x33];

pub fn local(number: u8) -> Bytes {
    vec![0x60 + number]
}

pub fn arg(number: u8) -> Bytes {
    vec![0x68 + number]
}

/// Things one after the other.
pub fn all(parts: &[&[u8]]) -> Bytes {
    parts.concat()
}

/// An operation by its code, with what it takes.
pub fn op(code: u16, takes: &[&[u8]]) -> Bytes {
    let mut bytes = if code > 0xff { vec![(code >> 8) as u8, code as u8] } else { vec![code as u8] };
    bytes.extend(takes.concat());
    bytes
}

/// A number, in the shortest form.
pub fn int(number: u64) -> Bytes {
    let bytes = number.to_le_bytes();
    match number {
        0 | 1 => vec![number as u8],
        2..=0xff => vec![0x0a, bytes[0]],
        0x100..=0xffff => all(&[&[0x0b], &bytes[..2]]),
        0x1_0000..=0xffff_ffff => all(&[&[0x0c], &bytes[..4]]),
        _ => all(&[&[0x0e], &bytes]),
    }
}

pub fn text(text: &str) -> Bytes {
    all(&[&[0x0d], text.as_bytes(), &[0]])
}

pub fn name(text: &str) -> Bytes {
    let path = if text.is_empty() { Path { start: Start::Here, segs: Vec::new() } } else { Path::parse(text).unwrap() };
    let mut bytes = match path.start {
        Start::Here => Vec::new(),
        Start::Root => vec![b'\\'],
        Start::Up(levels) => vec![b'^'; levels as usize],
    };
    match path.segs.len() {
        0 => bytes.push(0),
        1 => {}
        2 => bytes.push(0x2e),
        count => bytes.extend([0x2f, count as u8]),
    }
    path.segs.iter().for_each(|Seg(letters)| bytes.extend(letters));
    bytes
}

/// A length as it stands in the table, for `length` bytes in all.
pub fn length(length: usize) -> Bytes {
    match length {
        0..=0x3f => vec![length as u8],
        0x40..=0xfff => vec![0x40 | (length & 0xf) as u8, (length >> 4) as u8],
        0x1000..=0xf_ffff => vec![0x80 | (length & 0xf) as u8, (length >> 4) as u8, (length >> 12) as u8],
        _ => vec![0xc0 | (length & 0xf) as u8, (length >> 4) as u8, (length >> 12) as u8, (length >> 20) as u8],
    }
}

/// An operation with its length before what is in it.
pub fn part(code: u16, inside: &[&[u8]]) -> Bytes {
    let inside = inside.concat();
    // The length counts its own bytes.
    let own = (1..=4).find(|own| length(inside.len() + own).len() == *own).unwrap();
    all(&[&op(code, &[]), &length(inside.len() + own), &inside])
}

pub fn def_name(path: &str, value: &[u8]) -> Bytes {
    op(0x08, &[&name(path), value])
}

pub fn scope(path: &str, inside: &[&[u8]]) -> Bytes {
    part(0x10, &[&name(path), &inside.concat()])
}

pub fn device(path: &str, inside: &[&[u8]]) -> Bytes {
    part(0x5b82, &[&name(path), &inside.concat()])
}

pub fn method(path: &str, arguments: u8, inside: &[&[u8]]) -> Bytes {
    part(0x14, &[&name(path), &[arguments], &inside.concat()])
}

pub fn package(elements: &[&[u8]]) -> Bytes {
    part(0x12, &[&[elements.len() as u8], &elements.concat()])
}

pub fn buffer(bytes: &[u8]) -> Bytes {
    part(0x11, &[&int(bytes.len() as u64), bytes])
}

pub fn call(path: &str, arguments: &[&[u8]]) -> Bytes {
    all(&[&name(path), &arguments.concat()])
}

pub fn give(value: &[u8]) -> Bytes {
    op(0xa4, &[value])
}

pub fn store(value: &[u8], target: &[u8]) -> Bytes {
    op(0x70, &[value, target])
}

/// `If`, with the test and what is done then.
pub fn when(test: &[u8], inside: &[&[u8]]) -> Bytes {
    part(0xa0, &[test, &inside.concat()])
}

pub fn otherwise(inside: &[&[u8]]) -> Bytes {
    part(0xa1, inside)
}

pub fn repeat(test: &[u8], inside: &[&[u8]]) -> Bytes {
    part(0xa2, &[test, &inside.concat()])
}

/// A region by the number of its space, with what gives its address and its
/// length.
pub fn region(path: &str, space: u8, address: &[u8], length: &[u8]) -> Bytes {
    op(0x5b80, &[&name(path), &[space], address, length])
}

/// The bits of a list of fields that have a name, and those without.
pub fn named(seg: &str, bits: usize) -> Bytes {
    all(&[&name(seg), &length(bits)])
}

pub fn unnamed(bits: usize) -> Bytes {
    all(&[&[0], &length(bits)])
}

/// The fields behind this one in a list have another width of access.
pub fn access_as(kind: u8) -> Bytes {
    vec![1, kind, 0]
}

/// The widths of an access, as the flags of a list have them, and what is
/// added to them.
pub const ANY: u8 = 0;
pub const BYTE: u8 = 1;
pub const WORD: u8 = 2;
pub const DWORD: u8 = 3;
pub const QWORD: u8 = 4;
pub const LOCK: u8 = 0x10;
pub const WITH_ONES: u8 = 0x20;
pub const WITH_ZEROS: u8 = 0x40;

pub fn fields(region: &str, flags: u8, list: &[&[u8]]) -> Bytes {
    part(0x5b81, &[&name(region), &[flags], &list.concat()])
}

pub fn index_fields(index: &str, data: &str, flags: u8, list: &[&[u8]]) -> Bytes {
    part(0x5b86, &[&name(index), &name(data), &[flags], &list.concat()])
}

pub fn bank_fields(region: &str, bank: &str, value: &[u8], flags: u8, list: &[&[u8]]) -> Bytes {
    part(0x5b87, &[&name(region), &name(bank), value, &[flags], &list.concat()])
}
