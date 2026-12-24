//! The file system service.
//!
//! Holds the mounted root volume and is the only way the rest of the kernel
//! (the command prompt and the file explorer) reaches files. Every call
//! takes an absolute path; see [`duffos_fs::FileSystem`] for the semantics.
//!
//! Calls are serialized by a lock that leaves interrupts enabled, so a slow
//! disk does not stop the clock.
//!
//! A change is with the disk when the call for it returns, and may still be
//! in the disk's cache. [`sync`] is for whoever needs it on the medium. For
//! all others the task `kernel` calls [`tick`], which syncs the volume soon
//! after a change and marks it as clean once nothing was changed for a while
//! ([`duffos_fs::upkeep`] says when). Where the changes do not end, one of
//! them does the syncing now and then.
//!
//! Which file system the volume has only its opening knows
//! ([`crate::start`]), and [`quietly`], for which it makes a difference.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_desk::notices::Kind;
use duffos_fs::block::BlockError;
use duffos_fs::upkeep::{self, Due, Room, Upkeep};
use duffos_fs::{FileSystem, FsError, Metadata, Timestamp, VolumeInfo, VolumeKind, WriteMode};
use duffos_lang::{locale, tf, tr};

use crate::drivers::disk::InUse;
use crate::gui::desktop::{self, Notification};
use crate::klog::{log_info, log_warn, test_line};
use crate::sync::Mutex;
use crate::task::{self, TaskId};
use crate::time;

/// The root volume, whichever file system it has.
pub type RootVolume = dyn FileSystem + Send;

/// How long [`tick`] stays away from a volume that is in use at the moment,
/// in milliseconds.
const BUSY_MS: u64 = 250;

/// The root volume and what goes with it.
pub struct Root {
    pub volume: Box<RootVolume>,
    /// Keeps the sectors of the volume from being used by anybody else.
    _in_use: InUse,
    upkeep: Upkeep,
    room: Room,
    /// How often the volume was synced without anybody asking for it.
    pub syncs: u32,
    /// How often [`tick`] has marked it as clean as well.
    pub settles: u32,
    /// Whether it is known that nothing can be changed on it. That can also
    /// come later, when damage is found.
    told_of_damage: bool,
}

static ROOT: Mutex<Option<Root>> = Mutex::new("root-volume", None);
/// Counts the calls that may have changed something on the volume.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The time for the time stamps of files: from the network if a time
/// server has answered, else from the real-time clock.
pub fn clock() -> Timestamp {
    match crate::net::clock::now() {
        Ok(now) => Timestamp {
            year: now.year,
            month: now.month,
            day: now.day,
            hour: now.hour,
            minute: now.minute,
            second: now.second,
        },
        Err(_) => Timestamp::EPOCH,
    }
}

/// Makes `volume`, whose sectors are `in_use`, the root file system. Returns
/// `false`, and leaves things as they are, if there already is one.
pub fn set_root(volume: Box<RootVolume>, in_use: InUse) -> bool {
    let mut root = ROOT.lock();
    if root.is_some() {
        return false;
    }
    // What a check at the start has put right goes to the medium like any
    // change, and the volume is clean from then on.
    let mut upkeep = Upkeep::new();
    let health = volume.health();
    if health.marked || health.unsynced {
        upkeep.changed(time::uptime_ms());
    }
    *root = Some(Root {
        volume,
        _in_use: in_use,
        upkeep,
        room: Room::new(),
        syncs: 0,
        settles: 0,
        // Whoever has opened the volume has said so.
        told_of_damage: health.read_only.is_some(),
    });
    true
}

/// The file system service is in the middle of a call that does not end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StillInUse;

/// Takes the root volume out of service, for unmounting at shutdown.
/// Afterwards every call fails with [`FsError::NotMounted`]. Its sectors stay
/// in use until what comes with it is dropped.
///
/// A call that is under way is waited for, but not for longer than
/// `timeout_ms` milliseconds.
pub fn take_root(timeout_ms: u64) -> Result<Option<Root>, StillInUse> {
    let root = ROOT.lock_timeout(timeout_ms).ok_or(StillInUse)?.take();
    GENERATION.fetch_add(1, Ordering::Relaxed);
    Ok(root)
}

/// Whether there is a root volume.
pub fn is_mounted() -> bool {
    ROOT.lock().is_some()
}

/// Which file system the root volume has.
pub fn kind() -> Option<VolumeKind> {
    ROOT.lock().as_ref().map(|root| root.volume.kind())
}

/// A number that changes whenever the contents of the volume may have
/// changed. Lets a view of a folder notice that it is out of date.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// Why nothing can be changed on the root volume, if that is so.
pub fn only_to_read() -> Option<&'static str> {
    ROOT.lock().as_ref()?.volume.health().read_only
}

impl Root {
    /// Whether damage was found on the volume that nobody was told of yet.
    fn has_bad_news(&self) -> bool {
        !self.told_of_damage && self.volume.health().read_only.is_some()
    }
}

fn read_only<R>(f: impl FnOnce(&mut RootVolume) -> Result<R, FsError>) -> Result<R, FsError> {
    let (result, wake) = {
        let mut root = ROOT.lock();
        let root = root.as_mut().ok_or(FsError::NotMounted)?;
        (f(&mut *root.volume), root.has_bad_news())
    };
    if wake {
        task::wake_soon(TaskId::KERNEL);
    }
    result
}

fn modifying<R>(f: impl FnOnce(&mut RootVolume) -> Result<R, FsError>) -> Result<R, FsError> {
    // A failed operation counts too, here and below: it may have been carried
    // out in part.
    let mut wake = false;
    let result = match ROOT.lock().as_mut() {
        Some(root) => {
            let was_marked = root.volume.health().marked;
            let result = f(&mut *root.volume);
            let health = root.volume.health();
            wake = root.has_bad_news();
            // One that failed may have got no further than the mark, which
            // is on the medium at once and has to go again.
            if health.unsynced || health.marked != was_marked {
                let now = time::uptime_ms();
                wake |= root.upkeep.changed(now);
                // Between changes that follow one another closely `tick` may
                // never find the volume free. The one that has waited for
                // too long is synced along with this one then.
                if root.upkeep.due(now) == Due::Sync {
                    root.syncs += u32::from(write_out(root, false).is_ok());
                }
            }
            result
        }
        None => Err(FsError::NotMounted),
    };
    GENERATION.fetch_add(1, Ordering::Relaxed);
    if wake {
        task::wake_soon(TaskId::KERNEL);
    }
    result
}

/// Lets `f` change something on the volume that is no news for those who look
/// at its folders: [`generation`] stays as it is, or every File Explorer would
/// read its folder again. For the log on the disk, which nobody asks for.
///
/// The change is on the medium afterwards, and the volume as clean as it was
/// before. FAT32 has a mark for that, which is taken away again if it was not
/// there; else there are other changes, which are looked after as if this one
/// had not come. DuffFS has none: what is synced is safe in its journal, and
/// stays there until there is another reason to empty that. To empty it each
/// time would take four more writes for every line of the log.
///
/// `None` if the volume is in use for longer than `timeout_ms` milliseconds.
pub fn quietly(
    timeout_ms: u64,
    f: impl FnOnce(&mut RootVolume) -> Result<(), FsError>,
) -> Option<Result<(), FsError>> {
    let mut root = ROOT.lock_timeout(timeout_ms)?;
    let Some(root) = root.as_mut() else {
        return Some(Err(FsError::NotMounted));
    };
    let was_marked = root.volume.health().marked;
    let result = f(&mut *root.volume);
    let health = root.volume.health();
    if !health.unsynced && health.marked == was_marked {
        return Some(result);
    }
    // After a failure the disk is given the time that [`tick`] gives it.
    let settle = root.volume.kind() == VolumeKind::Fat32 && !was_marked;
    let result = result.and_then(|()| write_out(root, settle));
    if result.is_err() {
        // What it has left behind is a change like any other. Nobody else may
        // have made one: a volume can also have the mark because it has to be
        // checked, and then nothing is to come for it.
        root.upkeep.changed(time::uptime_ms());
    }
    Some(result)
}

/// Syncs the volume, with `settle` also marks it as clean, and keeps the
/// books about it. The first failure in a row is logged, and that there are
/// no more of them.
fn write_out(root: &mut Root, settle: bool) -> Result<(), FsError> {
    let result = if settle { root.volume.settle() } else { root.volume.sync() };
    match result {
        Ok(()) => {
            let had_failed = if settle { root.upkeep.settled() } else { root.upkeep.synced() };
            if had_failed {
                log_info!("Root file system — its disk has all changes now");
            }
        }
        // That the disk was removed, and what it means, the log says already.
        Err(FsError::Disk(BlockError::Removed)) => root.upkeep.abandoned(),
        Err(error) => {
            if root.upkeep.failed(time::uptime_ms()) {
                log_warn!(
                    "Root file system — {error}: the last changes may not be on its disk for good; trying again every {} s",
                    upkeep::RETRY_AFTER_MS / 1000
                );
            }
        }
    }
    result
}

/// Puts every change made so far on the medium, where a power cut does not
/// take it away again.
pub fn sync() -> Result<(), FsError> {
    write_out(ROOT.lock().as_mut().ok_or(FsError::NotMounted)?, false)
}

/// Looks after the root volume: does what is due for it, and returns how many
/// milliseconds there are until something may be due again, if there is
/// anything to come.
///
/// The task `kernel` calls this, which has other things to do: a volume that
/// is in use is not waited for. Whoever changes something while nothing was
/// to come wakes that task.
pub fn tick() -> Option<u64> {
    if let Some(damage) = take_bad_news() {
        tell_of_damage(damage);
    }
    let mut nearly_full = None;
    {
        let Some(mut root) = ROOT.try_lock() else {
            return Some(BUSY_MS);
        };
        let root = root.as_mut()?;
        let settle = match root.upkeep.due(time::uptime_ms()) {
            Due::Nothing => return None,
            Due::In(wait) => return Some(wait),
            Due::Sync => false,
            Due::Settle => true,
        };
        if write_out(root, settle).is_ok() {
            root.syncs += 1;
            if settle && !root.volume.health().marked {
                root.settles += 1;
                test_line!("fs", "/ is marked as clean");
            }
            if let Ok(info) = root.volume.info()
                && root.room.is_news(info.free_bytes, info.total_bytes)
            {
                nearly_full = Some(info.free_bytes);
            }
        }
    }
    if let Some(free_bytes) = nearly_full {
        tell_that_it_is_full(free_bytes);
    }
    // The disk may have taken its time, and whoever woke the task meanwhile
    // for one of its other things was heard by the driver, if by anybody. So
    // the task looks at everything once more before it waits.
    Some(0)
}

/// What was found to be damaged on the root volume, once. Nothing if the volume is
/// in use: [`tick`] comes back then.
fn take_bad_news() -> Option<&'static str> {
    let mut root = ROOT.try_lock()?;
    let root = root.as_mut().filter(|root| root.has_bad_news())?;
    root.told_of_damage = true;
    root.volume.health().read_only
}

/// Tells the user why nothing can be saved any more. The next start repairs the
/// volume, for it says of itself now that it is damaged.
fn tell_of_damage(damage: &str) {
    log_warn!("Root file system — it is damaged ({damage}): nothing can be changed on it until the next start, which repairs it");
    desktop::notify_as(Kind::Problem, Notification {
        title: tr("The disk is damaged"),
        text: tr("Nothing can be saved until DuffOS has repaired it. Restart the computer."),
    });
}

/// Tells the user that there is little room left on the root volume.
fn tell_that_it_is_full(free_bytes: u64) {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    let free = match free_bytes {
        0 => None,
        bytes if bytes < MB => Some(tf!("{count} KB are free.", count = bytes.div_ceil(KB))),
        bytes => Some(tf!("{count} MB are free.", count = locale().decimal(bytes * 10 / MB))),
    };
    let advice = tr("Emptying the Recycle Bin makes room.");
    match free {
        Some(free) => desktop::notify_as(Kind::Warning, Notification {
            title: tr("The disk is nearly full"),
            text: &format!("{free} {advice}"),
        }),
        None => desktop::notify_as(Kind::Warning, Notification {
            title: tr("The disk is full"),
            text: advice,
        }),
    }
}

/// Lists a folder.
pub fn list(path: &str) -> Result<Vec<Metadata>, FsError> {
    read_only(|root| root.list(path))
}

/// Describes one file or folder.
pub fn metadata(path: &str) -> Result<Metadata, FsError> {
    read_only(|root| root.metadata(path))
}

/// Says how large the volume is and how much of it is free.
pub fn info() -> Result<VolumeInfo, FsError> {
    read_only(|root| root.info())
}

/// Reads from a file starting at `offset`; returns the number of bytes read.
pub fn read_at(path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
    read_only(|root| root.read_at(path, offset, buffer))
}

/// Reads the first `size` bytes of a file, or all of it if it has less. For
/// files that the kernel can do without: where there is no memory for one,
/// that is an error and nothing worse.
pub fn read_first(path: &str, size: usize) -> Result<Vec<u8>, FsError> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size).map_err(|_| FsError::NoMemory)?;
    bytes.resize(size, 0);
    let mut length = 0;
    while length < bytes.len() {
        match read_at(path, length as u64, &mut bytes[length..])? {
            0 => break,
            count => length += count,
        }
    }
    bytes.truncate(length);
    Ok(bytes)
}

/// Writes `data` to a file, creating it if necessary.
pub fn write(path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
    modifying(|root| root.write(path, data, mode))
}

/// Creates an empty folder.
pub fn create_dir(path: &str) -> Result<(), FsError> {
    modifying(|root| root.create_dir(path))
}

/// Removes a file or an empty folder.
pub fn remove(path: &str) -> Result<(), FsError> {
    modifying(|root| root.remove(path))
}

/// Gives a file or a folder another name, another folder, or both.
pub fn rename(from: &str, to: &str) -> Result<(), FsError> {
    modifying(|root| root.rename(from, to))
}

/// Puts a file in the place of another one, if there is one at `to`.
pub fn replace(from: &str, to: &str) -> Result<(), FsError> {
    modifying(|root| root.replace(from, to))
}
