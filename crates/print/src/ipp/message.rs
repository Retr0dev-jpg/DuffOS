//! What a message of IPP looks like (RFC 8010).
//!
//! Requests and answers are built alike: a version, a number that says what is asked or
//! how it went, a number the answer repeats, and then attributes in groups. An
//! attribute has a name and one value or several. Behind the last group come the bytes
//! of the document, if there is one. Numbers begin with their highest byte.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_lang::t;

use crate::PrintError;

/// Kinds of groups.
pub mod group {
    pub const OPERATION: u8 = 1;
    pub const JOB: u8 = 2;
    pub const END: u8 = 3;
    pub const PRINTER: u8 = 4;
    pub const UNSUPPORTED: u8 = 5;
}

/// Kinds of values.
pub mod kind {
    /// This one and those up to 0x1F stand where there is no value.
    pub const UNSUPPORTED: u8 = 0x10;
    pub const INTEGER: u8 = 0x21;
    pub const BOOLEAN: u8 = 0x22;
    pub const ENUM: u8 = 0x23;
    pub const RESOLUTION: u8 = 0x32;
    pub const RANGE: u8 = 0x33;
    pub const COLLECTION: u8 = 0x34;
    pub const TEXT_IN: u8 = 0x35;
    pub const NAME_IN: u8 = 0x36;
    pub const END_COLLECTION: u8 = 0x37;
    /// This one and those up to 0x5F are text.
    pub const TEXT: u8 = 0x41;
    pub const NAME: u8 = 0x42;
    pub const KEYWORD: u8 = 0x44;
    pub const URI: u8 = 0x45;
    pub const CHARSET: u8 = 0x47;
    pub const LANGUAGE: u8 = 0x48;
    pub const FORMAT: u8 = 0x49;
    pub const MEMBER: u8 = 0x4A;
}

/// So deep may collections lie in each other.
const DEEPEST: usize = 8;
/// The longest value there is: its length has 15 bits.
const LONGEST: usize = 0x7FFF;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// 2.0, but for printers that say they do not know it: those know 1.1.
    pub version: (u8, u8),
    /// In a request what is asked, in an answer how it went.
    pub code: u16,
    /// An answer has the number of its request.
    pub number: u32,
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// One of [`group`].
    pub kind: u8,
    pub attributes: Vec<Attribute>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribute {
    pub name: String,
    pub values: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Integer(i32),
    /// One of a list, by its number.
    Enum(i32),
    Boolean(bool),
    /// From the first to the second.
    Range(i32, i32),
    /// Dots across and down, to the inch if the last number is 3.
    Resolution(i32, i32, u8),
    /// A text of one of the kinds from [`kind::TEXT`] on: a name, an address, a word
    /// out of a list.
    Text(u8, String),
    /// A text of the kind [`kind::TEXT_IN`] or [`kind::NAME_IN`], and before it the
    /// language it is in.
    In(u8, String, String),
    Collection(Vec<Attribute>),
    /// Whatever else there is, with its kind. Without bytes this is also what stands
    /// where there is no value: not known, not supported.
    Other(u8, Vec<u8>),
}

impl Value {
    pub fn keyword(word: &str) -> Self {
        Value::Text(kind::KEYWORD, word.into())
    }

    /// The text, in whatever language.
    pub fn text(&self) -> Option<&str> {
        match self {
            Value::Text(_, text) | Value::In(_, _, text) => Some(text),
            _ => None,
        }
    }

    /// The number, of whatever it is one.
    pub fn number(&self) -> Option<i32> {
        match self {
            Value::Integer(number) | Value::Enum(number) => Some(*number),
            _ => None,
        }
    }
}

impl Message {
    /// The attribute with a name in the first group of that kind.
    pub fn get(&self, kind: u8, name: &str) -> Option<&[Value]> {
        let group = self.groups.iter().find(|group| group.kind == kind)?;
        group.attributes.iter().find(|attribute| attribute.name == name).map(|attribute| &attribute.values[..])
    }

    /// The first text of an attribute.
    pub fn text(&self, kind: u8, name: &str) -> Option<&str> {
        self.get(kind, name)?.first()?.text()
    }

    /// The first number of an attribute.
    pub fn number(&self, kind: u8, name: &str) -> Option<i32> {
        self.get(kind, name)?.first()?.number()
    }

    /// All the texts of an attribute; none if there is no such one.
    pub fn texts(&self, kind: u8, name: &str) -> impl Iterator<Item = &str> {
        self.get(kind, name).unwrap_or_default().iter().filter_map(Value::text)
    }

    /// Adds the bytes to `out`. A document follows right behind them.
    pub fn write(&self, out: &mut Vec<u8>) {
        out.extend([self.version.0, self.version.1]);
        out.extend(self.code.to_be_bytes());
        out.extend(self.number.to_be_bytes());
        for group in &self.groups {
            out.push(group.kind);
            for attribute in &group.attributes {
                // The name is only said once.
                let mut name = &attribute.name[..];
                for value in &attribute.values {
                    write_value(value, name, out);
                    name = "";
                }
            }
        }
        out.push(group::END);
    }

    /// Reads a message, and says how many bytes it takes: a document, if there is one,
    /// begins there.
    pub fn read(bytes: &[u8]) -> Result<(Self, usize), PrintError> {
        let mut parts = Parts { bytes, at: 0 };
        let &[major, minor, high, low, a, b, c, d] = parts.take(8)? else { return Err(PrintError::ENDS) };
        let (code, number) = (u16::from_be_bytes([high, low]), u32::from_be_bytes([a, b, c, d]));
        let mut message = Self { version: (major, minor), code, number, groups: Vec::new() };
        loop {
            let tag = parts.byte()?;
            match tag {
                group::END => return Ok((message, parts.at)),
                0..0x10 => message.groups.push(Group { kind: tag, attributes: Vec::new() }),
                _ => {
                    let attributes = &mut message.groups.last_mut().ok_or(PrintError::CONTRADICTS)?.attributes;
                    let name = parts.text()?;
                    let value = parts.value(tag, 0)?;
                    if !name.is_empty() {
                        attributes.push(Attribute { name, values: alloc::vec![value] });
                    } else {
                        // One value more for the last attribute.
                        attributes.last_mut().ok_or(PrintError::CONTRADICTS)?.values.push(value);
                    }
                }
            }
        }
    }
}

/// Something with its length in front.
fn write_long(bytes: &[u8], out: &mut Vec<u8>) {
    let bytes = &bytes[..bytes.len().min(LONGEST)];
    out.extend((bytes.len() as u16).to_be_bytes());
    out.extend(bytes);
}

fn write_value(value: &Value, name: &str, out: &mut Vec<u8>) {
    let mut long = |kind: u8, bytes: &[u8]| {
        out.push(kind);
        write_long(name.as_bytes(), out);
        write_long(bytes, out);
    };
    match value {
        Value::Integer(number) => long(kind::INTEGER, &number.to_be_bytes()),
        Value::Enum(number) => long(kind::ENUM, &number.to_be_bytes()),
        Value::Boolean(is) => long(kind::BOOLEAN, &[u8::from(*is)]),
        Value::Range(from, to) => long(kind::RANGE, [from.to_be_bytes(), to.to_be_bytes()].as_flattened()),
        Value::Resolution(across, down, unit) => {
            let mut bytes = Vec::from([across.to_be_bytes(), down.to_be_bytes()].as_flattened());
            bytes.push(*unit);
            long(kind::RESOLUTION, &bytes);
        }
        Value::Text(kind, text) => long(*kind, text.as_bytes()),
        Value::In(kind, language, text) => {
            let mut bytes = Vec::new();
            write_long(language.as_bytes(), &mut bytes);
            write_long(text.as_bytes(), &mut bytes);
            long(*kind, &bytes);
        }
        Value::Other(kind, bytes) => long(*kind, bytes),
        Value::Collection(members) => {
            long(kind::COLLECTION, &[]);
            for member in members {
                write_value(&Value::Text(kind::MEMBER, member.name.clone()), "", out);
                member.values.iter().for_each(|value| write_value(value, "", out));
            }
            write_value(&Value::Other(kind::END_COLLECTION, Vec::new()), "", out);
        }
    }
}

/// The bytes of a message, one part after the other.
struct Parts<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Parts<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], PrintError> {
        let taken = self.bytes[self.at..].get(..count).ok_or(PrintError::ENDS)?;
        self.at += count;
        Ok(taken)
    }

    fn byte(&mut self) -> Result<u8, PrintError> {
        Ok(self.take(1)?[0])
    }

    /// Something with its length in front.
    fn long(&mut self) -> Result<&'a [u8], PrintError> {
        let &[high, low] = self.take(2)? else { return Err(PrintError::ENDS) };
        self.take(usize::from(u16::from_be_bytes([high, low])))
    }

    /// A text. Bytes that are none are shown as such.
    fn text(&mut self) -> Result<String, PrintError> {
        Ok(String::from_utf8_lossy(self.long()?).into_owned())
    }

    /// A value of that kind, behind its name.
    fn value(&mut self, kind: u8, depth: usize) -> Result<Value, PrintError> {
        let bytes = self.long()?;
        // Whatever has another length than its kind is there, but nothing can be made of
        // it; so it is with the odd values some printers send.
        let number = |at: usize| bytes[at..].first_chunk().map_or(0, |&number| i32::from_be_bytes(number));
        Ok(match (kind, bytes.len()) {
            (kind::INTEGER, 4) => Value::Integer(number(0)),
            (kind::ENUM, 4) => Value::Enum(number(0)),
            (kind::BOOLEAN, 1) => Value::Boolean(bytes[0] != 0),
            (kind::RANGE, 8) => Value::Range(number(0), number(4)),
            (kind::RESOLUTION, 9) => Value::Resolution(number(0), number(4), bytes[8]),
            (kind::TEXT_IN | kind::NAME_IN, _) => {
                let mut inside = Parts { bytes, at: 0 };
                match (inside.text(), inside.text()) {
                    (Ok(language), Ok(text)) if inside.at == bytes.len() => Value::In(kind, language, text),
                    _ => Value::Other(kind, bytes.into()),
                }
            }
            (kind::COLLECTION, _) => Value::Collection(self.members(depth)?),
            (kind::END_COLLECTION | kind::MEMBER, _) => return Err(PrintError::CONTRADICTS),
            (0x40..0x60, _) => Value::Text(kind, String::from_utf8_lossy(bytes).into_owned()),
            _ => Value::Other(kind, bytes.into()),
        })
    }

    /// What is in a collection, up to its end.
    fn members(&mut self, depth: usize) -> Result<Vec<Attribute>, PrintError> {
        if depth == DEEPEST {
            return Err(PrintError::NotSupported(t!("too many lists within each other")));
        }
        let mut members: Vec<Attribute> = Vec::new();
        loop {
            let kind = self.byte()?;
            if !self.long()?.is_empty() {
                return Err(PrintError::CONTRADICTS);
            }
            match kind {
                kind::END_COLLECTION => {
                    self.long()?;
                    return Ok(members);
                }
                kind::MEMBER => members.push(Attribute { name: self.text()?, values: Vec::new() }),
                0x10.. => {
                    let value = self.value(kind, depth + 1)?;
                    members.last_mut().ok_or(PrintError::CONTRADICTS)?.values.push(value);
                }
                _ => return Err(PrintError::CONTRADICTS),
            }
        }
    }
}
