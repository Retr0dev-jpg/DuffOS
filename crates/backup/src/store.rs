//! The folder with the backups of one computer.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{FileSystem, FsError, Timestamp, WriteMode, path};
use duffos_pack::Sum;

use crate::error::{BackupError, is_the_end};
use crate::keep::keep;
use crate::lines::named;
use crate::pieces::{PIECE_BYTES, Pieces, Trouble, make_folder};
use crate::snapshot::{Name, Snapshot, find};

/// The folder for the backups of all computers, at the top of a volume.
pub const FOLDER: &str = "DuffOS Backup";
/// The pieces, and the lists.
const PIECES: &str = "objects";
const LISTS: &str = "snapshots";
/// Is there while there may be pieces that no list names.
const UNFINISHED: &str = "unfinished";

/// Whether something with this name in a folder says that backups are kept there, or were begun.
pub fn is_of_a_store(name: &str) -> bool {
    [PIECES, LISTS, UNFINISHED].contains(&name)
}

/// The folder for the backups of a computer with this name, seen from [`FOLDER`].
/// What a name of a file cannot have is changed.
pub fn folder_name(computer: &str) -> String {
    let name = computer.trim().replace(['/', '\\'], "_");
    match duffos_archive::safe_name(&name) {
        Ok(name) => name,
        Err(_) => "Computer".into(),
    }
}

/// What is being done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Files are read and what is new of them is written.
    Copy,
    /// Files are put back.
    Restore,
    /// Pieces are read and held against their sums.
    Check,
}

/// How far it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress<'a> {
    pub step: Step,
    /// Bytes.
    pub done: u64,
    pub total: u64,
    /// The file it is about; empty where it is about none.
    pub path: &'a str,
}

/// What came of taking backups away.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Removed {
    pub names: Vec<Name>,
    /// Pieces that no other backup needs, and the room they took.
    pub pieces: u64,
    pub bytes: u64,
    /// Nothing but the lists was removed, because these backups are damaged, or made
    /// by a later DuffOS: nobody can say which pieces they need.
    pub held_back_by: Vec<Name>,
}

/// What [`Store::check`] has found out about one backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedSnapshot {
    pub name: Name,
    /// Whether its list is as it was written.
    pub whole: bool,
    pub lost_lines: u64,
    /// A later DuffOS has made it, and nothing could be checked.
    pub is_later: bool,
    /// Files that are good.
    pub good: u64,
    /// The ones that are not. All others can be restored.
    pub damaged: Vec<String>,
}

/// What [`Store::check`] has found out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub snapshots: Vec<CheckedSnapshot>,
    /// Pieces that were read.
    pub pieces: u64,
    /// The ones that are not what they were.
    pub(crate) bad: BTreeSet<Sum>,
}

impl Checked {
    /// Whether every file of every backup can be restored.
    pub fn is_good(&self) -> bool {
        self.snapshots.iter().all(|snapshot| snapshot.whole && snapshot.damaged.is_empty())
    }

    /// How many pieces are not what they were.
    pub fn bad_pieces(&self) -> usize {
        self.bad.len()
    }
}

/// The backups of one computer.
pub struct Store<'a> {
    pub(crate) volume: &'a mut dyn FileSystem,
    /// Where they are.
    pub(crate) folder: String,
    /// How long a piece of a new backup is.
    pub(crate) piece_bytes: usize,
}

impl<'a> Store<'a> {
    /// The backups in `folder` of a volume. There need not be any yet, nor the
    /// folder.
    pub fn open(volume: &'a mut dyn FileSystem, folder: &str) -> Self {
        Self { volume, folder: path::normalize(path::ROOT, folder), piece_bytes: PIECE_BYTES }
    }

    pub(crate) fn lists(&self) -> String {
        path::join(&self.folder, LISTS)
    }

    pub(crate) fn list_path(&self, name: Name) -> String {
        path::join(&self.lists(), &name.file())
    }

    pub(crate) fn new_list_path(&self, name: Name) -> String {
        path::join(&self.lists(), &name.new_file())
    }

    fn mark_path(&self) -> String {
        path::join(&self.folder, UNFINISHED)
    }

    /// The pieces, as far as they can be found, to read them.
    pub(crate) fn find_pieces(&mut self) -> Result<Pieces, BackupError> {
        let folder = path::join(&self.folder, PIECES);
        Pieces::load(self.volume, folder.clone()).map_err(|error| BackupError::store(&folder, error))
    }

    /// The pieces, to write new ones or to take some away. For that all of them have to
    /// be known.
    pub(crate) fn load_pieces(&mut self) -> Result<Pieces, BackupError> {
        let mut pieces = self.find_pieces()?;
        match pieces.unread.take() {
            Some((path, error)) => Err(BackupError::store(&path, error)),
            None => Ok(pieces),
        }
    }

    /// Finished backups and ones that were cut off.
    pub(crate) fn find(&mut self) -> Result<(Vec<Name>, Vec<Name>), BackupError> {
        let lists = self.lists();
        find(self.volume, &lists).map_err(|error| BackupError::store(&lists, error))
    }

    /// The backups there are, the oldest first.
    pub fn snapshots(&mut self) -> Result<Vec<Name>, BackupError> {
        Ok(self.find()?.0)
    }

    /// What is in a backup, as far as its list can be read.
    pub fn read(&mut self, name: Name) -> Result<Snapshot, BackupError> {
        let path = self.list_path(name);
        Snapshot::read(self.volume, &path, name).map_err(|error| BackupError::store(&path, error))
    }

    pub(crate) fn sync(&mut self) -> Result<(), BackupError> {
        self.volume.sync().map_err(|error| BackupError::store(&self.folder, error))
    }

    /// Makes the folders, and the mark that something may be left behind. Says whether
    /// the mark was there: then something may be.
    pub(crate) fn begin(&mut self) -> Result<bool, BackupError> {
        let mut folders = Vec::from([String::from(path::ROOT)]);
        for name in path::components(&self.folder) {
            folders.push(path::join(&folders[folders.len() - 1], name));
        }
        folders.extend([PIECES, LISTS].map(|name| path::join(&self.folder, name)));
        for path in &folders[1..] {
            make_folder(self.volume, path).map_err(|error| BackupError::store(path, error))?;
        }
        self.mark()
    }

    /// Makes the mark. It has to be on the medium before anything that it speaks of. If it
    /// was there, so has everything else: a program that was ended has left it as it was,
    /// and what it has written last may be in the memory of the disk only. Whatever is
    /// found from here on can be taken for what is there.
    fn mark(&mut self) -> Result<bool, BackupError> {
        let mark = self.mark_path();
        match self.volume.metadata(&mark) {
            Ok(_) => self.sync().map(|()| true),
            Err(FsError::NotFound) => {
                self.volume.write(&mark, &[], WriteMode::Replace).map_err(|error| BackupError::store(&mark, error))?;
                self.sync()?;
                Ok(false)
            }
            Err(error) => Err(BackupError::store(&mark, error)),
        }
    }

    /// Takes the mark away, when there is nothing left that it would speak of.
    pub(crate) fn unmark(&mut self) -> Result<(), BackupError> {
        self.sync()?;
        let mark = self.mark_path();
        match self.volume.remove(&mark) {
            Ok(()) | Err(FsError::NotFound) => self.sync(),
            Err(error) => Err(BackupError::store(&mark, error)),
        }
    }

    /// The pieces that the lists name, and the lists of which nobody knows whether they
    /// name more.
    pub(crate) fn needed(&mut self, names: &[Name], unfinished: &[Name]) -> Result<(BTreeSet<Sum>, Vec<Name>), BackupError> {
        let (mut needed, mut unsure) = (BTreeSet::new(), Vec::new());
        for &name in names {
            let snapshot = self.read(name)?;
            named(&snapshot.things, &mut needed);
            if !snapshot.whole {
                unsure.push(name);
            }
        }
        for &name in unfinished {
            let path = self.new_list_path(name);
            let snapshot = Snapshot::read(self.volume, &path, name).map_err(|error| BackupError::store(&path, error))?;
            named(&snapshot.things, &mut needed);
        }
        Ok((needed, unsure))
    }

    /// Removes every piece that is not in `needed`, and what cannot become one any more.
    /// Says how many pieces there were and how much room they took.
    pub(crate) fn sweep(&mut self, pieces: &mut Pieces, needed: &BTreeSet<Sum>) -> Result<(u64, u64), BackupError> {
        let failed = |(path, error): (String, FsError)| BackupError::store(&path, error);
        pieces.settle_strays(self.volume).map_err(failed)?;
        let superfluous: Vec<Sum> = pieces.all().map(|(sum, _)| sum).filter(|sum| !needed.contains(sum)).collect();
        let mut bytes = 0;
        for sum in &superfluous {
            bytes += pieces.remove(self.volume, sum).map_err(failed)?;
        }
        pieces.forget_strays(self.volume, needed).map_err(failed)?;
        Ok((superfluous.len() as u64, bytes))
    }

    /// Takes backups away, with the pieces that only they have. The others stay as they
    /// are.
    pub fn remove(&mut self, names: &[Name]) -> Result<Removed, BackupError> {
        let (finished, unfinished) = self.find()?;
        let (names, stay): (Vec<Name>, Vec<Name>) = finished.into_iter().partition(|name| names.contains(name));
        let mut removed = Removed::default();
        if names.is_empty() {
            return Ok(removed);
        }
        match self.mark() {
            // The volume can be so full that there is no room for the mark, and this is
            // how room is made. Without it, what a power cut leaves behind stays
            // until the next time something is removed.
            Ok(_) | Err(BackupError::NoRoom) => {}
            Err(error) => return Err(error),
        }
        for &name in &names {
            let path = self.list_path(name);
            self.volume.remove(&path).map_err(|error| BackupError::store(&path, error))?;
            removed.names.push(name);
        }
        // No list may be there any more when the first piece goes.
        self.sync()?;
        let (needed, unsure) = self.needed(&stay, &unfinished)?;
        if !unsure.is_empty() {
            removed.held_back_by = unsure;
            return Ok(removed);
        }
        let mut pieces = self.load_pieces()?;
        (removed.pieces, removed.bytes) = self.sweep(&mut pieces, &needed)?;
        if unfinished.is_empty() {
            self.unmark()?;
        } else {
            self.sync()?;
        }
        Ok(removed)
    }

    /// Takes away the backups that [`keep`] does not keep. One whose list is damaged
    /// does not stand for its week or its month if there is a good one. One that a later
    /// DuffOS has made stays: nobody here knows what it is.
    pub fn thin(&mut self, now: Timestamp) -> Result<Removed, BackupError> {
        /// The ones of them that go.
        fn superfluous(names: &[Name], now: Timestamp) -> Vec<Name> {
            let made: Vec<Timestamp> = names.iter().map(|name| name.made).collect();
            names.iter().zip(keep(&made, now)).filter(|(_, keep)| !keep).map(|(name, _)| *name).collect()
        }
        let names = self.snapshots()?;
        let mut gone = superfluous(&names, now);
        if gone.is_empty() {
            return Ok(Removed::default());
        }
        let (mut good, mut later) = (Vec::new(), Vec::new());
        for &name in &names {
            let snapshot = self.read(name)?;
            if snapshot.whole {
                good.push(name);
            } else if snapshot.is_later {
                later.push(name);
            }
        }
        gone.retain(|name| !good.contains(name) && !later.contains(name));
        gone.extend(superfluous(&good, now));
        self.remove(&gone)
    }

    /// Reads all pieces and all lists, and says what of the backups is still good.
    /// Nothing is changed.
    pub fn check(&mut self, say: &mut dyn FnMut(Progress<'_>) -> bool) -> Result<Checked, BackupError> {
        let mut pieces = self.find_pieces()?;
        let names = self.snapshots()?;
        if pieces.unread.is_some() {
            for sum in &self.needed(&names, &[])?.0 {
                // What cannot be found is missing.
                let _ = pieces.look(self.volume, sum);
            }
        }
        let total = pieces.all().fold(0u64, |total, (_, bytes)| total.saturating_add(bytes));
        let (mut done, mut bad, mut contents) = (0u64, BTreeSet::new(), Vec::new());
        for (sum, bytes) in pieces.all() {
            if !say(Progress { step: Step::Check, done, total, path: "" }) {
                return Err(BackupError::Stopped);
            }
            match pieces.get(self.volume, &sum, &mut contents) {
                Ok(()) => {}
                Err(Trouble::Unread(error)) if is_the_end(error) || error == FsError::NoMemory => {
                    return Err(BackupError::store(&self.folder, error));
                }
                Err(_) => {
                    bad.insert(sum);
                }
            }
            done = done.saturating_add(bytes);
        }
        say(Progress { step: Step::Check, done, total, path: "" });
        let mut snapshots = Vec::new();
        for name in names {
            let snapshot = self.read(name)?;
            let is_good = |sum: &Sum| pieces.has(sum, None) && !bad.contains(sum);
            let (good, damaged): (Vec<_>, Vec<_>) = snapshot
                .things
                .iter()
                .filter(|thing| thing.has_contents())
                .partition(|thing| thing.is_named(snapshot.piece_bytes) && thing.pieces.iter().all(is_good));
            snapshots.push(CheckedSnapshot {
                name,
                whole: snapshot.whole,
                lost_lines: snapshot.lost_lines,
                is_later: snapshot.is_later,
                good: good.len() as u64,
                damaged: damaged.into_iter().map(|thing| thing.path.clone()).collect(),
            });
        }
        Ok(Checked { snapshots, pieces: pieces.all().len() as u64, bad })
    }

    /// Takes the pieces that are not what they were out of the way. A file that still
    /// has these contents gives them to the next backup, and with that to all others
    /// that name them. Each is read once more before: the disk may only have been slow,
    /// or the piece has been written anew since.
    pub fn set_aside(&mut self, checked: &Checked) -> Result<(), BackupError> {
        let mut pieces = self.load_pieces()?;
        let mut contents = Vec::new();
        for sum in &checked.bad {
            match pieces.get(self.volume, sum, &mut contents) {
                Ok(()) => continue,
                Err(Trouble::Unread(error)) if is_the_end(error) || error == FsError::NoMemory => {
                    return Err(BackupError::store(&self.folder, error));
                }
                Err(_) => {}
            }
            pieces.set_aside(self.volume, sum).map_err(|(path, error)| BackupError::store(&path, error))?;
        }
        self.sync()
    }
}
