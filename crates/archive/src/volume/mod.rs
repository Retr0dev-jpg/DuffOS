//! What a program does with an archive that lies on a volume.
//!
//! * [`Contents::read`] opens an archive and says what is in it; [`Inside`]
//!   shows that folder by folder, as a file explorer wants it.
//! * [`unpack`](unpack()) unpacks all of it, or some, into a folder.
//! * [`pack`](pack()) makes an archive, or adds to one that is there.
//! * [`Copies`] are the files that were opened out of one.
//!
//! An archive is only ever made beside its place, and put there when it is
//! whole: whoever cancels, or runs out of room, has the old one as it was. The
//! same goes for a file that is unpacked in the place of another.
//!
//! The volume is reached through [`Files`], and whoever watches is asked
//! through [`Watch`], so all of this is tested on the host.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::fmt;

use duffos_explorer::Files;
use duffos_explorer::ops::free_path;
use duffos_explorer::words::Size;
use duffos_fs::path::LeadsTo;
use duffos_fs::{FsError, Metadata, Timestamp, WriteMode, path};
use duffos_lang::{Plain, Say, Speaker, say};

use crate::{ArchiveError, Bytes, Stop, shown};

mod contents;
mod copies;
mod pack;
#[cfg(test)]
mod tests;
mod unpack;

pub use contents::{Contents, Inside};
pub use copies::{Copies, Own};
pub use duffos_explorer::archives::Kind;
pub use pack::pack;
pub use unpack::{Unpacking, folder_for, unpack};

/// An archive is read in pieces of this many bytes: every piece costs a few
/// requests to the disk beside its own, to find where the file goes on.
const READ_BYTES: usize = 256 * 1024;
/// And files are written in pieces of this many.
const WRITE_BYTES: usize = 512 * 1024;

/// The folders at the top of the volume in which nothing is unpacked, and no
/// archive made: DuffOS is in them, and what is installed. A program of the
/// system could write there, and an archive that says so would change either.
const KEPT: [&str; 2] = ["System", "Apps"];

/// Why something was not done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The archive, or something in it, is not in order.
    Archive(ArchiveError),
    /// The volume said no.
    Disk(FsError),
    /// Whoever was asked said so.
    Cancelled,
    /// There is less room on the volume than what is in the archive needs.
    NoRoom { needed: u64, free: u64 },
    /// It would have been in a folder that belongs to the system.
    Kept(&'static str),
    /// The name does not say what kind of archive it is.
    NoKind,
    /// It is a gzip, and that holds one file and no more.
    OneFile,
    /// Somebody else has changed the archive while something was added to it.
    Changed,
}

impl From<ArchiveError> for Failure {
    fn from(error: ArchiveError) -> Self {
        Failure::Archive(error)
    }
}

impl From<FsError> for Failure {
    fn from(error: FsError) -> Self {
        Failure::Disk(error)
    }
}

impl Failure {
    /// Whether nothing that comes after it can go better. Everything else costs
    /// only the file it is about.
    fn is_the_end(&self) -> bool {
        match self {
            Failure::Archive(error) => matches!(error, ArchiveError::Stopped),
            Failure::Disk(error) => matches!(
                error,
                FsError::NoSpace
                    | FsError::TooManyFiles
                    | FsError::NoMemory
                    | FsError::NotMounted
                    | FsError::Disk(_)
                    | FsError::Corrupt(_)
                    | FsError::Unsupported(_)
            ),
            _ => true,
        }
    }
}

impl Say for Failure {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Failure::Archive(error) => error.say(to),
            Failure::Disk(error) => error.say(to),
            Failure::Cancelled => say!(to, "it was cancelled"),
            Failure::NoRoom { needed, free } => {
                say!(to, "it needs {needed}, and {free} are free", needed = Size(*needed), free = Size(*free))
            }
            Failure::Kept(folder) => {
                let folder = Plain(path::join(path::ROOT, folder));
                say!(to, "nothing is put into {folder}, which belongs to the system", folder = folder)
            }
            Failure::NoKind => say!(to, "its name has to end with .zip, .tar, .tar.gz, .tgz or .gz"),
            Failure::OneFile => say!(to, "a .gz holds one file and no more, and no folder"),
            Failure::Changed => say!(to, "another program has changed it meanwhile"),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// How far it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress<'a> {
    /// What is being worked at, by its name in the archive.
    pub name: &'a str,
    /// Bytes, out of how many. Of an archive that is only read, those of the
    /// archive; of files, those of the files.
    pub done: u64,
    pub total: u64,
}

/// Something has the name already that is to be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taken<'a> {
    /// Where: a path on the volume, or for something that is added to an archive
    /// its name in there.
    pub path: &'a str,
    /// What has the name.
    pub there: (u64, Option<Timestamp>),
    /// What would have it.
    pub new: (u64, Option<Timestamp>),
}

/// What becomes of the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Replace,
    Skip,
    /// The new one gets a number behind its name.
    KeepBoth,
    /// Nothing more is done at all. What was done stays.
    Cancel,
}

/// Whoever wants to know how far it is, and has to be asked.
pub trait Watch {
    /// Called for every piece. `false` ends it.
    fn go_on(&mut self, progress: Progress<'_>) -> bool;

    /// Asked for every file whose name is taken by a file.
    fn taken(&mut self, taken: Taken<'_>) -> Answer;

    /// Asked instead while something is unpacked, if the file that is there has another name than
    /// the one in the archive and only looks the same, because an accent is written in another way.
    /// No file is replaced for its looks; only whoever has made it himself can know better.
    fn looks_the_same(&mut self, _: Taken<'_>) -> Answer {
        Answer::KeepBoth
    }
}

/// What came of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    /// Files that were unpacked, or packed.
    pub files: usize,
    /// Folders in the archive, or in what was packed.
    pub folders: usize,
    /// The bytes of the files.
    pub bytes: u64,
    /// Files that were left as they were, because somebody said so.
    pub skipped: usize,
    /// What could not be done, by its name in the archive or on the volume, and
    /// why. The rest was.
    pub failed: Vec<(String, Failure)>,
}

impl Done {
    /// The names that could not be done and why, for a list of not too many
    /// lines.
    pub fn told(&self, most: usize) -> Vec<String> {
        let lines = self.failed.iter().take(most);
        lines
            .map(|(name, why)| match why {
                // The name is there already.
                Failure::Archive(ArchiveError::Name { why, .. }) => alloc::format!("{}: {}", shown(name), duffos_lang::tr(why)),
                why => alloc::format!("{}: {}", shown(name), duffos_lang::shown(why)),
            })
            .collect()
    }
}

/// The volume and whoever watches, for everything that works on both at the
/// same time: the bytes of an archive are read while those of a file are
/// written, and either can fail or be told to stop. [`Stop`] does not say why,
/// so why is kept here.
struct Work<'a> {
    files: RefCell<&'a mut dyn Files>,
    watch: RefCell<&'a mut dyn Watch>,
    why: RefCell<Option<Failure>>,
}

impl<'a> Work<'a> {
    fn new(files: &'a mut dyn Files, watch: &'a mut dyn Watch) -> Self {
        Self { files: RefCell::new(files), watch: RefCell::new(watch), why: RefCell::new(None) }
    }

    /// Does something with the volume. Nothing else does meanwhile.
    fn with<R>(&self, act: impl FnOnce(&mut dyn Files) -> R) -> R {
        act(&mut **self.files.borrow_mut())
    }

    /// The answer that has no reason, with the reason kept.
    fn stop(&self, why: impl Into<Failure>) -> Stop {
        *self.why.borrow_mut() = Some(why.into());
        Stop
    }

    /// The error with its reason, if it is one that has none.
    fn failure(&self, error: ArchiveError) -> Failure {
        match (error, self.why.borrow_mut().take()) {
            (ArchiveError::Stopped, Some(why)) => why,
            (error, _) => Failure::Archive(error),
        }
    }

    /// Why it was told to stop, for whoever has asked itself.
    fn stopped(&self) -> Failure {
        self.failure(ArchiveError::Stopped)
    }

    /// Says how far it is, and asks whether to go on.
    fn tell(&self, name: &str, done: u64, total: u64) -> Result<(), Stop> {
        if self.watch.borrow_mut().go_on(Progress { name, done, total }) { Ok(()) } else { Err(self.stop(Failure::Cancelled)) }
    }

    /// Fails unless something may be written into this folder.
    fn may_write(&self, folder: &str) -> Result<(), Failure> {
        let Some(top) = path::components(folder).next() else { return Ok(()) };
        // What can be a short name is asked for on the volume: it knows what
        // the folder is called in truth. If it cannot say, nothing is written.
        let real = match path::leads_to(top, KEPT[0]) {
            LeadsTo::AskTheVolume => match self.with(|files| files.metadata(&path::join(path::ROOT, top))) {
                Ok(found) => Some(found.name),
                Err(FsError::NotFound) => None,
                Err(error) => return Err(error.into()),
            },
            _ => None,
        };
        let top = real.as_deref().unwrap_or(top);
        match KEPT.into_iter().find(|kept| path::leads_to(top, kept) == LeadsTo::Yes) {
            Some(kept) => Err(Failure::Kept(kept)),
            None => Ok(()),
        }
    }
}

/// An archive on the volume, read piece by piece.
struct File<'a, 'w> {
    work: &'a Work<'w>,
    path: &'a str,
    size: u64,
    /// The last piece, and where it begins.
    piece: Vec<u8>,
    from: u64,
    /// Whether it is said how far the reading is: that is so while nothing but
    /// the archive is known.
    told: bool,
}

impl<'a, 'w> File<'a, 'w> {
    fn open(work: &'a Work<'w>, path: &'a str, told: bool) -> Result<Self, Failure> {
        let found = work.with(|files| files.metadata(path))?;
        if found.is_dir {
            return Err(FsError::IsAFolder.into());
        }
        Ok(Self { work, path, size: found.size, piece: Vec::new(), from: 0, told })
    }
}

impl Bytes for File<'_, '_> {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&mut self, at: u64, buffer: &mut [u8]) -> Result<usize, Stop> {
        let here = |at: u64, piece: &[u8], from: u64| {
            at.checked_sub(from).and_then(|inside| usize::try_from(inside).ok()).filter(|&inside| inside < piece.len())
        };
        let inside = match here(at, &self.piece, self.from) {
            Some(inside) => inside,
            None => {
                if self.told {
                    self.work.tell(path::file_name(self.path).unwrap_or_default(), at.min(self.size), self.size)?;
                }
                let bytes = self.size.saturating_sub(at).min(READ_BYTES as u64) as usize;
                self.piece.clear();
                self.piece.try_reserve_exact(bytes).map_err(|_| self.work.stop(FsError::NoMemory))?;
                self.piece.resize(bytes, 0);
                self.from = at;
                let read = self.work.with(|files| files.read_at(self.path, at, &mut self.piece));
                // What was not read is nothing, and not so many zeros.
                self.piece.truncate(*read.as_ref().unwrap_or(&0));
                read.map_err(|error| self.work.stop(error))?;
                0
            }
        };
        let piece = &self.piece[inside.min(self.piece.len())..];
        let count = piece.len().min(buffer.len());
        buffer[..count].copy_from_slice(&piece[..count]);
        Ok(count)
    }
}

/// A file that is being written, in pieces that are worth the way to the disk.
struct Written<'a, 'w> {
    work: &'a Work<'w>,
    path: String,
    piece: Vec<u8>,
    /// Whether there is a file on the volume already.
    begun: bool,
}

impl<'a, 'w> Written<'a, 'w> {
    /// Nothing is on the volume until the first piece is full, or
    /// [`Written::finish`] is called: of a small file that turns out to be
    /// damaged there is never anything.
    fn new(work: &'a Work<'w>, path: String) -> Self {
        Self { work, path, piece: Vec::new(), begun: false }
    }

    fn put_piece(&mut self) -> Result<(), Stop> {
        let mode = if self.begun { WriteMode::Append } else { WriteMode::Replace };
        // From here on there may be a file, however this ends.
        self.begun = true;
        self.work.with(|files| files.write(&self.path, &self.piece, mode)).map_err(|error| self.work.stop(error))?;
        self.piece.clear();
        Ok(())
    }

    fn write(&mut self, mut data: &[u8]) -> Result<(), Stop> {
        while !data.is_empty() {
            let count = data.len().min(WRITE_BYTES - self.piece.len());
            self.piece.try_reserve(count).map_err(|_| self.work.stop(FsError::NoMemory))?;
            self.piece.extend_from_slice(&data[..count]);
            data = &data[count..];
            if self.piece.len() == WRITE_BYTES {
                self.put_piece()?;
            }
        }
        Ok(())
    }

    /// Writes the rest. An empty file is one as well.
    fn finish(&mut self) -> Result<(), Stop> {
        if self.piece.is_empty() && self.begun { Ok(()) } else { self.put_piece() }
    }

    /// Takes away what was written: it is not whole.
    fn give_up(self) {
        if self.begun {
            // If it cannot be removed, the volume has said why it is not whole.
            let _ = self.work.with(|files| files.remove(&self.path));
        }
    }
}

/// What a listing says of a file, for a question about it.
fn facts(found: &Metadata) -> (u64, Option<Timestamp>) {
    (found.size, found.modified)
}
