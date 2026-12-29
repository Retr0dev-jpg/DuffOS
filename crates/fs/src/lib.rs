//! Storage stack of DuffOS above the disk driver.
//!
//! * [`block`]: the block device interface a disk driver implements,
//! * [`disk`]: what makes a block device a disk, and what is known about it,
//! * [`gpt`] and [`mbr`]: the partition tables of today and of older disks,
//! * [`parts`]: the volumes there are on a disk, whichever table it has,
//! * [`probe`]: what is on a partition,
//! * [`swap`]: the partition for memory that is moved to the disk,
//! * [`fat32`]: the FAT32 file system driver (read and write, long names),
//! * [`duff`]: DuffFS, the file system of DuffOS, with a journal,
//! * [`findings`]: what a check of a volume has found, whichever file system it has,
//! * [`access`]: who may do what with a file, where the volume keeps that,
//! * [`upkeep`]: when a mounted volume is looked after without being asked,
//! * [`followed`]: which folders somebody shows, and whether one may be different by now,
//! * [`path`]: path syntax (`/` separated, `.` and `..`),
//! * [`name`]: what a name may be, and when two are the same,
//! * [`crc`]: the checksum of what is on a disk,
//! * [`report`]: a file that is written without a file system, after a panic,
//! * [`words`]: the reasons that stand in an error.
//!
//! The crate knows nothing about the kernel: it only needs an allocator. That
//! lets `cargo test` run it on the host, where the FAT32 driver is checked
//! against an independent implementation.

#![cfg_attr(not(test), no_std)]

extern crate alloc;
// The tests of power cuts are taken in from `tests/cut`, where this crate goes
// by its name.
#[cfg(test)]
extern crate self as duffos_fs;

pub mod access;
pub mod block;
mod bytes;
pub mod crc;
pub mod disk;
pub mod duff;
pub mod fat32;
pub mod findings;
pub mod followed;
pub mod gpt;
pub mod mbr;
mod memory;
pub mod name;
pub mod opened;
pub mod parts;
pub mod path;
pub mod probe;
mod progress;
pub mod report;
mod repaired;
pub mod shelter;
pub mod swap;
pub mod upkeep;
pub mod words;

use alloc::collections::TryReserveError;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use access::Who;
use block::BlockError;
use duffos_lang::{Say, Speaker, Word, say};
use findings::Findings;

/// A calendar date and time, as stored with files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl Timestamp {
    /// The earliest time FAT can express; used when no clock is available.
    pub const EPOCH: Self = Self {
        year: 1980,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
    };
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute
        )
    }
}

/// Errors reported by file system operations. The user sees them in the
/// command prompt and in the windows of programs. A reason that goes with one
/// is marked in [`words`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsError {
    /// The path does not name an existing file or folder.
    NotFound,
    /// A folder was required but the path names a file.
    NotAFolder,
    /// A file was required but the path names a folder.
    IsAFolder,
    /// The name is already taken.
    AlreadyExists,
    /// The folder still has contents.
    FolderNotEmpty,
    /// The name contains characters that are not allowed, or is empty.
    InvalidName,
    /// The name is longer than 255 characters.
    NameTooLong,
    /// The operation is not possible on the root folder.
    RootFolder,
    /// A folder cannot be moved into itself or into a folder inside it.
    IntoItself,
    /// The volume or the folder is full.
    NoSpace,
    /// There is room on the volume, but it has as many files and folders as it can have.
    TooManyFiles,
    /// The file would exceed the 4 GiB limit of FAT32.
    FileTooLarge,
    /// The file ends before the place that was asked for, in an operation
    /// that does not make files longer.
    BeyondEnd,
    /// The system does not let this program do it.
    NotAllowed(&'static str),
    /// There is not enough memory to do it.
    NoMemory,
    /// The on-disk structures are inconsistent.
    Corrupt(&'static str),
    /// The volume is not something this driver can use.
    Unsupported(&'static str),
    /// Nothing can be changed on the volume, and nothing is wrong with it.
    ReadOnly(&'static str),
    /// The disk reported an error.
    Disk(BlockError),
    /// There is no volume to work on.
    NotMounted,
    /// The two places of one operation are on different volumes.
    OtherVolume,
    /// Somebody else has it, and it is one that only one can have: a part of a disk, or
    /// a volume that is being checked.
    InUse,
    /// It is an encrypted volume that nobody has opened.
    Locked,
}

impl FsError {
    /// Whether this says that one place on the disk is damaged or cannot be read, and
    /// nothing about all others: whoever saves what is left goes on with those.
    pub fn is_of_one_place(&self) -> bool {
        matches!(self, FsError::Corrupt(_) | FsError::Disk(BlockError::DeviceError))
    }

    /// Whether nothing new fits on the volume, and it helps to delete something.
    pub fn is_full(&self) -> bool {
        matches!(self, FsError::NoSpace | FsError::TooManyFiles)
    }
}

impl Say for FsError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match *self {
            FsError::NotFound => say!(to, "no such file or folder"),
            FsError::NotAFolder => say!(to, "not a folder"),
            FsError::IsAFolder => say!(to, "is a folder"),
            FsError::AlreadyExists => say!(to, "already exists"),
            FsError::FolderNotEmpty => say!(to, "folder is not empty"),
            FsError::InvalidName => say!(to, "invalid name"),
            FsError::NameTooLong => say!(to, "name is too long"),
            FsError::RootFolder => say!(to, "not possible for the root folder"),
            FsError::IntoItself => say!(to, "a folder cannot be moved into itself"),
            FsError::NoSpace => say!(to, "no space left"),
            FsError::TooManyFiles => say!(to, "the volume has as many files as it can have"),
            FsError::FileTooLarge => say!(to, "file would be larger than 4 GiB"),
            FsError::BeyondEnd => say!(to, "beyond the end of the file"),
            FsError::NotAllowed(why) => say!(to, "not allowed ({why})", why = Word(why)),
            FsError::NoMemory => say!(to, "not enough memory"),
            FsError::Corrupt(what) => say!(to, "file system is damaged ({what})", what = Word(what)),
            FsError::Unsupported(what) => say!(to, "unsupported volume ({what})", what = Word(what)),
            FsError::ReadOnly(why) => say!(to, "the volume can only be read ({why})", why = Word(why)),
            FsError::Disk(error) => say!(to, "disk error ({error})", error = error),
            FsError::NotMounted => say!(to, "no file system is mounted"),
            FsError::OtherVolume => say!(to, "it is on another volume"),
            FsError::InUse => say!(to, "it is in use"),
            FsError::Locked => say!(to, "the volume is locked"),
        }
    }
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl From<BlockError> for FsError {
    fn from(error: BlockError) -> Self {
        FsError::Disk(error)
    }
}

impl From<TryReserveError> for FsError {
    fn from(_: TryReserveError) -> Self {
        FsError::NoMemory
    }
}

/// What a folder listing says about one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metadata {
    pub name: String,
    pub is_dir: bool,
    /// Size in bytes; zero for folders.
    pub size: u64,
    /// Time of the last modification, if the entry records a valid one.
    pub modified: Option<Timestamp>,
}

/// What can be read of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub entries: Vec<Metadata>,
    /// Why there may be more in the folder than `entries` has; `None` if that is all of
    /// it. Whoever shows or copies what there is has to say it.
    pub missing: Option<FsError>,
}

impl Listing {
    /// Everything that is in a folder.
    pub fn whole(entries: Vec<Metadata>) -> Self {
        Self { entries, missing: None }
    }

    /// The entries, for whoever has no use for a part of them.
    pub fn all(self) -> Result<Vec<Metadata>, FsError> {
        self.missing.map_or(Ok(self.entries), Err)
    }

    /// The same, unless nothing at all could be read: that is no folder without anything in
    /// it, but an error.
    fn unless_empty(self) -> Result<Self, FsError> {
        match self.missing {
            Some(why) if self.entries.is_empty() => Err(why),
            _ => Ok(self),
        }
    }
}

/// How [`FileSystem::write`] treats existing contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    /// Create the file, or replace everything it contains.
    Replace,
    /// Create the file, or add to the end of it.
    Append,
}

/// Facts about a mounted volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeInfo {
    pub label: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub cluster_bytes: u32,
    /// `None` if there can be as many as there is room for, or nobody knows.
    pub files: Option<FileCount>,
}

/// How many files and folders there are on a volume, and how many there can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileCount {
    pub there: u32,
    pub most: u32,
}

/// The file systems there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeKind {
    Fat32,
    /// DuffFS, the file system of DuffOS, with a journal and permissions.
    Duff,
}

/// How a mounted volume is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Health {
    /// Why nothing can be changed on the volume, if that is so.
    pub read_only: Option<&'static str>,
    /// Whether the volume says on the disk that it needs a check, or that it
    /// is being changed, which is the same to whoever finds it that way.
    pub marked: bool,
    /// Whether something was changed that may not be on the medium yet,
    /// because the disk was not told to empty its cache since.
    pub unsynced: bool,
}

/// Whose a file or a folder is, and who may do what with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Access {
    /// The number of the user it belongs to; 0 is the system.
    pub owner: u32,
    /// The bits below, added up.
    pub mode: u16,
}

impl Access {
    pub const OWNER_READS: u16 = 1;
    pub const OWNER_WRITES: u16 = 2;
    pub const OTHERS_READ: u16 = 4;
    pub const OTHERS_WRITE: u16 = 8;
}

/// What somebody may do with a file or a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rights {
    pub read: bool,
    pub write: bool,
    /// Whether it is his own. What his own things refuse him he can change himself.
    pub is_his: bool,
}

/// What somebody may do at a path. If a folder on the way there does not let him through,
/// both are about that one, and neither says whether there is anything behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reach {
    /// The folder it is in. The root folder is in itself.
    pub folder: Rights,
    /// What is there, if anything is.
    pub thing: Option<Rights>,
}

/// The answer of a file system to what it does not do.
const NOT_OFFERED: FsError = FsError::Unsupported("its file system does not do this");

/// The operations DuffOS needs from a file system.
///
/// Paths are absolute and use `/` as separator; `.` and `..` components are
/// resolved lexically. Names are matched without regard to case. There are no
/// file handles: every call names the file it works on, which keeps the
/// interface (and the driver) small.
///
/// The second half of the trait is what several parts of the system have
/// agreed to need. Those operations have a default that answers
/// [`FsError::Unsupported`], so that a file system says itself what it does
/// not do; the comment of each says which step of `PLAN-PHASE-7.md` fills it.
pub trait FileSystem {
    /// Lists a folder, or says why something in it may be missing from the list: whoever
    /// calls this has all of it. The entries `.` and `..` are not included.
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        self.list_readable(path)?.all()
    }

    /// Lists what can be read of a folder where a part of it is damaged, or where the disk
    /// cannot read a part of it, and says that this is not all. For whoever shows a folder,
    /// or saves what is left. An error if nothing of it can be read, or if the disk does
    /// not answer at all.
    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError>;

    /// Describes one file or folder.
    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError>;

    /// Reads from a file starting at `offset`. Returns the number of bytes
    /// read, which is less than the buffer length only at the end of the file.
    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError>;

    /// Writes `data` to a file, creating it if necessary.
    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError>;

    /// Creates an empty folder.
    fn create_dir(&mut self, path: &str) -> Result<(), FsError>;

    /// Removes a file or an empty folder.
    fn remove(&mut self, path: &str) -> Result<(), FsError>;

    /// Gives a file or a folder another name, another folder, or both: what
    /// is at `from` is at `to` afterwards, with everything it contains.
    /// Fails with [`FsError::AlreadyExists`] if there is something at `to`
    /// already, unless that is the thing itself in another spelling.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError>;

    /// Writes everything that is still cached to the disk.
    fn sync(&mut self) -> Result<(), FsError>;

    /// Does what [`Self::settle`] does, as the last call there is.
    fn unmount(&mut self) -> Result<(), FsError>;

    /// Reports label, size and free space.
    fn info(&mut self) -> Result<VolumeInfo, FsError>;

    /// Which file system it is.
    fn kind(&self) -> VolumeKind;

    /// How the volume is doing, as far as is known without looking.
    fn health(&self) -> Health;

    /// Changes bytes inside a file, in place: the file keeps its length and
    /// its place on the disk, and nothing but the sectors with those bytes is
    /// written, not even the time of the last change. Of each sector either
    /// the old bytes are there after a power cut or the new ones. Fails with
    /// [`FsError::BeyondEnd`], and changes nothing, if the file ends before
    /// `data` does.
    ///
    /// For what is written while little can be relied on: the boot record,
    /// and [`Self::write_at`].
    fn overwrite(&mut self, path: &str, offset: u64, data: &[u8]) -> Result<(), FsError> {
        let _ = (path, offset, data);
        Err(NOT_OFFERED)
    }

    /// Creates a file of `bytes` zeros that lies on the disk in one piece.
    /// Fails with [`FsError::AlreadyExists`] if the name is taken, and with
    /// [`FsError::NoSpace`] if there is no free piece as long as that.
    ///
    /// For the report of a panic, which goes to sectors that were looked up
    /// before.
    fn create_contiguous(&mut self, path: &str, bytes: u32) -> Result<(), FsError> {
        let _ = (path, bytes);
        Err(NOT_OFFERED)
    }

    /// Where the contents of a file are: first sector and number of sectors
    /// of each piece, in the order of the file, counted in units of 512 bytes
    /// from the beginning of the device the volume is on.
    ///
    /// It holds until the file is written to in any other way than
    /// [`Self::overwrite`], renamed over or removed.
    fn runs(&mut self, path: &str) -> Result<Vec<(u64, u32)>, FsError> {
        let _ = path;
        Err(NOT_OFFERED)
    }

    /// As [`Self::rename`], but a file that has the name `to` is replaced by
    /// the file at `from`; the name keeps the spelling it has. Fails with
    /// [`FsError::AlreadyExists`] if either of the two is a folder.
    ///
    /// There is no moment at which neither the old nor the new contents are
    /// there. On FAT32 a power cut can come between the last two steps: the
    /// new contents have both names then, until the check of the volume takes
    /// away `from`.
    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let _ = (from, to);
        Err(NOT_OFFERED)
    }

    /// As [`Self::sync`], and the volume is marked as clean until the next
    /// change: for sticks, which are pulled out without a word, and for a
    /// computer that is switched off while nobody uses it. A volume that has
    /// to be checked keeps its mark.
    fn settle(&mut self) -> Result<(), FsError> {
        Err(NOT_OFFERED)
    }

    /// Looks whether everything on the volume is in order. With `repair` damage is
    /// repaired as far as the file system knows how, and without it nothing can be changed
    /// on a damaged volume from then on. FAT32 leaves a report on the volume that `repair`
    /// writes; on DuffFS whoever has asked for the repair does ([`duff::leave_report`]).
    /// `say` is told how far it is, in thousandths, by those that know. It takes as long as
    /// it takes to read all folders of the volume and what says which of its parts are free,
    /// and if something is wrong a few times as long.
    fn inspect(
        &mut self,
        repair: Option<fat32::WriteReport<'_>>,
        say: &mut dyn FnMut(u32),
    ) -> Result<Findings, FsError> {
        let _ = (repair, say);
        Err(NOT_OFFERED)
    }

    /// The next repair ([`Self::inspect`]) may leave out files that are damaged anyway, if the
    /// volume is so full that there is no room for it otherwise. A look at the volume says
    /// which ones that are ([`DuffReport::left_out`](duff::DuffReport::left_out)), and whoever
    /// calls this has asked the person. FAT32 needs no such thing.
    fn may_leave_out(&mut self) {}

    /// Whether a repair was begun at some time and did not come to its end. The next one does
    /// not say what that one has found.
    fn was_repair_cut_off(&self) -> bool {
        false
    }

    /// The path of something that is there, as it is spelled on the volume:
    /// with the case it was given, and with the long name where the path has
    /// the short one.
    fn real_name(&mut self, path: &str) -> Result<String, FsError> {
        let _ = path;
        Err(NOT_OFFERED)
    }

    /// Whose a file or a folder is, and who may do what with it. FAT32 has no
    /// place to keep it and stays with this answer: a made-up one would get
    /// into every backup and from there onto a volume that keeps it.
    fn access(&mut self, path: &str) -> Result<Access, FsError> {
        let _ = path;
        Err(NOT_OFFERED)
    }

    /// Changes what [`Self::access`] says. FAT32 has no place to keep it and
    /// stays with this answer.
    fn set_access(&mut self, path: &str, access: Access) -> Result<(), FsError> {
        let _ = (path, access);
        Err(NOT_OFFERED)
    }

    /// What somebody may do with a file or a folder and with the one it is in.
    /// All of it takes the right to read every folder on the way to it. FAT32
    /// has nothing to say it by.
    fn rights(&mut self, path: &str, who: &Who<'_>) -> Result<Reach, FsError> {
        let _ = (path, who);
        Err(NOT_OFFERED)
    }

    /// What somebody may do with the first thing he cannot read in the folder at
    /// `path`, however deep it is; `None` if he can read all of it, or if this is a
    /// file. Whoever asked for each by its path would go through all that is above
    /// it each time, while nobody else gets at the volume.
    fn closed_in(&mut self, path: &str, who: &Who<'_>) -> Result<Option<Rights>, FsError> {
        let _ = (path, who);
        Err(NOT_OFFERED)
    }

    /// Says whose the things are that are made from now on: those of this
    /// user, or, as long as nobody has said it, of the owner of the folder
    /// that each is made in. FAT32 keeps no owners.
    fn set_maker(&mut self, maker: Option<u32>) {
        let _ = maker;
    }

    /// Writes over what is in a file at `offset`, and behind its end where
    /// `data` goes further than that; what lies between the old end and
    /// `offset` is filled with zeros. The file has to be there. No data is no
    /// change, wherever it was to go. If there is no room for all of it, all is
    /// as it was.
    ///
    /// It is one change however much it is, so whoever leaves a large gap keeps
    /// everybody else from the volume until that is filled ([`Self::write_near`]).
    fn write_at(&mut self, path: &str, offset: u64, data: &[u8]) -> Result<(), FsError> {
        self.write_near(path, offset, data, u64::MAX)
    }

    /// The same if the gap is `most_gap` bytes at the most. If it is more, that is
    /// [`FsError::BeyondEnd`] and nothing has happened: then the file is to be made
    /// longer first, in as many steps as the others may want to come in between.
    fn write_near(&mut self, path: &str, offset: u64, data: &[u8], most_gap: u64) -> Result<(), FsError> {
        let _ = (path, offset, data, most_gap);
        Err(NOT_OFFERED)
    }

    /// Gives a file another length: what is behind it goes, what is missing
    /// is filled with zeros. A file that has this length already is not
    /// changed at all.
    fn set_len(&mut self, path: &str, size: u64) -> Result<(), FsError> {
        let _ = (path, size);
        Err(NOT_OFFERED)
    }

    /// Sets the time of the last change of a file or a folder. The root folder
    /// has none. FAT32 knows the years from 1980 to 2107 and every second one of
    /// the seconds, and takes the time that is next to this one.
    fn set_modified(&mut self, path: &str, time: Timestamp) -> Result<(), FsError> {
        let _ = (path, time);
        Err(NOT_OFFERED)
    }
}

/// Puts a folder listing into the order in which DuffOS shows it: folders
/// first, then files, each group sorted by name without regard to case.
pub fn sort_entries(entries: &mut [Metadata]) {
    fn folded(name: &str) -> impl Iterator<Item = char> + '_ {
        name.chars().flat_map(char::to_lowercase)
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| folded(&a.name).cmp(folded(&b.name)))
            .then_with(|| a.name.cmp(&b.name))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listings_are_sorted_folders_first() {
        let entry = |name: &str, is_dir| Metadata {
            name: name.into(),
            is_dir,
            size: 0,
            modified: None,
        };
        let mut entries = [
            entry("zebra.txt", false),
            entry("Beta", true),
            entry("apple.txt", false),
            entry("alpha", true),
            entry("Apple.txt", false),
            entry("10.txt", false),
        ];
        sort_entries(&mut entries);
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["alpha", "Beta", "10.txt", "Apple.txt", "apple.txt", "zebra.txt"]);
    }
}
