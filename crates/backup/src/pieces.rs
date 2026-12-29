//! The pieces of the files, each under the sum of its contents.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;
use core::fmt;

use duffos_archive::{Stop, gzip};
use duffos_fs::{FileSystem, FsError, WriteMode, path};
use duffos_lang::{Say, Speaker, say};
use duffos_net::time::Zone;
use duffos_pack::{Sha256, Sum};

use crate::error::is_the_end;
use crate::lines::{read_sum, write_sum};

/// How long a piece is.
pub const PIECE_BYTES: usize = 16 * 1024 * 1024;
/// The longest piece that is read. Whatever a list says, no more is kept in memory.
pub const MAX_PIECE_BYTES: usize = 64 * 1024 * 1024;
/// Bytes that go to the volume, or come from it, at once.
pub(crate) const STEP_BYTES: usize = 1024 * 1024;

/// The ending of a piece that is packed.
const PACKED: &str = ".gz";
/// The ending of a piece that may not be there as a whole yet.
const PART: &str = ".part";
/// The ending of a piece that turned out to be something else than it was.
const BAD: &str = ".bad";

/// Why a piece is no good.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// It is not there.
    Missing,
    /// What is there is not what was written.
    Damaged,
    /// The disk does not give it out.
    Unread(FsError),
    /// The list of the backup does not say which pieces the file has.
    Unnamed,
}

impl Say for Trouble {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Trouble::Missing => say!(to, "a part of it is missing in the backup"),
            Trouble::Damaged => say!(to, "a part of it is damaged in the backup"),
            Trouble::Unread(error) => say!(to, "a part of it cannot be read: {error}", error = error),
            Trouble::Unnamed => say!(to, "the list of the backup does not say what belongs to it"),
        }
    }
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// How a piece is on the volume.
#[derive(Debug, Clone, Copy)]
struct Stored {
    packed: bool,
    bytes: u64,
    /// It still has the name of a part.
    part: bool,
}

/// All the pieces there are.
pub(crate) struct Pieces {
    folder: String,
    there: BTreeMap<Sum, Stored>,
    /// Which of the 256 folders are there.
    folders: [bool; 256],
    /// The ones of which nobody knows what is in them, and why that is so.
    unlisted: [bool; 256],
    pub unread: Option<(String, FsError)>,
    /// Files that were pieces once, or were to become some.
    pub strays: Vec<String>,
}

/// What the name of a file here means.
enum Named {
    Piece { sum: Sum, packed: bool },
    Part { sum: Sum, packed: bool },
    Bad,
    /// Nothing of ours.
    Other,
}

fn read_name(name: &str) -> Named {
    let (rest, is_part) = name.strip_suffix(PART).map_or((name, false), |rest| (rest, true));
    if rest.strip_suffix(BAD).is_some_and(|rest| read_sum(rest.strip_suffix(PACKED).unwrap_or(rest)).is_some()) {
        return Named::Bad;
    }
    let (rest, packed) = rest.strip_suffix(PACKED).map_or((rest, false), |rest| (rest, true));
    match read_sum(rest) {
        Some(sum) if is_part => Named::Part { sum, packed },
        Some(sum) => Named::Piece { sum, packed },
        None => Named::Other,
    }
}

/// Which piece a file was, or was to become.
fn stray_sum(path: &str) -> Option<Sum> {
    path::file_name(path)?.get(..2 * size_of::<Sum>()).and_then(read_sum)
}

impl Pieces {
    /// Looks what is there in `folder`. If a part of that cannot be read, the rest is
    /// still good to restore from: see [`Self::look`].
    pub fn load(volume: &mut dyn FileSystem, folder: String) -> Result<Self, FsError> {
        let mut pieces = Self {
            folder,
            there: BTreeMap::new(),
            folders: [false; 256],
            unlisted: [false; 256],
            unread: None,
            strays: Vec::new(),
        };
        let folders = match volume.list(&pieces.folder) {
            Ok(folders) => folders,
            // There was no backup yet.
            Err(FsError::NotFound) => return Ok(pieces),
            Err(error) if is_the_end(error) || error == FsError::NoMemory => return Err(error),
            Err(error) => {
                pieces.unread = Some((pieces.folder.clone(), error));
                pieces.unlisted = [true; 256];
                return Ok(pieces);
            }
        };
        for folder in folders.iter().filter(|folder| folder.is_dir) {
            let Some(number) = Some(&folder.name)
                .filter(|name| name.len() == 2 && name.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
                .and_then(|name| u8::from_str_radix(name, 16).ok())
            else {
                continue;
            };
            pieces.folders[number as usize] = true;
            let inside = path::join(&pieces.folder, &folder.name);
            let files = match volume.list(&inside) {
                Ok(files) => files,
                Err(error) if is_the_end(error) || error == FsError::NoMemory => return Err(error),
                Err(error) => {
                    pieces.unread = Some((inside, error));
                    pieces.unlisted[number as usize] = true;
                    continue;
                }
            };
            for file in files.into_iter().filter(|file| !file.is_dir) {
                match read_name(&file.name) {
                    Named::Piece { sum, packed } if sum[0] == number => {
                        pieces.there.insert(sum, Stored { packed, bytes: file.size, part: false });
                    }
                    Named::Part { .. } | Named::Bad => pieces.strays.push(path::join(&inside, &file.name)),
                    _ => {}
                }
            }
        }
        Ok(pieces)
    }

    /// Looks for a piece in a folder that could not be listed. Where only a part of a
    /// folder is damaged, what is in the rest of it can still be found by its name.
    pub fn look(&mut self, volume: &mut dyn FileSystem, sum: &Sum) -> Result<(), FsError> {
        let mut result = Ok(());
        if self.unlisted[sum[0] as usize] && !self.there.contains_key(sum) {
            for packed in [false, true] {
                let stored = Stored { packed, bytes: 0, part: false };
                match volume.metadata(&self.path(sum, stored)) {
                    Ok(is) => {
                        self.there.insert(*sum, Stored { bytes: is.size, ..stored });
                        return Ok(());
                    }
                    Err(FsError::NotFound) => {}
                    Err(error) => result = Err(error),
                }
            }
        }
        result
    }

    /// The name of a piece without an ending.
    fn base(&self, sum: &Sum) -> String {
        let mut base = format!("{}/{:02x}/", self.folder, sum[0]);
        write_sum(sum, &mut base);
        base
    }

    fn path(&self, sum: &Sum, stored: Stored) -> String {
        [self.base(sum).as_str(), if stored.packed { PACKED } else { "" }, if stored.part { PART } else { "" }].concat()
    }

    /// Whether this piece is there, by all that can be said without reading it.
    /// `bytes` is how long it is unpacked, if that is known.
    pub fn has(&self, sum: &Sum, bytes: Option<u64>) -> bool {
        self.there.get(sum).is_some_and(|stored| {
            stored.bytes > 0 && bytes.is_none_or(|bytes| if stored.packed { stored.bytes < bytes } else { stored.bytes == bytes })
        })
    }

    /// All pieces, and how much room each takes.
    pub fn all(&self) -> impl ExactSizeIterator<Item = (Sum, u64)> {
        self.there.iter().map(|(sum, stored)| (*sum, stored.bytes))
    }

    /// Reads a piece into `into`, and holds it against its sum.
    pub fn get(&self, volume: &mut dyn FileSystem, sum: &Sum, into: &mut Vec<u8>) -> Result<(), Trouble> {
        let stored = *self.there.get(sum).ok_or(Trouble::Missing)?;
        self.read(volume, sum, stored, into)
    }

    fn read(&self, volume: &mut dyn FileSystem, sum: &Sum, stored: Stored, into: &mut Vec<u8>) -> Result<(), Trouble> {
        let bytes = usize::try_from(stored.bytes).ok().filter(|bytes| *bytes <= MAX_PIECE_BYTES).ok_or(Trouble::Damaged)?;
        let path = self.path(sum, stored);
        if stored.packed {
            let mut packed = Vec::new();
            read_file(volume, &path, bytes, &mut packed)?;
            unpack(&packed, into)?;
        } else {
            read_file(volume, &path, bytes, into)?;
        }
        if Sha256::of(into) == *sum { Ok(()) } else { Err(Trouble::Damaged) }
    }

    /// Writes a piece that is not there, packed if that is worth it, and says how
    /// much room it takes. It has the name of a part until [`Self::name_parts`].
    pub fn put(&mut self, volume: &mut dyn FileSystem, sum: Sum, data: &[u8], room: &mut Vec<u8>) -> Result<u64, FsError> {
        let packed = pack(data, room);
        let data = if packed { room.as_slice() } else { data };
        let stored = Stored { packed, bytes: data.len() as u64, part: true };
        let folder = sum[0] as usize;
        if !self.folders[folder] {
            make_folder(volume, &format!("{}/{folder:02x}", self.folder))?;
            self.folders[folder] = true;
        }
        let path = self.path(&sum, stored);
        for (index, piece) in data.chunks(STEP_BYTES).enumerate() {
            let mode = if index == 0 { WriteMode::Replace } else { WriteMode::Append };
            if let Err(error) = volume.write(&path, piece, mode) {
                // What is there of it is of no use to anybody. If it cannot be taken
                // away now it is with the next backup.
                let _ = volume.remove(&path);
                return Err(error);
            }
        }
        self.there.insert(sum, stored);
        Ok(stored.bytes)
    }

    /// Gives the pieces that were written since the last time their own names. They
    /// have to be on the medium by then: whoever finds a piece under its name takes
    /// it for whole.
    pub fn name_parts(&mut self, volume: &mut dyn FileSystem) -> Result<(), (String, FsError)> {
        let parts: Vec<Sum> = self.there.iter().filter(|(_, stored)| stored.part).map(|(sum, _)| *sum).collect();
        for sum in parts {
            self.name_part(volume, sum)?;
        }
        Ok(())
    }

    fn name_part(&mut self, volume: &mut dyn FileSystem, sum: Sum) -> Result<(), (String, FsError)> {
        let base = self.base(&sum);
        if let Some(stored) = self.there.get_mut(&sum) {
            let packed = if stored.packed { PACKED } else { "" };
            let named = [&base, packed].concat();
            volume.rename(&[&named, PART].concat(), &named).map_err(|error| (named, error))?;
            stored.part = false;
        }
        Ok(())
    }

    /// Looks at what an earlier backup has left behind: a part that is whole becomes
    /// a piece, everything else goes. What was set aside as damaged goes as soon as
    /// there is a good one, and otherwise stays.
    pub fn settle_strays(&mut self, volume: &mut dyn FileSystem) -> Result<(), (String, FsError)> {
        let mut contents = Vec::new();
        for path in core::mem::take(&mut self.strays) {
            let at = |error| (path.clone(), error);
            let name = path::file_name(&path).unwrap_or_default();
            match read_name(name) {
                Named::Part { sum, packed } => {
                    let bytes = volume.metadata(&path).map_err(at)?.size;
                    let stored = Stored { packed, bytes, part: true };
                    if self.read(volume, &sum, stored, &mut contents).is_err() {
                        volume.remove(&path).map_err(at)?;
                    } else if self.there.contains_key(&sum) {
                        // A renaming that was cut off can leave both names for one
                        // file. To remove one of them would take the contents from
                        // the other; to put it in its place does not.
                        let named = self.path(&sum, Stored { part: false, ..stored });
                        match volume.replace(&path, &named) {
                            Ok(()) => {}
                            Err(FsError::Unsupported(_)) => volume.remove(&path).map_err(at)?,
                            Err(error) => return Err(at(error)),
                        }
                        self.there.insert(sum, Stored { part: false, ..stored });
                    } else {
                        self.there.insert(sum, stored);
                        match self.name_part(volume, sum) {
                            // The volume is full to the last byte. Then it goes, or nobody
                            // could make room any more.
                            Err((_, error)) if error.is_full() => {
                                self.remove(volume, &sum)?;
                            }
                            result => result?,
                        }
                    }
                }
                _ => {
                    if stray_sum(&path).is_some_and(|sum| self.there.contains_key(&sum)) {
                        volume.remove(&path).map_err(at)?;
                    } else {
                        self.strays.push(path);
                    }
                }
            }
        }
        Ok(())
    }

    /// Takes a piece that is not what it should be out of the way. Its file stays, for
    /// somebody who wants to look what is left of it, and the next backup that has
    /// these contents writes them anew.
    pub fn set_aside(&mut self, volume: &mut dyn FileSystem, sum: &Sum) -> Result<(), (String, FsError)> {
        let Some(stored) = self.there.get(sum).copied() else {
            return Ok(());
        };
        let path = self.path(sum, stored);
        let aside = [&path, BAD].concat();
        match volume.remove(&aside) {
            Ok(()) | Err(FsError::NotFound) => {}
            Err(error) => return Err((aside, error)),
        }
        volume.rename(&path, &aside).map_err(|error| (path, error))?;
        self.there.remove(sum);
        self.strays.push(aside);
        Ok(())
    }

    /// Removes what was set aside as damaged and is not in `needed`.
    pub fn forget_strays(&mut self, volume: &mut dyn FileSystem, needed: &BTreeSet<Sum>) -> Result<(), (String, FsError)> {
        for path in core::mem::take(&mut self.strays) {
            if stray_sum(&path).is_some_and(|sum| needed.contains(&sum)) {
                self.strays.push(path);
            } else {
                volume.remove(&path).map_err(|error| (path, error))?;
            }
        }
        Ok(())
    }

    /// Removes a piece and says how much room it took.
    pub fn remove(&mut self, volume: &mut dyn FileSystem, sum: &Sum) -> Result<u64, (String, FsError)> {
        let Some(stored) = self.there.get(sum).copied() else {
            return Ok(0);
        };
        let path = self.path(sum, stored);
        match volume.remove(&path) {
            Ok(()) | Err(FsError::NotFound) => {}
            Err(error) => return Err((path, error)),
        }
        self.there.remove(sum);
        Ok(stored.bytes)
    }
}

/// Makes a folder, if it is not there already.
pub(crate) fn make_folder(volume: &mut dyn FileSystem, path: &str) -> Result<(), FsError> {
    match volume.create_dir(path) {
        // Not every error of a folder that is there says so: one above all volumes may
        // not be made by anybody.
        Err(_) if volume.metadata(path).is_ok_and(|is| is.is_dir) => Ok(()),
        result => result,
    }
}

/// Memory for this many bytes, if there is some.
pub(crate) fn make_room(room: &mut Vec<u8>, bytes: usize) -> Result<(), FsError> {
    room.clear();
    room.try_reserve_exact(bytes).map_err(|_| FsError::NoMemory)?;
    room.resize(bytes, 0);
    Ok(())
}

/// Reads a file that is `bytes` long.
pub(crate) fn read_file(volume: &mut dyn FileSystem, path: &str, bytes: usize, into: &mut Vec<u8>) -> Result<(), Trouble> {
    make_room(into, bytes).map_err(Trouble::Unread)?;
    let mut done = 0;
    while done < bytes {
        let end = bytes.min(done + STEP_BYTES);
        match volume.read_at(path, done as u64, &mut into[done..end]) {
            Ok(0) => return Err(Trouble::Damaged),
            Ok(count) => done += count,
            Err(FsError::NotFound) => return Err(Trouble::Missing),
            Err(error) => return Err(Trouble::Unread(error)),
        }
    }
    Ok(())
}

/// Packs contents into `into`, and says whether that saves a twentieth.
fn pack(data: &[u8], into: &mut Vec<u8>) -> bool {
    /// After so many bytes it is known whether it is worth going on. Pictures, sound
    /// and archives are packed already, and there is a lot of them.
    const TRIAL: usize = 1024 * 1024;
    let worth = |bytes: usize| bytes - bytes / 20;
    into.clear();
    let given = Cell::new(0);
    let mut out = |packed: &[u8]| {
        if into.len() + packed.len() > worth(data.len()) || given.get() >= TRIAL && into.len() > worth(given.get()) {
            return Err(Stop);
        }
        into.extend_from_slice(packed);
        Ok(())
    };
    let Ok(mut writer) = gzip::Writer::new(&mut out, None, None, Zone::UTC) else {
        return false;
    };
    for piece in data.chunks(TRIAL / 16) {
        if writer.write(piece).is_err() {
            return false;
        }
        given.set(given.get() + piece.len());
    }
    writer.finish().is_ok()
}

fn unpack(mut packed: &[u8], into: &mut Vec<u8>) -> Result<(), Trouble> {
    into.clear();
    let mut reader = gzip::Reader::open(&mut packed, MAX_PIECE_BYTES as u64).map_err(|_| Trouble::Damaged)?;
    let mut done = 0;
    loop {
        if into.len() < done + STEP_BYTES {
            into.try_reserve(STEP_BYTES).map_err(|_| Trouble::Unread(FsError::NoMemory))?;
            into.resize(done + STEP_BYTES, 0);
        }
        match reader.read(&mut into[done..]).map_err(|_| Trouble::Damaged)? {
            0 => break,
            count => done += count,
        }
    }
    into.truncate(done);
    Ok(())
}
