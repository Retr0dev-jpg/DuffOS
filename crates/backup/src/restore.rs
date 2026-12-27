//! Putting files back.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_explorer::names;
use duffos_fs::path::{file_name, join, parent};
use duffos_fs::{FileSystem, FsError, Metadata, WriteMode, path};
use duffos_pack::Sha256;

use crate::error::{BackupError, is_the_end};
use crate::lines::{Kind, Thing};
use crate::pieces::{MAX_PIECE_BYTES, Pieces, STEP_BYTES, Trouble, make_folder, make_room};
use crate::snapshot::Snapshot;
use crate::store::{Progress, Step, Store};

/// A file on its way back is written under this name, in its folder, and gets its own
/// when it is whole. Whatever has this name was left behind by a restoring that was
/// cut off, and is written over.
pub(crate) const ON_ITS_WAY: &str = "DuffOS restores a file here.tmp";

/// Where things are put.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place<'a> {
    /// Where they were.
    Back,
    /// Into this folder, as if they had been copied there.
    Folder(&'a str),
}

/// What is put back, and where.
#[derive(Debug, Clone, Copy)]
pub struct Wanted<'a> {
    /// Files, and folders with everything in them. Without any it is everything.
    pub paths: &'a [String],
    pub place: Place<'a>,
}

/// Something else has the name of a file that is to be put back.
#[derive(Debug, Clone, Copy)]
pub struct Taken<'a> {
    pub path: &'a str,
    /// The file that is there.
    pub there: &'a Metadata,
    /// The one from the backup.
    pub kept: &'a Thing,
}

/// What to do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Replace,
    Skip,
    /// The one from the backup gets another name: "note - restored.txt".
    KeepBoth,
    Stop,
}

/// What was put back, and what was not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Restored {
    pub files: u64,
    /// Folders that were not there.
    pub folders: u64,
    pub bytes: u64,
    /// Files that were there already, byte by byte.
    pub same: u64,
    /// The ones among `files` that were being changed when they were backed up: they may
    /// be of no use.
    pub torn: Vec<String>,
    /// Files that were left as they are, because the answer was [`Answer::Skip`].
    pub skipped: u64,
    /// Files whose contents are not in the backup as they were. Nothing was written for
    /// them.
    pub damaged: Vec<(String, Trouble)>,
    /// What could not be written, and why.
    pub failed: Vec<(String, FsError)>,
    /// The volume did not take the times, or whose the files are.
    pub without_times: bool,
    pub without_access: bool,
}

/// What came of one file.
enum Outcome {
    Written,
    Same,
    Skipped,
    Damaged(Trouble),
    Failed(FsError),
}

/// Ends the work on one file.
enum End {
    File(Outcome),
    Everything(BackupError),
}

impl From<BackupError> for End {
    fn from(error: BackupError) -> Self {
        End::Everything(error)
    }
}

impl Store<'_> {
    /// Puts back what is wanted of a backup. `ask` is called for each file that is there
    /// already with other contents.
    ///
    /// Every piece is held against its sum before it is written, so what is put back is
    /// what was backed up. A file that is damaged in the backup is left out, and stands in
    /// `restored` like everything else that has come of it, also if the work ends with an
    /// error.
    pub fn restore(
        &mut self,
        snapshot: &Snapshot,
        wanted: &Wanted<'_>,
        target: &mut dyn FileSystem,
        ask: &mut dyn FnMut(&Taken<'_>) -> Answer,
        say: &mut dyn FnMut(Progress<'_>) -> bool,
        restored: &mut Restored,
    ) -> Result<(), BackupError> {
        let paths: Vec<String> = wanted.paths.iter().map(|path| path::normalize(path::ROOT, path)).collect();
        let wanted = &Wanted { paths: &paths, ..*wanted };
        let mut things: Vec<(String, &Thing)> = snapshot
            .things
            .iter()
            .filter(|thing| !matches!(thing.kind, Kind::Extra | Kind::Unread))
            .filter_map(|thing| Some((destination(&thing.path, wanted)?, thing)))
            .collect();
        // Each folder before what is in it. And the names with a `~` before the others:
        // FAT32 gives a file with a long name a short one beside it, `LETTER~1.TXT`, but
        // none that is there already.
        things.sort_by_cached_key(|(to, _)| (path::components(to).count(), !file_name(to).is_some_and(|name| name.contains('~'))));
        let mut work = Work {
            pieces: self.find_pieces()?,
            store: self.volume,
            store_folder: &self.folder,
            piece_bytes: snapshot.piece_bytes,
            target,
            piece: Vec::new(),
            total: things.iter().fold(0u64, |total, (_, thing)| total.saturating_add(thing.bytes)),
            done: 0,
            say,
            restored,
        };
        let mut made = Vec::new();
        for (to, thing) in &things {
            work.tell(&thing.path, 0)?;
            if thing.kind == Kind::Folder {
                match work.folder(to) {
                    Ok(true) => made.push((to, thing)),
                    Ok(false) => {}
                    Err(error) => work.failed(&thing.path, error)?,
                }
                continue;
            }
            let outcome = match work.file(to, thing, ask) {
                Ok(outcome) | Err(End::File(outcome)) => outcome,
                Err(End::Everything(error)) => return Err(error),
            };
            work.done = work.done.saturating_add(thing.bytes);
            match outcome {
                Outcome::Written => {
                    work.restored.files += 1;
                    if thing.kind == Kind::Torn {
                        work.restored.torn.push(thing.path.clone());
                    }
                    work.restored.bytes = work.restored.bytes.saturating_add(thing.bytes);
                }
                Outcome::Same => work.restored.same += 1,
                Outcome::Skipped => work.restored.skipped += 1,
                Outcome::Damaged(trouble) => work.restored.damaged.push((thing.path.clone(), trouble)),
                Outcome::Failed(error) => work.failed(&thing.path, error)?,
            }
        }
        // A folder changes when something is put into it, and it may be one that nothing
        // can be put into any more.
        for (to, thing) in made.into_iter().rev() {
            work.dress(to, thing);
        }
        work.target.sync().map_err(|error| BackupError::Target(path::ROOT.into(), error))
    }

    /// The contents of something in a backup in one piece: for what is no file of a volume,
    /// and for a file that is short.
    pub fn contents(&mut self, thing: &Thing) -> Result<Vec<u8>, Trouble> {
        let bytes = usize::try_from(thing.bytes).ok().filter(|bytes| *bytes <= MAX_PIECE_BYTES);
        let bytes = bytes.ok_or(Trouble::Unread(FsError::FileTooLarge))?;
        let mut pieces = self.find_pieces().map_err(|error| match error {
            BackupError::Store(_, error) => Trouble::Unread(error),
            _ => Trouble::Unread(FsError::NoMemory),
        })?;
        let (mut contents, mut piece) = (Vec::new(), Vec::new());
        for sum in &thing.pieces {
            pieces.look(self.volume, sum).map_err(Trouble::Unread)?;
            pieces.get(self.volume, sum, &mut piece)?;
            if contents.len() + piece.len() > bytes {
                return Err(Trouble::Damaged);
            }
            contents.try_reserve(piece.len()).map_err(|_| Trouble::Unread(FsError::NoMemory))?;
            contents.extend_from_slice(&piece);
        }
        if contents.len() == bytes { Ok(contents) } else { Err(Trouble::Unnamed) }
    }
}

/// Where something of a backup goes, if it is wanted.
fn destination(from: &str, wanted: &Wanted<'_>) -> Option<String> {
    let is_in = |folder: &str| from.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    // What was chosen goes into the folder without the folders it was in.
    let above = match wanted.paths.iter().find(|path| is_in(path) || *path == path::ROOT) {
        Some(path) => parent(path),
        None if wanted.paths.is_empty() => path::ROOT,
        None => return None,
    };
    Some(match wanted.place {
        Place::Back => from.into(),
        Place::Folder(folder) => {
            let inside = from.strip_prefix(above).unwrap_or(from).trim_start_matches('/');
            join(&path::normalize(path::ROOT, folder), inside)
        }
    })
}

struct Work<'w> {
    pieces: Pieces,
    store: &'w mut dyn FileSystem,
    store_folder: &'w str,
    target: &'w mut dyn FileSystem,
    /// How long all pieces of a file are but the last.
    piece_bytes: usize,
    /// Room for a piece.
    piece: Vec<u8>,
    done: u64,
    total: u64,
    say: &'w mut dyn FnMut(Progress<'_>) -> bool,
    restored: &'w mut Restored,
}

impl Work<'_> {
    fn tell(&mut self, path: &str, more: u64) -> Result<(), BackupError> {
        let done = self.done.saturating_add(more).min(self.total);
        if (self.say)(Progress { step: Step::Restore, done, total: self.total, path }) {
            Ok(())
        } else {
            Err(BackupError::Stopped)
        }
    }

    /// Notes that something could not be written. Some errors are ones of everything.
    fn failed(&mut self, path: &str, error: FsError) -> Result<(), BackupError> {
        match error {
            FsError::NoSpace => Err(BackupError::NoRoom),
            FsError::NoMemory => Err(BackupError::NoMemory),
            error if is_the_end(error) => Err(BackupError::Target(path.into(), error)),
            error => {
                self.restored.failed.push((path.into(), error));
                Ok(())
            }
        }
    }

    /// What is at a path. A name that only leads to something else, as the short ones of
    /// FAT32 do, is an error: what is there has nothing to do with what is wanted there.
    fn look(&mut self, to: &str) -> Result<Option<Metadata>, FsError> {
        match self.target.metadata(to) {
            Ok(there) => {
                let folded = |name: &str| name.chars().flat_map(char::to_lowercase).collect::<String>();
                match file_name(to) {
                    Some(name) if folded(name) != folded(&there.name) => Err(FsError::AlreadyExists),
                    _ => Ok(Some(there)),
                }
            }
            Err(FsError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Makes a folder, and the ones it lies in, and says whether it was not there.
    fn folder(&mut self, to: &str) -> Result<bool, FsError> {
        match self.look(to)? {
            Some(there) if there.is_dir => return Ok(false),
            Some(_) => return Err(FsError::NotAFolder),
            None => {}
        }
        // What was backed up need not begin at the top of the volume.
        let mut missing = Vec::from([to]);
        while self.look(parent(missing[missing.len() - 1]))?.is_none() {
            missing.push(parent(missing[missing.len() - 1]));
        }
        for folder in missing.into_iter().rev() {
            make_folder(self.target, folder)?;
            self.restored.folders += 1;
        }
        Ok(true)
    }

    fn file(&mut self, to: &str, thing: &Thing, ask: &mut dyn FnMut(&Taken<'_>) -> Answer) -> Result<Outcome, End> {
        let failed = |error| End::File(Outcome::Failed(error));
        if !thing.is_named(self.piece_bytes) {
            return Ok(Outcome::Damaged(Trouble::Unnamed));
        }
        for sum in &thing.pieces {
            match self.pieces.look(self.store, sum) {
                Err(error) if is_the_end(error) => return Err(BackupError::store(self.store_folder, error).into()),
                Err(error) => return Ok(Outcome::Damaged(Trouble::Unread(error))),
                Ok(()) if !self.pieces.has(sum, None) => return Ok(Outcome::Damaged(Trouble::Missing)),
                Ok(()) => {}
            }
        }
        let folder = parent(to);
        if folder != path::ROOT {
            self.folder(folder).map_err(failed)?;
        }
        let there = self.look(to).map_err(failed)?;
        let mut to = String::from(to);
        let mut replaces = None;
        if let Some(there) = there {
            if there.is_dir {
                return Ok(Outcome::Failed(FsError::IsAFolder));
            }
            if there.size == thing.bytes && self.is_the_same(&to, thing)? {
                self.dress(&to, thing);
                return Ok(Outcome::Same);
            }
            match ask(&Taken { path: &to, there: &there, kept: thing }) {
                Answer::Replace => replaces = Some(there.name),
                Answer::Skip => return Ok(Outcome::Skipped),
                Answer::KeepBoth => {
                    let mut trouble = None;
                    let name = names::restored(file_name(&to).unwrap_or_default(), &mut |name| {
                        match self.target.metadata(&join(folder, name)) {
                            Ok(_) => true,
                            Err(FsError::NotFound) => false,
                            // Otherwise the search would never end.
                            Err(error) => {
                                trouble = Some(error);
                                false
                            }
                        }
                    });
                    if let Some(error) = trouble {
                        return Ok(Outcome::Failed(error));
                    }
                    to = join(folder, &name);
                }
                Answer::Stop => return Err(BackupError::Stopped.into()),
            }
        }

        let new = join(folder, ON_ITS_WAY);
        let result = self.write(&new, thing).and_then(|()| {
            // What takes the place of a file has the rights of that one, whatever it had before.
            // So it gets its own only then; any other has them before it has its name.
            if replaces.is_none() {
                self.dress(&new, thing);
            }
            self.put_in_place(&new, &to, replaces.as_deref()).map_err(failed)?;
            if replaces.is_some() {
                self.dress(&to, thing);
            }
            Ok(())
        });
        if result.is_err() {
            // If it cannot be removed, the next restoring writes over it.
            let _ = self.target.remove(&new);
        }
        result.map(|()| Outcome::Written)
    }

    /// Writes the contents of a file as `new`.
    fn write(&mut self, new: &str, thing: &Thing) -> Result<(), End> {
        let failed = |error| End::File(Outcome::Failed(error));
        let damaged = |trouble| End::File(Outcome::Damaged(trouble));
        self.target.write(new, &[], WriteMode::Replace).map_err(failed)?;
        let mut done = 0u64;
        for sum in &thing.pieces {
            match self.pieces.get(self.store, sum, &mut self.piece) {
                Ok(()) => {}
                Err(Trouble::Unread(FsError::NoMemory)) => return Err(BackupError::NoMemory.into()),
                Err(Trouble::Unread(error)) if is_the_end(error) => return Err(BackupError::store(self.store_folder, error).into()),
                Err(trouble) => return Err(damaged(trouble)),
            }
            for at in (0..self.piece.len()).step_by(STEP_BYTES) {
                let end = self.piece.len().min(at + STEP_BYTES);
                self.target.write(new, &self.piece[at..end], WriteMode::Append).map_err(failed)?;
                self.tell(&thing.path, done + end as u64)?;
            }
            done += self.piece.len() as u64;
        }
        // The pieces are good. Whether they make up the file is another question, if somebody
        // has written the list by hand.
        if done == thing.bytes { Ok(()) } else { Err(damaged(Trouble::Unnamed)) }
    }

    /// Gives a file that is whole its own name. `replaces` is the name, as it is spelled
    /// there, of the file that goes for it.
    fn put_in_place(&mut self, new: &str, to: &str, replaces: Option<&str>) -> Result<(), FsError> {
        let Some(old) = replaces else {
            return self.target.rename(new, to);
        };
        self.target.replace(new, to)?;
        // A file that is replaced leaves its name, with the letters it had.
        if file_name(to) == Some(old) { Ok(()) } else { self.target.rename(to, to) }
    }

    /// Whether a file that is as long as the one of the backup has the same contents.
    fn is_the_same(&mut self, to: &str, thing: &Thing) -> Result<bool, End> {
        let mut at = 0u64;
        for sum in &thing.pieces {
            let length = (thing.bytes - at).min(self.piece_bytes as u64);
            make_room(&mut self.piece, length as usize).map_err(|_| BackupError::NoMemory)?;
            let mut filled = 0;
            while filled < self.piece.len() {
                let end = self.piece.len().min(filled + STEP_BYTES);
                match self.target.read_at(to, at + filled as u64, &mut self.piece[filled..end]) {
                    Ok(0) => return Ok(false),
                    Ok(count) => filled += count,
                    // Whoever is asked about it can decide to replace it.
                    Err(error) if !is_the_end(error) => return Ok(false),
                    Err(error) => return Err(BackupError::Target(to.into(), error).into()),
                }
            }
            if Sha256::of(&self.piece) != *sum {
                return Ok(false);
            }
            at += length;
            self.tell(&thing.path, at)?;
        }
        Ok(at == thing.bytes)
    }

    /// Gives something the time it had, and to whom it belonged.
    fn dress(&mut self, to: &str, thing: &Thing) {
        if let Some(time) = thing.modified {
            self.restored.without_times |= self.target.set_modified(to, time).is_err();
        }
        if let Some(access) = thing.access {
            self.restored.without_access |= self.target.set_access(to, access).is_err();
        }
    }
}
