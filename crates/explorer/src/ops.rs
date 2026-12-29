//! What the explorer does with files and folders: copying, moving,
//! removing and measuring them, with everything they contain.
//!
//! On a damaged disk not everything can be read. What can be is copied all the same, for
//! that is how somebody saves his files, and he is told what is not among them
//! ([`LeftOut`]). Nothing is moved or removed of which there may be more than can be seen.
//!
//! None of this calls itself for the folders inside a folder: the folders
//! still to do are kept in a list, so that a deep tree does not need a deep
//! stack.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_fs::{FsError, Metadata, WriteMode, path, words};

use crate::{Files, inside, names};

/// Files are copied in pieces of this many bytes: every piece costs a few
/// requests to the disk beside its own, to find where the file goes on.
const PIECE: usize = 1024 * 1024;
/// And in pieces of this many if there is no memory for those.
const SMALL_PIECE: usize = 64 * 1024;

/// The name of a copy that is not a whole one yet.
pub const UNFINISHED: &str = ".copy";

/// Why an operation did not finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// The disk refused.
    Error(FsError),
    /// The one who asked for it said to stop.
    Stopped,
}

impl From<FsError> for Halt {
    fn from(error: FsError) -> Self {
        Halt::Error(error)
    }
}

/// Why not everything was put where it was to go ([`paste`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unpasted {
    /// The path of the thing that could not be done. What comes before it is done, and what comes
    /// behind it was left alone.
    pub source: String,
    pub halt: Halt,
    /// All of it is where it was to go, and could not be taken away where it was, or not all of it.
    pub has_arrived: bool,
}

/// How many of the things that were left out are named.
const MOST_NAMED: usize = 100;

/// What was left out because it is damaged, or because the disk cannot read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    first: Vec<Unread>,
    count: usize,
}

/// One of these things.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unread {
    pub path: String,
    /// It is a folder, and something in it is missing: nobody knows what.
    pub is_folder: bool,
    pub why: FsError,
}

impl LeftOut {
    pub fn note(&mut self, path: &str, is_folder: bool, why: FsError) {
        self.count += 1;
        if self.first.len() < MOST_NAMED {
            self.first.push(Unread { path: String::from(path), is_folder, why });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// How many things there are, those that have no place in [`Self::first`] among them.
    pub fn count(&self) -> usize {
        self.count
    }

    /// The first hundred of them.
    pub fn first(&self) -> &[Unread] {
        &self.first
    }
}

/// Whether there is something at a path. A disk that cannot say counts as
/// yes, so that nothing is written over. Whoever goes on with another name
/// after a yes asks [`is_there`] instead, or [`free_path`].
pub fn exists(files: &mut dyn Files, path: &str) -> bool {
    !matches!(files.metadata(path), Err(FsError::NotFound))
}

/// Whether there is something at a path, or why the disk does not say.
pub fn is_there(files: &mut dyn Files, path: &str) -> Result<bool, FsError> {
    match files.metadata(path) {
        Ok(_) => Ok(true),
        Err(FsError::NotFound) => Ok(false),
        Err(error) => Err(error),
    }
}

/// A path like `wanted` at which there is nothing: the name gets a number if it
/// is taken. An error of the volume ends the search. Behind a name it says
/// nothing about there could be anything, and a disk that is gone says nothing
/// about any name: whoever took that for a name that is taken would look for
/// ever.
pub fn free_path(files: &mut dyn Files, wanted: &str) -> Result<String, FsError> {
    let folder = path::parent(wanted);
    let name = path::file_name(wanted).ok_or(FsError::RootFolder)?;
    let mut number = 1;
    loop {
        let path = path::join(folder, &names::numbered(name, number));
        if !is_there(files, &path)? {
            return Ok(path);
        }
        number += 1;
    }
}

/// The memory that a file of `size` bytes is copied through.
fn room_for_a_piece(size: u64) -> Result<Vec<u8>, FsError> {
    let mut bytes = PIECE.min(size as usize).max(1);
    let mut piece = Vec::new();
    if piece.try_reserve_exact(bytes).is_err() {
        bytes = bytes.min(SMALL_PIECE);
        piece.try_reserve_exact(bytes).map_err(|_| FsError::NoMemory)?;
    }
    piece.resize(bytes, 0);
    Ok(piece)
}

/// Copies the file `from` to `to`, which must not exist. If a part of it cannot be read there
/// is no copy, and `left_out` has it: a file with a hole in it would look like a whole one.
/// Returns whether there is a copy.
fn copy_file(
    files: &mut dyn Files,
    from: &str,
    to: &str,
    size: u64,
    left_out: &mut LeftOut,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<bool, Halt> {
    let mut piece = room_for_a_piece(size)?;
    files.write(to, &[], WriteMode::Replace)?;
    let mut done = 0;
    loop {
        let count = match files.read_at(from, done, &mut piece) {
            Err(why) if why.is_of_one_place() => {
                files.remove(to)?;
                left_out.note(from, false, why);
                return Ok(false);
            }
            read => read?,
        };
        if count == 0 {
            return Ok(true);
        }
        if !go_on() {
            return Err(Halt::Stopped);
        }
        files.write(to, &piece[..count], WriteMode::Append)?;
        done += count as u64;
    }
}

/// Copies a file, or a folder with everything in it, to `to`, which must
/// not exist. `go_on` is asked now and then whether to continue; what was
/// copied until then stays.
///
/// What cannot be read is no reason to stop: it is noted in `left_out`, and whoever says that
/// something was copied says that too. Returns whether there is something at `to` now, which
/// is not so for a file that could not be read.
pub fn copy(
    files: &mut dyn Files,
    from: &str,
    to: &str,
    left_out: &mut LeftOut,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<bool, Halt> {
    let source = files.metadata(from)?;
    if !source.is_dir {
        return copy_file(files, from, to, source.size, left_out, go_on);
    }
    if inside(to, from) {
        return Err(Halt::Error(FsError::IntoItself));
    }
    let mut pending = vec![(String::from(from), String::from(to))];
    while let Some((from, to)) = pending.pop() {
        files.create_dir(&to)?;
        for entry in list_noting(files, &from, left_out)? {
            if !go_on() {
                return Err(Halt::Stopped);
            }
            let (from, to) = (path::join(&from, &entry.name), path::join(&to, &entry.name));
            if entry.is_dir {
                pending.push((from, to));
            } else {
                copy_file(files, &from, &to, entry.size, left_out, go_on)?;
            }
        }
    }
    Ok(true)
}

/// What can be read of a folder. If there may be more in it, `left_out` has the folder.
fn list_noting(files: &mut dyn Files, folder: &str, left_out: &mut LeftOut) -> Result<Vec<Metadata>, FsError> {
    let (entries, missing) = match files.list_readable(folder) {
        Ok(listing) => (listing.entries, listing.missing),
        Err(why) if why.is_of_one_place() => (Vec::new(), Some(why)),
        Err(error) => return Err(error),
    };
    if let Some(why) = missing {
        left_out.note(folder, true, why);
    }
    Ok(entries)
}

/// Moves a file, or a folder with everything in it, to `to` on another volume, where no
/// name can be given to it. If there is a file at `to`, a file takes its place.
///
/// The thing is copied under another name beside `to`, gets its name when all of it is on
/// the disk for good, and is only then removed where it was. So whatever comes in between,
/// a power cut or a disk that is full, there is one whole in either of the two places. What
/// is left of a copy that was not finished is taken away again, unless it was the power cut.
///
/// If not all of it can be read nothing is moved, for what cannot be read would be gone with
/// the rest. Then `left_out` has what that is, and the error is that of the first thing.
pub fn move_across(
    files: &mut dyn Files,
    from: &str,
    to: &str,
    left_out: &mut LeftOut,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<(), Halt> {
    bring_across(files, from, to, left_out, go_on)?;
    take_away(files, from, to)
}

/// The first half of [`move_across`]: afterwards it is in both places.
fn bring_across(
    files: &mut dyn Files,
    from: &str,
    to: &str,
    left_out: &mut LeftOut,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<(), Halt> {
    let is_file = !files.metadata(from)?.is_dir;
    let unfinished = free_path(files, &path::join(path::parent(to), UNFINISHED))?;
    let before = left_out.count;
    let copied = copy(files, from, &unfinished, left_out, go_on).and_then(|_| {
        if left_out.count > before {
            let why = left_out.first.get(before).map_or(FsError::NotFound, |unread| unread.why);
            return Err(Halt::Error(why));
        }
        files.sync(&unfinished)?;
        if is_file && is_there(files, to)? {
            files.replace(&unfinished, to)?;
        } else {
            files.rename(&unfinished, to)?;
        }
        Ok(())
    });
    if copied.is_err() {
        let _ = remove(files, &unfinished, &mut || true);
    }
    copied
}

/// The second half: what has arrived at `to` goes where it was.
fn take_away(files: &mut dyn Files, from: &str, to: &str) -> Result<(), Halt> {
    files.sync(to)?;
    // It is there twice now, and to stop here would leave it that way.
    remove(files, from, &mut || true)
}

/// Whether something with this name is on its way from another volume and not all there yet, as
/// [`move_across`] calls it.
pub fn is_unfinished(name: &str) -> bool {
    name.strip_prefix(UNFINISHED).is_some_and(|rest| {
        let number = rest.strip_prefix(' ').unwrap_or_default();
        rest.is_empty() || (!number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
    })
}

/// Removes a file, or a folder with everything in it. A volume is no folder for this: all
/// that is on it would be gone before it turned out that it cannot be removed.
pub fn remove(files: &mut dyn Files, target: &str, go_on: &mut dyn FnMut() -> bool) -> Result<(), Halt> {
    if path::is_a_volume(target) {
        return Err(Halt::Error(FsError::NotAllowed(words::FOLDER_OF_VOLUMES)));
    }
    if !files.metadata(target)?.is_dir {
        return Ok(files.remove(target)?);
    }
    // One that has to stay where it is says so while everything in it is still there. One that is
    // empty is gone with this.
    match files.remove(target) {
        Err(FsError::FolderNotEmpty) => {}
        answer => return Ok(answer?),
    }
    // A folder is listed first and removed when it comes up again, by
    // which time it is empty.
    let mut pending = vec![(String::from(target), false)];
    while let Some((folder, emptied)) = pending.pop() {
        if emptied {
            files.remove(&folder)?;
            continue;
        }
        pending.push((folder.clone(), true));
        for entry in files.list(&folder)? {
            if !go_on() {
                return Err(Halt::Stopped);
            }
            let child = path::join(&folder, &entry.name);
            if entry.is_dir {
                pending.push((child, false));
            } else {
                files.remove(&child)?;
            }
        }
    }
    Ok(())
}

/// How much a file or a folder holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measure {
    pub bytes: u64,
    pub files: u32,
    /// The folders inside, not counting the folder itself.
    pub folders: u32,
    /// Why there may be more: a part of one of the folders cannot be read.
    pub missing: Option<FsError>,
}

impl Measure {
    /// Adds what something else holds.
    pub fn add(&mut self, other: Measure) {
        self.bytes += other.bytes;
        self.files += other.files;
        self.folders += other.folders;
        self.missing = self.missing.or(other.missing);
    }
}

/// Adds up what a file is, or what a folder contains.
pub fn measure(files: &mut dyn Files, target: &str) -> Result<Measure, FsError> {
    measure_while(files, target, &mut || true).map_err(|halt| match halt {
        Halt::Error(error) => error,
        // Nobody has said that here.
        Halt::Stopped => FsError::InUse,
    })
}

/// The same for what can take long. `go_on` is asked at every folder whether to
/// continue.
pub fn measure_while(files: &mut dyn Files, target: &str, go_on: &mut dyn FnMut() -> bool) -> Result<Measure, Halt> {
    let found = files.metadata(target)?;
    if !found.is_dir {
        return Ok(Measure {
            bytes: found.size,
            files: 1,
            ..Measure::default()
        });
    }
    let mut measure = Measure::default();
    let mut pending = vec![String::from(target)];
    while let Some(folder) = pending.pop() {
        if !go_on() {
            return Err(Halt::Stopped);
        }
        let (entries, missing) = match files.list_readable(&folder) {
            Ok(listing) => (listing.entries, listing.missing),
            Err(why) if why.is_of_one_place() => (Vec::new(), Some(why)),
            Err(error) => return Err(error.into()),
        };
        measure.missing = measure.missing.or(missing);
        for entry in entries {
            if entry.is_dir {
                measure.folders += 1;
                pending.push(path::join(&folder, &entry.name));
            } else {
                measure.files += 1;
                measure.bytes += entry.size;
            }
        }
    }
    Ok(measure)
}

/// Puts the things that were copied or cut into the folder `into`: the
/// ones that were cut are moved there, the ones that were copied are
/// copied. A copy that would get a name that is taken gets another one
/// ("... - copy"); a thing that is moved does not: that is refused.
///
/// Returns the names the things have in `into`. If one of them cannot be
/// done, the rest is left, and the answer says which one it is. So it is when
/// `go_on` says that it is enough: that one is where it is as it was, and so
/// is everything behind it.
/// What cannot be read of those that are copied is left out and noted in
/// `left_out`, as in [`copy`]; what cannot be read whole is not moved to
/// another volume ([`move_across`]).
pub fn paste(
    files: &mut dyn Files,
    sources: &[String],
    cut: bool,
    into: &str,
    left_out: &mut LeftOut,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<Vec<String>, Unpasted> {
    let mut pasted = Vec::new();
    for source in sources {
        let fail = |halt: Halt| Unpasted { source: source.clone(), halt, has_arrived: false };
        if !go_on() {
            return Err(fail(Halt::Stopped));
        }
        let name = path::file_name(source).ok_or_else(|| fail(Halt::Error(FsError::RootFolder)))?;
        let found = match files.metadata(source) {
            Ok(found) => found,
            // What cannot be read of this one is nothing the others have to do with.
            Err(why) if !cut && why.is_of_one_place() => {
                left_out.note(source, false, why);
                continue;
            }
            Err(error) => return Err(fail(error.into())),
        };
        if found.is_dir && inside(into, source) {
            return Err(fail(Halt::Error(FsError::IntoItself)));
        }
        let target = path::join(into, name);
        if cut {
            // Moved to where it is: nothing to do.
            if !path::parent(source).eq_ignore_ascii_case(into) {
                if is_there(files, &target).map_err(|error| fail(error.into()))? {
                    return Err(fail(Halt::Error(FsError::AlreadyExists)));
                }
                match files.rename(source, &target) {
                    Err(FsError::OtherVolume) => {
                        bring_across(files, source, &target, left_out, go_on).map_err(fail)?;
                        take_away(files, source, &target).map_err(|halt| Unpasted { has_arrived: true, ..fail(halt) })?;
                    }
                    moved => moved.map_err(|error| fail(error.into()))?,
                }
            }
            pasted.push(String::from(name));
            continue;
        }
        // If the disk is pulled out between two of the things it is that, and
        // not a name that is taken.
        let target = match is_there(files, &target) {
            Ok(true) => free_path(files, &path::join(into, &names::of_a_copy(name))),
            Ok(false) => Ok(target),
            Err(error) => Err(error),
        }
        .map_err(|error| fail(error.into()))?;
        match copy(files, source, &target, left_out, go_on) {
            Ok(true) => pasted.extend(path::file_name(&target).map(String::from)),
            // The file could not be read. The others can be saved all the same.
            Ok(false) => {}
            Err(halt) => {
                // Half a copy is of no use to anyone.
                let _ = remove(files, &target, &mut || true);
                return Err(fail(halt));
            }
        }
    }
    Ok(pasted)
}
