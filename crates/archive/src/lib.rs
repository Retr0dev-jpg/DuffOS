//! Archives: files that hold other files, packed.
//!
//! * [`zip`]: ZIP, the kind everybody sends around. [`list`] says what is in
//!   one, [`extract`] unpacks a file of it, [`Writer`] makes one.
//! * [`tar`]: tar, which only puts files behind each other.
//! * [`gzip`]: gzip, which packs one file, most often a tar.
//! * [`names`]: what the things in an archive may be called on a volume.
//! * [`volume`]: what a program does with an archive that lies on a volume: say
//!   what is in it, unpack it into a folder, make one, add to it.
//! * [`words`]: the words the program Archive is started with.
//!
//! An archive comes from anywhere, and what it says about itself may be a
//! mistake or a trap. So nothing in it is taken for granted:
//!
//! * a name that leads out of the folder it is unpacked into is refused, and
//!   no two things get the same name ([`names::Names`]);
//! * a file never becomes longer than the archive said beforehand, so whoever
//!   compares [`total_size`] with the room on the volume knows before the first
//!   file whether everything has room. Where nothing says it beforehand, in
//!   gzip, the caller says how much is taken at the most;
//! * every place and length is held against the length of the archive, and what
//!   is kept in memory has a limit that the archive cannot raise.
//!
//! The bytes of an archive are fetched as they are needed ([`Bytes`]), and
//! what is unpacked is handed on piece by piece: neither is in memory as a
//! whole. What is written is only ever added to the end, because the files of
//! a volume grow in no other way.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod deflate;
pub mod gzip;
pub mod names;
pub mod tar;
#[cfg(test)]
mod testing;
pub mod volume;
pub mod words;
pub mod zip;

use alloc::string::String;
use core::fmt;

use duffos_fs::Timestamp;
use duffos_lang::{Plain, Say, Speaker, Word, say, t};
use duffos_net::time::{Date, Zone};

pub use names::safe_name;
pub use zip::{Writer, extract, list};

/// The most things an archive may hold. The sources of a large system are
/// two thirds of that.
pub const MAX_ENTRIES: usize = 128 * 1024;
/// The longest name of a thing in an archive, in bytes, with all its folders.
pub const MAX_NAME_BYTES: usize = 4096;
/// The bytes that all names of an archive may have together. They are in memory
/// at the same time, and a hundred megabytes of them pack to one.
pub const MAX_ALL_NAMES_BYTES: usize = 32 * 1024 * 1024;

/// So many bytes are unpacked, or read to be packed, in one go.
const PIECE_BYTES: usize = 32 * 1024;

/// Whoever was asked for bytes, or was given some, cannot go on: the disk
/// reports an error, the volume is full, somebody has pressed Cancel. Why is
/// known to the one who says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop;

/// The bytes of an archive, wherever they are.
pub trait Bytes {
    /// How many there are.
    fn size(&self) -> u64;

    /// Fills the front of `buffer` with the bytes from `at` on, and says how
    /// many it has fetched. Less than there is room for means nothing, but
    /// none means that there are no more.
    fn read_at(&mut self, at: u64, buffer: &mut [u8]) -> Result<usize, Stop>;
}

/// An archive that is in memory.
impl Bytes for &[u8] {
    fn size(&self) -> u64 {
        self.len() as u64
    }

    fn read_at(&mut self, at: u64, buffer: &mut [u8]) -> Result<usize, Stop> {
        let rest = usize::try_from(at).ok().and_then(|at| self.get(at..)).unwrap_or_default();
        let count = rest.len().min(buffer.len());
        buffer[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    }
}

/// Fills all of `buffer`. An archive that ends before that is damaged.
fn read_exactly(bytes: &mut dyn Bytes, at: u64, buffer: &mut [u8]) -> Result<(), ArchiveError> {
    let mut done = 0;
    while done < buffer.len() {
        let place = at.checked_add(done as u64).ok_or(ArchiveError::ENDS)?;
        match bytes.read_at(place, &mut buffer[done..])? {
            0 => return Err(ArchiveError::ENDS),
            count => done += count,
        }
    }
    Ok(())
}

/// How much of an archive is in memory while it is listed or made: every thing in
/// it with its name. Reading and writing have the same limits, so that nothing is
/// packed here that cannot be unpacked here.
#[derive(Default)]
struct Held {
    things: usize,
    names_bytes: usize,
}

impl Held {
    /// Whether there is room for one more thing.
    fn check(&self, name: &str) -> Result<(), ArchiveError> {
        if self.things == MAX_ENTRIES {
            return Err(ArchiveError::TooMany);
        }
        if name.len() > MAX_ALL_NAMES_BYTES - self.names_bytes { Err(ArchiveError::TooLarge) } else { Ok(()) }
    }

    /// Counts a thing for which there is room.
    fn add(&mut self, name: &str) {
        self.things += 1;
        self.names_bytes += name.len();
    }
}

/// How a file is packed in a ZIP archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Not at all.
    Stored,
    Deflated,
    /// In a way that is not read here, with the number ZIP has for it.
    Other(u16),
}

impl Method {
    fn from_number(number: u16) -> Self {
        match number {
            0 => Method::Stored,
            8 => Method::Deflated,
            other => Method::Other(other),
        }
    }

    fn number(self) -> u16 {
        match self {
            Method::Stored => 0,
            Method::Deflated => 8,
            Method::Other(number) => number,
        }
    }

    /// What it is called.
    fn name(self) -> &'static str {
        match self {
            Method::Stored => "stored",
            Method::Deflated => "deflate",
            Method::Other(9) => "Deflate64",
            Method::Other(12) => "bzip2",
            Method::Other(14) => "LZMA",
            Method::Other(93) => "Zstandard",
            Method::Other(95) => "XZ",
            Method::Other(98) => "PPMd",
            Method::Other(_) => "unknown",
        }
    }
}

/// A file or a folder in an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The name as the archive has it, folders and all, with `/` between them
    /// and none at the end. It is good for showing. For the volume there is
    /// [`names::Names`].
    pub name: String,
    pub is_dir: bool,
    /// The bytes of the file. There may be fewer in truth, and then the
    /// archive is damaged; there are never more.
    pub size: u64,
    /// The bytes it takes in the archive.
    pub packed: u64,
    /// When the file was last changed, by the clock of whoever packed it. tar
    /// says it in universal time, which becomes that of the clock here.
    pub modified: Option<Timestamp>,
    pub method: Method,
    /// It can only be read with a password.
    pub encrypted: bool,
    /// The checksum of the bytes, in a ZIP archive.
    crc: u32,
    /// Where what belongs to the file begins in the archive, and where the next
    /// thing does. In a tar that is packed, they count what comes of it.
    from: u64,
    to: u64,
    along: zip::Along,
}

/// The bytes all of these need together. What they claim may be more than
/// there are numbers for; the sum stops at the greatest one.
pub fn total_size(entries: &[Entry]) -> u64 {
    entries.iter().fold(0, |sum, entry| sum.saturating_add(entry.size))
}

/// Text of a system on which nothing says what characters its bytes are: UTF-8
/// today, and what was usual in Western Europe before that.
fn unix_text(bytes: &[u8]) -> String {
    match core::str::from_utf8(bytes) {
        Ok(text) => String::from(text),
        Err(_) => bytes.iter().map(|&byte| char::from(byte)).collect(),
    }
}

/// The time of a file, from a date there is.
fn timestamp(date: Date) -> Timestamp {
    Timestamp { year: date.year, month: date.month, day: date.day, hour: date.hour, minute: date.minute, second: date.second }
}

/// The time by a clock in `zone` that many seconds after the start of 1970 in
/// universal time.
fn from_seconds(seconds: i64, zone: Zone) -> Option<Timestamp> {
    Date::from_seconds(seconds.checked_add(zone.seconds())?).map(timestamp)
}

/// The other way. Nothing for a time that is not known or that there is not.
fn to_seconds(time: Option<Timestamp>, zone: Zone) -> Option<i64> {
    let time = time?;
    let date = Date { year: time.year, month: time.month, day: time.day, hour: time.hour, minute: time.minute, second: time.second };
    Some(date.to_seconds()? - zone.seconds())
}

/// Why an archive, or something in it, cannot be read or written. The text
/// reads on after "the archive cannot be opened: " or "notes.txt cannot be
/// unpacked: ".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveError {
    /// Whoever fetches the bytes, or takes them, could not go on ([`Stop`]).
    Stopped,
    /// It is something else.
    NotAnArchive,
    /// It contradicts itself; the words say where.
    Damaged(&'static str),
    /// What was unpacked is not what was packed.
    Checksum,
    /// It has a password.
    Encrypted,
    /// The file is packed in a way that is not read here.
    Method(Method),
    /// It is one of several files that make one archive together.
    SeveralParts,
    /// It uses something else that is not read here; the words say what.
    NotSupported(&'static str),
    /// There are more things in it than [`MAX_ENTRIES`].
    TooMany,
    /// There is more in it than the caller has room for, or more than the kind
    /// of archive can hold, or its names are longer than
    /// [`MAX_ALL_NAMES_BYTES`] together.
    TooLarge,
    /// A file was shorter than its length said when it was packed.
    Shorter,
    /// Something in it has a name that is not used. The reason is marked for the
    /// translators where it stands, like those in [`ArchiveError::Damaged`] and
    /// [`ArchiveError::NotSupported`].
    Name { name: String, why: &'static str },
}

impl ArchiveError {
    /// What nearly everything comes to that was cut off.
    const ENDS: Self = ArchiveError::Damaged(t!("it ends too early"));
}

impl From<Stop> for ArchiveError {
    fn from(_: Stop) -> Self {
        ArchiveError::Stopped
    }
}

impl Say for ArchiveError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            ArchiveError::Stopped => say!(to, "it was not finished"),
            ArchiveError::NotAnArchive => say!(to, "it is not an archive"),
            ArchiveError::Damaged(why) => say!(to, "it is damaged ({why})", why = Word(why)),
            ArchiveError::Checksum => say!(to, "it is damaged (what was unpacked is not what was packed)"),
            ArchiveError::Encrypted => say!(to, "it needs a password, which Archive cannot use yet"),
            ArchiveError::Method(method @ Method::Other(number)) if method.name() == "unknown" => {
                say!(to, "it is packed in a way that is not known here (number {number})", number = Plain(number))
            }
            ArchiveError::Method(method) => {
                say!(to, "it is packed in a way that is not read here ({method})", method = Plain(method.name()))
            }
            ArchiveError::SeveralParts => say!(to, "it is one part of an archive that consists of several files"),
            ArchiveError::NotSupported(what) => say!(to, "it has something that is not read here ({what})", what = Word(what)),
            ArchiveError::TooMany => say!(to, "it holds more than {count} files and folders", count = Plain(MAX_ENTRIES)),
            ArchiveError::TooLarge => say!(to, "it is too large"),
            ArchiveError::Shorter => say!(to, "a file became shorter while it was read"),
            ArchiveError::Name { name, why } => {
                say!(to, "a name in it cannot be used (\"{name}\": {why})", name = Plain(shown(name)), why = Word(why))
            }
        }
    }
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// A name from an archive as it can be shown: without what is no character to
/// print.
pub fn printable(name: &str) -> String {
    name.chars().map(|ch| if ch.is_control() { '?' } else { ch }).collect()
}

/// The same, and not longer than a line of words has room for.
fn shown(name: &str) -> String {
    const LONGEST: usize = 60;
    let mut shown: String = printable(name).chars().take(LONGEST).collect();
    if name.chars().nth(LONGEST).is_some() {
        shown.push_str("...");
    }
    shown
}
