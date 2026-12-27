//! Keyboards, mice and touchpads on an I2C bus: how their reports get over it.
//!
//! What such a device reports, and how it describes that, is the same as on USB
//! (`duffos-hid`). USB has requests of its own for the rest; I2C knows nothing but
//! writing and reading, so Microsoft has written down what has to be written for each of
//! them (HID over I2C Protocol Specification, version 1.00). The device has a handful of
//! registers with numbers of 16 bits, and the first thing that is read from it, the
//! [`Descriptor`], says which numbers. Where that one is, only the tables of the
//! firmware know ([`HID_DESCRIPTOR`]).
//!
//! * A [`Request`] is what is written: a command such as to reset itself, or what stands
//!   before a report that is sent.
//! * Whatever the device answers with a report begins with a length of two bytes, which
//!   counts itself ([`answer`]). A length of zero says that there is no news.
//!
//! A device pulls a line of its own when it has something to report. In most laptops that
//! line ends at a chip that every chipset has another of, for which there is no driver, so
//! the device has to be asked again and again ([`Pace`]). The standard does not say what it does
//! then. It answers that there is no news, or it answers nothing at all, which reads as a length
//! of 0xFFFF: the wire is high when nobody pulls it. Or it does not even listen to its address.
//! None of that is a fault, and some pads do it each time. Other lengths that cannot be are, and
//! somebody who answers with nothing else is not asked for ever ([`Trust`]).

use core::fmt;

use crate::designware::Fault;

mod talk;

pub use talk::{Bus, Trouble};

/// The question to the device in the tables of the firmware in which register its
/// descriptor is: the number of the maker, the revision, and the number of the question.
pub const HID_DESCRIPTOR: (&str, u64, u64) = ("3CDFF6F7-4267-4555-AD05-B30A3D8938DE", 1, 1);
/// The names of such devices in those tables.
pub const NAMES: [&str; 2] = ["PNP0C50", "ACPI0C50"];

/// How long the descriptor is.
pub const DESCRIPTOR_BYTES: usize = 30;
/// Before each report stands how long it is.
pub const LENGTH_BYTES: usize = 2;
/// The only version there is.
const VERSION: u16 = 0x0100;

/// What a device says about how it can be talked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Descriptor {
    /// Where its report descriptor is, and how long that is.
    pub report_descriptor: u16,
    pub report_descriptor_bytes: u16,
    /// The longest of its reports, with the length before it.
    pub longest_input: u16,
    /// Where reports go that it is sent. If there is no such place they are sent with a
    /// command.
    pub output: Option<u16>,
    command: u16,
    data: u16,
    pub vendor: u16,
    pub product: u16,
}

/// Why something is no such descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DescriptorFault {
    /// It says that it has another length.
    Length(u16),
    Version(u16),
    /// It has no report descriptor, or no room for a report.
    NothingToReport,
}

impl fmt::Display for DescriptorFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DescriptorFault::Length(bytes) => write!(f, "a length of {bytes} bytes instead of {DESCRIPTOR_BYTES}"),
            DescriptorFault::Version(version) => write!(f, "version {:x}.{:02x} of the protocol, which is not known", version >> 8, version & 0xFF),
            DescriptorFault::NothingToReport => f.write_str("no reports"),
        }
    }
}

impl Descriptor {
    pub fn parse(bytes: &[u8; DESCRIPTOR_BYTES]) -> Result<Self, DescriptorFault> {
        let word = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        if usize::from(word(0)) != DESCRIPTOR_BYTES {
            return Err(DescriptorFault::Length(word(0)));
        }
        if word(2) != VERSION {
            return Err(DescriptorFault::Version(word(2)));
        }
        let descriptor = Self {
            report_descriptor_bytes: word(4),
            report_descriptor: word(6),
            // The register for reports stands at 8. They are read without naming it.
            longest_input: word(10),
            output: (word(14) > LENGTH_BYTES as u16).then_some(word(12)),
            command: word(16),
            data: word(18),
            vendor: word(20),
            product: word(22),
        };
        if descriptor.report_descriptor_bytes == 0 || descriptor.longest_input <= LENGTH_BYTES as u16 {
            return Err(DescriptorFault::NothingToReport);
        }
        Ok(descriptor)
    }

    /// How many bytes are read when a report is fetched: as many as the device says that its longest
    /// has, which is what the standard asks for. `described` is the longest that its report
    /// descriptor speaks of, without the length before it, and `most` as many as anybody wants to read.
    pub fn input_bytes(&self, described: usize, most: usize) -> usize {
        usize::from(self.longest_input).max(LENGTH_BYTES + described).min(most)
    }

    /// A command without anything behind it. `low` is what the command is about.
    fn command(&self, what: u8, low: u8) -> Request {
        let mut request = Request::default();
        request.word(self.command);
        request.byte(low);
        request.byte(what);
        request
    }

    /// The device begins anew. When it is done it says that there is no news.
    pub fn reset(&self) -> Request {
        self.command(command::RESET, 0)
    }

    /// The device works, or saves power until it is told to work again.
    pub fn set_power(&self, on: bool) -> Request {
        self.command(command::SET_POWER, if on { 0 } else { 1 })
    }

    /// A command about a report, up to the register that the report goes through.
    fn about_report(&self, what: u8, kind: Kind, number: u8) -> Request {
        /// Behind the command there is a byte for a number that has no room in it.
        const LONG: u8 = 0x0F;
        let mut request = self.command(what, (kind as u8) << 4 | number.min(LONG));
        if number >= LONG {
            request.byte(number);
        }
        request.word(self.data);
        request
    }

    /// Asks for the report with this number, which is zero if the reports have none. The
    /// answer is read in the same transfer ([`answer`]).
    pub fn get_report(&self, kind: Kind, number: u8) -> Request {
        self.about_report(command::GET_REPORT, kind, number)
    }

    /// What is written before a report of `bytes` bytes that the device is sent. If the
    /// reports have numbers, the number is the first of them. `None` if the length has no room
    /// for it.
    pub fn set_report(&self, kind: Kind, number: u8, bytes: usize) -> Option<Request> {
        let length = length_of(bytes)?;
        let mut request = match (kind, self.output) {
            (Kind::Output, Some(register)) => {
                let mut request = Request::default();
                request.word(register);
                request
            }
            _ => self.about_report(command::SET_REPORT, kind, number),
        };
        request.word(length);
        Some(request)
    }
}

/// The length that stands before a report of so many bytes.
fn length_of(bytes: usize) -> Option<u16> {
    u16::try_from(bytes.checked_add(LENGTH_BYTES)?).ok()
}

mod command {
    pub const RESET: u8 = 1;
    pub const GET_REPORT: u8 = 2;
    pub const SET_REPORT: u8 = 3;
    pub const SET_POWER: u8 = 8;
}

/// The kinds of reports that are asked for or sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// What the device is sent, such as the lights of a keyboard.
    Output = 2,
    /// What it can say about itself or be told.
    Feature = 3,
}

/// Something that is written to a device: at most the register for commands, a command with
/// a long number, the register for data and a length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Request {
    bytes: [u8; Self::LONGEST],
    len: usize,
}

impl Request {
    pub const LONGEST: usize = 9;

    /// The register that is read.
    pub fn register(register: u16) -> Self {
        let mut request = Self::default();
        request.word(register);
        request
    }

    fn byte(&mut self, byte: u8) {
        self.bytes[self.len] = byte;
        self.len += 1;
    }

    fn word(&mut self, word: u16) {
        word.to_le_bytes().into_iter().for_each(|byte| self.byte(byte));
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

/// What a device has answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer<'a> {
    /// There is no news.
    Nothing,
    Report(&'a [u8]),
    /// A length that cannot be.
    Rubbish(u16),
}

/// Reads what a device has answered, which begins with its length. There can be more bytes
/// behind it, with which the device has only filled up what was asked for.
pub fn answer(bytes: &[u8]) -> Answer<'_> {
    /// How it reads when nobody pulls the wire.
    const NOBODY: u16 = u16::MAX;
    let Some((&length, rest)) = bytes.split_first_chunk() else {
        return Answer::Nothing;
    };
    let length = u16::from_le_bytes(length);
    match length {
        // A report of no bytes says nothing either.
        0 | NOBODY | 2 => Answer::Nothing,
        _ => match usize::from(length).checked_sub(LENGTH_BYTES).and_then(|bytes| rest.get(..bytes)) {
            Some(report) => Answer::Report(report),
            None => Answer::Rubbish(length),
        },
    }
}

/// How often a device is asked that has no line to say that there is something. That takes
/// about a millisecond on the bus each time, and a processor that rests has to wake for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    heard_ms: u64,
}

impl Pace {
    /// As long as somebody is at it.
    pub const QUICK_MS: u64 = 10;
    const SLOW_MS: u64 = 30;
    /// When power is to be saved and nobody has been at it for long. The first touch is seen
    /// a tenth of a second late then; the device keeps its report meanwhile.
    const RARE_MS: u64 = 100;
    /// So long after a report somebody is still at it. A finger that touches a pad has it
    /// report about every hundredth of a second.
    const AT_IT_MS: u64 = 200;
    const LONG_MS: u64 = 60_000;

    pub fn new(now_ms: u64) -> Self {
        Self { heard_ms: now_ms }
    }

    /// A report has come.
    pub fn heard(&mut self, now_ms: u64) {
        self.heard_ms = now_ms;
    }

    /// In how many milliseconds the device is to be asked again.
    pub fn next_ms(&self, now_ms: u64, saves_power: bool) -> u64 {
        match now_ms.saturating_sub(self.heard_ms) {
            0..Self::AT_IT_MS => Self::QUICK_MS,
            Self::LONG_MS.. if saves_power => Self::RARE_MS,
            _ => Self::SLOW_MS,
        }
    }
}

/// Why a device was asked for a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Occasion {
    /// It has pulled its line.
    Called,
    /// It has a line and has not pulled it. An interrupt can get lost.
    InCase,
    /// It has no line, so nobody knows whether there is something.
    NoLine,
}

/// Whether it is worth going on with a device. It is kept as long as anybody has to do with the
/// device, also when that is started anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Trust {
    /// So many times in a row it has answered wrongly, and so many times in a way that is
    /// nothing to hold against it.
    wrong: u32,
    excused: u32,
    /// How often it has reported something since it was started, and how often it was started anew.
    reports: u32,
    starts: u32,
}

/// What to do about a device that does not answer as it should.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It happens.
    GoOn,
    /// It may be gone. Ask it for something that it always has to answer, and say what came of it
    /// ([`Trust::right`], [`Trust::is_gone`]).
    Ask,
    /// It has worked, so it is started once more.
    StartAnew,
    GiveUp,
}

impl Trust {
    /// So often in a row it may go wrong.
    pub const MOST: u32 = 50;
    /// So often it is started anew. One that needs it again and again is broken.
    const MOST_STARTS: u32 = 5;
    /// Whoever has reported so much since is as good as one that was never started anew. That is some
    /// ten seconds with a finger on the pad.
    const MANY_REPORTS: u32 = 1_000;

    /// The device has answered as it should, with a report or that there is none.
    pub fn right(&mut self, is_report: bool) {
        (self.wrong, self.excused) = (0, 0);
        if is_report {
            self.reports = self.reports.saturating_add(1);
        }
        if self.reports >= Self::MANY_REPORTS {
            self.starts = 0;
        }
    }

    /// It has not. How one behaves that is asked although it has not called is written nowhere:
    /// some answer nonsense then, and others do not even listen, which without a line happens each
    /// time that there is no news. So that says nothing about the device, but that it is there has
    /// to be seen some other way now and then.
    pub fn wrong(&mut self, occasion: Occasion, trouble: &Trouble) -> Verdict {
        let is_excused = match occasion {
            Occasion::Called => false,
            Occasion::InCase => true,
            Occasion::NoLine => matches!(trouble, Trouble::Bus(Fault::NobodyAnswers(_))),
        };
        if is_excused {
            self.excused += 1;
            return if self.excused.is_multiple_of(Self::MOST) { Verdict::Ask } else { Verdict::GoOn };
        }
        self.wrong += 1;
        if self.wrong < Self::MOST { Verdict::GoOn } else { self.is_gone() }
    }

    /// It is there no more, or it might as well not be.
    pub fn is_gone(&mut self) -> Verdict {
        if self.reports == 0 || self.starts == Self::MOST_STARTS {
            return Verdict::GiveUp;
        }
        *self = Self { starts: self.starts + 1, ..Self::default() };
        Verdict::StartAnew
    }
}

#[cfg(test)]
mod tests;
