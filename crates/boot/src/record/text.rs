//! The boot record as the bytes of its file.

use alloc::format;
use alloc::string::String;
use core::fmt;

use super::{LONGEST_WAIT, Once, Record, version_of};
use crate::sector::{self, SECTOR_BYTES, SectorError};

/// The length of the file: one sector.
pub const RECORD_BYTES: usize = SECTOR_BYTES;

/// What the first line says, before the number of the format. The number only
/// changes when an older version would do something wrong with the record; a
/// line more is no reason.
const FIRST_LINE: &str = "DuffOS boot record ";
const FORMAT: u32 = 1;

/// How many bytes of lines this version does not know are kept. Together with
/// all others at their longest they fit into the file.
pub(super) const UNKNOWN_BYTES: usize = 166;

/// Why a record cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordError {
    /// The file has another length than a record.
    Length(usize),
    /// It does not begin like one, or is not text.
    NoRecord,
    /// It is one of a later version, which this one cannot read.
    Format(u32),
    /// The checksum is wrong or missing.
    Checksum,
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecordError::Length(bytes) => write!(f, "it has {bytes} bytes and not {RECORD_BYTES}"),
            RecordError::NoRecord => f.write_str("it is not a boot record"),
            RecordError::Format(format) => write!(f, "it is of a later kind ({format})"),
            RecordError::Checksum => f.write_str("its checksum is wrong"),
        }
    }
}

impl From<SectorError> for RecordError {
    fn from(error: SectorError) -> Self {
        match error {
            SectorError::Length(bytes) => RecordError::Length(bytes),
            SectorError::Another => RecordError::NoRecord,
            SectorError::Kind(kind) => RecordError::Format(kind),
            SectorError::Checksum => RecordError::Checksum,
        }
    }
}

impl Once {
    const ALL: [(Self, &'static str); 5] = [
        (Self::Safe, "safe"),
        (Self::Recovery, "recovery"),
        (Self::Choices, "choices"),
        (Self::Previous, "previous"),
        (Self::Check, "check"),
    ];

    pub(crate) fn word(self) -> &'static str {
        Self::ALL.iter().find(|(once, _)| *once == self).map_or("", |(_, word)| word)
    }

    pub(crate) fn from_word(word: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, known)| *known == word).map(|(once, _)| *once)
    }
}

impl Record {
    /// Reads a record.
    pub fn parse(bytes: &[u8]) -> Result<Self, RecordError> {
        let mut record = Self::default();
        for line in sector::lines(bytes, FIRST_LINE, FORMAT)? {
            record.take_line(line);
        }
        Ok(record)
    }

    /// Takes what a line says. Something that makes no sense says nothing.
    fn take_line(&mut self, line: &str) {
        let (key, value) = sector::split(line);
        match key {
            "current" => self.current = version_of(value),
            "previous" => self.previous = version_of(value),
            "trying" => self.trying = version_of(value),
            "tried" => self.tried = version_of(value),
            "failed" => self.failed = version_of(value),
            "unfinished" => self.unfinished = value.parse().unwrap_or(0),
            "once" => self.once = Once::from_word(value),
            "wait" => self.wait = value.parse().map_or(0, |seconds: u8| seconds.min(LONGEST_WAIT)),
            "entry" => self.entry_wanted = value == "wanted",
            "root" => self.root = value.parse().ok(),
            "oldest" => self.oldest = version_of(value),
            "" => {}
            _ if self.unknown.len() + line.trim_end().len() < UNKNOWN_BYTES => {
                self.unknown.push_str(line.trim_end());
                self.unknown.push('\n');
            }
            _ => {}
        }
    }

    /// The bytes of the file.
    pub fn bytes(&self) -> [u8; RECORD_BYTES] {
        fn or_nothing(version: &Option<String>) -> &str {
            version.as_deref().unwrap_or("")
        }
        let mut text = format!("{FIRST_LINE}{FORMAT}\n");
        let root = self.root.map(|root| format!("{root}")).unwrap_or_default();
        for (key, value) in [
            ("current", or_nothing(&self.current)),
            ("previous", or_nothing(&self.previous)),
            ("trying", or_nothing(&self.trying)),
            ("tried", or_nothing(&self.tried)),
            ("failed", or_nothing(&self.failed)),
            ("unfinished", &format!("{}", self.unfinished)),
            ("once", self.once.map_or("", Once::word)),
            ("wait", &format!("{}", self.wait)),
            ("entry", if self.entry_wanted { "wanted" } else { "done" }),
            ("root", &root),
            ("oldest", or_nothing(&self.oldest)),
        ] {
            sector::add_line(&mut text, key, value);
        }
        text.push_str(&self.unknown);
        // It always fits: versions have at most 24 bytes, and what is unknown
        // has its share.
        sector::sealed(text)
    }
}
