//! The file system service.
//!
//! Holds the mounted root volume and is the only way the rest of the kernel
//! and the programs reach files. Every call takes an absolute path; see
//! [`duffos_fs::FileSystem`] for the semantics. The files of the other volumes
//! ([`crate::volumes`]) are below `/Volumes/<name>`, and which volume is meant
//! is found out here, once for every call. Everything else here means the same
//! for all of them.
//!
//! Calls to one volume are serialized by a lock that leaves interrupts enabled,
//! so a slow disk does not stop the clock, nor what is on another disk.
//!
//! A change is with the disk when the call for it returns, and may still be
//! in the disk's cache. [`sync`] is for whoever needs it on the medium. For
//! all others the task `kernel` calls [`tick`], which syncs the volume soon
//! after a change and marks it as clean once nothing was changed for a while
//! ([`duffos_fs::upkeep`] says when). Where the changes do not end, one of
//! them does the syncing now and then ([`Mounted`]).
//!
//! Which file system the volume has only its opening knows
//! ([`open`]), and [`quietly`], for which it makes a difference.

mod mounted;
pub mod open;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_desk::notices::Kind;
use duffos_fs::name::names_equal;
use duffos_fs::upkeep::Upkeep;
use duffos_fs::{FileSystem, FsError, Health, Metadata, Timestamp, VolumeInfo, VolumeKind, WriteMode, path, words};
use duffos_lang::{locale, tf, tr};

pub use mounted::{Done, Mounted};

use crate::drivers::disk::InUse;
use crate::gui::desktop::{self, Notification};
use crate::klog::log_warn;
use crate::room;
use crate::volumes::{self, At, PULLED_OUT};
use crate::sync::Mutex;
use crate::task::{self, TaskId};

/// A volume, whichever file system it has.
pub type AnyVolume = dyn FileSystem + Send;

/// How long [`tick`] stays away from a volume that is in use at the moment,
/// in milliseconds.
pub const BUSY_MS: u64 = 250;

static ROOT: Mutex<Option<Mounted>> = Mutex::new("root-volume", None);
/// Counts the calls that may have changed something on a volume, and the volumes that
/// came and went.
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
pub fn set_root(volume: Box<AnyVolume>, in_use: InUse) -> bool {
    let mut root = ROOT.lock();
    if root.is_some() {
        return false;
    }
    *root = Some(Mounted::new(volume, in_use, path::ROOT, Upkeep::new()));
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
pub fn take_root(timeout_ms: u64) -> Result<Option<Mounted>, StillInUse> {
    let root = ROOT.lock_timeout(timeout_ms).ok_or(StillInUse)?.take();
    note_change();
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

/// A number that changes whenever the contents of a volume may have
/// changed. Lets a view of a folder notice that it is out of date.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// Something may be different now from what it was for whoever has looked at a folder.
pub fn note_change() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// Which file system the root volume has, and how it is doing.
pub fn kind_and_health() -> Result<(VolumeKind, Health), FsError> {
    read_only(path::ROOT, |root, _| Ok((root.kind(), root.health())))
}

/// Why nothing can be changed on the root volume, if that is so.
pub fn only_to_read() -> Option<&'static str> {
    ROOT.lock().as_ref()?.volume.health().read_only
}

/// Wakes the task that looks after the root volume, if `wake` says so.
fn wake_if(wake: bool) {
    if wake {
        task::wake_soon(TaskId::KERNEL);
    }
}

/// Lets `f` read something on the volume that `path` leads to. It gets the path as that
/// volume knows it. What is asked for of the folder that the other volumes are in is for
/// the caller to answer, who gets an error for it.
fn read_only<R>(path: &str, f: impl FnOnce(&mut AnyVolume, &str) -> Result<R, FsError>) -> Result<R, FsError> {
    match volumes::find(path) {
        At::Root | At::Reserved => {
            let (result, wake) = ROOT.lock().as_mut().ok_or(FsError::NotMounted)?.read(|root| f(root, path));
            wake_if(wake);
            result
        }
        At::Volume(volume, inside) => volume.read(|volume| f(volume, &inside)),
        At::Folder => Err(FsError::IsAFolder),
        At::Nothing => Err(FsError::NotFound),
        At::PulledOut => Err(PULLED_OUT),
    }
}

/// Lets `f` change something on the volume that `path` has led to, which is `at`.
fn modifying(
    at: At,
    path: &str,
    f: impl FnOnce(&mut AnyVolume, &str) -> Result<(), FsError>,
) -> Result<(), FsError> {
    let result = match at {
        At::Root | At::Reserved => {
            let (result, wake) = match ROOT.lock().as_mut() {
                Some(root) => root.change(|root| f(root, path)),
                None => (Err(FsError::NotMounted), false),
            };
            wake_if(wake);
            result
        }
        At::Volume(volume, inside) => volume.change(|volume| f(volume, &inside)),
        At::Folder => Err(IN_THE_FOLDER_OF_VOLUMES),
        At::Nothing => Err(FsError::NotFound),
        At::PulledOut => Err(PULLED_OUT),
    };
    // A failed operation counts too, here and below: it may have been carried
    // out in part.
    note_change();
    result
}

/// What a change right in the folder of the other volumes is refused with.
const IN_THE_FOLDER_OF_VOLUMES: FsError = FsError::NotAllowed(words::FOLDER_OF_VOLUMES);

/// Lets `f` change something on the root volume that is no news for those who look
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
    f: impl FnOnce(&mut AnyVolume) -> Result<(), FsError>,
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
    let result = result.and_then(|()| root.write_out(settle));
    if result.is_err() {
        // What it has left behind is a change like any other. Nobody else may
        // have made one: a volume can also have the mark because it has to be
        // checked, and then nothing is to come for it.
        root.was_changed();
    }
    Some(result)
}

/// Puts every change made so far on the volume that `path` is on, whether something is
/// there or not, on the medium, where a power cut does not take it away again.
pub fn sync(path: &str) -> Result<(), FsError> {
    match volumes::find(path) {
        At::Root | At::Reserved => ROOT.lock().as_mut().ok_or(FsError::NotMounted)?.write_out(false),
        At::Volume(volume, _) => volume.sync(),
        At::Folder | At::Nothing => Err(FsError::NotFound),
        At::PulledOut => Err(PULLED_OUT),
    }
}

/// Looks after the root volume: does what is due for it, and returns how many
/// milliseconds there are until something may be due again, if there is
/// anything to come.
///
/// The task `kernel` calls this, which has other things to do: a volume that
/// is in use is not waited for. Whoever changes something while nothing was
/// to come wakes that task. The other volumes have a task of their own
/// ([`crate::volumes`]), so that none of their disks can hold this one up.
pub fn tick() -> Option<u64> {
    // Nothing if the volume is in use: this is asked again then.
    let news = ROOT.try_lock().and_then(|mut root| root.as_mut()?.take_bad_news());
    if let Some(damage) = news {
        tell_of_damage(damage);
    }
    let nearly_full = {
        let Some(mut root) = ROOT.try_lock() else {
            return Some(BUSY_MS);
        };
        let root = root.as_mut()?;
        match root.look_after() {
            Done::Nothing(wait) => return wait,
            Done::Written { .. } => root.is_nearly_full(),
            Done::Failed => None,
        }
    };
    if let Some(free_bytes) = nearly_full {
        tell_that_it_is_full(free_bytes);
    }
    // The disk may have taken its time, and whoever woke the task meanwhile
    // for one of its other things was heard by the driver, if by anybody. So
    // the task looks at everything once more before it waits.
    Some(0)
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

/// Lists a folder. While there are other volumes than the root, the folder they are in
/// is at its top.
pub fn list(path: &str) -> Result<Vec<Metadata>, FsError> {
    if let At::Folder = volumes::find(path) {
        return Ok(volumes::names().into_iter().map(folder).collect());
    }
    let mut entries = read_only(path, |volume, path| volume.list(path))?;
    if path::components(path).next().is_none() && volumes::are_open() {
        entries.retain(|entry| !names_equal(&entry.name, volumes::FOLDER));
        entries.push(folder(volumes::FOLDER.into()));
    }
    Ok(entries)
}

/// What a listing says about a folder that is on no volume.
fn folder(name: String) -> Metadata {
    Metadata { name, is_dir: true, size: 0, modified: None }
}

/// Describes one file or folder.
pub fn metadata(path: &str) -> Result<Metadata, FsError> {
    match volumes::find(path) {
        At::Folder => return Ok(folder(volumes::FOLDER.into())),
        // The volume itself has no name for the folder at its top.
        At::Volume(volume, inside) if inside == path::ROOT => return Ok(folder(volume.name().into())),
        _ => {}
    }
    read_only(path, |volume, path| volume.metadata(path))
}

/// Says how large the root volume is and how much of it is free.
pub fn info() -> Result<VolumeInfo, FsError> {
    read_only(path::ROOT, |root, _| root.info())
}

/// Reads from a file starting at `offset`; returns the number of bytes read.
pub fn read_at(path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
    read_only(path, |volume, path| volume.read_at(path, offset, buffer))
}

/// Reads the first `size` bytes of a file, or all of it if it has less. For
/// files that the kernel can do without: where there is no memory for one,
/// that is an error and nothing worse.
pub fn read_first(path: &str, size: usize) -> Result<Vec<u8>, FsError> {
    let mut bytes = room::zeros(size)?;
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

/// Where something is to be made. That is nowhere below the folder that the other
/// volumes are in but on one of them, also while there is none: what goes there is meant
/// for a volume, and would be on the wrong one, and out of sight as soon as the right one
/// is opened.
fn place_for_new(path: &str) -> Result<At, FsError> {
    match volumes::find(path) {
        At::Reserved => Err(IN_THE_FOLDER_OF_VOLUMES),
        // Right in the folder. What is further down would be on a volume that is not there.
        At::Nothing if path::components(path).count() == 2 => Err(IN_THE_FOLDER_OF_VOLUMES),
        at => Ok(at),
    }
}

/// Writes `data` to a file, creating it if necessary.
pub fn write(path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
    modifying(place_for_new(path)?, path, |volume, path| volume.write(path, data, mode))
}

/// Creates an empty folder.
pub fn create_dir(path: &str) -> Result<(), FsError> {
    let at = place_for_new(path)?;
    if matches!(&at, At::Folder) || matches!(&at, At::Volume(_, inside) if inside == path::ROOT) {
        return Err(FsError::AlreadyExists);
    }
    modifying(at, path, |volume, path| volume.create_dir(path))
}

/// Removes a file or an empty folder.
pub fn remove(path: &str) -> Result<(), FsError> {
    modifying(not_a_volume(volumes::find(path))?, path, |volume, path| volume.remove(path))
}

/// Gives a file or a folder another name, another folder, or both.
pub fn rename(from: &str, to: &str) -> Result<(), FsError> {
    from_one_to_another(from, to, |volume, from, to| volume.rename(from, to))
}

/// Puts a file in the place of another one, if there is one at `to`.
pub fn replace(from: &str, to: &str) -> Result<(), FsError> {
    from_one_to_another(from, to, |volume, from, to| volume.replace(from, to))
}

/// Refuses to do something to a volume as if it was a folder.
fn not_a_volume(at: At) -> Result<At, FsError> {
    match at {
        At::Volume(_, inside) if inside == path::ROOT => Err(IN_THE_FOLDER_OF_VOLUMES),
        at => Ok(at),
    }
}

/// Lets `f` do something with two paths, which have to be on one volume.
fn from_one_to_another(
    from: &str,
    to: &str,
    f: impl FnOnce(&mut AnyVolume, &str, &str) -> Result<(), FsError>,
) -> Result<(), FsError> {
    let (at, target) = (not_a_volume(volumes::find(from))?, not_a_volume(place_for_new(to)?)?);
    let to = match (&at, &target) {
        (At::Root | At::Reserved, At::Root) => to,
        (At::Volume(one, _), At::Volume(other, inside)) if one.id() == other.id() => inside,
        (At::Folder, _) | (_, At::Folder) => return Err(IN_THE_FOLDER_OF_VOLUMES),
        (At::Nothing, _) | (_, At::Nothing) => return Err(FsError::NotFound),
        (At::PulledOut, _) | (_, At::PulledOut) => return Err(PULLED_OUT),
        _ => return Err(FsError::OtherVolume),
    };
    modifying(at, from, |volume, from| f(volume, from, to))
}
