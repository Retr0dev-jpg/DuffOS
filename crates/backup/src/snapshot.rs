//! One backup: its name, and the list of what is in it.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::{FileSystem, FsError, Timestamp, path};

use crate::error::is_damage;
use crate::keep::seconds;
use crate::lines::{Kind, Reading, Thing};
use crate::pieces::STEP_BYTES;

/// Bytes of a list that are read at once,
const LARGE: usize = STEP_BYTES / 4;
/// and around a place that cannot be read.
const SMALL: usize = 4096;
/// After so many small pieces in a row that cannot be read nobody waits for the rest: a
/// disk can take seconds to say that it cannot do it.
const MOST_UNREAD: usize = 16;

/// How the file of a list ends.
const ENDING: &str = ".txt";
/// The same while it is not finished.
const NEW: &str = ".new";

/// What a backup is called: by the time at which it was begun, and by a number
/// where there are several of one second.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Name {
    pub made: Timestamp,
    /// 1 for the first of that second.
    pub number: u32,
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Timestamp { year, month, day, hour, minute, second } = self.made;
        write!(f, "{year:04}-{month:02}-{day:02} {hour:02}.{minute:02}.{second:02}")?;
        if self.number > 1 {
            write!(f, " ({})", self.number)?;
        }
        Ok(())
    }
}

impl Name {
    fn read(text: &str) -> Option<Self> {
        let (made, number) = match text.split_once(" (") {
            Some((made, number)) => (made, number.strip_suffix(')')?.parse().ok()?),
            None => (text, 1),
        };
        let mut numbers = made.split(['-', ' ', '.']).map(|part| part.parse::<u16>().ok());
        let year = numbers.next()??;
        let mut small = || u8::try_from(numbers.next()??).ok();
        let made = Timestamp { year, month: small()?, day: small()?, hour: small()?, minute: small()?, second: small()? };
        let name = Self { made, number };
        // Only what is written in the same way: there is one name for one backup.
        (seconds(made).is_some() && format!("{name}") == text).then_some(name)
    }

    /// The file of the list.
    pub(crate) fn file(&self) -> String {
        format!("{self}{ENDING}")
    }

    pub(crate) fn new_file(&self) -> String {
        format!("{self}{ENDING}{NEW}")
    }
}

/// The backups in a folder: finished ones, and ones that were cut off. Both begin
/// with the oldest.
pub(crate) fn find(volume: &mut dyn FileSystem, folder: &str) -> Result<(Vec<Name>, Vec<Name>), FsError> {
    let (mut finished, mut unfinished) = (Vec::new(), Vec::new());
    let files = match volume.list(folder) {
        Ok(files) => files,
        Err(FsError::NotFound) => Vec::new(),
        Err(error) => return Err(error),
    };
    for file in files.iter().filter(|file| !file.is_dir) {
        let (name, into) = match file.name.strip_suffix(NEW) {
            Some(name) => (name, &mut unfinished),
            None => (file.name.as_str(), &mut finished),
        };
        into.extend(name.strip_suffix(ENDING).and_then(Name::read));
    }
    finished.sort_unstable();
    unfinished.sort_unstable();
    Ok((finished, unfinished))
}

/// What is in a backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub name: Name,
    /// Everything in it, each folder before what is in it.
    pub things: Vec<Thing>,
    /// Whether the list is as it was written. If not, `things` is what is still good of
    /// it.
    pub whole: bool,
    /// So many lines are known to be missing. There can be more behind the last one that
    /// is good.
    pub lost_lines: u64,
    /// A later DuffOS has made it, and this one does not know what is in it.
    pub is_later: bool,
    /// How long a piece of it is.
    pub(crate) piece_bytes: usize,
}

impl Snapshot {
    /// Reads a list as far as it can be read. What the disk does not give out of it is lost
    /// like what is damaged. An error is one of all of the volume, or says that there is no
    /// list.
    pub(crate) fn read(volume: &mut dyn FileSystem, path: &str, name: Name) -> Result<Self, FsError> {
        let mut reading = Reading::new();
        let mut piece = vec![0; LARGE];
        let (mut at, mut careful_until, mut unread) = (0u64, 0u64, 0);
        loop {
            let step = if at < careful_until { SMALL } else { LARGE };
            match volume.read_at(path, at, &mut piece[..step]) {
                Ok(0) => break,
                Ok(count) => {
                    reading.add(&piece[..count]);
                    at += count as u64;
                    unread = 0;
                }
                Err(error) if !is_damage(error) => return Err(error),
                Err(_) if step == LARGE => careful_until = at + LARGE as u64,
                Err(_) => {
                    // What is before the hole and what is behind it makes no line whose
                    // checksum is right.
                    at += SMALL as u64;
                    unread += 1;
                    if unread == MOST_UNREAD {
                        break;
                    }
                }
            }
        }
        reading.finish();
        Ok(Self {
            name,
            things: reading.things,
            whole: reading.whole,
            lost_lines: reading.lost,
            is_later: reading.is_later,
            piece_bytes: reading.piece_bytes,
        })
    }

    /// The file, the folder or the extra with this name.
    pub fn get(&self, path: &str) -> Option<&Thing> {
        self.things.iter().find(|thing| thing.path == path)
    }

    /// What lies in a folder, to show a backup like one.
    pub fn list<'a>(&'a self, folder: &'a str) -> impl Iterator<Item = &'a Thing> {
        self.things.iter().filter(move |thing| thing.kind != Kind::Extra && path::parent(&thing.path) == folder)
    }

    /// The files in it, and how long they are together.
    pub fn size(&self) -> (u64, u64) {
        let files = self.things.iter().filter(|thing| matches!(thing.kind, Kind::File | Kind::Torn));
        files.fold((0, 0), |(count, bytes), file| (count + 1, bytes.saturating_add(file.bytes)))
    }
}
