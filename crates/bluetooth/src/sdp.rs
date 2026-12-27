//! Asking a device what it is.
//!
//! A device keeps records of what it can do and hands them out on a channel for
//! that (Service Discovery Protocol, volume 3, part B of the specification). The
//! record of a keyboard or a mouse has its report descriptor in it, which says
//! what its reports mean, and how it wants to be treated (Human Interface Device
//! Profile, section 5.3).

use alloc::vec::Vec;

use crate::bytes::Reader;

/// The most bytes of records that are read from a device. Those of a keyboard
/// have about six hundred.
const MAX_RECORDS_BYTES: usize = 16 * 1024;
/// The longest report descriptor that is kept: it is stored with the key of the
/// device, and has to fit there (see [`crate::Bond::to_lines`]). Those of touch
/// screens have about a thousand bytes.
pub(crate) const MAX_DESCRIPTOR_BYTES: usize = 4096;

const ERROR: u8 = 0x01;
const SEARCH: u8 = 0x06;
const SEARCH_ANSWER: u8 = 0x07;

/// Where an answer goes on is said with this many bytes at most.
const MAX_CONTINUATION_BYTES: usize = 16;

/// What this computer asks for: the records of whatever is a human interface
/// device, everything in them, as long as they are.
const QUESTION: [u8; 14] = [
    // A list of services with one in it, by its short number.
    0x35, 0x03, 0x19, 0x11, 0x24, //
    // The most bytes in one answer. The device sends fewer, since a frame has
    // room for fewer.
    0xFF, 0xFF, //
    // A list of numbers of attributes with one range in it: from the first to
    // the last.
    0x35, 0x05, 0x0A, 0x00, 0x00, 0xFF, 0xFF,
];

/// Numbers of attributes in the record.
mod attribute {
    /// The device comes back by itself when it is used again.
    pub const CALLS_BACK: u16 = 0x0205;
    pub const VIRTUAL_CABLE: u16 = 0x0204;
    pub const DESCRIPTORS: u16 = 0x0206;
    pub const LOST_AFTER: u16 = 0x020C;
    pub const BOOT_PROTOCOL: u16 = 0x020E;
}

/// What a keyboard or a mouse says of itself.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Record {
    /// What its reports mean, for [`duffos_hid::parse`]. Empty if it did not say.
    pub descriptor: Vec<u8>,
    /// It also knows the plain reports that all keyboards and mice share.
    pub has_boot_protocol: bool,
    /// It comes back by itself when it is used after a pause. One that does not
    /// has to be called.
    pub calls_back: bool,
    /// It belongs to one computer at a time and can be told that this is over.
    pub has_virtual_cable: bool,
    /// After how long without a sign of it the connection is to be over, in units of
    /// 0.625 ms, if it has said that.
    pub lost_after: Option<u16>,
}

/// How a question goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// This is to be sent next.
    Ask(Vec<u8>),
    /// All was said. `None` if the device is no human interface device, or if
    /// what it said cannot be understood.
    Done(Option<Record>),
}

/// The question that is put to a device, and the parts of the answer so far.
#[derive(Debug, Default)]
pub(crate) struct Question {
    /// Counts what was asked.
    number: u16,
    records: Vec<u8>,
}

impl Question {
    /// What to send first.
    pub(crate) fn begin(&mut self) -> Vec<u8> {
        self.ask(&[])
    }

    /// Asks for the part of the answer that a device has marked with
    /// `continuation`.
    fn ask(&mut self, continuation: &[u8]) -> Vec<u8> {
        self.number = self.number.wrapping_add(1);
        let mut question = [&QUESTION[..], &[continuation.len() as u8], continuation].concat();
        let length = (question.len() as u16).to_be_bytes();
        question.splice(0..0, [&[SEARCH][..], &self.number.to_be_bytes(), &length].concat());
        question
    }

    /// Takes an answer. `None` if it is not the one to what was asked last.
    pub(crate) fn on_answer(&mut self, answer: &[u8]) -> Option<Step> {
        let mut reader = Reader::new(answer);
        let [kind, number @ ..] = reader.array::<3>()?;
        if number != self.number.to_be_bytes() {
            return None;
        }
        let step = match kind {
            SEARCH_ANSWER => self.on_part(reader),
            ERROR => None,
            _ => return None,
        };
        Some(step.unwrap_or(Step::Done(None)))
    }

    /// Takes a part of the records. `None` if it makes no sense.
    fn on_part(&mut self, mut reader: Reader) -> Option<Step> {
        let length = u16::from_be_bytes(reader.array()?);
        let mut reader = Reader::new(reader.take(length.into())?);
        let length = u16::from_be_bytes(reader.array()?);
        let part = reader.take(length.into())?;
        let length = usize::from(reader.byte()?);
        let continuation = reader.take(length)?;
        if self.records.len() + part.len() > MAX_RECORDS_BYTES || length > MAX_CONTINUATION_BYTES {
            return None;
        }
        self.records.extend_from_slice(part);
        if continuation.is_empty() {
            return Some(Step::Done(find_record(&self.records)));
        }
        // An answer that goes on and on without saying anything has no end.
        (!part.is_empty()).then(|| Step::Ask(self.ask(continuation)))
    }
}

/// One value of a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Value<'a> {
    /// A number without a sign, if it has no more than 32 bits.
    Number(u32),
    Bool(bool),
    Text(&'a [u8]),
    List(Values<'a>),
    /// Something that is not needed here.
    Other,
}

/// Values one behind the other. It ends where they end, or where one is not
/// there whole. What is in a list is only looked at when somebody asks for it, so
/// it does not matter how deep a device puts lists into lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Values<'a>(&'a [u8]);

impl<'a> Iterator for Values<'a> {
    type Item = Value<'a>;

    fn next(&mut self) -> Option<Value<'a>> {
        /// The kinds, in the upper five bits of the first byte.
        const NOTHING: u8 = 0;
        const NUMBER: u8 = 1;
        const TEXT: u8 = 4;
        const BOOL: u8 = 5;
        const LIST: u8 = 6;
        let mut reader = Reader::new(self.0);
        let first = reader.byte()?;
        let kind = first >> 3;
        // The lower three say how long it is, or how long the number is that
        // says it.
        let length = match first & 7 {
            0 if kind == NOTHING => 0,
            power @ 0..=4 => 1 << power,
            5 => reader.byte()?.into(),
            6 => u16::from_be_bytes(reader.array()?).into(),
            _ => usize::try_from(u32::from_be_bytes(reader.array()?)).ok()?,
        };
        let bytes = reader.take(length)?;
        self.0 = reader.rest();
        Some(match (kind, bytes) {
            (NUMBER, &[a]) => Value::Number(a.into()),
            (NUMBER, &[a, b]) => Value::Number(u16::from_be_bytes([a, b]).into()),
            (NUMBER, &[a, b, c, d]) => Value::Number(u32::from_be_bytes([a, b, c, d])),
            (BOOL, &[flag]) => Value::Bool(flag != 0),
            (TEXT, text) => Value::Text(text),
            (LIST, list) => Value::List(Values(list)),
            _ => Value::Other,
        })
    }
}

impl<'a> Values<'a> {
    /// The lists among the values.
    fn lists(self) -> impl Iterator<Item = Values<'a>> {
        self.filter_map(|value| match value {
            Value::List(list) => Some(list),
            _ => None,
        })
    }
}

/// Finds the first record that has something to say about reports, in a list of
/// lists, each with the number of an attribute and its value in turns.
fn find_record(records: &[u8]) -> Option<Record> {
    let all = Values(records).lists().next()?;
    all.lists().filter_map(read_record).next()
}

fn read_record(mut values: Values) -> Option<Record> {
    let mut record = Record::default();
    while let (Some(Value::Number(number)), Some(value)) = (values.next(), values.next()) {
        match (u16::try_from(number).ok()?, value) {
            (attribute::CALLS_BACK, Value::Bool(yes)) => record.calls_back = yes,
            (attribute::VIRTUAL_CABLE, Value::Bool(yes)) => record.has_virtual_cable = yes,
            (attribute::BOOT_PROTOCOL, Value::Bool(yes)) => record.has_boot_protocol = yes,
            (attribute::LOST_AFTER, Value::Number(slots)) => record.lost_after = u16::try_from(slots).ok(),
            (attribute::DESCRIPTORS, Value::List(list)) => record.descriptor = find_descriptor(list).unwrap_or_default(),
            _ => {}
        }
    }
    (record.has_boot_protocol || !record.descriptor.is_empty()).then_some(record)
}

/// The report descriptor in the list of descriptors of a device: each is a list of
/// what kind it is and its bytes.
fn find_descriptor(list: Values) -> Option<Vec<u8>> {
    /// The number of report descriptors, the same as with USB.
    const REPORT: u32 = 0x22;
    let mut descriptors = list.lists().filter_map(|mut values| match (values.next(), values.next()) {
        (Some(Value::Number(REPORT)), Some(Value::Text(bytes))) => Some(bytes),
        _ => None,
    });
    descriptors.next().filter(|bytes| bytes.len() <= MAX_DESCRIPTOR_BYTES).map(<[u8]>::to_vec)
}
