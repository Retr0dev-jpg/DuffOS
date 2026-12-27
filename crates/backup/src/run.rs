//! Making a backup.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{FileSystem, FsError, Timestamp, WriteMode, path};
use duffos_lang::t;
use duffos_pack::{Sha256, Sum};

use crate::error::{BackupError, is_the_end};
use crate::keep::seconds;
use crate::lines::{Kind, Lines, Thing, named};
use crate::pieces::{Pieces, STEP_BYTES, make_room};
use crate::plan::{Found, Plan};
use crate::snapshot::{Name, Snapshot};
use crate::store::{Progress, Step, Store};

/// After as much as this many new pieces, 256 MiB, they get their names, and what is done
/// is entered in the list. If the backup is cut off, the next one goes on from there.
const CHECKPOINT_PIECES: usize = 16;
/// Room that a folder can take for new names, beside what a list takes itself.
const ROOM_FOR_NAMES: u64 = 256 * 1024;
/// A file has to be so many seconds older than a backup to be taken for the same as in
/// that backup. FAT32 keeps the time to two seconds, so a file that was read and
/// changed right after that can have the time it had.
const OLDER_BY: i64 = 2;
/// Why a list that was just written is not used.
const NOT_AS_WRITTEN: &str = t!("the disk gives back something else than was written");
/// How often a file is read that does not hold still.
const ATTEMPTS: usize = 3;

/// What a backup has come to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub name: Name,
    /// The files in it, and how long they are together.
    pub files: u64,
    pub bytes: u64,
    /// The files that are as they were in the last backup, and were not read.
    pub unchanged: u64,
    /// The room that the new pieces take.
    pub written: u64,
    /// Files that were being changed each time they were read. They are in the backup,
    /// but may be of no use there.
    pub torn: Vec<String>,
    /// What could not be read, and why.
    pub unread: Vec<(String, FsError)>,
    /// Folders of which a part is damaged or cannot be read. What there is is in the backup,
    /// and nobody knows what is missing.
    pub cut: Vec<(String, FsError)>,
    /// The backup is whole, but what is not needed any more could not be taken away. The
    /// next one tries that again.
    pub untidy: Option<BackupError>,
}

/// What was read of a file.
enum Read {
    File(Thing),
    /// It is not there any more.
    Gone,
    Unread(FsError),
}

/// A backup in the making.
struct Run<'s, 'a> {
    store: &'s mut Store<'a>,
    pieces: Pieces,
    name: Name,
    lines: Lines,
    /// The list has a beginning on the volume already.
    has_list: bool,
    /// Bytes of pieces since what was done was last entered in the list, and since pieces
    /// last got their names.
    since: u64,
    unnamed: u64,
    /// The pieces that the new backup names, and the ones that were written for it.
    used: BTreeSet<Sum>,
    written: BTreeSet<Sum>,
    done: Done,
    /// What is taken over from older backups and from ones that were cut off: these pieces
    /// are needed, though the list does not name them yet.
    taken: BTreeSet<Sum>,
    /// Backups that were finished, and ones that were cut off.
    finished: Vec<Name>,
    unfinished: Vec<Name>,
    /// Something may be there that no list names, and it was not looked for yet to make
    /// room.
    is_littered: bool,
    can_make_room: bool,
    /// Room for a piece, and for the same packed.
    piece: Vec<u8>,
    packed: Vec<u8>,
}

impl Store<'_> {
    /// Makes a backup of what `plan` has found on `source`, and of `extras`, which are
    /// a name and contents each. `now` is the time by the clock that the files of
    /// `source` have theirs from. `say` hears how far it is, and stops the work with
    /// `false`.
    ///
    /// If it comes to an error, the older backups are as they were, and what was done is
    /// there for the next one to go on from. Only if there is no room is all of it
    /// thrown away.
    pub fn back_up(
        &mut self,
        source: &mut dyn FileSystem,
        plan: &Plan,
        extras: &[(&str, &[u8])],
        now: Timestamp,
        say: &mut dyn FnMut(Progress<'_>) -> bool,
    ) -> Result<Done, BackupError> {
        let mut run = Run::begin(self, now)?;
        let result = run.everything(source, plan, extras, say);
        // Whatever goes wrong here is less important than why it is done.
        let _ = match result {
            Err(BackupError::NoRoom | BackupError::Store(_, FsError::TooManyFiles)) => run.give_up(),
            Err(BackupError::Stopped | BackupError::Source(..)) => run.pause(),
            _ => Ok(()),
        };
        result?;
        Ok(run.done)
    }
}

impl<'s, 'a> Run<'s, 'a> {
    fn begin(store: &'s mut Store<'a>, now: Timestamp) -> Result<Self, BackupError> {
        let is_littered = store.begin()?;
        let mut pieces = store.load_pieces()?;
        pieces.settle_strays(store.volume).map_err(|(path, error)| BackupError::store(&path, error))?;
        let (mut finished, found) = store.find()?;
        let mut unfinished = Vec::new();
        for name in found {
            if store.finish_list(&pieces, name)? {
                finished.push(name);
            } else {
                unfinished.push(name);
            }
        }
        finished.sort_unstable();
        finished.dedup();

        let made = if seconds(now).is_some() { now } else { Timestamp::EPOCH };
        let mut name = Name { made, number: 1 };
        while finished.contains(&name) || unfinished.contains(&name) {
            name.number += 1;
        }
        let done =
            Done { name, files: 0, bytes: 0, unchanged: 0, written: 0, torn: Vec::new(), unread: Vec::new(), cut: Vec::new(), untidy: None };
        Ok(Self {
            lines: Lines::new(made, store.piece_bytes),
            store,
            pieces,
            name,
            has_list: false,
            since: 0,
            unnamed: 0,
            used: BTreeSet::new(),
            written: BTreeSet::new(),
            done,
            taken: BTreeSet::new(),
            finished,
            is_littered,
            can_make_room: is_littered,
            unfinished,
            piece: Vec::new(),
            packed: Vec::new(),
        })
    }

    fn everything(
        &mut self,
        source: &mut dyn FileSystem,
        plan: &Plan,
        extras: &[(&str, &[u8])],
        say: &mut dyn FnMut(Progress<'_>) -> bool,
    ) -> Result<(), BackupError> {
        make_room(&mut self.piece, self.store.piece_bytes).map_err(|_| BackupError::NoMemory)?;
        for &(name, contents) in extras {
            self.extra(name, contents)?;
        }
        let mut unchanged = self.unchanged(plan)?.into_iter();
        let mut done = 0u64;
        for found in &plan.found {
            let path = found.path.as_str();
            if !say(Progress { step: Step::Copy, done, total: plan.bytes, path }) {
                return Err(BackupError::Stopped);
            }
            let unchanged = unchanged.next().flatten();
            let is = match &found.is {
                Ok(is) => is,
                Err(error) => {
                    self.unread(path, *error);
                    continue;
                }
            };
            if let Some(why) = found.missing {
                self.done.cut.push((path.into(), why));
            }
            if path == path::ROOT {
                // It is there on every volume, and has no line in the list.
                continue;
            }
            let bytes = if is.is_dir { 0 } else { is.size };
            let read = if is.is_dir {
                Read::File(Thing {
                    kind: Kind::Folder,
                    path: path.into(),
                    bytes: 0,
                    modified: is.modified,
                    access: None,
                    pieces: Vec::new(),
                })
            } else if let Some(pieces) = unchanged {
                self.done.unchanged += 1;
                Read::File(Thing { kind: Kind::File, path: path.into(), bytes, modified: is.modified, access: None, pieces })
            } else {
                let mut say = |read: u64| {
                    say(Progress { step: Step::Copy, done: done + read.min(bytes), total: plan.bytes, path })
                };
                self.file(source, found, &mut say)?
            };
            match read {
                Read::File(mut thing) => {
                    thing.access = source.access(path).ok();
                    self.enter(&thing)?;
                    if found.missing.is_some() {
                        self.lines.thing(&Thing { kind: Kind::Unread, pieces: Vec::new(), ..thing });
                    }
                }
                Read::Gone => {}
                Read::Unread(error) if is_the_end(error) => return Err(BackupError::Source(path.into(), error)),
                Read::Unread(error) => self.unread(path, error),
            }
            done = done.saturating_add(bytes);
        }
        say(Progress { step: Step::Copy, done, total: plan.bytes, path: "" });
        // A backup without a single file would look as if everything was in order.
        if self.done.files == 0
            && let Some((path, error)) = self.done.unread.iter().chain(&self.done.cut).next()
        {
            return Err(BackupError::Source(path.clone(), *error));
        }
        self.finish()
    }

    /// What of the plan is as it was in an older backup, with its pieces, in the order of
    /// the plan.
    fn unchanged(&mut self, plan: &Plan) -> Result<Vec<Option<Vec<Sum>>>, BackupError> {
        // By path: what is known of the last backup, and over that what the ones that
        // were cut off have come to.
        let mut known: BTreeMap<String, Thing> = BTreeMap::new();
        let mut paths: Vec<(Name, String)> = self.finished.last().map(|&name| (name, self.store.list_path(name))).into_iter().collect();
        paths.extend(self.unfinished.iter().map(|&name| (name, self.store.new_list_path(name))));
        for (name, path) in paths {
            let snapshot =
                Snapshot::read(self.store.volume, &path, name).map_err(|error| BackupError::store(&path, error))?;
            if snapshot.piece_bytes != self.store.piece_bytes {
                continue;
            }
            let Some(made) = seconds(name.made) else {
                continue;
            };
            for thing in snapshot.things {
                let is_older = thing.modified.and_then(seconds).is_some_and(|modified| modified + OLDER_BY < made);
                if thing.kind == Kind::File && thing.is_named(snapshot.piece_bytes) && is_older {
                    known.insert(thing.path.clone(), thing);
                }
            }
        }
        let piece_bytes = self.store.piece_bytes as u64;
        let unchanged: Vec<Option<Vec<Sum>>> = plan
            .found
            .iter()
            .map(|found| {
                let is = found.is.as_ref().ok().filter(|is| !is.is_dir)?;
                let thing = known.remove(&found.path)?;
                let is_there = |(index, sum): (usize, &Sum)| {
                    self.pieces.has(sum, Some((is.size - index as u64 * piece_bytes).min(piece_bytes)))
                };
                let is_same = thing.bytes == is.size && thing.modified == is.modified;
                (is_same && thing.pieces.iter().enumerate().all(is_there)).then_some(thing.pieces)
            })
            .collect();
        self.taken.extend(unchanged.iter().flatten().flatten().copied());
        Ok(unchanged)
    }

    fn unread(&mut self, path: &str, error: FsError) {
        self.lines.thing(&Thing {
            kind: Kind::Unread,
            path: path.into(),
            bytes: 0,
            modified: None,
            access: None,
            pieces: Vec::new(),
        });
        self.done.unread.push((path.into(), error));
    }

    /// Enters something in the list, whose pieces are all there.
    fn enter(&mut self, thing: &Thing) -> Result<(), BackupError> {
        if matches!(thing.kind, Kind::File | Kind::Torn) {
            self.done.files += 1;
            self.done.bytes = self.done.bytes.saturating_add(thing.bytes);
        }
        if thing.kind == Kind::Torn {
            self.done.torn.push(thing.path.clone());
        }
        self.used.extend(thing.pieces.iter().copied());
        self.lines.thing(thing);
        if self.since >= self.checkpoint_bytes() {
            self.checkpoint()?;
        }
        Ok(())
    }

    fn checkpoint_bytes(&self) -> u64 {
        (CHECKPOINT_PIECES * self.store.piece_bytes) as u64
    }

    fn extra(&mut self, name: &str, contents: &[u8]) -> Result<(), BackupError> {
        let mut pieces = Vec::new();
        for piece in contents.chunks(self.store.piece_bytes) {
            self.piece[..piece.len()].copy_from_slice(piece);
            pieces.push(self.put(piece.len())?);
        }
        let bytes = contents.len() as u64;
        self.enter(&Thing { kind: Kind::Extra, path: name.into(), bytes, modified: None, access: None, pieces })
    }

    /// Reads a file and writes the pieces that are not there yet. If it is changed
    /// meanwhile it is read again, some times.
    fn file(
        &mut self,
        source: &mut dyn FileSystem,
        found: &Found,
        say: &mut dyn FnMut(u64) -> bool,
    ) -> Result<Read, BackupError> {
        let path = found.path.as_str();
        let gone_or = |error| match error {
            FsError::NotFound | FsError::NotAFolder | FsError::IsAFolder => Read::Gone,
            error => Read::Unread(error),
        };
        let mut attempt = 1;
        loop {
            let before = match source.metadata(path) {
                Ok(before) if before.is_dir => return Ok(Read::Gone),
                Ok(before) => before,
                Err(error) => return Ok(gone_or(error)),
            };
            // No further than it was long: somebody may write to its end as fast as it is
            // read here.
            let (mut bytes, mut pieces) = (0, Vec::new());
            while bytes < before.size {
                let wanted = (before.size - bytes).min(self.piece.len() as u64) as usize;
                let mut filled = 0;
                while filled < wanted {
                    let end = wanted.min(filled + STEP_BYTES);
                    match source.read_at(path, bytes + filled as u64, &mut self.piece[filled..end]) {
                        Ok(0) => break,
                        Ok(count) => filled += count,
                        Err(error) => return Ok(gone_or(error)),
                    }
                    if !say(bytes + filled as u64) {
                        return Err(BackupError::Stopped);
                    }
                }
                if filled > 0 {
                    pieces.push(self.put(filled)?);
                    bytes += filled as u64;
                }
                if filled < wanted {
                    break;
                }
            }
            let after = match source.metadata(path) {
                Ok(after) => after,
                Err(error) => return Ok(gone_or(error)),
            };
            let held_still = bytes == before.size && !after.is_dir && (after.size, after.modified) == (before.size, before.modified);
            if held_still || attempt == ATTEMPTS {
                let kind = if held_still { Kind::File } else { Kind::Torn };
                let thing = Thing { kind, path: path.into(), bytes, modified: before.modified, access: None, pieces };
                return Ok(Read::File(thing));
            }
            attempt += 1;
        }
    }

    /// Sees to it that the first `bytes` bytes of [`Self::piece`] are there as a piece,
    /// and says which one it is.
    fn put(&mut self, bytes: usize) -> Result<Sum, BackupError> {
        let sum = Sha256::of(&self.piece[..bytes]);
        if self.pieces.has(&sum, Some(bytes as u64)) {
            // Perhaps no list names it, and none will before the file has come to its end.
            self.taken.insert(sum);
            return Ok(sum);
        }
        // One that is there and cannot be what it should be.
        self.pieces.set_aside(self.store.volume, &sum).map_err(|(path, error)| BackupError::store(&path, error))?;
        let mut result = self.pieces.put(self.store.volume, sum, &self.piece[..bytes], &mut self.packed);
        if result.is_err_and(|error| error.is_full()) && self.make_room()? {
            result = self.pieces.put(self.store.volume, sum, &self.piece[..bytes], &mut self.packed);
        }
        let room = result.map_err(|error| BackupError::store(&self.store.folder, error))?;
        self.written.insert(sum);
        self.done.written += room;
        self.since += room;
        self.unnamed += room;
        // In the middle of a long file, too: whatever has no name is read by the next backup
        // before it does anything else.
        if self.unnamed >= self.checkpoint_bytes() {
            self.name_parts()?;
        }
        Ok(sum)
    }

    /// Throws away what a backup that was cut off has left behind and this one has no use
    /// for. Says whether there was something.
    fn make_room(&mut self) -> Result<bool, BackupError> {
        if !core::mem::take(&mut self.can_make_room) {
            return Ok(false);
        }
        let (mut needed, unsure) = self.store.needed(&self.finished, &[])?;
        if !unsure.is_empty() {
            return Ok(false);
        }
        needed.extend([&self.used, &self.taken, &self.written].into_iter().flatten());
        // The lists have been read, and are in the way like all the rest.
        let had_lists = !self.unfinished.is_empty();
        self.forget_unfinished()?;
        let (count, _) = self.store.sweep(&mut self.pieces, &needed)?;
        // A volume with a journal gives the room out again when the medium has the
        // changes.
        self.store.sync()?;
        Ok(had_lists || count > 0)
    }

    /// Gives the new pieces their names. First they have to be on the medium with all they
    /// hold: a piece that has its name is whole.
    fn name_parts(&mut self) -> Result<(), BackupError> {
        self.unnamed = 0;
        self.store.sync()?;
        self.pieces.name_parts(self.store.volume).map_err(|(path, error)| BackupError::store(&path, error))
    }

    /// Enters what is done in the list, so that the next backup can go on from there if
    /// this one is cut off.
    fn checkpoint(&mut self) -> Result<(), BackupError> {
        self.since = 0;
        // A list that was written by half cannot be written again, so this is asked before.
        // Whoever does not know how much is free will see.
        let bytes = self.lines.text.len() as u64 + ROOM_FOR_NAMES;
        if self.can_make_room && self.store.volume.info().is_ok_and(|info| info.free_bytes < bytes) {
            self.make_room()?;
        }
        self.name_parts()?;
        let path = self.store.new_list_path(self.name);
        for piece in self.lines.text.chunks(STEP_BYTES) {
            let mode = if self.has_list { WriteMode::Append } else { WriteMode::Replace };
            // Also if it fails there may be something of it.
            self.has_list = true;
            self.store.volume.write(&path, piece, mode).map_err(|error| BackupError::store(&path, error))?;
        }
        // With its memory: the list can be as long as everything else that is kept there.
        self.lines.text = Vec::new();
        Ok(())
    }

    fn finish(&mut self) -> Result<(), BackupError> {
        self.lines.end();
        self.checkpoint()?;
        // The names of the pieces and the whole list, before it counts.
        self.store.sync()?;
        if !self.store.finish_list(&self.pieces, self.name)? {
            let path = self.store.new_list_path(self.name);
            return Err(BackupError::Store(path, FsError::Corrupt(NOT_AS_WRITTEN)));
        }
        self.finished.push(self.name);
        self.done.untidy = self.tidy().err();
        Ok(())
    }

    /// Takes away what nobody needs now that the backup is there.
    fn tidy(&mut self) -> Result<(), BackupError> {
        self.forget_unfinished()?;
        let mut is_clean = true;
        if self.is_littered {
            let (needed, unsure) = self.store.needed(&self.finished, &[])?;
            is_clean = unsure.is_empty();
            if is_clean {
                self.store.sweep(&mut self.pieces, &needed)?;
            }
        } else {
            // Of a file that was read more than once.
            for sum in self.written.difference(&self.used) {
                self.pieces.remove(self.store.volume, sum).map_err(|(path, error)| BackupError::store(&path, error))?;
            }
        }
        // Pieces that were damaged and are there again.
        self.pieces.settle_strays(self.store.volume).map_err(|(path, error)| BackupError::store(&path, error))?;
        if is_clean { self.store.unmark() } else { self.store.sync() }
    }

    /// Removes the lists of backups that were cut off.
    fn forget_unfinished(&mut self) -> Result<(), BackupError> {
        for name in core::mem::take(&mut self.unfinished) {
            let path = self.store.new_list_path(name);
            match self.store.volume.remove(&path) {
                Ok(()) | Err(FsError::NotFound) => {}
                Err(error) => return Err(BackupError::store(&path, error)),
            }
        }
        Ok(())
    }

    /// Leaves everything so that the next backup can go on from here.
    fn pause(&mut self) -> Result<(), BackupError> {
        self.checkpoint()?;
        self.store.sync()
    }

    /// Throws away everything that was done. The older backups are as they were, and the
    /// volume has the room it had.
    fn give_up(&mut self) -> Result<(), BackupError> {
        if self.has_list {
            self.unfinished.push(self.name);
        }
        self.forget_unfinished()?;
        // Asked anew: the last thing to fail may have been the last thing to do, and the
        // backup is finished.
        let finished = self.store.snapshots()?;
        let (needed, unsure) = self.store.needed(&finished, &[])?;
        if unsure.is_empty() {
            self.store.sweep(&mut self.pieces, &needed)?;
            self.store.unmark()
        } else {
            for sum in self.written.difference(&needed) {
                self.pieces.remove(self.store.volume, sum).map_err(|(path, error)| BackupError::store(&path, error))?;
            }
            self.store.sync()
        }
    }
}

impl Store<'_> {
    /// Gives a list its own name if it is whole and all its pieces are there, and says
    /// whether it was. The list of a backup that was only just cut off can be.
    fn finish_list(&mut self, pieces: &Pieces, name: Name) -> Result<bool, BackupError> {
        let (new, path) = (self.new_list_path(name), self.list_path(name));
        let snapshot = Snapshot::read(self.volume, &new, name).map_err(|error| BackupError::store(&new, error))?;
        let mut needed = BTreeSet::new();
        named(&snapshot.things, &mut needed);
        if !snapshot.whole || !needed.iter().all(|sum| pieces.has(sum, None)) {
            return Ok(false);
        }
        // If the renaming was cut off before, both names may lead to the one file.
        let result = match self.volume.rename(&new, &path) {
            Err(FsError::AlreadyExists) => self.volume.replace(&new, &path),
            result => result,
        };
        result.map_err(|error| BackupError::store(&path, error))?;
        self.sync()?;
        Ok(true)
    }
}
