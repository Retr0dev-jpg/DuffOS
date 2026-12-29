//! Files and folders.
//!
//! A path names a file from the root of the volume, like `/Home/notes.txt`,
//! or from the current folder of the program ([`crate::env::folder`]), like
//! `notes.txt` or `../Pictures`; names are found without regard to large
//! and small letters. What a program may read and change depends on where it was
//! started from ([`crate::env::is_system`]), on where the file is, and on
//! whose it is ([`access()`]).
//!
//! The functions here name the file they mean each time, and that is all it takes to
//! read or write a whole one. [`File`] is one that stays open: for a file that is read or
//! changed in parts, and for one that has to stay where it is meanwhile.

mod file;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

pub use duffos_abi::access;
use duffos_abi::{DateTime, DirEntry, ENTRY_FOLDER, Error, VolumeInfo, WRITE_APPEND, WRITE_REPLACE, call};
use duffos_lang::{Name, Say, Speaker, say};

pub use self::file::{File, Keep, Options, Seek, State};
use crate::sys;

/// A file or a folder, as a folder lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The name, as it is stored.
    pub name: String,
    /// Size in bytes; zero for a folder.
    pub size: u64,
    pub is_folder: bool,
    /// When it was last changed, if that is recorded.
    pub modified: Option<DateTime>,
}

/// The volume: its name, its size and what is free on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    pub label: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    /// Bytes of the pieces the volume hands out to files.
    pub cluster_bytes: u32,
}

/// Reads the records the kernel writes for the entries of a folder. What
/// is cut short or is not text ends the reading; the entries before it
/// are returned.
pub fn parse_entries(mut bytes: &[u8]) -> Vec<Entry> {
    let mut entries = Vec::new();
    while let Some(header) = duffos_abi::from_bytes::<DirEntry>(bytes) {
        let name_len = header.name_len as usize;
        let record_len = DirEntry::record_len(name_len);
        let Some(name) = bytes.get(DirEntry::HEADER..DirEntry::HEADER + name_len) else {
            break;
        };
        let Ok(name) = core::str::from_utf8(name) else {
            break;
        };
        entries.push(Entry {
            name: String::from(name),
            size: header.size,
            is_folder: header.flags & ENTRY_FOLDER != 0,
            modified: (header.modified.valid != 0).then_some(header.modified),
        });
        bytes = bytes.get(record_len..).unwrap_or(&[]);
    }
    entries
}

/// What can be read of a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// Why there may be more in the folder: a part of it is damaged, or the disk cannot read
    /// it. `None` if that is everything. Whoever shows or copies what there is says it.
    pub missing: Option<Error>,
}

/// Asks for records with a buffer that grows until they fit. `why` is where the kernel
/// answers, with [`call::FS_LIST_READABLE`], why there may be more.
fn records(number: u64, path: &str, why: Option<&mut u64>) -> Result<Vec<Entry>, Error> {
    let why = why.map_or(0, |why| (&raw mut *why) as u64);
    let (path_at, path_len) = sys::span(path.as_bytes());
    let mut buffer = alloc::vec![0u8; 1024];
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the
        // buffer, which is this function's, and one number to `why`, which is
        // the caller's.
        let needed = unsafe { sys::ask(number, [path_at, path_len, buffer_at, buffer_len, why, 0]) }? as usize;
        if needed <= buffer.len() {
            return Ok(parse_entries(&buffer[..needed]));
        }
        // The folder may grow between two calls: ask again as often as it
        // takes.
        buffer.resize(needed, 0);
    }
}

/// Lists a folder, in the order the entries are stored: all of it, or an error.
pub fn list(path: &str) -> Result<Vec<Entry>, Error> {
    records(call::FS_LIST, path, None)
}

/// Lists what can be read of a folder where a part of it is damaged, and says that there may
/// be more ([`Listing::missing`]): for whoever shows a folder, or saves what is left.
pub fn list_readable(path: &str) -> Result<Listing, Error> {
    let mut why = 0;
    let entries = records(call::FS_LIST_READABLE, path, Some(&mut why))?;
    Ok(Listing { entries, missing: (why != 0).then(|| Error::from_code(why as u32)) })
}

/// Describes one file or folder.
pub fn metadata(path: &str) -> Result<Entry, Error> {
    records(call::FS_METADATA, path, None)?.pop().ok_or(Error::NotFound)
}

/// Whether there is a file or a folder with this path.
pub fn exists(path: &str) -> bool {
    metadata(path).is_ok()
}

/// The volume.
pub fn volume() -> Result<Volume, Error> {
    let mut info = VolumeInfo {
        total_bytes: 0,
        free_bytes: 0,
        cluster_bytes: 0,
        label_len: 0,
        label: [0; 32],
    };
    // SAFETY: the kernel writes one `VolumeInfo` to the address, which is
    // that of a `VolumeInfo` of this function.
    unsafe { sys::ask(call::FS_INFO, [(&raw mut info) as u64, 0, 0, 0, 0, 0]) }?;
    let label = &info.label[..(info.label_len as usize).min(info.label.len())];
    Ok(Volume {
        label: String::from(core::str::from_utf8(label).unwrap_or("")),
        total_bytes: info.total_bytes,
        free_bytes: info.free_bytes,
        cluster_bytes: info.cluster_bytes,
    })
}

/// Reads from a file, from `offset` on, into `buffer`. Returns the number
/// of bytes read, which is less than the buffer holds only at the end of
/// the file.
pub fn read_at(path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, Error> {
    let (path_at, path_len) = sys::span(path.as_bytes());
    let (buffer_at, buffer_len) = sys::span_mut(buffer);
    // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer,
    // which the caller lent for it.
    unsafe { sys::ask(call::FS_READ, [path_at, path_len, offset, buffer_at, buffer_len, 0]) }.map(|read| read as usize)
}

/// Reads a whole file.
pub fn read(path: &str) -> Result<Vec<u8>, Error> {
    let entry = metadata(path)?;
    if entry.is_folder {
        return Err(Error::IsAFolder);
    }
    let size = usize::try_from(entry.size).map_err(|_| Error::NoMemory)?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size).map_err(|_| Error::NoMemory)?;
    bytes.resize(size, 0);
    let mut done = 0;
    while done < bytes.len() {
        match read_at(path, done as u64, &mut bytes[done..])? {
            // The file became shorter while it was read.
            0 => break,
            count => done += count,
        }
    }
    bytes.truncate(done);
    Ok(bytes)
}

/// Reads a whole file that holds text. [`Error::BadText`] if it does not.
pub fn read_to_string(path: &str) -> Result<String, Error> {
    String::from_utf8(read(path)?).map_err(|_| Error::BadText)
}

fn write_with(path: &str, data: &[u8], mode: u64) -> Result<(), Error> {
    let (path_at, path_len) = sys::span(path.as_bytes());
    let (data_at, data_len) = sys::span(data);
    // SAFETY: the kernel only reads the path and the data.
    unsafe { sys::ask(call::FS_WRITE, [path_at, path_len, data_at, data_len, mode, 0]) }.map(|_| ())
}

/// Writes a file: makes it, or replaces all it holds. The system has the
/// data when the call returns; it is on the disk within some seconds, or at
/// once with [`sync`].
pub fn write(path: &str, data: &[u8]) -> Result<(), Error> {
    write_with(path, data, WRITE_REPLACE)
}

/// Adds to the end of a file, which is made if it is not there.
pub fn append(path: &str, data: &[u8]) -> Result<(), Error> {
    write_with(path, data, WRITE_APPEND)
}

/// The calls that take one path and have nothing to answer.
fn change(number: u64, path: &str) -> Result<(), Error> {
    let (path_at, path_len) = sys::span(path.as_bytes());
    // SAFETY: the kernel only reads the path.
    unsafe { sys::ask(number, [path_at, path_len, 0, 0, 0, 0]) }.map(|_| ())
}

/// Makes an empty folder.
pub fn create_dir(path: &str) -> Result<(), Error> {
    change(call::FS_CREATE_DIR, path)
}

/// Removes a file or an empty folder.
pub fn remove(path: &str) -> Result<(), Error> {
    change(call::FS_REMOVE, path)
}

/// Gives a file or a folder another name or another place. It keeps its owner and its
/// rights ([`access()`]); into the home folder of somebody comes nothing that he cannot read.
pub fn rename(from: &str, to: &str) -> Result<(), Error> {
    let (from_at, from_len) = sys::span(from.as_bytes());
    let (to_at, to_len) = sys::span(to.as_bytes());
    // SAFETY: the kernel only reads the two paths.
    unsafe { sys::ask(call::FS_RENAME, [from_at, from_len, to_at, to_len, 0, 0]) }.map(|_| ())
}

/// Puts the file at `from` in the place of the file at `to`, in one step: at
/// every moment there is a file at `to`, with all of the old contents or all
/// of the new ones. Without a file at `to` this is [`rename`].
///
/// A program that writes a file anew writes the new contents beside it, with
/// [`write`], and then calls this: a disk that is full or a power cut in the
/// middle leaves the old file whole. The new contents outlast a power cut
/// from the next [`sync`] on. The owner and the rights are those of the old
/// file afterwards, and until then what is beside it has those of the folder.
pub fn replace(from: &str, to: &str) -> Result<(), Error> {
    let (from_at, from_len) = sys::span(from.as_bytes());
    let (to_at, to_len) = sys::span(to.as_bytes());
    // SAFETY: the kernel only reads the two paths.
    unsafe { sys::ask(call::FS_REPLACE, [from_at, from_len, to_at, to_len, 0, 0]) }.map(|_| ())
}

/// Changes when a file or a folder is said to have been changed last: for a copy that is to
/// be as old as what it was made from. FAT32 has only the years from 1980 on, and every second one of
/// the seconds.
pub fn set_modified(path: &str, time: DateTime) -> Result<(), Error> {
    let (path_at, path_len) = sys::span(path.as_bytes());
    // SAFETY: the kernel only reads the path and one `DateTime` at the address of this one.
    unsafe { sys::ask(call::FS_SET_TIME, [path_at, path_len, (&raw const time) as u64, 0, 0, 0]) }.map(|_| ())
}

/// Waits until every change made so far on the volume that holds `path` is on
/// the medium, where a power cut does not take it away again. The system does
/// this by itself some seconds after a change; a program calls it before it
/// tells the user that something is safe. It can take a moment.
pub fn sync(path: &str) -> Result<(), Error> {
    change(call::FS_SYNC, path)
}

/// Whose a file or a folder is, and who may do what with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    /// The number of the user it belongs to ([`crate::users::list`]), or
    /// [`access::SYSTEM`].
    pub owner: u32,
    /// The bits of [`access`], added up.
    pub mode: u32,
}

/// Whose the file or folder at `path` is. What is in the home folder of whoever
/// is signed in is his. [`Error::Unsupported`] where this is not kept, on FAT32,
/// or does not count, on every volume but the one the system runs from.
pub fn access(path: &str) -> Result<Access, Error> {
    set_access(path, None, None)
}

/// Gives a file or a folder another owner, other rights, or both, and answers
/// what it had before. What is in a folder is not changed along with it. The
/// rights are for the owner to change or for an administrator, the owner only
/// for an administrator.
pub fn set_access(path: &str, owner: Option<u32>, mode: Option<u32>) -> Result<Access, Error> {
    let (path_at, path_len) = sys::span(path.as_bytes());
    let [owner, mode] = [owner, mode].map(|given| given.map_or(access::KEEP, u64::from));
    // SAFETY: the kernel only reads the path.
    let before = unsafe { sys::ask(call::FS_ACCESS, [path_at, path_len, owner, mode, 0, 0]) }?;
    Ok(Access { owner: (before >> 32) as u32, mode: before as u32 })
}

/// A number that changes whenever what is on the volume may have changed,
/// whoever changed it and wherever. A program that shows a folder follows
/// that one instead ([`crate::follow`]).
pub fn generation() -> u64 {
    sys::ask_plain(call::FS_GENERATION, [0; 6]).unwrap_or(0)
}

/// A number that changes whenever what is at `path` may have changed, whoever
/// changed it: a file, or what is right in a folder. What happens further down
/// does not count. A [`Follower`](crate::follow::Follower) asks for it at the
/// right times.
pub fn changes(path: &str) -> Result<u64, Error> {
    let (path_at, path_len) = sys::span(path.as_bytes());
    // SAFETY: the kernel only reads the path.
    unsafe { sys::ask(call::FS_CHANGES, [path_at, path_len, 0, 0, 0, 0]) }
}

/// The words that go with the last error of this program, where an error
/// has some: a damaged volume says what is damaged. Empty otherwise.
pub fn error_detail() -> String {
    let mut buffer = [0u8; 256];
    let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
    // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer,
    // which is this function's.
    let length = unsafe { sys::ask(call::ERROR_DETAIL, [buffer_at, buffer_len, 0, 0, 0, 0]) }.unwrap_or(0) as usize;
    let mut fits = length.min(buffer.len());
    // What did not fit whole may end inside a character.
    while fits > 0 && core::str::from_utf8(&buffer[..fits]).is_err() {
        fits -= 1;
    }
    String::from(core::str::from_utf8(&buffer[..fits]).unwrap_or(""))
}

/// An error of a file with the words the system adds to it, from [`describe`]:
/// "file system is damaged (a file ends before its length)", or, if another program has
/// the file open, "Notepad is using it". In English as it
/// stands, and through [`crate::lang::shown`] in the language of the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Described {
    error: Error,
    detail: String,
}

impl Say for Described {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        if self.detail.is_empty() {
            self.error.say(to)
        } else if self.error == Error::InUse {
            say!(to, "{program} is using it", program = Name(&self.detail))
        } else {
            to.say("{error} ({why})", &[("error", &self.error), ("why", &Name(&self.detail))])
        }
    }
}

impl fmt::Display for Described {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// The words for an error of a file, with what the system adds to it. To be
/// asked for before the program makes another call.
pub fn describe(error: Error) -> Described {
    let detail = match error {
        Error::Corrupt | Error::Unsupported | Error::ReadOnlyVolume | Error::NotAllowed | Error::InUse => {
            error_detail()
        }
        _ => String::new(),
    };
    Described { error, detail }
}
