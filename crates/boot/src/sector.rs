//! A file that is one sector of text.
//!
//! A disk writes a sector as a whole or not at all: after a power cut there is the old
//! text or the new one. The first line says what the file is and of which kind, the last
//! one has a checksum of everything above it, and blanks fill the rest. The boot record
//! ([`crate::record`]), the settings for the start ([`crate::settings`]) and what the next
//! start is asked for ([`crate::next`]) are such files.

use alloc::format;
use alloc::string::String;
use core::fmt;

use duffos_fs::crc::crc32;

/// The length of such a file.
pub const SECTOR_BYTES: usize = 512;

/// What the last line begins with.
const CHECK: &str = "check =";

/// Why such a file cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectorError {
    /// The file has another length.
    Length(usize),
    /// It does not begin like one of its name.
    Another,
    /// It is of this kind, which another version of DuffOS writes.
    Kind(u32),
    /// The checksum is wrong or missing.
    Checksum,
}

impl fmt::Display for SectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SectorError::Length(bytes) => write!(f, "it has {bytes} bytes and not {SECTOR_BYTES}"),
            SectorError::Another => f.write_str("it is something else"),
            SectorError::Kind(kind) => write!(f, "another version of DuffOS has written it (kind {kind})"),
            SectorError::Checksum => f.write_str("its checksum is wrong"),
        }
    }
}

/// The lines between the first and the last one, each with its end, if the file is whole
/// and of the kind that is asked for. Takes no heap.
pub(crate) fn lines<'a>(bytes: &'a [u8], first_line: &str, kind: u32) -> Result<impl Iterator<Item = &'a str>, SectorError> {
    if bytes.len() != SECTOR_BYTES {
        return Err(SectorError::Length(bytes.len()));
    }
    // The first line is looked at first, so that whoever finds something else there is
    // told so, whatever follows.
    let found = bytes.strip_prefix(first_line.as_bytes()).ok_or(SectorError::Another)?;
    let digits = found.iter().position(|byte| !byte.is_ascii_digit()).unwrap_or(found.len());
    match str::from_utf8(&found[..digits]).ok().and_then(|digits| digits.parse().ok()) {
        Some(found) if found == kind => {}
        Some(found) => return Err(SectorError::Kind(found)),
        None => return Err(SectorError::Another),
    }
    let text = str::from_utf8(bytes).map_err(|_| SectorError::Checksum)?;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if let Some(sum) = line.strip_prefix(CHECK) {
            let sum = sum.trim();
            let is_right = sum.len() == 8 && u32::from_str_radix(sum, 16) == Ok(crc32(&bytes[..at]));
            let is_last = text[at + line.len()..].trim().is_empty();
            return if is_right && is_last { Ok(text[..at].split_inclusive('\n').skip(1)) } else { Err(SectorError::Checksum) };
        }
        at += line.len();
    }
    Err(SectorError::Checksum)
}

/// The bytes of the file with this text, which begins with its first line and leaves room
/// for the last one.
pub(crate) fn sealed(mut text: String) -> [u8; SECTOR_BYTES] {
    let sum = crc32(text.as_bytes());
    text.push_str(&format!("{CHECK} {sum:08X}\n"));
    let mut bytes = [b' '; SECTOR_BYTES];
    bytes[..text.len()].copy_from_slice(text.as_bytes());
    bytes
}

/// Adds a line that sets `key`, to nothing if `value` is empty.
pub(crate) fn add_line(text: &mut String, key: &str, value: &str) {
    text.push_str(key);
    text.push_str(if value.is_empty() { " =" } else { " = " });
    text.push_str(value);
    text.push('\n');
}

/// What a line sets, and what to.
pub(crate) fn split(line: &str) -> (&str, &str) {
    let (key, value) = line.split_once('=').unwrap_or((line, ""));
    (key.trim(), value.trim())
}
