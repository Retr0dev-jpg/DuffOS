//! The list of a backup, line by line.
//!
//! A list can be damaged as everything on a disk can. Each line has a checksum and
//! a number, so that what is good in it can be told from what is not, and it can be
//! said how much is missing.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use duffos_fs::crc::Crc32;
use duffos_fs::{Access, Timestamp, path};
use duffos_pack::{SUM_BYTES, Sha256, Sum};

use crate::keep::seconds;
use crate::pieces::{MAX_PIECE_BYTES, PIECE_BYTES};
use crate::plan::THING_MEMORY;

/// What a list begins with; the version of the format follows.
const FIRST_LINE: &str = "DuffOS backup ";
const FORMAT: u32 = 1;
/// Pieces that are named in one line.
const PIECES_PER_LINE: usize = 64;
/// The longest line. A path has 4096 bytes at most, each of which can become six.
pub(crate) const MAX_LINE_BYTES: usize = 64 * 1024;

/// So much memory a list takes at most when it is read, which is twice what one of a
/// backup can take. Whoever makes one up cannot use up all there is.
const MOST_MEMORY: usize = 1024 * 1024 * 1024;

/// What a thing in a backup is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    /// A file that was being changed each time it was read: what is here of it can be
    /// half of the one and half of the other.
    Torn,
    /// Could not be read. There is nothing here of it but its name.
    Unread,
    /// No file of the volume, but something the program that made the backup has
    /// handed to it. Its name is no path.
    Extra,
}

/// A file, a folder, or something else in a backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thing {
    pub kind: Kind,
    pub path: String,
    pub bytes: u64,
    /// When it was changed last.
    pub modified: Option<Timestamp>,
    /// Whose it is, and who may do what with it.
    pub access: Option<Access>,
    /// The sums of its pieces, in their order. Fewer than its length asks for if
    /// lines of the list are lost.
    pub pieces: Vec<Sum>,
}

impl Thing {
    /// Whether there should be contents of it.
    pub fn has_contents(&self) -> bool {
        matches!(self.kind, Kind::File | Kind::Torn | Kind::Extra)
    }

    /// Whether all its pieces are named, if a piece has so many bytes.
    pub(crate) fn is_named(&self, piece_bytes: usize) -> bool {
        self.pieces.len() as u64 == self.bytes.div_ceil(piece_bytes as u64)
    }
}

/// Writes a sum as 64 digits.
pub(crate) fn write_sum(sum: &Sum, into: &mut String) {
    for byte in sum {
        // Writing to a `String` does not fail.
        let _ = write!(into, "{byte:02x}");
    }
}

/// Reads a sum as [`write_sum`] writes it.
pub(crate) fn read_sum(text: &str) -> Option<Sum> {
    let (pairs, []) = text.as_bytes().as_chunks::<2>() else {
        return None;
    };
    let digit = |digit: u8| match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    };
    let mut sum = [0; SUM_BYTES];
    if pairs.len() != sum.len() {
        return None;
    }
    for (byte, &[high, low]) in sum.iter_mut().zip(pairs) {
        *byte = digit(high)? << 4 | digit(low)?;
    }
    Some(sum)
}

/// A path so that it is always a part of one line.
fn write_path(path: &str) -> String {
    let mut written = String::with_capacity(path.len());
    for ch in path.chars() {
        if ch == '\\' || ch.is_control() {
            let _ = write!(written, "\\{{{:x}}}", ch as u32);
        } else {
            written.push(ch);
        }
    }
    written
}

fn read_path(text: &str) -> Option<String> {
    let mut path = String::with_capacity(text.len());
    let mut parts = text.split('\\');
    path.push_str(parts.next()?);
    for part in parts {
        let (code, rest) = part.strip_prefix('{')?.split_once('}')?;
        path.push(char::from_u32(u32::from_str_radix(code, 16).ok()?)?);
        path.push_str(rest);
    }
    Some(path)
}

/// A time, or `-` if there is none. One that cannot be is as good as none.
fn write_time(time: Option<Timestamp>) -> String {
    match time.filter(|time| seconds(*time).is_some()) {
        Some(Timestamp { year, month, day, hour, minute, second }) => {
            format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}")
        }
        None => "-".into(),
    }
}

fn read_time(text: &str) -> Option<Timestamp> {
    let (date, time) = text.split_once('T')?;
    let mut numbers = date.splitn(3, '-').chain(time.splitn(3, ':')).map(|part| part.parse::<u16>().ok());
    let mut next = || numbers.next()?;
    let year = next()?;
    let mut small = || u8::try_from(next()?).ok();
    let time = Timestamp { year, month: small()?, day: small()?, hour: small()?, minute: small()?, second: small()? };
    // Whatever reads it can count on a time there is.
    seconds(time).map(|_| time)
}

/// Lines on their way to a list, with the sum of all that were made so far.
pub(crate) struct Lines {
    /// What is not on the volume yet.
    pub text: Vec<u8>,
    number: u64,
    things: u64,
    sum: Sha256,
}

impl Lines {
    pub fn new(made: Timestamp, piece_bytes: usize) -> Self {
        let mut lines = Self { text: Vec::new(), number: 0, things: 0, sum: Sha256::new() };
        lines.text.extend_from_slice(format!("{FIRST_LINE}{FORMAT}\n").as_bytes());
        lines.sum.update(&lines.text);
        lines.push(&format!("made {} pieces {piece_bytes}", write_time(Some(made))));
        lines
    }

    fn push(&mut self, content: &str) {
        self.number += 1;
        let numbered = format!(" {} {content}", self.number);
        let line = format!("{:08x}{numbered}\n", crc(numbered.as_bytes()));
        self.sum.update(line.as_bytes());
        self.text.extend_from_slice(line.as_bytes());
    }

    pub fn thing(&mut self, thing: &Thing) {
        self.things += 1;
        let path = write_path(&thing.path);
        let modified = write_time(thing.modified);
        let access = match thing.access {
            Some(Access { owner, mode }) => format!("{owner}:{mode}"),
            None => "-".into(),
        };
        let mut groups = thing.pieces.chunks(PIECES_PER_LINE).map(|group| {
            let mut sums = String::with_capacity(group.len() * (2 * SUM_BYTES + 1));
            for (index, sum) in group.iter().enumerate() {
                if index > 0 {
                    sums.push(',');
                }
                write_sum(sum, &mut sums);
            }
            sums
        });
        let pieces = groups.next().unwrap_or("-".into());
        let bytes = thing.bytes;
        match thing.kind {
            Kind::Folder => self.push(&format!("folder {modified} {access} {path}")),
            Kind::File => self.push(&format!("file {bytes} {modified} {access} {pieces} {path}")),
            Kind::Torn => self.push(&format!("torn {bytes} {modified} {access} {pieces} {path}")),
            Kind::Extra => self.push(&format!("extra {bytes} {pieces} {path}")),
            Kind::Unread => self.push(&format!("unread {path}")),
        }
        for (index, sums) in groups.enumerate() {
            self.push(&format!("more {} {sums}", (index + 1) * PIECES_PER_LINE));
        }
    }

    /// The last line, without which a list is not whole.
    pub fn end(&mut self) {
        let mut line = format!("end {} ", self.things);
        write_sum(&self.sum.clone().finish(), &mut line);
        self.push(&line);
    }
}

fn crc(data: &[u8]) -> u32 {
    let mut crc = Crc32::new();
    crc.add(data);
    crc.value()
}

/// A list that is read, piece by piece as it comes from the volume.
pub(crate) struct Reading {
    pub made: Option<Timestamp>,
    pub piece_bytes: usize,
    pub things: Vec<Thing>,
    /// Lines that are missing or damaged, as far as that can be told: behind the last
    /// good one nobody knows.
    pub lost: u64,
    /// The last line was there, and everything before it is as it was written.
    pub whole: bool,
    /// A later DuffOS has written it, and nothing in it is understood here.
    pub is_later: bool,
    /// The number the next line should have.
    next: u64,
    /// The last thing may go on in the next line.
    open: bool,
    /// What has come of a line whose end has not.
    rest: Vec<u8>,
    /// The line is longer than one can be, or a part of it cannot be read. It is passed over.
    unusable: bool,
    first: bool,
    ended: bool,
    sum: Sha256,
    /// How much memory `things` may still take.
    pub memory: usize,
}

impl Reading {
    pub fn new() -> Self {
        Self {
            made: None,
            piece_bytes: PIECE_BYTES,
            things: Vec::new(),
            lost: 0,
            whole: false,
            is_later: false,
            next: 1,
            open: false,
            rest: Vec::new(),
            unusable: false,
            first: true,
            ended: false,
            sum: Sha256::new(),
            memory: MOST_MEMORY,
        }
    }

    pub fn add(&mut self, mut data: &[u8]) {
        while let Some(end) = data.iter().position(|&byte| byte == b'\n') {
            self.gather(&data[..end]);
            data = &data[end + 1..];
            let line = core::mem::take(&mut self.rest);
            if core::mem::take(&mut self.unusable) {
                // Its number is missing, and nothing may stand behind the end.
                self.whole = false;
            } else {
                self.line(&line);
            }
            // The room is used again.
            self.rest = line;
            self.rest.clear();
        }
        self.gather(data);
    }

    fn gather(&mut self, data: &[u8]) {
        if self.rest.len() + data.len() > MAX_LINE_BYTES {
            self.unusable = true;
        }
        if !self.unusable {
            self.rest.extend_from_slice(data);
        }
    }

    /// Something cannot be read here. The line it is in is lost, and what comes next is the
    /// middle of one.
    pub fn gap(&mut self) {
        self.unusable = true;
    }

    /// Nothing more comes.
    pub fn finish(&mut self) {
        // Nothing stands behind the end of a list.
        self.whole &= self.rest.is_empty() && !self.unusable;
    }

    fn line(&mut self, line: &[u8]) {
        // Whatever stands behind the end does not belong to it.
        self.whole = false;
        let sum_before = self.sum.clone();
        self.sum.update(line);
        self.sum.update(b"\n");
        if core::mem::take(&mut self.first)
            && let Some(format) = line.strip_prefix(FIRST_LINE.as_bytes())
        {
            let format = core::str::from_utf8(format).ok().and_then(|format| format.parse::<u32>().ok());
            self.is_later = format.is_some_and(|format| format > FORMAT);
            return;
        }
        if self.is_later {
            return;
        }
        let Some((number, content)) = checked(line) else {
            return;
        };
        if number < self.next || self.ended {
            return;
        }
        if number > self.next {
            // What is missing may have been the pieces of the last thing.
            self.open = false;
            self.lost = self.lost.saturating_add(number - self.next);
        }
        self.next = number.saturating_add(1);
        // A line is at least as long as what comes of it, but for a constant.
        let Some(memory) = self.memory.checked_sub(line.len() + THING_MEMORY) else {
            self.open = false;
            self.lost = self.lost.saturating_add(1);
            return;
        };
        self.memory = memory;
        let (word, rest) = content.split_once(' ').unwrap_or((content, ""));
        match word {
            "made" => self.head(rest),
            "more" => self.more(rest),
            "end" => self.end(rest, sum_before),
            _ => match thing(word, rest) {
                Some(thing) => {
                    self.open = thing.has_contents();
                    self.things.push(thing);
                }
                None => {
                    self.open = false;
                    self.lost = self.lost.saturating_add(1);
                }
            },
        }
    }

    fn head(&mut self, text: &str) {
        let Some((made, pieces)) = text.split_once(" pieces ") else {
            return;
        };
        if let Some(bytes) = pieces.parse().ok().filter(|bytes| (1..=MAX_PIECE_BYTES).contains(bytes)) {
            self.made = read_time(made);
            self.piece_bytes = bytes;
        }
    }

    fn more(&mut self, text: &str) {
        let (Some(last), Some((above, sums))) = (self.things.last_mut(), text.split_once(' ')) else {
            return;
        };
        if self.open
            && above.parse() == Ok(last.pieces.len())
            && let Some(sums) = read_sums(sums)
        {
            last.pieces.extend(sums);
        } else {
            self.open = false;
        }
    }

    fn end(&mut self, text: &str, sum: Sha256) {
        self.ended = true;
        self.whole = self.lost == 0
            && self.made.is_some()
            && text.split_once(' ').is_some_and(|(count, written)| {
                count.parse() == Ok(self.things.len()) && read_sum(written) == Some(sum.finish())
            });
    }
}

/// The number of a line and what it says, if its checksum is right.
fn checked(line: &[u8]) -> Option<(u64, &str)> {
    let line = core::str::from_utf8(line).ok()?;
    let (sum, numbered) = line.split_at_checked(8)?;
    if sum != format!("{:08x}", crc(numbered.as_bytes())) {
        return None;
    }
    let (number, content) = numbered.strip_prefix(' ')?.split_once(' ')?;
    Some((number.parse().ok()?, content))
}

fn read_sums(text: &str) -> Option<Vec<Sum>> {
    if text == "-" {
        return Some(Vec::new());
    }
    text.split(',').map(read_sum).collect()
}

/// Whether a path can be one in a backup: from the top of the volume, and with
/// nothing in it that leads anywhere else.
fn is_path(path: &str) -> bool {
    path.len() > 1 && path::normalize(path::ROOT, path) == path
}

/// A line that is a thing of its own.
fn thing(word: &str, text: &str) -> Option<Thing> {
    let kind = match word {
        "folder" => Kind::Folder,
        "file" => Kind::File,
        "torn" => Kind::Torn,
        "unread" => Kind::Unread,
        "extra" => Kind::Extra,
        _ => return None,
    };
    let fields = match kind {
        Kind::Folder => 2,
        Kind::File | Kind::Torn => 4,
        Kind::Extra => 2,
        Kind::Unread => 0,
    };
    // The path is last, because it can have blanks in it.
    let mut fields = text.splitn(fields + 1, ' ');
    let mut thing =
        Thing { kind, path: String::new(), bytes: 0, modified: None, access: None, pieces: Vec::new() };
    if thing.has_contents() {
        thing.bytes = fields.next()?.parse().ok()?;
    }
    if matches!(kind, Kind::Folder | Kind::File | Kind::Torn) {
        thing.modified = match fields.next()? {
            "-" => None,
            time => Some(read_time(time)?),
        };
        thing.access = match fields.next()? {
            "-" => None,
            access => {
                let (owner, mode) = access.split_once(':')?;
                Some(Access { owner: owner.parse().ok()?, mode: mode.parse().ok()? })
            }
        };
    }
    if thing.has_contents() {
        thing.pieces = read_sums(fields.next()?)?;
    }
    thing.path = read_path(fields.next()?)?;
    (kind == Kind::Extra || is_path(&thing.path)).then_some(thing)
}

/// Every piece that something in a list names.
pub(crate) fn named(things: &[Thing], into: &mut BTreeSet<Sum>) {
    into.extend(things.iter().flat_map(|thing| thing.pieces.iter().copied()));
}
