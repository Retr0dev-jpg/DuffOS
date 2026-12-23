//! Values, and how one kind becomes another.
//!
//! A table compares a text with a number, joins a buffer to a text, and
//! expects what other systems make of that. [`Rules`] has it in one place.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt::{self, Write};

use crate::error::Why;
use crate::name::Path;
use crate::namespace::NodeId;

/// How many packages can be in each other. Values are copied, compared and
/// thrown away by functions that call themselves for what is inside, so this
/// bounds the stack they take. Tables of real computers need three or four.
pub(crate) const NESTING: usize = 16;

/// What a table computes with, and what it answers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Value {
    /// Nothing was put here yet.
    #[default]
    Uninit,
    Integer(u64),
    /// Its characters, without the 0 at the end. Meant to be ASCII; nobody
    /// has checked.
    Text(Vec<u8>),
    Buffer(Vec<u8>),
    Package(Vec<Value>),
    /// Something that has no value of its own, such as a device or a method.
    /// Inside of a package that a table has made it can be anything with a
    /// name; what is answered has its value instead.
    Name(NodeId),
    /// A name in a package that led nowhere so far. It is looked for again
    /// whenever it is used, because a table that comes later may have it.
    Unresolved(Box<Unresolved>),
    /// Where a value is, instead of the value.
    Reference(Box<Place>),
}

/// A name, and from where it is looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unresolved {
    pub scope: NodeId,
    pub path: Path,
}

/// A place a value can be in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub(crate) root: Root,
    /// The way into it: which element of a package, which of the package in
    /// there, and at last perhaps which byte of a buffer or a text.
    pub(crate) path: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Root {
    Node(NodeId),
    /// A local (0-7) or an argument (8-14) of a method that is running. Each
    /// run has a number of its own, so that a reference which outlives it
    /// leads to nothing.
    Slot { run: u64, slot: u8 },
    /// In nobody's hands but those of the reference: a part of a value that
    /// was made in the middle of an expression.
    Own(Value),
    /// The log.
    Debug,
}

impl Place {
    pub(crate) fn node(id: NodeId) -> Place {
        Place { root: Root::Node(id), path: Vec::new() }
    }

    /// The memory it holds besides itself.
    pub(crate) fn bytes(&self) -> usize {
        let own = match &self.root {
            Root::Own(value) => value.bytes(),
            _ => 0,
        };
        own + size_of_val(self.path.as_slice())
    }

    pub(crate) fn copy(&self) -> Result<Place, Why> {
        let root = match &self.root {
            Root::Own(value) => Root::Own(value.copy()?),
            other => other.clone(),
        };
        Ok(Place { root, path: self.path.clone() })
    }
}

impl Value {
    /// The number, if it is one. No conversion.
    pub fn integer(&self) -> Option<u64> {
        match self {
            Value::Integer(number) => Some(*number),
            _ => None,
        }
    }

    /// The characters, if it is a text.
    pub fn text(&self) -> Option<&[u8]> {
        match self {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The bytes, if it is a buffer.
    pub fn buffer(&self) -> Option<&[u8]> {
        match self {
            Value::Buffer(bytes) => Some(bytes),
            _ => None,
        }
    }

    /// What is in it, if it is a package.
    pub fn elements(&self) -> Option<&[Value]> {
        match self {
            Value::Package(elements) => Some(elements),
            _ => None,
        }
    }

    /// The words for it in an error.
    pub(crate) fn words(&self) -> &'static str {
        match self {
            Value::Uninit => "nothing",
            Value::Integer(_) => "a number",
            Value::Text(_) => "a text",
            Value::Buffer(_) => "a buffer",
            Value::Package(_) => "a package",
            Value::Name(_) | Value::Unresolved(_) => "a name",
            Value::Reference(_) => "a reference",
        }
    }

    /// The memory it takes, with everything in it.
    pub(crate) fn bytes(&self) -> usize {
        let inside = match self {
            Value::Text(bytes) | Value::Buffer(bytes) => bytes.len(),
            Value::Package(elements) => elements.iter().map(Value::bytes).sum(),
            Value::Unresolved(name) => size_of::<Unresolved>() + size_of_val(name.path.segs.as_slice()),
            Value::Reference(place) => size_of::<Place>() + place.bytes(),
            _ => 0,
        };
        size_of::<Value>() + inside
    }

    /// The same value once more. How large it is was for the table to say, so
    /// this can fail where `clone` would end the kernel.
    pub(crate) fn copy(&self) -> Result<Value, Why> {
        Ok(match self {
            Value::Text(text) => Value::Text(copy_of(text)?),
            Value::Buffer(bytes) => Value::Buffer(copy_of(bytes)?),
            Value::Package(elements) => {
                let mut copy = room(elements.len())?;
                for element in elements {
                    copy.push(element.copy()?);
                }
                Value::Package(copy)
            }
            Value::Reference(place) => Value::Reference(Box::new(place.copy()?)),
            other => other.clone(),
        })
    }

    /// How many values are in each other, itself included.
    pub(crate) fn nesting(&self) -> usize {
        match self {
            Value::Package(elements) => 1 + elements.iter().map(Value::nesting).max().unwrap_or(0),
            Value::Reference(place) => match &place.root {
                Root::Own(value) => 1 + value.nesting(),
                _ => 1,
            },
            _ => 1,
        }
    }
}

/// How a value looks in the log. Never more than a line of it: a table may
/// hand over a megabyte.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut line = Line { to: f, left: 200 };
        match show(self, &mut line) {
            Err(fmt::Error) if line.left == 0 => f.write_str(" ..."),
            done => done,
        }
    }
}

struct Line<'a, 'b> {
    to: &'a mut fmt::Formatter<'b>,
    left: usize,
}

impl Write for Line<'_, '_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for letter in text.chars() {
            self.left = self.left.checked_sub(1).ok_or(fmt::Error)?;
            self.to.write_char(letter)?;
        }
        Ok(())
    }
}

fn show(value: &Value, line: &mut Line<'_, '_>) -> fmt::Result {
    match value {
        Value::Uninit => line.write_str("nothing"),
        Value::Integer(number) => write!(line, "{number:#x}"),
        Value::Text(text) => write!(line, "\"{}\"", text.escape_ascii()),
        Value::Buffer(bytes) => {
            line.write_str("{")?;
            for (at, byte) in bytes.iter().enumerate() {
                write!(line, "{}{byte:02x}", if at == 0 { "" } else { " " })?;
            }
            line.write_str("}")
        }
        Value::Package(elements) => {
            line.write_str("(")?;
            for (at, element) in elements.iter().enumerate() {
                if at > 0 {
                    line.write_str(", ")?;
                }
                show(element, line)?;
            }
            line.write_str(")")
        }
        Value::Name(_) => line.write_str("a name"),
        Value::Unresolved(name) => write!(line, "{}", name.path),
        Value::Reference(_) => line.write_str("a reference"),
    }
}

/// How a value becomes text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    /// Where a text is needed and something else is there.
    Plain,
    /// `ToDecimalString`.
    Decimal,
    /// `ToHexString`.
    Hex,
}

/// What the conversions depend on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rules {
    /// Numbers have 64 bits; with a DSDT of revision 1 they have 32.
    pub wide: bool,
    /// No result is larger.
    pub object_bytes: usize,
}

/// An empty list with room for so many, if the computer has it.
pub(crate) fn room<T>(count: usize) -> Result<Vec<T>, Why> {
    let mut list = Vec::new();
    list.try_reserve_exact(count).map_err(|_| Why::OutOfMemory)?;
    Ok(list)
}

pub(crate) fn copy_of(bytes: &[u8]) -> Result<Vec<u8>, Why> {
    let mut copy = room(bytes.len())?;
    copy.extend_from_slice(bytes);
    Ok(copy)
}

impl Rules {
    /// How many bytes a number has.
    pub fn width(self) -> usize {
        if self.wide { 8 } else { 4 }
    }

    /// A number as wide as numbers are here.
    pub fn cut(self, number: u64) -> u64 {
        if self.wide { number } else { number & 0xffff_ffff }
    }

    /// The answer of a comparison: all bits set for yes.
    pub fn truth(self, yes: bool) -> Value {
        Value::Integer(if yes { self.cut(u64::MAX) } else { 0 })
    }

    /// Refuses what is larger than an object may be, before it is made.
    pub fn fits(self, bytes: usize) -> Result<usize, Why> {
        if bytes > self.object_bytes { Err(Why::TooLarge) } else { Ok(bytes) }
    }

    /// The number a value stands for where a number is needed. `explicit` is
    /// for `ToInteger`, which reads a text as people write numbers; without it
    /// a text is hexadecimal whatever it looks like.
    pub fn integer(self, value: &Value, explicit: bool) -> Result<u64, Why> {
        match value {
            Value::Integer(number) => Ok(self.cut(*number)),
            Value::Buffer(bytes) => {
                if bytes.is_empty() {
                    return Err(Why::BadValue("an empty buffer where a number is needed"));
                }
                Ok(little_endian(&bytes[..bytes.len().min(self.width())]))
            }
            Value::Text(text) => Ok(self.number_in(text, explicit)),
            other => Err(Why::WrongKind { wanted: "a number", found: other.words() }),
        }
    }

    /// Reads as many digits as there are and as fit.
    fn number_in(self, text: &[u8], explicit: bool) -> u64 {
        let text = text.trim_ascii_start();
        let (digits, base) = match text {
            [b'0', b'x' | b'X', rest @ ..] => (rest, 16),
            _ if explicit => (text, 10),
            _ => (text, 16),
        };
        let mut number: u64 = 0;
        for &letter in digits {
            let Some(digit) = char::from(letter).to_digit(base) else { break };
            let next = number.checked_mul(u64::from(base)).and_then(|number| number.checked_add(u64::from(digit)));
            match next.filter(|&next| self.cut(next) == next) {
                Some(next) => number = next,
                None => break,
            }
        }
        number
    }

    /// The bytes a value stands for where a buffer is needed.
    pub fn buffer(self, value: &Value) -> Result<Vec<u8>, Why> {
        match value {
            Value::Integer(number) => copy_of(&number.to_le_bytes()[..self.width()]),
            Value::Buffer(bytes) => copy_of(bytes),
            Value::Text(text) => {
                // With the 0 at its end, as it stands in a table.
                let mut bytes = room(self.fits(text.len() + 1)?)?;
                bytes.extend_from_slice(text);
                bytes.push(0);
                Ok(bytes)
            }
            other => Err(Why::WrongKind { wanted: "a buffer", found: other.words() }),
        }
    }

    /// The characters a value stands for where a text is needed.
    pub fn text(self, value: &Value, style: Style) -> Result<Vec<u8>, Why> {
        match value {
            Value::Text(text) => copy_of(text),
            Value::Integer(number) => {
                let mut text = Bytes(room(20)?);
                let _ = match style {
                    Style::Decimal => write!(text, "{number}"),
                    _ => write!(text, "{number:0digits$X}", digits = 2 * self.width()),
                };
                Ok(text.0)
            }
            Value::Buffer(bytes) => {
                // "0x5A " and "255," take the most.
                let most = if style == Style::Decimal { 4 } else { 5 };
                let mut text = Bytes(room(self.fits(bytes.len().saturating_mul(most))?)?);
                for (at, byte) in bytes.iter().enumerate() {
                    if at > 0 {
                        text.0.push(if style == Style::Plain { b' ' } else { b',' });
                    }
                    let _ = match style {
                        Style::Decimal => write!(text, "{byte}"),
                        _ => write!(text, "0x{byte:02X}"),
                    };
                }
                Ok(text.0)
            }
            other => Err(Why::WrongKind { wanted: "a text", found: other.words() }),
        }
    }

    /// Compares two values. The first one says as what.
    pub fn compare(self, a: &Value, b: &Value) -> Result<Ordering, Why> {
        Ok(match a {
            Value::Integer(a) => a.cmp(&self.integer(b, false)?),
            Value::Text(a) => match b {
                Value::Text(b) => a.cmp(b),
                other => a.cmp(&self.text(other, Style::Plain)?),
            },
            Value::Buffer(a) => match b {
                Value::Buffer(b) => a.cmp(b),
                other => a.cmp(&self.buffer(other)?),
            },
            other => return Err(Why::WrongKind { wanted: "a number, a text or a buffer", found: other.words() }),
        })
    }

    /// Puts one value behind another. The first one says as what: two numbers
    /// become a buffer with both.
    pub fn concatenate(self, a: &Value, b: &Value) -> Result<Value, Why> {
        let joined = |a: &[u8], b: &[u8]| -> Result<Vec<u8>, Why> {
            let mut both = room(self.fits(a.len() + b.len())?)?;
            both.extend_from_slice(a);
            both.extend_from_slice(b);
            Ok(both)
        };
        Ok(match a {
            Value::Integer(number) => {
                let other = self.integer(b, false)?;
                let width = self.width();
                Value::Buffer(joined(&number.to_le_bytes()[..width], &other.to_le_bytes()[..width])?)
            }
            Value::Buffer(bytes) => Value::Buffer(joined(bytes, &self.buffer(b)?)?),
            Value::Text(text) => Value::Text(joined(text, &self.text(b, Style::Plain)?)?),
            other => return Err(Why::WrongKind { wanted: "a number, a text or a buffer", found: other.words() }),
        })
    }

    /// Joins two lists of resources: the end mark of the first goes, that of
    /// the second stays. Its sum of 0 means that nobody has worked one out.
    pub fn concatenate_resources(self, a: &Value, b: &Value) -> Result<Value, Why> {
        let (a, b) = (self.buffer(a)?, self.buffer(b)?);
        let (a, b) = (resources_in(&a)?, resources_in(&b)?);
        let mut both = room(self.fits(a.len() + b.len() + 2)?)?;
        both.extend_from_slice(a);
        both.extend_from_slice(b);
        both.extend_from_slice(&[0x79, 0]);
        Ok(Value::Buffer(both))
    }
}

/// Text that is written into bytes.
struct Bytes(Vec<u8>);

impl Write for Bytes {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.extend_from_slice(text.as_bytes());
        Ok(())
    }
}

/// The number in up to eight bytes, the lowest first.
pub(crate) fn little_endian(bytes: &[u8]) -> u64 {
    bytes.iter().take(8).rev().fold(0, |number, &byte| number << 8 | u64::from(byte))
}

/// The part of a list of resources before its end mark. An empty buffer
/// counts as an empty list.
fn resources_in(bytes: &[u8]) -> Result<&[u8], Why> {
    const NO_END: Why = Why::BadValue("a list of resources without an end mark");
    if bytes.is_empty() {
        return Ok(bytes);
    }
    let mut at = 0;
    loop {
        let tag = *bytes.get(at).ok_or(NO_END)?;
        if tag & 0xf8 == 0x78 {
            return Ok(&bytes[..at]);
        }
        at += if tag & 0x80 == 0 {
            1 + usize::from(tag & 7)
        } else {
            let length = bytes.get(at + 1..at + 3).ok_or(NO_END)?;
            3 + little_endian(length) as usize
        };
    }
}

/// Takes `bits` bits from bit `from` on out of a buffer; the lowest comes
/// first. Nothing if they are not all there.
pub(crate) fn read_bits(bytes: &[u8], from: u32, bits: u32) -> Option<Vec<u8>> {
    let (first, shift) = (from as usize / 8, from % 8);
    let end = from.checked_add(bits)?.div_ceil(8) as usize;
    let part = bytes.get(first..end)?;
    let mut out = Vec::new();
    out.try_reserve_exact(bits.div_ceil(8) as usize).ok()?;
    for at in 0..bits.div_ceil(8) as usize {
        let low = part.get(at)? >> shift;
        // The higher bits are in the next byte, if they are wanted at all.
        let high = part.get(at + 1).map_or(0, |&byte| (u16::from(byte) << (8 - shift)) as u8);
        out.push(low | high);
    }
    if let Some(last) = out.last_mut().filter(|_| !bits.is_multiple_of(8)) {
        *last &= (1 << (bits % 8)) - 1;
    }
    Some(out)
}

/// Puts `source` into the bits from bit `from` on. What it is too short for
/// becomes 0, what is too much is left out, and the bits beside stay as they
/// are. Nothing happens if the buffer does not have all of them.
pub(crate) fn write_bits(bytes: &mut [u8], from: u32, bits: u32, source: &[u8]) -> Option<()> {
    let end = from.checked_add(bits)?;
    let part = bytes.get_mut(from as usize / 8..end.div_ceil(8) as usize)?;
    let shift = from % 8;
    let given = |at: usize| u16::from(source.get(at).copied().unwrap_or(0));
    let mut left = bits;
    for (at, byte) in part.iter_mut().enumerate() {
        // The first byte begins with bit `shift`, all others with bit 0.
        let (begin, new) = if at == 0 {
            (shift, given(0) << shift)
        } else {
            (0, given(at) << shift | given(at - 1) >> (8 - shift))
        };
        let count = left.min(8 - begin);
        let mask = (((1u16 << count) - 1) << begin) as u8;
        *byte = *byte & !mask | new as u8 & mask;
        left -= count;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    use alloc::string::String;
    use alloc::vec;

    const WIDE: Rules = Rules { wide: true, object_bytes: 1000 };
    const NARROW: Rules = Rules { wide: false, object_bytes: 1000 };

    fn text(text: &str) -> Value {
        Value::Text(text.as_bytes().to_vec())
    }

    fn as_text(rules: Rules, value: &Value, style: Style) -> String {
        String::from_utf8(rules.text(value, style).unwrap()).unwrap()
    }

    #[test]
    fn a_value_is_small() {
        // Every local, every argument and every element is one.
        assert!(size_of::<Value>() <= 32);
    }

    #[test]
    fn bits_are_taken_out_and_put_in_across_the_borders_of_bytes() {
        let mut bytes = vec![0xffu8; 5];
        write_bits(&mut bytes, 3, 10, &[0x55, 0x01]).unwrap();
        assert_eq!(read_bits(&bytes, 3, 10).unwrap(), [0x55, 0x01]);
        assert_eq!(bytes, [0xaf, 0xea, 0xff, 0xff, 0xff]);
        // Each start and each length, against a slow way that takes bit by bit.
        let pattern: Vec<u8> = (0..12u32).map(|at| (at * 73 + 41) as u8).collect();
        let bit = |bytes: &[u8], at: u32| bytes.get(at as usize / 8).is_some_and(|byte| byte >> (at % 8) & 1 == 1);
        for from in 0..20 {
            for bits in 1..70 {
                let taken = read_bits(&pattern, from, bits).unwrap();
                assert_eq!(taken.len() as u32, bits.div_ceil(8));
                assert!((0..bits.next_multiple_of(8)).all(|at| bit(&taken, at) == (at < bits && bit(&pattern, from + at))));
                let source = [0xa5, 0x3c, 0x7e];
                let mut changed = pattern.clone();
                write_bits(&mut changed, from, bits, &source).unwrap();
                for at in 0..96 {
                    let inside = at >= from && at < from + bits;
                    let expected = if inside { bit(&source, at - from) } else { bit(&pattern, at) };
                    assert_eq!(bit(&changed, at), expected, "bit {at} of {bits} from {from}");
                }
            }
        }
        assert_eq!(read_bits(&pattern, 90, 7), None);
        assert_eq!(write_bits(&mut bytes, 39, 2, &[3]), None);
        assert_eq!(read_bits(&pattern, u32::MAX, 2), None);
        assert_eq!(write_bits(&mut bytes, u32::MAX, 2, &[3]), None);
    }

    #[test]
    fn lists_of_resources_are_joined_with_one_end_mark() {
        let first = Value::Buffer(vec![0x22, 0x20, 0x00, 0x79, 0x3d]);
        let second = Value::Buffer(vec![0x86, 0x02, 0x00, 1, 2, 0x79, 0]);
        let both = WIDE.concatenate_resources(&first, &second).unwrap();
        assert_eq!(both, Value::Buffer(vec![0x22, 0x20, 0x00, 0x86, 0x02, 0x00, 1, 2, 0x79, 0]));
        assert_eq!(WIDE.concatenate_resources(&Value::Buffer(vec![]), &Value::Buffer(vec![])), Ok(Value::Buffer(vec![0x79, 0])));
        for bad in [vec![0x22, 0x20], vec![0x86, 0x02], vec![0x86, 0xff, 0xff, 0x79]] {
            assert!(WIDE.concatenate_resources(&Value::Buffer(bad), &second).is_err());
        }
    }

    #[test]
    fn a_line_of_the_log_never_gets_long() {
        assert_eq!(format!("{}", Value::Package(vec![Value::Integer(16), text("a\nb"), Value::Buffer(vec![1, 0xab])])), "(0x10, \"a\\nb\", {01 ab})");
        let long = format!("{}", Value::Buffer(vec![0; 1000]));
        assert!(long.len() < 210 && long.ends_with(" ..."), "{long}");
    }

    #[test]
    fn values_are_measured_with_what_is_in_them() {
        let one = size_of::<Value>();
        let inner = Value::Package(vec![Value::Integer(1), Value::Buffer(vec![0; 100])]);
        assert_eq!(inner.bytes(), 3 * one + 100);
        assert_eq!(inner.nesting(), 2);
        let held = Value::Reference(Box::new(Place { root: Root::Own(inner), path: vec![1] }));
        assert_eq!(held.bytes(), one + size_of::<Place>() + 4 + 3 * one + 100);
        assert_eq!(held.nesting(), 3);
    }

    #[test]
    fn nothing_larger_than_allowed_is_made() {
        let half = Value::Buffer(vec![0; 501]);
        assert_eq!(WIDE.concatenate(&half, &half), Err(Why::TooLarge));
        assert_eq!(WIDE.text(&half, Style::Plain), Err(Why::TooLarge));
        assert_eq!(WIDE.text(&half, Style::Decimal), Err(Why::TooLarge));
        assert_eq!(WIDE.buffer(&Value::Text(vec![b'a'; 1000])), Err(Why::TooLarge));
        assert_eq!(WIDE.concatenate_resources(&Value::Buffer(vec![0x79; 2]), &half), Err(Why::BadValue("a list of resources without an end mark")));
    }

    #[test]
    fn numbers_become_text_and_back() {
        let number = Value::Integer(0xab);
        assert_eq!(as_text(WIDE, &number, Style::Plain), "00000000000000AB");
        assert_eq!(as_text(NARROW, &number, Style::Plain), "000000AB");
        assert_eq!(as_text(WIDE, &number, Style::Decimal), "171");
        assert_eq!(as_text(NARROW, &number, Style::Hex), "000000AB");
        assert_eq!(NARROW.integer(&text("123456789"), false), Ok(0x1234_5678));
    }
}
