//! The EFI partition: what is on it, and putting the files there that start
//! DuffOS.
//!
//! The partition may belong to another system, which does not start any more if
//! it is damaged. So it is used only if there is nothing at all wrong with it,
//! and nothing on it is changed but files that are DuffOS's own.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_boot::record::Record;
use duffos_boot::volume::{self, BOOT_MANAGER, KernelError, WITHOUT_ENTRY};
use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE};
use duffos_fs::fat32::{Clock, Fat32};
use duffos_fs::probe::Content;
use duffos_fs::{FileSystem, FsError, WriteMode};
use duffos_lang::{Plain, Say, Speaker, say};
use duffos_pack::{SUMS_FILE, Sha256, Sums};

use crate::device::Untouched;
use crate::source::{KERNEL_FILE, MANAGER_FILE, Source, version_file};
use crate::words::{ContentName, Size};

/// The least room an EFI partition of another system must have: for three
/// kernels, the boot manager twice, and for them to grow.
pub(crate) const LEAST_FREE: u64 = 20 * 1024 * 1024;
/// How often the boot files of the version that is installed must fit: this one,
/// the one before, and one that is being tried.
pub(crate) const VERSIONS: u64 = 3;

/// The boot program of Windows.
const WINDOWS: &str = "/EFI/Microsoft/Boot/bootmgfw.efi";
const OWN_FOLDER: &str = "/EFI/DUFFOS";

/// What is known about an EFI partition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EfiView {
    /// Bytes that are free on it.
    pub free: u64,
    /// Why the boot files of DuffOS cannot go there. `None` if nothing is wrong
    /// with it.
    pub unusable: Option<Unusable>,
    /// It is not marked as closed. The computer lost its power, or another
    /// system is only asleep and goes on using the partition as it remembers
    /// it. Nobody can tell from outside.
    pub left_open: bool,
    /// Whether it has the boot program of Windows.
    pub windows: bool,
    /// What the firmware starts from the disk when it knows nothing about it.
    pub without_entry: WithoutEntry,
    /// What DuffOS has there already. That can be what is left of one whose
    /// volume is gone.
    pub own: Option<OwnFiles>,
}

/// Whose `\EFI\BOOT\BOOTX64.EFI` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WithoutEntry {
    Nobody,
    DuffOs,
    Another,
}

/// The files of DuffOS on an EFI partition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnFiles {
    /// The boot record, if there is one that can be read.
    pub record: Option<Record>,
    /// The versions whose kernel is there.
    pub kernels: Vec<String>,
    /// Whether the boot manager is there.
    pub manager: bool,
}

/// Why an EFI partition is left alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unusable {
    /// It has another file system than FAT32.
    FileSystem(Content),
    /// It cannot be read, or its files and folders are damaged.
    Damaged(FsError),
    /// It is not marked as closed, and DuffOS has no files there.
    LeftOpen,
    /// It has findings that DuffOS would put right on a volume of its own.
    NotInOrder,
    /// Too little is free; this many bytes.
    Full(u64),
}

impl Say for Unusable {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Unusable::FileSystem(content) => say!(to, "it has another file system ({name})", name = ContentName(*content)),
            Unusable::Damaged(error) => say!(to, "it cannot be read ({error})", error = error),
            Unusable::LeftOpen => say!(to, "another system has not closed it"),
            Unusable::NotInOrder => say!(to, "its files are not in order"),
            Unusable::Full(free) => say!(to, "only {free} are free on it", free = Size(*free)),
        }
    }
}

impl EfiView {
    /// One nobody has looked at yet, which is not a reason to use it.
    pub(crate) fn unknown() -> Self {
        Self {
            free: 0,
            unusable: Some(Unusable::FileSystem(Content::Unknown)),
            left_open: false,
            windows: false,
            without_entry: WithoutEntry::Nobody,
            own: None,
        }
    }
}

/// Looks at an EFI partition. Nothing is written to it.
pub(crate) fn look_at<D: BlockDevice>(disk: D, clock: Clock) -> EfiView {
    let mut view = EfiView::unknown();
    if let Err(error) = examine(disk, clock, &mut view) {
        view.unusable = Some(Unusable::Damaged(error));
    }
    view
}

/// Whether the second entry of the table of the clusters says that the volume
/// was not closed, or that its disk has failed. Windows notes it there; Linux
/// and DuffOS have a mark of their own in the first sector, which the driver
/// knows.
fn has_note_of_windows<D: BlockDevice>(disk: &mut D) -> Result<bool, BlockError> {
    /// Both bits are there as long as everything is fine.
    const CLOSED_AND_SOUND: u32 = 0x0C00_0000;
    let mut sector = [0; SECTOR_SIZE];
    disk.read(0, &mut sector)?;
    let number = |at: usize| u16::from_le_bytes([sector[at], sector[at + 1]]) as u64;
    // The table begins behind this many sectors of the volume.
    let table = number(14) * number(11) / SECTOR_SIZE as u64;
    disk.read(table, &mut sector)?;
    let note = u32::from_le_bytes([sector[4], sector[5], sector[6], sector[7]]);
    Ok(note & CLOSED_AND_SOUND != CLOSED_AND_SOUND)
}

fn examine<D: BlockDevice>(mut disk: D, clock: Clock, view: &mut EfiView) -> Result<(), FsError> {
    let has_note = has_note_of_windows(&mut disk)?;
    let (mut volume, rescue) = Fat32::open(Untouched::new(disk), clock)?;
    view.left_open = volume.was_dirty() || has_note;
    // Whose partition it is can be said even if it is damaged.
    view.windows = is_file(&mut volume, WINDOWS)?;
    let report = volume.check()?;
    if let Some(what) = report.damage {
        return Err(FsError::Corrupt(what));
    }
    // The check has put right what it found, in memory. The files are those that
    // are left then: a cut can leave one with two names, and whoever checks the
    // partition the next time takes one of them away.
    view.without_entry = without_entry(&mut volume)?;
    view.own = own_files(&mut volume, view.without_entry)?;
    view.free = volume.info()?.free_bytes;
    // Clusters that belong to nothing do not matter to whoever adds a file. The
    // two copies of the table do: a write goes to both of them, and what only
    // the second one still knew about the files of others would be gone.
    let findings = rescue.is_some()
        || report.rescue.is_some()
        || report.mirrored_sectors > 0
        || report.orphaned_slots > 0
        || report.second_names > 0;
    view.unusable = if view.own.is_none() && findings {
        Some(Unusable::NotInOrder)
    } else if view.free < LEAST_FREE {
        Some(Unusable::Full(view.free))
    } else {
        None
    };
    Ok(())
}

fn own_files(volume: &mut dyn FileSystem, without_entry: WithoutEntry) -> Result<Option<OwnFiles>, FsError> {
    // The first versions of DuffOS had no folder of their own.
    if !exists(volume, OWN_FOLDER)? && without_entry != WithoutEntry::DuffOs {
        return Ok(None);
    }
    Ok(Some(OwnFiles {
        record: volume::read_record(volume).ok(),
        kernels: volume::kernels(volume)?,
        manager: is_file(volume, BOOT_MANAGER)?,
    }))
}

fn without_entry(volume: &mut dyn FileSystem) -> Result<WithoutEntry, FsError> {
    /// Bytes that are looked at again with the next piece, so that a name
    /// which is cut in two is found.
    const AGAIN: usize = 11;
    /// No boot program is larger than this, and nobody wants to wait for more.
    const MOST: u64 = 64 * 1024 * 1024;

    if !is_file(volume, WITHOUT_ENTRY)? {
        return Ok(WithoutEntry::Nobody);
    }
    let mut piece = vec![0; 256 * 1024];
    let mut at = 0;
    while at < MOST {
        let read = volume.read_at(WITHOUT_ENTRY, at, &mut piece)?;
        if volume::names_duffos(&piece[..read]) {
            return Ok(WithoutEntry::DuffOs);
        }
        if read < piece.len() {
            break;
        }
        at += (read - AGAIN) as u64;
    }
    Ok(WithoutEntry::Another)
}

pub(crate) fn exists(volume: &mut dyn FileSystem, path: &str) -> Result<bool, FsError> {
    match volume.metadata(path) {
        Ok(_) => Ok(true),
        Err(FsError::NotFound | FsError::NotAFolder) => Ok(false),
        Err(error) => Err(error),
    }
}

pub(crate) fn is_file(volume: &mut dyn FileSystem, path: &str) -> Result<bool, FsError> {
    match volume.metadata(path) {
        Ok(found) => Ok(!found.is_dir),
        Err(FsError::NotFound | FsError::NotAFolder) => Ok(false),
        Err(error) => Err(error),
    }
}

/// The files that start a version of DuffOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootFiles {
    version: String,
    kernel: Vec<u8>,
    manager: Vec<u8>,
}

/// Why the boot files of a version were not read. All have the path of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoBootFiles {
    File(String, FsError),
    /// The file is something else than a program that the firmware starts.
    NoProgram(String),
    /// It is not what the list of the version says any more.
    Damaged(String),
}

impl Say for NoBootFiles {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            NoBootFiles::File(path, error) => {
                say!(to, "{path} cannot be read: {error}", path = Plain(path), error = error)
            }
            NoBootFiles::NoProgram(path) => {
                say!(to, "{path} is not a program that can start the computer", path = Plain(path))
            }
            NoBootFiles::Damaged(path) => say!(to, "{path} is damaged", path = Plain(path)),
        }
    }
}

impl BootFiles {
    /// Reads them from where a system keeps them (`/System/Versions`), and holds them
    /// against the list with their sums. A folder without a list is that of a system
    /// somebody has put together by hand; what is there is taken as it is.
    pub fn read(source: &mut dyn Source, version: &str) -> Result<Self, NoBootFiles> {
        /// The mark that a program for the firmware begins with.
        const PROGRAM: &[u8] = b"MZ";
        let list = version_file(version, SUMS_FILE);
        let sums = match whole(source, &list) {
            Ok(bytes) => Some(Sums::parse(&bytes).ok_or(NoBootFiles::Damaged(list))?),
            Err(FsError::NotFound) => None,
            Err(error) => return Err(NoBootFiles::File(list, error)),
        };
        let mut program = |name: &str| {
            let path = version_file(version, name);
            match whole(source, &path) {
                Ok(contents) if !contents.starts_with(PROGRAM) => Err(NoBootFiles::NoProgram(path)),
                Ok(contents) if sums.as_ref().is_some_and(|sums| sums.of(name) != Some(&Sha256::of(&contents))) => {
                    Err(NoBootFiles::Damaged(path))
                }
                Ok(contents) => Ok(contents),
                Err(error) => Err(NoBootFiles::File(path, error)),
            }
        };
        Ok(Self {
            version: version.into(),
            kernel: program(KERNEL_FILE)?,
            manager: program(MANAGER_FILE)?,
        })
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    /// Bytes they take on the EFI partition. The boot manager can be there
    /// twice.
    pub(crate) fn bytes(&self) -> u64 {
        (self.kernel.len() + 2 * self.manager.len()) as u64
    }
}

/// Reads a file into memory.
pub(crate) fn whole(source: &mut dyn Source, path: &str) -> Result<Vec<u8>, FsError> {
    let mut contents = Vec::new();
    let mut piece = vec![0; 256 * 1024];
    loop {
        let read = source.read(path, contents.len() as u64, &mut piece)?;
        if read == 0 {
            return Ok(contents);
        }
        contents.try_reserve(read).map_err(|_| FsError::NoMemory)?;
        contents.extend_from_slice(&piece[..read]);
    }
}

/// Why the boot files are not all there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootError {
    File(FsError),
    /// The disk gives back something else than was written.
    Differs,
}

impl From<FsError> for BootError {
    fn from(error: FsError) -> Self {
        BootError::File(error)
    }
}

impl From<KernelError> for BootError {
    fn from(error: KernelError) -> Self {
        match error {
            KernelError::File(error) => BootError::File(error),
            KernelError::Differs => BootError::Differs,
            KernelError::NoVersion => BootError::File(FsError::InvalidName),
        }
    }
}

impl Say for BootError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            BootError::File(error) => error.say(to),
            BootError::Differs => say!(to, "the disk gives back something else than was written"),
        }
    }
}

/// Puts the boot files of a version on an EFI partition, with the record that
/// goes with them.
///
/// What the firmware starts comes last. So at no moment is there a program that
/// would be started and does not find what it needs. A file that is there
/// already and is the same is left alone; one that is different is there until
/// the new one is whole.
///
/// `\EFI\BOOT\BOOTX64.EFI` is written only if there is none, or if it is
/// DuffOS's own.
pub fn write_boot_files(volume: &mut dyn FileSystem, files: &BootFiles, record: &Record) -> Result<(), BootError> {
    if !is_same(volume, &volume::kernel_path(&files.version), &files.kernel)? {
        volume::write_kernel(volume, &files.version, &files.kernel)?;
    }
    if volume::read_record(volume).as_ref() != Ok(record) {
        volume::write_record(volume, record)?;
        if volume::read_record(volume).as_ref() != Ok(record) {
            return Err(BootError::Differs);
        }
    }
    put(volume, BOOT_MANAGER, &files.manager)?;
    if without_entry(volume)? != WithoutEntry::Another {
        match volume.create_dir("/EFI/BOOT") {
            Ok(()) | Err(FsError::AlreadyExists) => {}
            Err(error) => return Err(error.into()),
        }
        put(volume, WITHOUT_ENTRY, &files.manager)?;
    }
    // Only now is it certain that nobody needs the others.
    volume::remove_other_kernels(volume, record, &files.version)?;
    volume.sync()?;
    Ok(())
}

/// Puts a file in its place when it is whole and has been read back.
pub(crate) fn put(volume: &mut dyn FileSystem, path: &str, contents: &[u8]) -> Result<(), BootError> {
    if is_same(volume, path, contents)? {
        return Ok(());
    }
    let new = match path.rfind('.') {
        Some(end) => [&path[..end], ".new"].concat(),
        None => [path, ".new"].concat(),
    };
    volume.write(&new, contents, WriteMode::Replace)?;
    volume.sync()?;
    if !is_same(volume, &new, contents)? {
        // It is of no use to anybody. If it stays, the next attempt writes over
        // it.
        let _ = volume.remove(&new);
        return Err(BootError::Differs);
    }
    volume.replace(&new, path)?;
    volume.sync()?;
    Ok(())
}

/// Whether a file has exactly these contents. `false` if there is none.
fn is_same(volume: &mut dyn FileSystem, path: &str, contents: &[u8]) -> Result<bool, FsError> {
    match volume.metadata(path) {
        Ok(found) if !found.is_dir && found.size == contents.len() as u64 => {}
        Ok(_) | Err(FsError::NotFound | FsError::NotAFolder) => return Ok(false),
        Err(error) => return Err(error),
    }
    let mut piece = vec![0; 256 * 1024];
    let mut at = 0;
    for expected in contents.chunks(piece.len()) {
        let read = volume.read_at(path, at, &mut piece[..expected.len()])?;
        if piece[..read] != *expected {
            return Ok(false);
        }
        at += read as u64;
    }
    Ok(true)
}
