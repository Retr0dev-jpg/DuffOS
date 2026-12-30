//! Putting the start of the system that runs in order: the kernels and the boot manager
//! on its EFI partition, the boot record, and the entry in the firmware.
//!
//! An installation repairs a system from outside, from another medium. This is for a
//! system that did start, in one way or the other, and is to do so again by itself: the
//! kernel that is used cannot be read and the one before runs, the boot record is
//! damaged and somebody had to choose, the firmware has forgotten its entry. What is
//! written comes from the system's own volume, where every version keeps the files it is
//! started with (`/System/Versions`) and a list of their sums.
//!
//! At every moment there is what the next start needs, also if the power goes: a kernel
//! and a boot manager get their names when they are whole and were read back, the record
//! is one sector that is written in place, and it is written after the kernels it names.
//! No file is removed.
//!
//! # A partition that is damaged
//!
//! The partition may be one that another system starts from as well. Where its table has a
//! good second copy, and where a power cut has left something behind, that is put right on
//! every one: nobody loses anything by it. Everything else has no second source, and a repair
//! has to decide whose a cluster is. That is done only if all of it is DuffOS's own, by the
//! partitions of the disks ([`crate::is_only_for_this_duffos`]) and by the files that are
//! there. Then nothing can be lost either: every file is written anew from the volume of the
//! system. On any other nothing is touched, nor where the folders cannot be read to their end,
//! and whoever wants to repair it is told how ([`NotMended::Shared`]).

use alloc::string::String;
use alloc::vec::Vec;

use duffos_boot::entry::{self, LoadOption, Variables};
use duffos_boot::manager::ENTRY_NAME;
use duffos_boot::origin::HardDrive;
use duffos_boot::record::{Record, RecordError};
use duffos_boot::signature;
use duffos_boot::update::oldest_reader;
use duffos_boot::volume::{self, BOOT_MANAGER, NoRecord, WITHOUT_ENTRY};
use duffos_fs::block::BlockDevice;
use duffos_fs::fat32::{Clock, Fat32};
use duffos_fs::gpt::{GptPartition, Guid};
use duffos_fs::{FileSystem, FsError, VolumeKind, path};
use duffos_lang::{Plain, Said, Say, Speaker, Word, said, say};

use crate::device::InOrder;
use crate::efi::{BootError, BootFiles, NoBootFiles, WithoutEntry};
use crate::install::{Entry, Firmware};
use crate::source::Source;

/// The system that runs, whose start is put in order.
#[derive(Debug, Clone, Copy)]
pub struct Running<'a> {
    pub version: &'a str,
    /// The partition with its volume, and the file system of that.
    pub root: Guid,
    pub kind: VolumeKind,
    /// Whether that volume is encrypted.
    pub is_encrypted: bool,
    /// Whether the firmware starts nothing but what is signed (Secure Boot).
    pub signed_only: bool,
    /// Whether there is no other system that could have files on the EFI partition
    /// ([`crate::is_only_for_this_duffos`]).
    pub is_alone: bool,
}

/// What was done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mended {
    /// The version that a start like any other comes to.
    pub used: String,
    /// The EFI partition was damaged, and was put in order.
    pub partition: bool,
    /// The versions whose kernel was missing or damaged and is there again.
    pub kernels: Vec<String>,
    /// The boot record could not be used, and there is a new one.
    pub record: bool,
    /// The boot manager was missing or damaged, in one place or in both.
    pub manager: bool,
    /// Versions that the record names and whose files on the volume are not what they
    /// were. Their kernels stay as they are, whatever that is.
    pub beyond: Vec<(String, NoBootFiles)>,
    /// What became of the entry in the firmware.
    pub entry: Entry,
}

/// Why nothing could be done, or not all of it. What was there still is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotMended {
    /// The EFI partition cannot be opened, or cannot be repaired.
    Partition(FsError),
    /// It is damaged, and another system may have files there.
    Shared(&'static str),
    /// A later version of DuffOS has written the boot record. It may be as good as ever.
    LaterRecord,
    /// The files of the version that is used are not what they were.
    NoFiles(NoBootFiles),
    /// The firmware asks for signatures, and would not start this version with these files.
    Signature(String),
    /// Something could not be written.
    Boot(BootError),
}

impl From<BootError> for NotMended {
    fn from(error: BootError) -> Self {
        NotMended::Boot(error)
    }
}

impl From<FsError> for NotMended {
    fn from(error: FsError) -> Self {
        NotMended::Boot(BootError::File(error))
    }
}

impl From<volume::ProgramError> for NotMended {
    fn from(error: volume::ProgramError) -> Self {
        NotMended::Boot(error.into())
    }
}

impl Say for NotMended {
    fn say(&self, to: &mut Speaker<'_>) -> core::fmt::Result {
        match self {
            NotMended::Partition(error) => say!(
                to,
                "The partition the computer starts from cannot be used: {error}. Start the computer from the medium DuffOS was installed from, and choose Repair in Install DuffOS.",
                error = error
            ),
            NotMended::Shared(damage) => say!(
                to,
                "The partition the computer starts from is damaged ({damage}), and another system may have files there, so DuffOS leaves it as it is. Have the other system check it. Or start the computer from the medium DuffOS was installed from, and choose Repair in Install DuffOS: it can give DuffOS a partition of its own if there is free room on the disk.",
                damage = Word(damage)
            ),
            NotMended::LaterRecord => {
                say!(to, "The boot record is that of a later version of DuffOS, which has to be the one that repairs it.")
            }
            NotMended::NoFiles(why) => say!(
                to,
                "The files that DuffOS would be started with are not whole on this disk: {why}. Start the computer from the medium DuffOS was installed from, and choose Repair in Install DuffOS.",
                why = why
            ),
            NotMended::Signature(version) => say!(
                to,
                "Secure Boot is on, and the files of DuffOS {version} are signed with another key than those the computer has started. It would refuse them.",
                version = Plain(version)
            ),
            NotMended::Boot(error) => say!(to, "The files that start DuffOS cannot be written: {error}.", error = error),
        }
    }
}

impl Mended {
    /// Whether everything was as it had to be.
    pub fn was_in_order(&self) -> bool {
        !self.partition && !self.record && !self.manager && self.kernels.is_empty()
    }

    /// What was done and what the user has to know of it, a sentence each.
    pub fn in_words(&self) -> Vec<Said> {
        let mut words = Vec::new();
        if self.was_in_order() {
            words.push(said!("The files that start DuffOS were in order."));
        }
        if self.partition {
            words.push(said!("The partition the computer starts from was damaged, and is in order again."));
        }
        for version in &self.kernels {
            words.push(said!("DuffOS {version} has its kernel again.", version = Plain(version)));
        }
        if self.manager {
            words.push(said!("The program that starts DuffOS was written again."));
        }
        if self.record {
            words.push(said!(
                "The boot record was made anew. DuffOS {version} is the version that is used from now on.",
                version = Plain(&self.used)
            ));
        }
        for (version, why) in &self.beyond {
            words.push(said!(
                "DuffOS {version} stays as it is, because its files are not whole on this disk: {why}.",
                version = Plain(version),
                why = why
            ));
        }
        match &self.entry {
            Entry::Made(_) => words.push(said!("The firmware of the computer has its entry for DuffOS.")),
            Entry::NotOffered => {
                words.push(said!("The next start sees to it that the firmware of the computer has its entry for DuffOS."));
            }
            Entry::Refused(_) => words.push(said!(
                "The firmware of the computer did not take an entry for DuffOS. If it does not start by itself, choose this disk in the settings of the computer."
            )),
        }
        words
    }
}

/// Puts the start of `running` in order. `partition` is where the boot files are, `disk`
/// gives out that partition and nothing else, and `source` the volume of the system.
/// `firmware` has the variables of the firmware, if there is a way to them.
pub fn mend_start<D: BlockDevice>(
    disk: D,
    partition: &GptPartition,
    sector_bytes: u32,
    clock: Clock,
    source: &mut dyn Source,
    running: &Running<'_>,
    firmware: Option<&mut dyn Variables>,
) -> Result<Mended, NotMended> {
    // What a power cut has left in disorder, and what is damaged, is put right before anything is
    // written: a write to a damaged volume can take the place of something else.
    let (mut volume, was_damaged) = open_partition(InOrder(disk), clock, running)?;
    let result = mend_files(&mut volume, source, running).and_then(|(mut mended, mut record)| {
        mended.partition = was_damaged;
        // Without its files the entry would lead nowhere, so it comes last.
        if let Some(firmware) = firmware {
            mended.entry = make_entry(firmware, partition, sector_bytes);
        }
        // What cannot be done from here the boot manager does, which has the firmware to itself.
        let is_made = matches!(mended.entry, Entry::Made(_));
        if record.is_entry_wanted() == is_made {
            if is_made { record.entry_made() } else { record.want_entry() }
            volume::write_record(&mut volume, &record)?;
        }
        Ok(mended)
    });
    // Whatever happened, the partition is left closed if it can be.
    let closed = volume.unmount();
    let mended = result?;
    closed?;
    Ok(mended)
}

/// Opens the EFI partition and puts it in order, as far as that is DuffOS's business. Says as
/// well whether it was damaged.
fn open_partition<D: BlockDevice>(disk: D, clock: Clock, running: &Running<'_>) -> Result<(Fat32<D>, bool), NotMended> {
    let (mut volume, rescue) = Fat32::open(disk, clock).map_err(NotMended::Partition)?;
    // A volume that was closed can have a damaged table as well. The check goes on with the
    // second copy then; a write before it would spoil that one too.
    let report = volume.check().map_err(NotMended::Partition)?;
    let Some(damage) = report.damage else {
        return Ok((volume, rescue.is_some() || report.rescue.is_some()));
    };
    if !running.is_alone || holds_others(&mut volume) {
        return Err(NotMended::Shared(damage));
    }
    // What has lost its place gets one in a folder of its own. All of that was DuffOS's, whose
    // files are written anew, and there may be no room for both.
    let repair = volume.repair(damage, &|_| String::new(), &mut |_| {}).map_err(NotMended::Partition)?;
    if let Some(folder) = &repair.folder
        && let Err(error) = remove_all(&mut volume, folder)
    {
        // It is in order all the same, so it is not left open.
        let _ = volume.unmount();
        return Err(error.into());
    }
    Ok((volume, true))
}

/// Whether there is anything on the EFI partition that DuffOS has not put there, or may be. Its
/// own are all files in its two folders, and the program the firmware starts when it has no
/// entry, if that says so.
fn holds_others(volume: &mut dyn FileSystem) -> bool {
    /// The folders that DuffOS puts something into, and what can be in them.
    const OWN: [(&str, &[&str]); 3] = [("/", &["EFI", "DUFFOS"]), ("/EFI", &["DUFFOS", "BOOT"]), ("/EFI/BOOT", &["BOOTX64.EFI"])];
    let is_own = |known: &[&str], name: &str| known.iter().any(|own| own.eq_ignore_ascii_case(name));
    let has_others = OWN.into_iter().any(|(folder, known)| match volume.list(folder) {
        // A repair that was cut off may have left its folder.
        Ok(entries) => {
            entries.iter().any(|entry| !is_own(known, &entry.name) && !(folder == "/" && path::is_recovered(&entry.name)))
        }
        Err(FsError::NotFound) => false,
        // Nobody knows what else was in it.
        Err(_) => true,
    });
    has_others || !matches!(volume::without_entry(volume), Ok(WithoutEntry::Nobody | WithoutEntry::DuffOs))
}

/// Removes a folder with everything in it.
fn remove_all(volume: &mut dyn FileSystem, folder: &str) -> Result<(), FsError> {
    for entry in volume.list(folder)? {
        let path = path::join(folder, &entry.name);
        if entry.is_dir { remove_all(volume, &path)? } else { volume.remove(&path)? }
    }
    volume.remove(folder)
}

/// Puts the files on the EFI partition in order, and returns the record that is there now.
fn mend_files(
    volume: &mut dyn FileSystem,
    source: &mut dyn Source,
    running: &Running<'_>,
) -> Result<(Mended, Record), NotMended> {
    let kernels = volume::kernels(volume)?;
    let found = match volume::read_record(volume) {
        Ok(record) => Some(record).filter(|record| {
            // One that knows no version was made after another was lost, and nobody has
            // chosen yet. One for another volume is that of a system this one has taken
            // the place of.
            record.current().is_some() && record.root().is_none_or(|root| root == running.root)
        }),
        Err(NoRecord::Contents(RecordError::Format(_))) => return Err(NotMended::LaterRecord),
        // One that the disk does not give out may be as good as ever, so the boot manager
        // does not write over it by itself. But here somebody asks for a start that works.
        Err(NoRecord::Contents(_) | NoRecord::File(FsError::NotFound | FsError::NotAFolder | FsError::Disk(_))) => None,
        Err(NoRecord::File(error)) => return Err(error.into()),
    };
    let is_new = found.is_none();
    let mut record = match found {
        Some(record) => record,
        // The version that runs works.
        None => Record::made_anew(running.version, running.root, &kernels).ok_or(BootError::File(FsError::InvalidName))?,
    };
    record.set_root(running.root);
    if let Some(oldest) = oldest_reader(running.kind, running.is_encrypted, running.version) {
        record.root_needs(oldest);
    }

    // The version that is used comes first: whatever happens later, that one starts.
    let used = record.current().map(String::from).unwrap_or_else(|| running.version.into());
    let named = [Some(used.as_str()), record.previous(), record.trying(), Some(running.version)];
    let mut versions: Vec<&str> = Vec::new();
    for version in named.into_iter().flatten() {
        if !versions.iter().any(|other| other.eq_ignore_ascii_case(version)) {
            versions.push(version);
        }
    }
    let accepted = if running.signed_only {
        let signer = match signature::signer_on(volume, &volume::kernel_path(running.version)) {
            // It was read when the computer started. Now it is to be written again.
            Err(FsError::Disk(_)) => None,
            signer => signer?,
        };
        Some(signer.map(|signer| signer.certificate))
    } else {
        None
    };
    let (mut good, mut beyond) = (Vec::new(), Vec::new());
    for version in versions {
        match BootFiles::read(source, version) {
            // One that the firmware would refuse is not written. If it is not the one that
            // is used, it stays as it is, and the boot manager goes on without it.
            Ok(files) if !accepted.as_ref().is_none_or(|accepted| is_accepted(&files, accepted.as_deref())) => {
                if version.eq_ignore_ascii_case(&used) {
                    return Err(NotMended::Signature(used));
                }
            }
            Ok(files) => good.push(files),
            Err(why) => beyond.push((String::from(version), why)),
        }
    }
    // A repair after which DuffOS does not start is none.
    if let Some(at) = beyond.iter().position(|(version, _)| version.eq_ignore_ascii_case(&used)) {
        return Err(NotMended::NoFiles(beyond.remove(at).1));
    }

    let mut written = Vec::new();
    for files in &good {
        if !volume::is_same(volume, &volume::kernel_path(files.version()), &files.kernel)? {
            volume::write_kernel(volume, files.version(), &files.kernel)?;
            written.push(String::from(files.version()));
        }
    }
    if volume::read_record(volume).as_ref() != Ok(&record) {
        volume::write_record(volume, &record)?;
        if volume::read_record(volume).as_ref() != Ok(&record) {
            return Err(BootError::Differs.into());
        }
    }
    let manager = mend_manager(volume, &good, running.version)?;
    volume.sync()?;
    let mended = Mended { used, partition: false, kernels: written, record: is_new, manager, beyond, entry: Entry::NotOffered };
    Ok((mended, record))
}

/// Whether the firmware that has started a program with the certificate `known` starts
/// these files. Where nobody can say what it has started, they have to be signed at all.
fn is_accepted(files: &BootFiles, known: Option<&[u8]>) -> bool {
    let of = |program: &[u8]| signature::signer_in(program).map(|signer| signer.certificate);
    match (of(&files.kernel), of(&files.manager)) {
        (Some(kernel), Some(manager)) => kernel == manager && known.is_none_or(|known| known == kernel),
        _ => false,
    }
}

/// Sees to it that both boot managers are there and whole: the one the firmware has an
/// entry for, and the one it finds without, unless that belongs to somebody else. `true`
/// if one of them had to be written.
///
/// One that is the same as that of any version here is left alone. A newer one can start
/// an older system as well, and has shown that it works on this computer.
fn mend_manager(volume: &mut dyn FileSystem, good: &[BootFiles], running: &str) -> Result<bool, NotMended> {
    let is_known = |volume: &mut dyn FileSystem, path: &str| -> Result<bool, FsError> {
        for files in good {
            if volume::is_same(volume, path, &files.manager)? {
                return Ok(true);
            }
        }
        Ok(false)
    };
    // That of the version that runs, if it is whole, and else that of the one that is used.
    let Some(own) = good.iter().find(|files| files.version().eq_ignore_ascii_case(running)).or(good.first()) else {
        return Ok(false);
    };
    let mut is_written = false;
    if !is_known(volume, BOOT_MANAGER)? {
        volume::write_certificate(volume, own.certificate.as_deref())?;
        volume::write_program(volume, BOOT_MANAGER, &own.manager)?;
        is_written = true;
    }
    let whose = match volume::without_entry(volume) {
        // One that cannot be read may be anybody's.
        Err(FsError::Disk(_)) => WithoutEntry::Another,
        whose => whose?,
    };
    if whose != WithoutEntry::Another && !is_known(volume, WITHOUT_ENTRY)? {
        volume::write_program(volume, WITHOUT_ENTRY, &own.manager)?;
        is_written = true;
    }
    Ok(is_written)
}

fn make_entry(firmware: &mut dyn Variables, partition: &GptPartition, sector_bytes: u32) -> Entry {
    let option = LoadOption::file(&HardDrive::of(partition, sector_bytes), BOOT_MANAGER, ENTRY_NAME);
    match entry::install_entry(&mut Firmware(firmware), &option) {
        Ok(number) => Entry::Made(number),
        Err(error) => Entry::Refused(error),
    }
}
