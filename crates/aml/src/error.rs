//! What can go wrong, and where.

use alloc::string::String;
use core::fmt;

use crate::host::{Fault, Space};
use crate::name::Path;

/// What went wrong.
///
/// Nearly all of these are faults of the table: it comes from the maker of
/// the computer, and whoever asked for something can only do without it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// The table ends in the middle of something, or the part of it does that
    /// was being read.
    CutOff,
    /// A byte that begins nothing the specification knows.
    UnknownOpcode(u16),
    /// A name without letters, or one that goes up beyond the root.
    BadName,
    /// A part that says it is shorter than what is already in it.
    BadLength,
    /// Nothing has this name.
    NotFound(Path),
    /// Something else has this name already.
    Exists(Path),
    /// One kind of thing where another is needed.
    WrongKind { wanted: &'static str, found: &'static str },
    /// An index behind the end of a buffer, a text or a package.
    BeyondEnd { index: u64, length: usize },
    /// A value nothing can be done with; the text says which.
    BadValue(&'static str),
    /// A value is needed, and there is none.
    NoValue,
    /// A reference to something that is not there any more.
    Gone,
    /// This does not belong where it stands.
    Misplaced(&'static str),
    /// The host did not read or write something for the table.
    Access { space: Space, address: u64, fault: Fault },
    /// The lock that the firmware shares with the system could not be had.
    LockedOut,
    /// The specification knows it, this interpreter does not.
    Unsupported(&'static str),
    /// The firmware itself says that something is badly wrong.
    Fatal { kind: u8, code: u32, argument: u64 },
    /// [`Limits::steps`](crate::Limits::steps) was reached.
    TooManySteps,
    /// Too much inside of each other: [`Limits::depth`](crate::Limits::depth),
    /// packages in packages, or names below names.
    TooDeep,
    /// An object above [`Limits::object_bytes`](crate::Limits::object_bytes).
    TooLarge,
    /// [`Limits::memory_bytes`](crate::Limits::memory_bytes) was reached, or
    /// the computer has no more.
    OutOfMemory,
    /// [`Limits::time_ms`](crate::Limits::time_ms) is over.
    TooLong,
    /// More tables than can be told apart.
    TooManyTables,
}

impl Why {
    /// Whether the evaluation as a whole has used up what it may use, so that
    /// nothing after this can be tried either.
    pub(crate) fn ends_everything(&self) -> bool {
        matches!(self, Why::TooManySteps | Why::OutOfMemory | Why::TooLong | Why::Fatal { .. })
    }
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Why::CutOff => f.write_str("the table ends in the middle of something"),
            Why::UnknownOpcode(code) => write!(f, "the opcode {code:#04x} is not known"),
            Why::BadName => f.write_str("this is no name"),
            Why::BadLength => f.write_str("a part is shorter than what is in it"),
            Why::NotFound(path) => write!(f, "{path} names nothing"),
            Why::Exists(path) => write!(f, "{path} is there already"),
            Why::WrongKind { wanted, found } => write!(f, "{found} where {wanted} is needed"),
            Why::BeyondEnd { index, length } => write!(f, "index {index} of something with a length of {length}"),
            Why::BadValue(what) => f.write_str(what),
            Why::NoValue => f.write_str("there is no value where one is needed"),
            Why::Gone => f.write_str("a reference to something that is not there any more"),
            Why::Misplaced(what) => write!(f, "{what} does not belong here"),
            Why::Access { space, address, fault } => {
                let fault = match fault {
                    Fault::NoSuchSpace => "there is no way to it",
                    Fault::Refused => "a table has no business there",
                    Fault::TimedOut => "it does not answer",
                };
                write!(f, "{space} {address:#x}: {fault}")
            }
            Why::LockedOut => f.write_str("the firmware does not give back the lock it shares with the system"),
            Why::Unsupported(what) => write!(f, "{what} is not supported"),
            Why::Fatal { kind, code, argument } => {
                write!(f, "the firmware reports a fatal error (type {kind:#x}, code {code:#x}, argument {argument:#x})")
            }
            Why::TooManySteps => f.write_str("it takes too many steps"),
            Why::TooDeep => f.write_str("too much inside of each other"),
            Why::TooLarge => f.write_str("an object is too large"),
            Why::OutOfMemory => f.write_str("it takes too much memory"),
            Why::TooLong => f.write_str("it takes too long"),
            Why::TooManyTables => f.write_str("there are too many tables"),
        }
    }
}

/// Where in the tables something happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    /// The table, as whoever loaded it called it.
    pub table: String,
    /// Counted from the beginning of the table with its header, as in a dump.
    pub offset: u32,
    /// The method that was running; none while a table is loaded.
    pub method: Option<String>,
}

impl fmt::Display for Spot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.method {
            Some(method) => write!(f, "{method}, {} at {:#x}", self.table, self.offset),
            None => write!(f, "{} at {:#x}", self.table, self.offset),
        }
    }
}

/// What went wrong and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub why: Why,
    /// Not there if it happened before a table was looked at.
    pub spot: Option<Spot>,
}

impl From<Why> for Error {
    fn from(why: Why) -> Error {
        Error { why, spot: None }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.spot {
            Some(spot) => write!(f, "{} ({spot})", self.why),
            None => write!(f, "{}", self.why),
        }
    }
}

impl core::error::Error for Error {}
