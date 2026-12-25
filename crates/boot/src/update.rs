//! Taking a new version: from the moment it is on the volume of the system to
//! the one at which the next start tries it.
//!
//! The version itself, all of it, already lies in `/System/Versions/<version>`
//! ([`duffos_pack::versions`]). What is left is the EFI partition: its kernel has to
//! be there, because the volume of the system is one the firmware cannot read, and
//! the boot record has to say that it is to be tried. [`enter`] does both, in an
//! order in which the power can go at any moment: the record names a kernel only
//! as long as that is there, whole.
//!
//! An EFI partition is small, and may belong to another system. A new kernel often
//! has no room beside the others until those are gone that nobody needs, and at
//! times not even then. As a last resort the version before is given up, to which
//! one could go back until then; the one that runs never is. [`prepare`] finds out
//! what it will come to, and changes nothing, so that whoever has to be asked can
//! be asked before.
//!
//! [`look`] says which versions there are and what the next start comes to, and
//! [`go_back`] has the version before used again from the next start on.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::{FileSystem, FsError, VolumeKind};
use duffos_lang::{Plain, Say, Speaker, say};
use duffos_pack::versions::UNFINISHED;
use duffos_pack::{compare_versions, is_version};

use crate::record::Record;
use crate::signature;
use crate::volume::{self, NoRecord, ProgramError};

/// What [`enter`] does beside entering the version.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    /// The version one could go back to until now, whose kernel has to make room.
    pub gives_up: Option<String>,
}

/// Why a version cannot be entered. The text reads on after a colon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoUpdate {
    /// There is no boot record, or none that can be used. The next start asks what
    /// is to be done and makes a new one.
    Record(NoRecord),
    /// It is the version that is used already.
    Used,
    /// It cannot read the volume of the system: a later version has changed that.
    CannotRead,
    /// The name of the version cannot be used.
    NoVersion,
    /// The kernel does not fit on the EFI partition, whatever else goes.
    Room { needs: u64, free: u64 },
    /// The kernel could not be written.
    Kernel(ProgramError),
    /// There is no version before that could be started, or not the one that was meant.
    NoneBefore,
    /// The firmware asks for signatures, and this program does not have that of whoever
    /// has signed the kernel that runs.
    Signature,
    /// There is no version before that could be started, or not the one that was meant.
    NoneBefore,
    File(FsError),
}

impl From<FsError> for NoUpdate {
    fn from(error: FsError) -> Self {
        NoUpdate::File(error)
    }
}

impl Say for NoUpdate {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        /// Whole kilobytes.
        fn kilobytes(bytes: u64) -> u64 {
            bytes.div_ceil(1024)
        }
        match self {
            NoUpdate::Record(_) => say!(to, "the boot record cannot be read; the next start asks what is to be done"),
            NoUpdate::Used => say!(to, "it is the version that is used already"),
            NoUpdate::CannotRead => say!(to, "it cannot read the volume of the system any more"),
            NoUpdate::NoVersion | NoUpdate::Kernel(ProgramError::NoVersion) => {
                say!(to, "the name of the version cannot be used")
            }
            NoUpdate::Room { needs, free } => say!(
                to,
                "the partition the computer starts from has not enough room: {needs} KB are needed, and {free} KB can be made free",
                needs = Plain(kilobytes(*needs)),
                free = Plain(free / 1024)
            ),
            NoUpdate::NoneBefore => say!(to, "there is no version any more that one could go back to"),
            NoUpdate::Kernel(ProgramError::Differs) => say!(to, "the disk gives back something else than was written"),
            NoUpdate::Signature => {
                say!(to, "Secure Boot is on, and it is not signed with the key that the kernel is signed with")
            }
            NoUpdate::Kernel(ProgramError::File(error)) | NoUpdate::File(error) => error.say(to),
        }
    }
}

/// For the log.
impl fmt::Display for NoUpdate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoUpdate::Record(why) => write!(f, "the boot record cannot be used: {why}"),
            _ => self.say(&mut Speaker::english(f)),
        }
    }
}

/// Finds out whether `version`, with a kernel of so many bytes, can be entered while
/// `running` runs, and at which price. Changes nothing.
pub fn prepare(volume: &mut dyn FileSystem, running: &str, version: &str, kernel_bytes: u64) -> Result<Plan, NoUpdate> {
    let record = volume::read_record(volume).map_err(NoUpdate::Record)?;
    // One that is still being written is none yet, whatever its folder is called.
    if !is_version(version) || version.ends_with(UNFINISHED) {
        return Err(NoUpdate::NoVersion);
    }
    if record.current().is_none_or(|current| current.eq_ignore_ascii_case(version)) {
        return Err(NoUpdate::Used);
    }
    if !record.clone().try_version(version) {
        return Err(NoUpdate::CannotRead);
    }

    let info = volume.info()?;
    // The folder may grow as well.
    let cluster = u64::from(info.cluster_bytes.max(1));
    let needs = kernel_bytes.next_multiple_of(cluster) + cluster;
    let mut without_update = record.clone();
    without_update.forget_update();
    let mut without_previous = without_update.clone();
    without_previous.forget_previous();
    // What is free when nothing is left but what the record names.
    let mut free_with = |record: &Record| -> Result<u64, FsError> {
        let removable = volume::removable(volume, record, running)?;
        Ok(info.free_bytes + removable.iter().map(|(_, bytes)| bytes.next_multiple_of(cluster)).sum::<u64>())
    };
    if free_with(&without_update)? >= needs {
        return Ok(Plan::default());
    }
    let free = free_with(&without_previous)?;
    if free < needs {
        return Err(NoUpdate::Room { needs, free });
    }
    Ok(Plan { gives_up: record.previous().map(String::from) })
}

/// Has the next start try `version`: brings its kernel to the EFI partition and
/// enters it into the boot record. `running` is the version that runs.
///
/// Whatever happens in between, the next start finds one that works. An update that
/// was waiting is not tried any more: its kernel goes first. After an error that
/// comes with the kernel or later that one may be gone, and the version before if
/// it had to make room; the one that is used is never touched.
pub fn enter(volume: &mut dyn FileSystem, running: &str, version: &str, kernel: &[u8]) -> Result<Plan, NoUpdate> {
    let plan = prepare(volume, running, version, kernel.len() as u64)?;
    let mut record = volume::read_record(volume).map_err(NoUpdate::Record)?;
    let mut is_changed = record.forget_update();
    if plan.gives_up.is_some() {
        is_changed |= record.forget_previous();
    }
    if is_changed {
        volume::write_record(volume, &record)?;
    }
    volume::remove_other_kernels(volume, &record, running)?;
    volume::write_kernel(volume, version, kernel).map_err(NoUpdate::Kernel)?;
    if !record.try_version(version) {
        return Err(NoUpdate::CannotRead);
    }
    volume::write_record(volume, &record)?;
    Ok(plan)
}

/// The versions there are, as the one that runs sees them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Versions {
    /// The one that the next start comes to, if this one goes well and nobody wants
    /// anything else.
    pub next: Option<String>,
    /// The one that can be gone back to ([`go_back`]). When `next` is not the one that
    /// runs, because somebody went back before, that is mostly the one that runs.
    pub before: Option<String>,
    /// The update that the next start tries. It is `next` then.
    pub waiting: Option<String>,
    /// The one that is used if that update does not get to the desktop. It need not be the
    /// one that runs: somebody may have started the one before for once.
    pub used: Option<String>,
    /// The new version whose first start this is, as long as nobody knows yet whether it
    /// is a good one.
    pub on_trial: Option<String>,
    /// The last update that did not get to the desktop.
    pub failed: Option<String>,
}

/// Which versions there are. Changes nothing.
pub fn look(volume: &mut dyn FileSystem) -> Result<Versions, NoUpdate> {
    let record = volume::read_record(volume).map_err(NoUpdate::Record)?;
    let kernels = volume::kernels(volume)?;
    let named = |version: Option<&str>| version.map(String::from);
    Ok(Versions {
        next: named(record.next_version(&kernels)),
        before: named(record.version_before(&kernels)),
        waiting: named(record.trial(&kernels)),
        used: named(record.usual(&kernels)),
        on_trial: named(record.first_start()),
        failed: named(record.failed()),
    })
}

/// Has the version `to` used from the next start on, which is the one that [`look`] has
/// called the one before. The one that is used until then takes its place, so that the
/// same leads back again; an update that was waiting is not tried any more. Whoever has
/// looked some time ago cannot get another version than the one that was shown.
pub fn go_back(volume: &mut dyn FileSystem, to: &str) -> Result<(), NoUpdate> {
    let mut record = volume::read_record(volume).map_err(NoUpdate::Record)?;
    let kernels = volume::kernels(volume)?;
    let is_the_one = record.version_before(&kernels).is_some_and(|before| before.eq_ignore_ascii_case(to));
    if !is_the_one || !record.go_back(&kernels) {
        return Err(NoUpdate::NoneBefore);
    }
    Ok(volume::write_record(volume, &record)?)
}

/// The oldest version that can read a volume of the system of this kind, as `running`
/// can, which uses it. `None` if every one can that a boot record may name. See
/// [`Record::root_needs`].
pub fn oldest_reader(kind: VolumeKind, running: &str) -> Option<&str> {
    /// The first version whose kernel runs from a volume with DuffFS.
    const DUFFFS: &str = "0.7.0";
    match kind {
        VolumeKind::Fat32 => None,
        // One that is only on its way there has the number of the one before. A test build
        // that is to be its next version has a fourth part behind that number, and must not
        // say that the one it has come from cannot.
        VolumeKind::Duff if compare_versions(running, DUFFFS).is_lt() => {
            Some(running.match_indices('.').nth(2).map_or(running, |(end, _)| &running[..end]))
        }
        VolumeKind::Duff => Some(DUFFFS),
    }
}

/// A boot manager that was replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replaced {
    /// The one in the folder of DuffOS.
    Usual,
    /// The one the firmware starts when it has no entry for the disk.
    WithoutEntry,
}

/// What [`put_in_order`] is told about the start that is going on.
pub struct Start<'a> {
    /// The version that runs.
    pub running: &'a str,
    /// That of the boot manager that has started it, if it says so.
    pub by: Option<&'a str>,
    /// Whether the firmware starts nothing but what is signed (Secure Boot).
    pub signed_only: bool,
}

/// What [`put_in_order`] has done.
#[derive(Debug, PartialEq, Eq)]
pub struct InOrder {
    /// So many kernels were removed.
    pub removed: usize,
    /// The boot manager that was replaced, if one was.
    pub manager: Result<Option<Replaced>, NoUpdate>,
}

/// Does on the EFI partition what is left of an update once its first start was a good
/// one, and `record` says so. `manager` reads the boot manager that has come with the
/// version that runs, and is asked only if an older one is there.
///
/// The kernels nobody needs go first: on a small partition there may be no room for the
/// new boot manager before that. There can be two of those. The one the firmware has an
/// entry for is replaced first; the one that it falls back to stays as it is until the
/// new one has started a system. A computer on which the new one does not work starts
/// with the old one then.
pub fn put_in_order(
    volume: &mut dyn FileSystem,
    record: &Record,
    start: &Start<'_>,
    manager: impl FnOnce() -> Option<Vec<u8>>,
) -> Result<InOrder, FsError> {
    let removed = volume::remove_other_kernels(volume, record, start.running)?;
    Ok(InOrder { removed, manager: renew_manager(volume, start, manager) })
}

/// Brings the boot manager of the version that runs to the EFI partition if there is an
/// older one, and the certificate it is signed with. One that is as new or newer stays: an
/// older version runs because somebody went back, and the boot manager of the newer one can
/// start both.
fn renew_manager(
    volume: &mut dyn FileSystem,
    start: &Start<'_>,
    manager: impl FnOnce() -> Option<Vec<u8>>,
) -> Result<Option<Replaced>, NoUpdate> {
    let is_older = |version: Option<&str>| version.is_none_or(|version| compare_versions(version, start.running).is_lt());
    let place = if is_older(manager_on(volume, volume::BOOT_MANAGER)?.as_deref()) {
        Replaced::Usual
    } else if !is_older(start.by)
        && volume::without_entry(volume)? == volume::WithoutEntry::DuffOs
        && is_older(manager_on(volume, volume::WITHOUT_ENTRY)?.as_deref())
    {
        Replaced::WithoutEntry
    } else {
        return Ok(None);
    };
    // What says that it is of another version is not what is looked for, and would be
    // written anew at every start.
    let Some(program) = manager().filter(|program| volume::manager_version(program).is_some_and(|version| !is_older(Some(version)))) else {
        return Ok(None);
    };
    let certificate = signature::signer_in(&program).map(|signer| signer.certificate);
    // The firmware has accepted the kernel that runs. If it refused the boot manager, no
    // DuffOS would start any more, not even the version before.
    if start.signed_only {
        let accepted = signature::signer_on(volume, &volume::kernel_path(start.running))?.map(|signer| signer.certificate);
        if certificate.is_none() || certificate != accepted {
            return Err(NoUpdate::Signature);
        }
    }
    let path = match place {
        Replaced::Usual => {
            // Before the boot manager: if the power goes in between, the next start finds
            // the older one and does both.
            volume::write_certificate(volume, certificate.as_deref()).map_err(NoUpdate::Kernel)?;
            volume::BOOT_MANAGER
        }
        Replaced::WithoutEntry => volume::WITHOUT_ENTRY,
    };
    volume::write_program(volume, path, &program).map_err(NoUpdate::Kernel)?;
    Ok(Some(place))
}

/// The version of the boot manager that is there. `None` for none, and for one that
/// does not say it.
fn manager_on(volume: &mut dyn FileSystem, path: &str) -> Result<Option<String>, FsError> {
    /// None is larger, and what is larger is something else.
    const MOST: u64 = 16 * 1024 * 1024;
    let size = match volume.metadata(path) {
        Ok(file) if !file.is_dir && file.size <= MOST => file.size as usize,
        Ok(_) | Err(FsError::NotFound | FsError::NotAFolder) => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut contents = Vec::new();
    contents.try_reserve_exact(size).map_err(|_| FsError::NoMemory)?;
    contents.resize(size, 0);
    let read = volume.read_at(path, 0, &mut contents)?;
    Ok(volume::manager_version(&contents[..read]).map(String::from))
}

#[cfg(test)]
mod tests;
