//! Fetching into a file, and going on with one that came in part.
//!
//! Until all of `movie.bin` is there it is called `movie.bin.part`, and beside
//! it lies `movie.bin.part.txt`, which says where it comes from:
//!
//! ```text
//! address = http://files.lab/movie.bin
//! tag = "5f3a-18e2"
//! length = 300000
//! ```
//!
//! So a file with its own name is a whole one, and what was there under that
//! name stays until then. The tag is what the server knows the thing by. When
//! the fetching goes on, the server is asked for the rest of just that thing,
//! and if it has another one by now, all of it comes anew. A server that gives
//! no tag cannot be asked so; then nothing is kept of a file that is not
//! whole.
//!
//! Nothing keeps other programs away from the part: somebody may remove it, or
//! fetch into the same file at the same time. What comes of that is not taken
//! for the file, and not for a beginning of it either: before the part gets
//! its name, or is kept, it has to be as long as what was written to it.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_lang::{Plain, Said, said};
use duffos_net::http::{Url, tag_ok};

use crate::error::short;
use crate::{About, Done, FetchError, Sink, Stop, Trouble, Wanted, Wire, fetch};

/// The endings of a file that is not whole yet, and of the one that says where
/// it comes from.
const PART: &str = ".part";
const NOTE: &str = ".part.txt";
/// A longer file is not one that says where another one comes from. The
/// longest line in it is an address, which was in the head of an answer.
const MAX_NOTE_BYTES: u64 = 32 * 1024;
/// So many bytes are gathered before they are written: a disk is slow with
/// small pieces.
const GATHERED_BYTES: usize = 64 * 1024;

/// The files of the computer, as far as they are needed here. Every error is
/// in words that stand behind a colon.
pub trait Store {
    /// How many bytes a file has; `None` if there is none of that name. A
    /// folder is an error.
    fn size(&mut self, path: &str) -> Result<Option<u64>, Said>;
    /// All that is in a file.
    fn read(&mut self, path: &str) -> Result<Vec<u8>, Said>;
    /// Makes a file, or replaces all it holds.
    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<(), Said>;
    /// Adds to the end of a file, which may be made if it is not there.
    fn append(&mut self, path: &str, bytes: &[u8]) -> Result<(), Said>;
    /// Puts the file at `from` in the place of the one at `to`, if there is
    /// one.
    fn replace(&mut self, from: &str, to: &str) -> Result<(), Said>;
    fn remove(&mut self, path: &str) -> Result<(), Said>;
}

/// What an earlier attempt has left of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Begun {
    /// The path of the file that is not whole.
    pub part: String,
    /// How many bytes it has.
    pub bytes: u64,
    /// The address it was fetched from.
    pub address: String,
    /// What the server knew it by.
    tag: String,
}

/// What an earlier attempt to fetch the file at `path` has left that can be
/// gone on with; `None` if there is nothing of the kind.
pub fn begun(store: &mut dyn Store, path: &str) -> Option<Begun> {
    let (part, note) = (format!("{path}{PART}"), format!("{path}{NOTE}"));
    let bytes = store.size(&part).ok()?.filter(|&bytes| bytes > 0)?;
    store.size(&note).ok()?.filter(|&bytes| bytes <= MAX_NOTE_BYTES)?;
    let note = String::from_utf8(store.read(&note).ok()?).ok()?;
    let value = |name: &str| {
        let lines = note.lines().filter_map(|line| line.split_once(" = "));
        lines.into_iter().find(|(known, _)| *known == name).map(|(_, value)| value)
    };
    let (address, tag) = (value("address")?, value("tag")?);
    // Anybody may have written the note, and both go to the server.
    let sound = Url::parse(address).is_ok() && tag_ok(tag);
    // More than the whole thing is no beginning of it.
    let fits = value("length").is_none_or(|length| length.parse().is_ok_and(|length: u64| bytes <= length));
    (sound && fits).then(|| Begun {
        part,
        bytes,
        address: address.into(),
        tag: tag.into(),
    })
}

/// Fetches a thing into the file at `path`, as `wanted` says but for what is
/// there already: with `go_on`, what an earlier attempt has left of the same
/// address is gone on with, if there is something and if the server still has
/// the same thing. Without it all comes from the beginning.
///
/// `watch` is told how far it has come and how many bytes there are, ten times
/// a second at the least (see [`Sink::progress`]). `false` ends the fetching.
/// What has come until then, or until something went wrong, stays to be gone on
/// with ([`begun`]).
pub fn to_file(
    wire: &mut dyn Wire,
    store: &mut dyn Store,
    wanted: &Wanted<'_>,
    path: &str,
    go_on: bool,
    watch: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Done, FetchError> {
    // A name that no file can have is said before anybody is asked.
    store.size(path).map_err(|why| FetchError::Taker(not_written(why)))?;
    let address = Url::parse(wanted.url)
        .map_err(|error| FetchError::Address { address: short(wanted.url), error })?
        .to_string();
    let earlier = if go_on { begun(store, path).filter(|begun| begun.address == address) } else { None };
    let mut sink = ToFile {
        store,
        watch,
        address: &address,
        part: format!("{path}{PART}"),
        note: format!("{path}{NOTE}"),
        gathered: Vec::new(),
        written: None,
        made: false,
        can_go_on: false,
    };
    let wanted = Wanted {
        resume: earlier.as_ref().map(|begun| (begun.bytes, begun.tag.as_str())),
        ..*wanted
    };
    let fetched = fetch(wire, &mut sink, &wanted);
    // Also what came before something went wrong.
    let written = sink.write_gathered();
    let changed = sink.was_changed();
    let ToFile { store, part, note, made, can_go_on, .. } = sink;
    let whole = fetched.and_then(|done| {
        written.map_err(FetchError::Taker)?;
        if changed {
            let why = said!("something else has changed {part}", part = Plain(&part));
            return Err(FetchError::Taker(not_written(why)));
        }
        store.replace(&part, path).map_err(|why| FetchError::Taker(not_written(why)))?;
        Ok(done)
    });
    // A note about a file that is whole is of no use, and neither is a part
    // that cannot be gone on with, or that is too long to ever become a file.
    // If one of them cannot be removed, nothing is lost. A part that somebody
    // else has changed may be theirs, and stays, but nobody goes on with it.
    let too_long = matches!(&whole, Err(FetchError::Server { trouble: Trouble::TooLong(_), .. }));
    let useless = whole.is_err() && made && (too_long || !can_go_on);
    if useless && !changed {
        let _ = store.remove(&part);
    }
    if whole.is_ok() || useless || changed {
        let _ = store.remove(&note);
    }
    whole
}

fn not_written(why: Said) -> Said {
    said!("the file cannot be written ({why})", why = why)
}

/// Writes what comes into the file that is not whole yet.
struct ToFile<'a> {
    store: &'a mut dyn Store,
    watch: &'a mut dyn FnMut(u64, Option<u64>) -> bool,
    /// What was asked for, whole: the server may have sent on to another one.
    address: &'a str,
    part: String,
    note: String,
    /// What is not written yet.
    gathered: Vec<u8>,
    /// How many bytes the file has after what this attempt has written, at the
    /// least and at the most: a disk that is full takes a part of a piece.
    /// `None`: it has written nothing yet.
    written: Option<(u64, u64)>,
    /// Whether this attempt has made the file.
    made: bool,
    /// Whether another attempt can go on where this one ends.
    can_go_on: bool,
}

impl ToFile<'_> {
    /// Writes what was gathered. It is given up when that fails, so that what
    /// comes later never stands in its place.
    fn write_gathered(&mut self) -> Result<(), Said> {
        let gathered = core::mem::take(&mut self.gathered);
        if gathered.is_empty() {
            return Ok(());
        }
        let (before, _) = self.written.unwrap_or_default();
        let after = before + gathered.len() as u64;
        self.written = Some((before, after));
        self.store.append(&self.part, &gathered).map_err(not_written)?;
        self.written = Some((after, after));
        Ok(())
    }

    /// Whether somebody else has done something with the file that this attempt
    /// writes to. Where the disk does not say how long the file is, that is not
    /// known.
    fn was_changed(&mut self) -> bool {
        let Some((least, most)) = self.written else {
            return false;
        };
        match self.store.size(&self.part) {
            Ok(Some(bytes)) => !(least..=most).contains(&bytes),
            Ok(None) => true,
            Err(_) => false,
        }
    }

    /// Makes both files anew.
    fn begin(&mut self, about: &About<'_>) -> Result<(), Said> {
        // The old note says of the old file what is not true of the new one.
        if self.store.size(&self.note)?.is_some() {
            self.store.remove(&self.note)?;
        }
        self.store.write(&self.part, &[])?;
        self.made = true;
        self.written = Some((0, 0));
        if let Some(tag) = about.tag {
            let mut note = format!("address = {}\ntag = {tag}\n", self.address);
            if let Some(total) = about.total {
                note.push_str(&format!("length = {total}\n"));
            }
            self.store.write(&self.note, note.as_bytes())?;
            self.can_go_on = true;
        }
        Ok(())
    }
}

impl Sink for ToFile<'_> {
    fn start(&mut self, about: &About<'_>) -> Result<(), Stop> {
        if about.from == 0 {
            return self.begin(about).map_err(|why| Stop::Because(not_written(why)));
        }
        self.written = Some((about.from, about.from));
        Ok(())
    }

    fn data(&mut self, bytes: &[u8]) -> Result<(), Stop> {
        self.gathered.extend_from_slice(bytes);
        if self.gathered.len() >= GATHERED_BYTES { self.write_gathered().map_err(Stop::Because) } else { Ok(()) }
    }

    fn progress(&mut self, done: u64, total: Option<u64>) -> Result<(), Stop> {
        if (self.watch)(done, total) { Ok(()) } else { Err(Stop::ByUser) }
    }
}
