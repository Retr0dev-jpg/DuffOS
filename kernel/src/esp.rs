//! The EFI partition that the kernel was started from.
//!
//! The boot manager lives there, and with it the boot record and the kernels of an
//! installed system. On every disk the settings for the start are there
//! ([`crate::bootfile`]). It may belong to another system as well, and it is the one volume
//! without which the computer starts nothing. So it is not mounted while the system
//! runs, but for a moment, each time something is to be done there ([`with_esp`]). For
//! that moment its sectors are claimed ([`disk::DiskRef::set_in_use`]): a program that
//! has claimed them, the one that installs DuffOS for one, is not interfered with, and
//! none gets them meanwhile.
//!
//! # When it is damaged
//!
//! The computer has just started from it, so what a start needs is there. The boot record and
//! what else is one sector in its place is still written: without it a good start would count
//! as one that has failed. But no file is made there and none removed: on a volume where a place
//! belongs to two files, or to nobody although a file is there, that takes something from
//! somebody, and it may be another system. So whoever does that looks first ([`is_sound`]). The
//! user is told, with the way to the program that repairs it.
//!
//! [`disk::DiskRef::set_in_use`]: crate::drivers::disk::DiskRef::set_in_use

use core::fmt;

use duffos_boot::origin::HardDrive;
use duffos_fs::block::Partition;
use duffos_fs::fat32::Fat32;
use duffos_fs::{FileSystem, FsError, gpt};
use duffos_lang::{Say, Speaker, say};

use crate::boot::origin;
use crate::drivers::disk;
use crate::fs;
use crate::klog::{log_info, log_ok, log_warn};

/// Where the partition is.
#[derive(Clone, Copy)]
pub struct Place {
    pub disk: usize,
    pub partition: u32,
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "disk {}, partition {}", self.disk, self.partition)
    }
}

/// Why nothing can be done on it.
pub enum NoEsp {
    /// It is on no disk that DuffOS has a driver for.
    NotFound,
    /// Somebody else has claimed it, or some of it.
    InUse,
    Volume(FsError),
}

impl Say for NoEsp {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            NoEsp::NotFound => say!(to, "the partition the system was started from is on none of the disks"),
            NoEsp::InUse => say!(to, "a program is using the partition"),
            NoEsp::Volume(error) => error.say(to),
        }
    }
}

/// For the log.
impl fmt::Display for NoEsp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl From<FsError> for NoEsp {
    fn from(error: FsError) -> Self {
        NoEsp::Volume(error)
    }
}

/// Finds the partition that the firmware has described: its place, and its first sector
/// and the number of them.
fn find(described: &HardDrive) -> Option<(Place, u64, u64)> {
    let disk = origin::disk()?;
    let table = gpt::read(&mut disk::open(disk)?).ok()?;
    let found = table.partitions.iter().find(|partition| described.is(partition, table.sector_bytes))?;
    Some((Place { disk, partition: found.number }, found.first_lba, found.sectors()))
}

/// Where the partition is, if it is on a disk that DuffOS has a driver for.
pub fn place() -> Option<Place> {
    find(&origin::start()?.origin.partition?).map(|(place, ..)| place)
}

/// Mounts the partition, has `f` do something there, and unmounts it again. What `f` has
/// changed is on the disk afterwards.
pub fn with_esp<R>(f: impl FnOnce(&mut dyn FileSystem, Place) -> Result<R, FsError>) -> Result<R, NoEsp> {
    with_volume(|volume, place| f(volume, place))
}

/// Looks the whole partition through, also if it says of itself that nothing is wrong with it.
/// Writes nothing. `false`: it is damaged, and no file is to be made or removed there.
pub fn is_sound() -> Result<bool, NoEsp> {
    with_volume(|volume, place| {
        let damage = volume.look(&mut |_| {})?.damage;
        match damage {
            None => log_ok!("Checked the volume the system was started from ({place}); it is in order"),
            Some(damage) => log_warn!(
                "Volume the system was started from ({place}) — {damage}; until it is repaired (Recovery, Repair the start) no file is made or removed there"
            ),
        }
        Ok(damage.is_none())
    })
}

fn with_volume<R>(f: impl FnOnce(&mut Fat32<Partition<disk::DiskRef>>, Place) -> Result<R, FsError>) -> Result<R, NoEsp> {
    let described = origin::start().and_then(|start| start.origin.partition).ok_or(NoEsp::NotFound)?;
    let (place, first, sectors) = find(&described).ok_or(NoEsp::NotFound)?;
    let disk = disk::open(place.disk).ok_or(NoEsp::NotFound)?;
    let _in_use = disk.set_in_use(first, sectors).ok_or(NoEsp::InUse)?;
    let device = Partition::new(disk, first, sectors).map_err(FsError::Disk)?;
    let mut volume = Fat32::mount(device, fs::clock)?;
    if volume.was_dirty() {
        check(&mut volume, place)?;
    }
    let result = f(&mut volume, place);
    // Also after an error: what was done until then is put away.
    let unmounted = volume.unmount();
    let result = result?;
    unmounted?;
    Ok(result)
}

/// Puts in order what a change has left behind that was cut off.
fn check(volume: &mut Fat32<Partition<disk::DiskRef>>, place: Place) -> Result<(), FsError> {
    match volume.check()?.damage {
        None => log_info!("The volume the system was started from ({place}) was not left in order; it was checked"),
        // It is used all the same: without it there is no next start.
        Some(damage) => {
            log_warn!("Volume the system was started from ({place}) — {damage}; nothing was repaired");
        }
    }
    Ok(())
}
