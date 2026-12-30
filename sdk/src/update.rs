//! Having the next start try another version of the system, for programs of the system.
//!
//! The version is on the volume already, all of it, in `/System/Versions/<version>`; what
//! is there and why is in [`duffos_pack::versions`]. [`enter`] does the rest: it brings
//! the kernel to the partition the computer starts from and enters it into the boot
//! record. Nothing changes for the system that runs. At the next start the new version
//! has its trial, and if it does not get to the desktop, the start after that is one of
//! this version again.
//!
//! ```ignore
//! let price = update::prepare("0.8.0")?;
//! if let Some(version) = &price.gives_up { /* ask whether that may be */ }
//! update::enter("0.8.0")?;
//! ```
//!
//! [`versions`] says which versions there are and what the next start comes to, and
//! [`go_back`] has the one before used again.
//!
//! With the feature `signatures` there is the way from the file of an update as well
//! (`check_file`, `take_file`).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_abi::Error;
pub use duffos_boot::doubt::Doubt;
pub use duffos_boot::update::{NoUpdate, Plan, Versions};
use duffos_fs::block::Partition;
use duffos_fs::fat32::Fat32;
use duffos_fs::{FileSystem, FsError};
use duffos_lang::{Plain, Say, Speaker, say};
use duffos_pack::versions::{self, KERNEL_FILE};
use duffos_pack::{SUMS_FILE, Sha256, Sums, is_version};

#[cfg(feature = "signatures")]
mod file;
#[cfg(feature = "signatures")]
pub use file::{ENDING, NotTaken, Refusal, Stage, Update, check_file, has_signature, known, take_file};

use crate::disk::{self, OpenDisk};
use crate::packages::Here;
use crate::{boot, files, system};

/// No kernel is larger, and what is larger is not read into memory.
const LARGEST_KERNEL: u64 = 64 * 1024 * 1024;

/// Why the next start does not try a version. The text reads on after a colon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotEntered {
    /// This system was not started by the boot manager: it runs from an image or a live
    /// medium, which is replaced as a whole.
    NotInstalled,
    /// The partition the computer starts from is on none of the disks.
    NoPartition,
    /// Another program is using that partition.
    InUse,
    /// This file of the version cannot be read.
    File(String, FsError),
    /// This file of the version is not what the list of its files says.
    Damaged(String),
    /// The programs that came with this version are not on the disk any more.
    NoPrograms(String),
    /// The partition the computer starts from is damaged. What the next start needs is there,
    /// but nothing more is written to it.
    DamagedPartition,
    /// Something is wrong on the partition, or with the version.
    Update(NoUpdate),
    /// The system did not do what it was asked for.
    System(Error),
}

impl Say for NotEntered {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            NotEntered::NotInstalled => {
                say!(to, "this system runs from an image and is replaced as a whole; install it on a disk to be able to update it")
            }
            NotEntered::NoPartition => say!(to, "the partition the computer starts from is on none of the disks"),
            NotEntered::InUse => say!(to, "another program is using the partition the computer starts from"),
            NotEntered::File(path, error) => {
                say!(to, "{path} cannot be read: {error}", path = Plain(path), error = error)
            }
            NotEntered::Damaged(path) => say!(to, "{path} is damaged", path = Plain(path)),
            NotEntered::NoPrograms(version) => {
                say!(to, "the programs of DuffOS {version} are not on the disk any more", version = Plain(version))
            }
            NotEntered::DamagedPartition => {
                say!(to, "the partition the computer starts from is damaged, and Recovery has to repair it first (Settings, page Start)")
            }
            NotEntered::Update(why) => why.say(to),
            NotEntered::System(error) => error.say(to),
        }
    }
}

impl fmt::Display for NotEntered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl From<NoUpdate> for NotEntered {
    fn from(error: NoUpdate) -> Self {
        NotEntered::Update(error)
    }
}

impl From<FsError> for NotEntered {
    fn from(error: FsError) -> Self {
        NotEntered::Update(NoUpdate::File(error))
    }
}

/// Finds out whether the next start can try a version that is on the volume, and at which
/// price. Changes nothing.
pub fn prepare(version: &str) -> Result<Plan, NotEntered> {
    let path = kernel_path(version)?;
    let size = files::metadata(&path).map_err(|error| NotEntered::File(path, error))?.size;
    on_a_sound_esp(|volume| Ok(duffos_boot::update::prepare(volume, &system::version(), version, size)?))
}

/// Has the next start try a version that is on the volume. What it says it has done was
/// done also if the power goes right after.
pub fn enter(version: &str) -> Result<Plan, NotEntered> {
    on_a_sound_esp(|volume| enter_on(volume, version))
}

/// The same with the partition the computer starts from in hand.
fn enter_on(volume: &mut dyn FileSystem, version: &str) -> Result<Plan, NotEntered> {
    let kernel = kernel_of(version)?;
    Ok(duffos_boot::update::enter(volume, &system::version(), version, &kernel)?)
}

/// Which versions there are, and what the next start comes to. Changes nothing.
pub fn versions() -> Result<Versions, NotEntered> {
    on_the_esp(|volume| Ok(duffos_boot::update::look(volume)?))
}

/// Has the version before used again, from the next start on and for good: the two change
/// places. `to` is what [`Versions::before`] says; it is no other one that is taken if
/// there is another one by now.
pub fn go_back(to: &str) -> Result<(), NotEntered> {
    if !versions::has_programs(&mut Here, to) {
        return Err(NotEntered::NoPrograms(to.into()));
    }
    on_the_esp(|volume| Ok(duffos_boot::update::go_back(volume, to)?))
}

fn kernel_path(version: &str) -> Result<String, NotEntered> {
    // It becomes a part of a path.
    if is_version(version) { Ok(versions::kept(version, KERNEL_FILE)) } else { Err(NoUpdate::NoVersion.into()) }
}

/// Reads the kernel of a version and holds it against the list of its files.
fn kernel_of(version: &str) -> Result<Vec<u8>, NotEntered> {
    let list = versions::kept(version, SUMS_FILE);
    let sums = whole(&list)?;
    let sums = Sums::parse(&sums).ok_or(NotEntered::Damaged(list))?;
    let path = kernel_path(version)?;
    let kernel = whole(&path)?;
    if sums.of(KERNEL_FILE) == Some(&Sha256::of(&kernel)) { Ok(kernel) } else { Err(NotEntered::Damaged(path)) }
}

fn whole(path: &str) -> Result<Vec<u8>, NotEntered> {
    let read = || {
        let size = files::metadata(path)?.size;
        if size > LARGEST_KERNEL {
            return Err(FsError::FileTooLarge);
        }
        let mut contents = Vec::new();
        contents.try_reserve_exact(size as usize).map_err(|_| FsError::NoMemory)?;
        contents.resize(size as usize, 0);
        let read = files::read_at(path, 0, &mut contents)?;
        contents.truncate(read);
        Ok(contents)
    };
    read().map_err(|error| NotEntered::File(path.into(), error))
}

/// Mounts the partition that this system was started from, has `f` do something there, and
/// unmounts it again. Nobody else gets it for so long: the system itself comes back later
/// if it has something to write down there.
fn on_the_esp<R, E: From<NotEntered>>(f: impl FnOnce(&mut dyn FileSystem) -> Result<R, E>) -> Result<R, E> {
    unmounted_after(mount_the_esp()?, f)
}

/// The same for whoever writes new files there. The whole partition is looked through before:
/// on one that is damaged they could take the place of others, also of those of another system.
/// It need not say of itself that something is wrong. Nothing is written for that.
fn on_a_sound_esp<R, E: From<NotEntered>>(f: impl FnOnce(&mut dyn FileSystem) -> Result<R, E>) -> Result<R, E> {
    let mut volume = mount_the_esp()?;
    if volume.look(&mut |_| {}).map_err(NotEntered::from)?.damage.is_some() {
        return Err(NotEntered::DamagedPartition.into());
    }
    unmounted_after(volume, f)
}

fn unmounted_after<R, E: From<NotEntered>>(
    mut volume: Fat32<Partition<OpenDisk>>,
    f: impl FnOnce(&mut dyn FileSystem) -> Result<R, E>,
) -> Result<R, E> {
    let result = f(&mut volume);
    // Also after an error: what was done until then is put away.
    let unmounted = volume.unmount();
    let result = result?;
    unmounted.map_err(NotEntered::from)?;
    Ok(result)
}

fn mount_the_esp() -> Result<Fat32<Partition<OpenDisk>>, NotEntered> {
    let info = boot::info().map_err(NotEntered::System)?;
    if !info.manager {
        return Err(NotEntered::NotInstalled);
    }
    let disks = disk::list().map_err(NotEntered::System)?;
    let found = disks.iter().find(|disk| Some(disk.number) == info.disk).zip(info.partition);
    let (disk, place) = found.ok_or(NotEntered::NoPartition)?;
    let mut disk = OpenDisk::new(disk);
    disk.claim(place.first, place.sectors).map_err(|error| match error {
        Error::InUse => NotEntered::InUse,
        error => NotEntered::System(error),
    })?;
    let device = Partition::new(disk, place.first, place.sectors).map_err(FsError::Disk)?;
    let mut volume = Fat32::mount(device, files::clock)?;
    if volume.was_dirty() && volume.check()?.damage.is_some() {
        // It is what every system on this computer starts from.
        return Err(NotEntered::DamagedPartition);
    }
    Ok(volume)
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn why_in_words() {
        for (error, words) in [
            (NoUpdate::Used.into(), "it is the version that is used already"),
            (FsError::NoSpace.into(), "no space left"),
            (NotEntered::File("/a".into(), FsError::NotFound), "/a cannot be read: no such file or folder"),
            (NotEntered::Damaged("/a".into()), "/a is damaged"),
        ] {
            assert_eq!(error.to_string(), words);
        }
    }

    #[test]
    fn a_version_is_not_a_path() {
        assert_eq!(kernel_path("0.8.0").unwrap(), "/System/Versions/0.8.0/kernel.efi");
        assert_eq!(kernel_path("../../Home"), Err(NotEntered::Update(NoUpdate::NoVersion)));
    }
}
