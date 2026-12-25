//! The volumes: which there are, opening and closing them, and having one looked at for
//! damage.
//!
//! The one that the system runs from is `/`. Every other one that is open has its files at
//! `/Volumes/<name>`, where [`crate::fs`] works with them as with all others; only a file
//! cannot be renamed from one volume to another ([`Error::OtherVolume`]). What is on a disk
//! that is plugged in while the system runs is opened by itself, unless the user does not want
//! that. Of the disks that are there from the start nothing is opened before a program asks
//! for it.
//!
//! ```ignore
//! for volume in volumes::list()?.iter().filter(|volume| volume.can_be_opened()) {
//!     volumes::open(volume.id)?;
//! }
//! ```

use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::{Error, VolumeRecord, call, volume as abi};
pub use duffos_fs::probe::Content;

use crate::sys;

/// A volume, or a part of a disk that could be one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    /// The number it is called by here. No other one gets it before the next start.
    pub id: u32,
    /// The number of its disk ([`crate::disk::Disk::number`]).
    pub disk: u32,
    /// The partition, counted from 1; 0 if all of the disk is one volume.
    pub partition: u32,
    pub content: Content,
    pub name: String,
    /// The folder that its files are in, if it is open.
    pub path: Option<String>,
    /// The room for files on it. If it is not open, the size of its place on the disk.
    pub total_bytes: u64,
    /// Zero if it is not open, like the next.
    pub free_bytes: u64,
    /// Bytes of the pieces it hands out to files.
    pub cluster_bytes: u32,
    /// The system runs from it.
    pub is_root: bool,
    /// Its disk may be taken out once it is closed.
    pub is_removable: bool,
    pub is_read_only: bool,
    pub is_damaged: bool,
    /// It wants its password.
    pub is_locked: bool,
    /// The computer starts from it, or another system keeps it for itself.
    pub is_system: bool,
    /// How far a check of it is, in thousandths, while there is one.
    pub progress: Option<u32>,
}

impl Volume {
    /// Whether it is closed and [`open`] can do something about that.
    pub fn can_be_opened(&self) -> bool {
        self.path.is_none() && !self.is_system && matches!(self.content, Content::Fat32 | Content::Duff)
    }
}

/// What a number of the system says about what is on a volume. One that this program does not
/// know is something unknown.
fn content(number: u32) -> Content {
    match number {
        abi::EMPTY => Content::Empty,
        abi::FAT32 => Content::Fat32,
        abi::DUFF => Content::Duff,
        abi::ENCRYPTED_DUFF => Content::Encrypted,
        abi::FAT16 => Content::Fat16,
        abi::EXFAT => Content::ExFat,
        abi::NTFS => Content::Ntfs,
        abi::BITLOCKER => Content::BitLocker,
        abi::EXT => Content::Ext,
        abi::LUKS => Content::Luks,
        abi::SWAP => Content::Swap,
        _ => Content::Unknown,
    }
}

/// Reads the records that the kernel writes for volumes. What is cut short or is not text
/// ends the reading; those before it are returned.
pub fn parse(mut bytes: &[u8]) -> Vec<Volume> {
    let mut volumes = Vec::new();
    while let Some(record) = duffos_abi::from_bytes::<VolumeRecord>(bytes) {
        let (name_len, path_len) = (usize::from(record.name_len), usize::from(record.path_len));
        let texts = bytes.get(VolumeRecord::HEADER..VolumeRecord::HEADER + name_len + path_len);
        let Some((name, path)) = texts
            .and_then(|texts| core::str::from_utf8(texts).ok())
            .and_then(|texts| texts.split_at_checked(name_len))
        else {
            break;
        };
        let has = |flag: u32| record.flags & flag != 0;
        volumes.push(Volume {
            id: record.id,
            disk: record.disk,
            partition: record.partition,
            content: content(record.content),
            name: name.into(),
            path: has(abi::OPEN).then(|| path.into()),
            total_bytes: record.total_bytes,
            free_bytes: record.free_bytes,
            cluster_bytes: record.cluster_bytes,
            is_root: has(abi::ROOT),
            is_removable: has(abi::REMOVABLE),
            is_read_only: has(abi::READ_ONLY),
            is_damaged: has(abi::DAMAGED),
            is_locked: has(abi::LOCKED),
            is_system: has(abi::SYSTEM),
            progress: has(abi::BUSY).then_some(record.progress),
        });
        bytes = bytes.get(VolumeRecord::record_len(name_len + path_len)..).unwrap_or(&[]);
    }
    volumes
}

/// Makes a call that writes to a buffer, with one that grows until all of it fits. `ahead`
/// is what the call takes before the buffer.
fn with_buffer(number: u64, ahead: &[u64]) -> Result<Vec<u8>, Error> {
    let mut buffer = alloc::vec![0u8; 1024];
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        let mut arguments = [0; 6];
        arguments[..ahead.len()].copy_from_slice(ahead);
        arguments[ahead.len()..ahead.len() + 2].copy_from_slice(&[buffer_at, buffer_len]);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer, which is this
        // function's, and reads what `ahead` names, which the caller has lent.
        let needed = unsafe { sys::ask(number, arguments) }? as usize;
        if needed <= buffer.len() {
            buffer.truncate(needed);
            return Ok(buffer);
        }
        // There may be more by the next call: ask again as often as it takes.
        buffer.resize(needed, 0);
    }
}

/// The volumes there are, that of the system first and the others by their disks. If that of
/// the system could not be opened, there are only the others. The first time anybody asks, the
/// system looks at all disks, which can take a while.
pub fn list() -> Result<Vec<Volume>, Error> {
    with_buffer(call::VOLUME_LIST, &[]).map(|bytes| parse(&bytes))
}

/// The volume that `path` is on, whether something is there or not.
pub fn of(path: &str) -> Result<Volume, Error> {
    let (path_at, path_len) = sys::span(path.as_bytes());
    parse(&with_buffer(call::FS_VOLUME, &[path_at, path_len])?).pop().ok_or(Error::NotFound)
}

fn control(what: u64, id: u32) -> Result<(), Error> {
    sys::ask_plain(call::VOLUME_CONTROL, [what, id.into(), 0, 0, 0, 0]).map(|_| ())
}

/// Opens a volume. If it was not closed the last time it was used, it is put in order first,
/// which can take a while. It is no error if it is open already.
pub fn open(id: u32) -> Result<(), Error> {
    control(abi::CONTROL_OPEN, id)
}

/// Closes a volume once everything is written to it, and gets its disk ready to be taken
/// out, if that is one for it and nothing else on it is in use.
pub fn eject(id: u32) -> Result<(), Error> {
    control(abi::CONTROL_EJECT, id)
}

/// Closes a volume once everything is written to it, and leaves its disk where it is: for a
/// program that goes on to write to the disk itself ([`crate::disk::OpenDisk::claim`]).
pub fn close(id: u32) -> Result<(), Error> {
    control(abi::CONTROL_CLOSE, id)
}

/// Begins to look for damage on a volume that is open. How far it is says
/// [`Volume::progress`], and [`report`] what was found. Nobody can use its files meanwhile.
pub fn check(id: u32) -> Result<(), Error> {
    control(abi::CONTROL_CHECK, id)
}

/// The same, and repairs what is damaged. For programs of the system.
pub fn repair(id: u32) -> Result<(), Error> {
    control(abi::CONTROL_REPAIR, id)
}

/// Has the system look at the disks again, after they were divided anew. It does so by
/// itself for a disk that a program has written to. For programs of the system.
pub fn look_again() -> Result<(), Error> {
    control(abi::CONTROL_LOOK_AGAIN, 0)
}

/// What the last check of a volume has found, a line for each thing, in the language of the
/// user. [`Error::NotFound`] if there was none since it was opened.
pub fn report(id: u32) -> Result<String, Error> {
    String::from_utf8(with_buffer(call::VOLUME_REPORT, &[id.into()])?).map_err(|_| Error::BadText)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str, path: &str, content: u32, flags: u32) -> Vec<u8> {
        let header = VolumeRecord {
            id: 7,
            disk: 2,
            partition: 1,
            content,
            flags,
            progress: 250,
            total_bytes: 1 << 30,
            free_bytes: 1 << 20,
            cluster_bytes: 4096,
            name_len: name.len() as u16,
            path_len: path.len() as u16,
        };
        let mut bytes = duffos_abi::bytes_of(&header).to_vec();
        bytes.extend(name.bytes().chain(path.bytes()));
        bytes.resize(VolumeRecord::record_len(name.len() + path.len()), 0);
        bytes
    }

    #[test]
    fn the_records_of_volumes_are_read() {
        let mut bytes = record("Caffè", "/Volumes/Caffè", abi::FAT32, abi::OPEN | abi::REMOVABLE | abi::BUSY);
        bytes.extend(record("STICK", "", abi::DUFF, 0));
        bytes.extend(record("Disk 2 partition 1", "", abi::FAT32, abi::SYSTEM));
        // What a later system may find there.
        bytes.extend(record("new", "", 200, 1 << 31));
        let volumes = parse(&bytes);
        let names: Vec<&str> = volumes.iter().map(|volume| volume.name.as_str()).collect();
        assert_eq!(names, ["Caffè", "STICK", "Disk 2 partition 1", "new"]);
        assert_eq!(volumes[0].path.as_deref(), Some("/Volumes/Caffè"));
        assert_eq!((volumes[0].is_removable, volumes[0].progress), (true, Some(250)));
        assert_eq!((volumes[1].content, &volumes[1].path, volumes[1].progress), (Content::Duff, &None, None));
        assert_eq!(volumes[3].content, Content::Unknown);
        assert_eq!(volumes.iter().map(Volume::can_be_opened).collect::<Vec<_>>(), [false, true, false, false]);
    }

    #[test]
    fn records_that_are_cut_short_end_the_list() {
        let first = record("STICK", "/Volumes/STICK", abi::FAT32, abi::OPEN);
        let whole = [&first[..], &record("another", "", abi::FAT32, 0)].concat();
        for cut in 0..whole.len() {
            let there = usize::from(cut >= VolumeRecord::HEADER + 19) + usize::from(cut >= first.len() + VolumeRecord::HEADER + 7);
            assert_eq!(parse(&whole[..cut]).len(), there, "cut at {cut}");
        }
        // Lengths that lead out of it, and a name that is no text.
        let mut wrong = first.clone();
        wrong[VolumeRecord::HEADER - 1] = 0xFF;
        assert!(parse(&wrong).is_empty());
        let mut wrong = first;
        wrong[VolumeRecord::HEADER] = 0xFF;
        assert!(parse(&wrong).is_empty());
    }
}
