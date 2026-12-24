//! The volumes other than the one the system runs from.
//!
//! That one is `/`, belongs to [`crate::fs`], and is opened by the start. Every other
//! volume that is open has its files at `/Volumes/<name>`. The folder `/Volumes` is on no
//! disk: it is there while there is something in it, so that a computer with one volume
//! has none.
//!
//! # What is opened, and when
//!
//! Nothing, until a program asks for it ([`open`]). A disk that nobody has asked for is
//! not even read, but for what the start does to find the root: it may be slow, damaged or
//! that of another system, and the computer was not switched on for it. The first question
//! which volumes there are ([`list`]) looks at all disks, once. A disk that a program
//! has written to by itself is looked at again ([`disk_has_changed`]).
//!
//! A disk may come from anywhere. What its tables and volumes say is checked where it is
//! read ([`duffos_fs::parts`], and both file systems).
//!
//! What the computer starts from, and what other systems keep for themselves, is listed and
//! never opened. Nor is what somebody else has: the sectors of a volume that is open belong
//! to it, as those of a program do that it has claimed ([`crate::user`]), and nobody gets
//! the ones that another one has.
//!
//! # Who waits for whom
//!
//! The table is let go of before a disk is asked for anything, and every volume has a lock
//! of its own. So whoever uses one volume waits for its disk, and nobody else does. The
//! volumes are looked after by the task `disks`, not by the one that looks after the root.
//! At the shutdown each is closed by a task of its own, and all of them together are
//! waited for no longer than a disk may take for one answer ([`stop`]).
//!
//! While a volume is checked ([`check`]) nobody waits for it: a call that names one of its
//! files fails.
//!
//! # When the power goes, or after a panic
//!
//! A panic leaves these volumes as they are. Its report goes to the root and nowhere else.
//! What such a volume needs then it gets the next time it is opened: FAT32 a check, DuffFS
//! what is left in its journal.

mod check;
mod volume;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::mem;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use duffos_fs::block::{BlockDevice, BlockError};
use duffos_fs::name::names_equal;
use duffos_fs::parts::{self, Part};
use duffos_fs::path::{self, SEPARATOR};
use duffos_fs::probe::Content;
use duffos_fs::{FsError, words};

pub use check::{check, report};
pub use duffos_fs::path::VOLUMES as FOLDER;
pub use volume::{Info, Volume};

use crate::boot::origin;
use crate::drivers::disk::{self, DiskRef};
use crate::fs;
use crate::klog::{log_fail, log_ok, log_warn};
use crate::sync::Mutex;
use crate::task::{self, TaskId};
use crate::user::files;
use crate::{esp, time};

/// How long the shutdown waits for all volumes together. That is as long as a disk may take
/// to write out its cache, which is the longest that is waited for any answer of one.
const CLOSE_TIMEOUT_MS: u64 = 30_000;

/// What there is on the disks.
struct Table {
    /// By disk, and on each by place.
    volumes: Vec<Arc<Volume>>,
    /// The disks that were looked at.
    looked_at: Vec<usize>,
    /// The system is being shut down.
    is_over: bool,
}

static TABLE: Mutex<Table> = Mutex::new("volume-table", Table { volumes: Vec::new(), looked_at: Vec::new(), is_over: false });
/// Whoever looks at the disks has this. Others who want to know what is there wait for it.
static LOOKING: Mutex<()> = Mutex::new("volume-look", ());
/// The number of the next volume. None is given out twice.
static NEXT_ID: AtomicU32 = AtomicU32::new(1);
/// How many volumes are open. For the many calls that have nothing to do with any.
static OPEN: AtomicU32 = AtomicU32::new(0);
/// The task that looks after the volumes. It begins with the first that is opened.
static TASK: Mutex<Option<TaskId>> = Mutex::new("volume-task", None);
/// What it does besides, for somebody who must not wait for a disk ([`run_aside`]).
static ERRANDS: Mutex<Vec<Errand>> = Mutex::new("volume-errands", Vec::new());
/// How often it has synced one, and marked it as clean as well.
static SYNCS: AtomicU64 = AtomicU64::new(0);
static SETTLES: AtomicU64 = AtomicU64::new(0);

type Errand = Box<dyn FnOnce() + Send>;

/// Where a path leads.
pub enum At {
    /// To the root volume.
    Root,
    /// There as well, but only to something that is there already: the name is that of the
    /// folder of the volumes, and none is open.
    Reserved,
    /// To the folder of the volumes itself.
    Folder,
    /// To this volume, which knows it by this path.
    Volume(Arc<Volume>, String),
    /// To a volume that is not there.
    Nothing,
}

/// Finds the volume that a normalized path leads to. Asks no disk.
pub fn find(path: &str) -> At {
    let mut components = path::components(path);
    if !components.next().is_some_and(|first| names_equal(first, FOLDER)) {
        return At::Root;
    }
    if !are_open() {
        return At::Reserved;
    }
    let Some(name) = components.next() else {
        return At::Folder;
    };
    let volume = {
        let table = TABLE.lock();
        table.volumes.iter().find(|volume| volume.is_open() && names_equal(&volume.name, name)).cloned()
    };
    let Some(volume) = volume else {
        return At::Nothing;
    };
    let mut inside = String::new();
    for component in components {
        inside.push(SEPARATOR);
        inside.push_str(component);
    }
    At::Volume(volume, if inside.is_empty() { path::ROOT.into() } else { inside })
}

/// Whether any volume but the root is open.
pub fn are_open() -> bool {
    OPEN.load(Ordering::Acquire) != 0
}

/// The names of the volumes that are open.
pub fn names() -> Vec<String> {
    TABLE.lock().volumes.iter().filter(|volume| volume.is_open()).map(|volume| volume.name.clone()).collect()
}

/// The volumes there are, without the root. Looks at the disks that nobody has looked at yet.
pub fn list() -> Vec<Info> {
    // Whoever calls a volume by its name is not to get the root in its place.
    let root = fs::info().map(|info| info.label).unwrap_or_default();
    look(&root);
    let volumes = TABLE.lock().volumes.clone();
    volumes.iter().map(|volume| volume.info()).collect()
}

/// The volume with this number, if it is still what is on its disk.
fn by_id(id: u32) -> Result<Arc<Volume>, FsError> {
    let table = TABLE.lock();
    let volume = table.volumes.iter().find(|volume| volume.id == id).ok_or(FsError::NotFound)?;
    if !volume.is_held() && !table.looked_at.contains(&volume.disk.number()) {
        return Err(FsError::NotFound);
    }
    Ok(volume.clone())
}

/// Forgets what is known about the disk with this number, or about all of them, but for the
/// volumes that are open: a program has divided it anew, or put a volume on it.
pub fn disk_has_changed(number: Option<usize>) {
    TABLE.lock().looked_at.retain(|known| number.is_some_and(|number| number != *known));
    fs::note_change();
}

/// Whether any volume is being checked.
fn is_any_busy() -> bool {
    TABLE.lock().volumes.iter().any(|volume| volume.is_busy())
}

/// Finds out what is on the disks that nobody has looked at yet. `root_label` is what the
/// root is called.
fn look(root_label: &str) {
    let _turn = LOOKING.lock();
    for disk in (0..disk::count()).filter_map(disk::open) {
        let number = disk.number();
        {
            let mut table = TABLE.lock();
            if disk.is_gone() {
                table.volumes.retain(|volume| volume.disk.number() != number || volume.is_held());
                continue;
            }
            if table.is_over || table.looked_at.contains(&number) {
                continue;
            }
        }
        let mut found = parts::find(&mut disk.clone()).unwrap_or_else(|error| {
            // Whoever wants to know what is there will not hear of this disk, and why
            // stands here.
            log_warn!("Disk {number} — nobody can tell which volumes it has: {error}");
            Vec::new()
        });
        let root = origin::root().filter(|root| root.disk == number);
        found.retain(|part| root.is_none_or(|root| root.partition != part.partition));
        // The partition that the system was started from is not for files, whatever type it
        // has in the table.
        if origin::disk() == Some(number)
            && let Some(place) = esp::place()
            && let Some(part) = found.iter_mut().find(|part| part.partition == place.partition)
        {
            part.is_system = true;
        }
        add(&disk, found, root_label);
    }
}

/// Puts what was found on a disk into the table, in the place of what was known before.
fn add(disk: &DiskRef, found: Vec<Part>, root_label: &str) {
    let number = disk.number();
    let mut table = TABLE.lock();
    table.volumes.retain(|volume| volume.disk.number() != number || volume.is_held());
    for part in found {
        if table.volumes.iter().any(|volume| volume.disk.number() == number && volume.part.first == part.first) {
            continue;
        }
        let is_taken = |name: &str| {
            names_equal(root_label, name) || table.volumes.iter().any(|volume| names_equal(&volume.name, name))
        };
        let name = parts::name_of(&part.label, number, part.partition, is_taken);
        table.volumes.push(Arc::new(Volume::new(disk.clone(), part, name)));
    }
    table.volumes.sort_by_key(|volume| (volume.disk.number(), volume.part.first));
    table.looked_at.push(number);
}

/// Opens a volume. It is no error if it is open already.
///
/// If it was not unmounted, it is put in order first, which can take a while. Damage is not
/// repaired without being asked for: DuffFS can be read then and not changed, and FAT32 has
/// no repair.
pub fn open(id: u32) -> Result<(), FsError> {
    let volume = by_id(id)?;
    if volume.part.is_system {
        return Err(FsError::NotAllowed(words::NOT_FOR_FILES));
    }
    if !matches!(volume.part.content, Content::Fat32 | Content::Duff) {
        return Err(FsError::Unsupported(words::FORMAT_NOT_READ));
    }
    {
        // Whoever asks for the same volume meanwhile waits here, and finds it open. One that
        // is being checked is open too, and nobody has to wait for the end of that.
        let mut mounted = match volume.take() {
            Err(FsError::InUse) if volume.is_open() => return Ok(()),
            taken => taken?,
        };
        if mounted.is_some() {
            return Ok(());
        }
        {
            let table = TABLE.lock();
            if table.is_over || !table.volumes.iter().any(|known| Arc::ptr_eq(known, &volume)) {
                return Err(FsError::NotFound);
            }
            volume.is_held.store(true, Ordering::Release);
        }
        match volume.mount() {
            Ok(opened) => *mounted = Some(opened),
            Err(error) => {
                volume.leave(false);
                log_warn!("{} was not opened: {error}", volume.path());
                return Err(error);
            }
        }
        let is_over = {
            let table = TABLE.lock();
            volume.is_open.store(true, Ordering::Release);
            OPEN.fetch_add(1, Ordering::Release);
            table.is_over
        };
        if is_over {
            // The shutdown has begun meanwhile, and does not know of it.
            let _ = volume.close(&mut mounted, true);
            return Err(FsError::NotFound);
        }
    }
    fs::note_change();
    start_task();
    Ok(())
}

/// Closes a volume: everything is written out, and it is marked as clean. If it is on a disk
/// that is meant to be taken out, and nobody has anything on that disk any more, the disk is
/// stopped as well, and can be taken out.
pub fn eject(id: u32) -> Result<(), FsError> {
    let volume = by_id(id)?;
    if files::open_on(id).is_some() {
        return Err(FsError::InUse);
    }
    volume.close(&mut *volume.take()?, false)?;
    // What a check has found says nothing about the volume when it is opened the next time.
    *volume.report.lock() = None;
    fs::note_change();
    if volume.disk.can_be_taken_out() {
        stop_disk(&volume.disk)?;
    }
    Ok(())
}

/// Stops a disk that nobody uses, so that it can be taken out. If somebody does, nothing
/// happens.
fn stop_disk(disk: &DiskRef) -> Result<(), FsError> {
    let number = disk.number();
    if disk.is_gone() {
        return Ok(());
    }
    // Nobody can begin to use it as long as this is kept.
    let Some(_whole) = disk.set_in_use(0, disk.sector_count()) else {
        return Ok(());
    };
    match disk::take_out(number, CLOSE_TIMEOUT_MS) {
        Ok(done) => log_ok!("Disk {number} can be taken out ({done})"),
        Err(error) => {
            log_warn!("Disk {number} — it was not stopped before it is taken out: {error}");
            return Err(FsError::Disk(BlockError::DeviceError));
        }
    }
    TABLE.lock().volumes.retain(|volume| volume.disk.number() != number);
    Ok(())
}

/// Begins the task that looks after the volumes, or tells it that there is another one.
fn start_task() {
    let mut task = TASK.lock();
    if let Some(task) = *task {
        return task::wake_soon(task);
    }
    match task::spawn("disks", look_after) {
        Ok(id) => *task = Some(id),
        // The volumes are used all the same. Whoever changes much writes it out along with
        // that, and closing one writes out the rest.
        Err(error) => log_warn!("Background sync of other volumes than / — {error}"),
    }
}

fn wake_task() {
    if let Some(task) = *TASK.lock() {
        task::wake_soon(task);
    }
}

/// Has the task `disks` do something that may have to wait for the disk of a volume, for a
/// task that has more to do than that. If the shutdown comes first, nobody does it.
pub fn run_aside(work: impl FnOnce() + Send + 'static) {
    let task = *TASK.lock();
    match task {
        Some(task) => {
            ERRANDS.lock().push(Box::new(work));
            task::wake_soon(task);
        }
        // Without that task no volume is open, unless there was no room for one more task.
        None => work(),
    }
}

/// The task `disks`.
fn look_after() {
    loop {
        let volumes = {
            let table = TABLE.lock();
            if table.is_over {
                return;
            }
            table.volumes.clone()
        };
        // Nobody else is kept from asking for something meanwhile.
        let errands = mem::take(&mut *ERRANDS.lock());
        errands.into_iter().for_each(|work| work());
        match volumes.iter().filter_map(|volume| volume.tick()).min() {
            Some(milliseconds) => task::wait_timeout(milliseconds),
            None => task::wait(),
        }
    }
}

/// Closes all volumes, for the shutdown. `/` is still there after that.
///
/// Every volume is closed by a task of its own, so that a disk that does not answer holds
/// up neither the others nor, for longer than one answer may take, the shutdown. What is
/// left then stays as it is, and is put in order when it is opened again.
pub fn stop() {
    let held: Vec<_> = {
        let mut table = TABLE.lock();
        table.is_over = true;
        table.volumes.iter().filter(|volume| volume.is_held()).cloned().collect()
    };
    wake_task();
    let end = time::uptime_ms() + CLOSE_TIMEOUT_MS;
    let left = || end.saturating_sub(time::uptime_ms());
    let mut closing = Vec::new();
    for volume in held {
        if volume.is_busy() {
            log_warn!("Closing {} — it is still being checked; it stays as it is", volume.path());
            continue;
        }
        let own = volume.clone();
        match task::spawn("closing", move || own.close_at_the_end()) {
            Ok(task) => closing.push((volume, task)),
            Err(_) => volume.close_at_the_end(),
        }
    }
    for (volume, task) in closing {
        if !task::join(task, left()) {
            log_fail!("Closing {} — its disk does not answer; what was changed last may not be on it", volume.path());
        }
    }
    let task = TASK.lock().take();
    if let Some(task) = task {
        let (syncs, settles) = (SYNCS.load(Ordering::Relaxed), SETTLES.load(Ordering::Relaxed));
        if task::join(task, left()) {
            log_ok!(
                "Stopped background sync of the other volumes ({syncs} {} since boot, {settles} of them marked one clean)",
                if syncs == 1 { "sync" } else { "syncs" }
            );
        } else {
            log_fail!("Stopping background sync of the other volumes — it still waits for a disk");
        }
    }
}
