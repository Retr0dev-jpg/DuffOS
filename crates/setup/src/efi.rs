//! The EFI partition: what is on it, and putting the files there that start
//! DuffOS.
//!
//! The partition may belong to another system, which does not start any more if
//! it is damaged. So it is used only if there is nothing at all wrong with it,
//! and nothing on it is changed but files that are DuffOS's own.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_boot::record::Record;
pub use duffos_boot::volume::WithoutEntry;
use duffos_boot::signature::{self, Signer};
use duffos_boot::volume::{self, BOOT_MANAGER, ProgramError, WITHOUT_ENTRY};
use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE};
use duffos_fs::fat32::{Clock, Fat32};
use duffos_fs::probe::Content;
use duffos_fs::{FileSystem, FsError};
use duffos_lang::{Plain, Say, Speaker, say};
use duffos_pack::{SUMS_FILE, Sha256, Sums};

use crate::device::Untouched;
use crate::source::{CERTIFICATE_FILE, KERNEL_FILE, MANAGER_FILE, Source, version_file};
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

/// The files of DuffOS on an EFI partition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnFiles {
    /// The boot record, if there is one that can be read.
    pub record: Option<Box<Record>>,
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
    view.without_entry = volume::without_entry(&mut volume)?;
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
        record: volume::read_record(volume).ok().map(Box::new),
        kernels: volume::kernels(volume)?,
        manager: is_file(volume, BOOT_MANAGER)?,
    }))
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
    /// The certificate of whoever has signed them for Secure Boot. It goes beside them for
    /// the setup of the firmware, which nothing else here can show it to.
    certificate: Option<Vec<u8>>,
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
        let mut file = |name: &str, begins_with: &[u8]| {
            let path = version_file(version, name);
            match whole(source, &path) {
                Ok(contents) if !contents.starts_with(begins_with) => Err(NoBootFiles::NoProgram(path)),
                Ok(contents) if sums.as_ref().is_some_and(|sums| sums.of(name) != Some(&Sha256::of(&contents))) => {
                    Err(NoBootFiles::Damaged(path))
                }
                Ok(contents) => Ok(contents),
                Err(error) => Err(NoBootFiles::File(path, error)),
            }
        };
        let kernel = file(KERNEL_FILE, PROGRAM)?;
        let manager = file(MANAGER_FILE, PROGRAM)?;
        let certificate = match file(CERTIFICATE_FILE, &[]) {
            Ok(certificate) => Some(certificate),
            // Nobody has signed them, unless the list says otherwise.
            Err(NoBootFiles::File(_, FsError::NotFound)) if sums.as_ref().is_none_or(|sums| sums.of(CERTIFICATE_FILE).is_none()) => None,
            Err(why) => return Err(why),
        };
        Ok(Self { version: version.into(), kernel, manager, certificate })
    }

    /// Whose key both programs are signed with for Secure Boot, by the name in the
    /// certificate. `None` if one of them is not signed, or if two people have signed them:
    /// then a firmware that starts the one may refuse the other.
    pub fn signer(&self) -> Option<String> {
        let by = |program: &[u8]| -> Option<Signer> {
            let read = |at: u64, into: &mut [u8]| -> Result<usize, FsError> {
                let rest = usize::try_from(at).ok().and_then(|at| program.get(at..)).unwrap_or_default();
                let count = rest.len().min(into.len());
                into[..count].copy_from_slice(&rest[..count]);
                Ok(count)
            };
            signature::signer(read).ok()?
        };
        let (kernel, manager) = (by(&self.kernel)?, by(&self.manager)?);
        (kernel.certificate == manager.certificate).then(|| kernel.name.unwrap_or_else(|| "?".into()))
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    /// Bytes they take on the EFI partition. The boot manager can be there
    /// twice.
    pub(crate) fn bytes(&self) -> u64 {
        (self.kernel.len() + 2 * self.manager.len() + self.certificate.as_ref().map_or(0, Vec::len)) as u64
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

impl From<ProgramError> for BootError {
    fn from(error: ProgramError) -> Self {
        match error {
            ProgramError::File(error) => BootError::File(error),
            ProgramError::Differs => BootError::Differs,
            ProgramError::NoVersion => BootError::File(FsError::InvalidName),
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
    if !volume::is_same(volume, &volume::kernel_path(&files.version), &files.kernel)? {
        volume::write_kernel(volume, &files.version, &files.kernel)?;
    }
    if volume::read_record(volume).as_ref() != Ok(record) {
        volume::write_record(volume, record)?;
        if volume::read_record(volume).as_ref() != Ok(record) {
            return Err(BootError::Differs);
        }
    }
    match &files.certificate {
        Some(certificate) => volume::write_program(volume, signature::CERTIFICATE, certificate)?,
        // One that is there belongs to files that are being replaced.
        None => match volume.remove(signature::CERTIFICATE) {
            Ok(()) | Err(FsError::NotFound) => {}
            Err(error) => return Err(error.into()),
        },
    }
    volume::write_program(volume, BOOT_MANAGER, &files.manager)?;
    if volume::without_entry(volume)? != WithoutEntry::Another {
        volume::write_program(volume, WITHOUT_ENTRY, &files.manager)?;
    }
    // Only now is it certain that nobody needs the others.
    volume::remove_other_kernels(volume, record, &files.version)?;
    volume.sync()?;
    Ok(())
}
