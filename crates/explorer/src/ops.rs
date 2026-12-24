//! What the explorer does with files and folders: copying, moving,
//! removing and measuring them, with everything they contain.
//!
//! None of this calls itself for the folders inside a folder: the folders
//! still to do are kept in a list, so that a deep tree does not need a deep
//! stack.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_fs::{FsError, WriteMode, path};

use crate::{Files, inside, names};

/// Files are copied in pieces of this many bytes: every piece costs a few
/// requests to the disk beside its own, to find where the file goes on.
const PIECE: usize = 1024 * 1024;
/// And in pieces of this many if there is no memory for those.
const SMALL_PIECE: usize = 64 * 1024;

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

/// Whether there is something at a path. A disk that cannot say counts as
/// yes, so that nothing is written over.
pub fn exists(files: &mut dyn Files, path: &str) -> bool {
    !matches!(files.metadata(path), Err(FsError::NotFound))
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
        match files.metadata(&path) {
            Ok(_) => number += 1,
            Err(FsError::NotFound) => return Ok(path),
            Err(error) => return Err(error),
        }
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

/// Copies the file `from` to `to`, which must not exist.
fn copy_file(
    files: &mut dyn Files,
    from: &str,
    to: &str,
    size: u64,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<(), Halt> {
    let mut piece = room_for_a_piece(size)?;
    files.write(to, &[], WriteMode::Replace)?;
    let mut done = 0;
    loop {
        let count = files.read_at(from, done, &mut piece)?;
        if count == 0 {
            return Ok(());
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
pub fn copy(files: &mut dyn Files, from: &str, to: &str, go_on: &mut dyn FnMut() -> bool) -> Result<(), Halt> {
    let source = files.metadata(from)?;
    if !source.is_dir {
        return copy_file(files, from, to, source.size, go_on);
    }
    if inside(to, from) {
        return Err(Halt::Error(FsError::IntoItself));
    }
    let mut pending = vec![(String::from(from), String::from(to))];
    while let Some((from, to)) = pending.pop() {
        files.create_dir(&to)?;
        for entry in files.list(&from)? {
            if !go_on() {
                return Err(Halt::Stopped);
            }
            let (from, to) = (path::join(&from, &entry.name), path::join(&to, &entry.name));
            if entry.is_dir {
                pending.push((from, to));
            } else {
                copy_file(files, &from, &to, entry.size, go_on)?;
            }
        }
    }
    Ok(())
}

/// Removes a file, or a folder with everything in it.
pub fn remove(files: &mut dyn Files, target: &str, go_on: &mut dyn FnMut() -> bool) -> Result<(), Halt> {
    if !files.metadata(target)?.is_dir {
        return Ok(files.remove(target)?);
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
}

/// Adds up what a file is, or what a folder contains.
pub fn measure(files: &mut dyn Files, target: &str) -> Result<Measure, FsError> {
    let found = files.metadata(target)?;
    if !found.is_dir {
        return Ok(Measure {
            bytes: found.size,
            files: 1,
            folders: 0,
        });
    }
    let mut measure = Measure::default();
    let mut pending = vec![String::from(target)];
    while let Some(folder) = pending.pop() {
        for entry in files.list(&folder)? {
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
/// done, the rest is left, and the error comes with the path it is about.
pub fn paste(
    files: &mut dyn Files,
    sources: &[String],
    cut: bool,
    into: &str,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<Vec<String>, (String, Halt)> {
    let mut pasted = Vec::new();
    for source in sources {
        let fail = |halt: Halt| (source.clone(), halt);
        let name = path::file_name(source).ok_or_else(|| fail(Halt::Error(FsError::RootFolder)))?;
        let found = files.metadata(source).map_err(|error| fail(error.into()))?;
        if found.is_dir && inside(into, source) {
            return Err(fail(Halt::Error(FsError::IntoItself)));
        }
        let target = path::join(into, name);
        if cut {
            // Moved to where it is: nothing to do.
            if !path::parent(source).eq_ignore_ascii_case(into) {
                if exists(files, &target) {
                    return Err(fail(Halt::Error(FsError::AlreadyExists)));
                }
                files.rename(source, &target).map_err(|error| fail(error.into()))?;
            }
            pasted.push(String::from(name));
            continue;
        }
        let name = if exists(files, &target) {
            names::copy_of(name, &mut |candidate| exists(files, &path::join(into, candidate)))
        } else {
            String::from(name)
        };
        let target = path::join(into, &name);
        if let Err(halt) = copy(files, source, &target, go_on) {
            // Half a copy is of no use to anyone.
            let _ = remove(files, &target, &mut || true);
            return Err(fail(halt));
        }
        pasted.push(name);
    }
    Ok(pasted)
}
