//! The boot record as the bytes of its file.

use alloc::format;
use alloc::string::String;
use core::fmt;

use duffos_fs::crc::crc32;

use super::{LONGEST_WAIT, Once, Record, version_of};

/// The length of the file: one sector.
pub const RECORD_BYTES: usize = 512;

/// What the first line says, before the number of the format. The number only
/// changes when an older version would do something wrong with the record; a
/// line more is no reason.
const FIRST_LINE: &str = "DuffOS boot record ";
const FORMAT: u32 = 1;
/// What the last line begins with.
const CHECK: &str = "check =";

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

impl Once {
    const ALL: [(Self, &'static str); 5] = [
        (Self::Safe, "safe"),
        (Self::Recovery, "recovery"),
        (Self::Choices, "choices"),
        (Self::Previous, "previous"),
        (Self::Check, "check"),
    ];

    fn word(self) -> &'static str {
        Self::ALL.iter().find(|(once, _)| *once == self).map_or("", |(_, word)| word)
    }

    fn from_word(word: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, known)| *known == word).map(|(once, _)| *once)
    }
}

impl Record {
    /// Reads a record.
    pub fn parse(bytes: &[u8]) -> Result<Self, RecordError> {
        if bytes.len() != RECORD_BYTES {
            return Err(RecordError::Length(bytes.len()));
        }
        // The first line is looked at first, so that whoever finds something
        // else there is told so, whatever follows.
        let format = bytes.strip_prefix(FIRST_LINE.as_bytes()).ok_or(RecordError::NoRecord)?;
        let digits = format.iter().position(|byte| !byte.is_ascii_digit()).unwrap_or(format.len());
        let format = str::from_utf8(&format[..digits]).ok().and_then(|digits| digits.parse().ok());
        match format {
            Some(FORMAT) => {}
            Some(format) => return Err(RecordError::Format(format)),
            None => return Err(RecordError::NoRecord),
        }

        let text = str::from_utf8(bytes).map_err(|_| RecordError::Checksum)?;
        let mut record = Self::default();
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            if let Some(sum) = line.strip_prefix(CHECK) {
                let sum = sum.trim();
                let is_right = sum.len() == 8 && u32::from_str_radix(sum, 16) == Ok(crc32(&bytes[..at]));
                let is_last = text[at + line.len()..].trim().is_empty();
                return if is_right && is_last { Ok(record) } else { Err(RecordError::Checksum) };
            }
            if at > 0 {
                record.take_line(line);
            }
            at += line.len();
        }
        Err(RecordError::Checksum)
    }

    /// Takes what a line says. Something that makes no sense says nothing.
    fn take_line(&mut self, line: &str) {
        let (key, value) = line.split_once('=').unwrap_or((line, ""));
        let value = value.trim();
        match key.trim() {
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
            text.push_str(key);
            text.push_str(if value.is_empty() { " =" } else { " = " });
            text.push_str(value);
            text.push('\n');
        }
        text.push_str(&self.unknown);
        let sum = crc32(text.as_bytes());
        text.push_str(&format!("{CHECK} {sum:08X}\n"));

        // It always fits: versions have at most 24 bytes, and what is unknown
        // has its share.
        let mut bytes = [b' '; RECORD_BYTES];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        bytes
    }
}
