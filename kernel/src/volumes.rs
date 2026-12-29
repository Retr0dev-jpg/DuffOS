//! The volumes other than the one the system runs from.
//!
//! That one is `/`, belongs to [`crate::fs`], and is opened by the start. Every other
//! volume that is open has its files at `/Volumes/<name>`. The folder `/Volumes` is on no
//! disk: it is there while there is something in it, so that a computer with one volume
//! has none.
//!
//! # What is opened, and when
//!
//! Of the disks that are there when the system starts nothing, until a program asks for it
//! ([`open`]). A disk that nobody has asked for is not even read, but for what the start does
//! to find the root: it may be slow, damaged or that of another system, and the computer was
//! not switched on for it. The first question which volumes there are ([`list`]) looks at all
//! disks, once. A disk that a program has written to by itself is looked at again
//! ([`disk_has_changed`]).
//!
//! A disk that is plugged in while the system runs is another matter: somebody wants something
//! from it. Its volumes are opened at once ([`disk_came`]), unless the user does not want
//! that, and the user is told. Nothing on them is ever started by itself.
//!
//! # When a disk is pulled out
//!
//! Or when its medium is, or was changed, or if another disk is in its place for whatever other
//! reason: whoever finds that out calls [`disk_lost`]. What is there now is a new disk, and
//! [`disk_came`] is for that one. The two know nothing of each other, even if both are the same
//! card: somebody may have written to it elsewhere meanwhile.
//!
//! Its volumes are gone at that moment ([`disk_went`]): nobody finds them any more, and what
//! is under way on them ends with an error. They are closed by the task `disks`, which also
//! says whether everything was written. For a while a path to such a volume still says that
//! the disk is not connected any more, for the programs that were working there: that it was
//! never there would be wrong.
//!
//! Whoever is in the middle of copying a thousand files there may go on with the next one after
//! each error. All cards of a camera are called the same, and have files with the same names. So a
//! volume that comes does not get the name of another one that is gone while somebody still asks for
//! that one, or did so a moment ago: it is called `CARD 2`, as if both were there. If it is the same
//! one again it has its name back ([`Part::is_same_volume`]).
//!
//! A disk may come from anywhere. What its tables and volumes say is checked where it is
//! read ([`duffos_fs::parts`], and both file systems).
//!
//! An encrypted volume is opened by whoever knows its password, or has its recovery key. The
//! system asks for it, in its own panel, and the program that wants the volume opened never
//! sees it ([`unlock`]). The key is in the memory until the volume is closed, and that is at the
//! latest when the user signs out who has typed it ([`lock_all`]): the next one is to type it
//! himself. A locked screen closes nothing: whoever unlocks it is the same one.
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

pub mod check;
mod parked;
mod unlock;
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
use duffos_fs::{FsError, words};
use duffos_lang::{shown, tf, tr};

pub use check::{check, report};
pub use duffos_fs::path::VOLUMES as FOLDER;
pub use parked::{is_written_to, make_room, open_again};
pub use unlock::unlock;
pub use volume::{Info, Volume, tell_that_it_is_still_open};

use parked::{Parked, Ready};

use crate::boot::origin;
use crate::drivers::disk::{self, DiskRef, StopError};
use crate::fs;
use crate::gui::desktop::{self, Notification, guard};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::room::{self, NoMemory};
use crate::sync::Mutex;
use crate::task::{self, TaskId};
use crate::user::files;
use crate::{esp, settings, time};

/// How long the shutdown waits for all volumes together. That is as long as a disk may take
/// to write out its cache, which is the longest that is waited for any answer of one.
const CLOSE_TIMEOUT_MS: u64 = 30_000;

/// How many of the volumes that were pulled out are remembered.
const REMEMBERED: usize = 8;
/// So long after somebody has asked for something on a volume that is gone he may still be at
/// work, and no other volume gets its name. What he copies next may have to be read first.
const AT_WORK_MS: u64 = 5_000;

/// What there is on the disks.
struct Table {
    /// By disk, and on each by place.
    volumes: Vec<Arc<Volume>>,
    /// The disks that were looked at, by their serial numbers, with why it is not known what
    /// is on one if it did not say so.
    looked_at: Vec<(u64, Result<(), FsError>)>,
    /// The volumes that were open when their disks were pulled out, the last ones, and none
    /// whose name has another one by now.
    pulled_out: Vec<PulledOut>,
    /// The volumes that were closed for a program which writes to their disk by itself.
    parked: Vec<Parked>,
    /// The disks that a program has written to by itself since somebody has begun to look at them last,
    /// by their serial numbers. What is known about them may not be so any more.
    written: Vec<u64>,
    /// How often a user has signed out.
    sign_outs: u64,
    /// The system is being shut down.
    is_over: bool,
}

/// A volume whose disk was pulled out while it was open.
struct PulledOut {
    id: u32,
    name: String,
    part: Part,
    /// When somebody has asked for something there last, before it was pulled out or since.
    asked_ms: Option<u64>,
}

static TABLE: Mutex<Table> = Mutex::new(
    "volume-table",
    Table {
        volumes: Vec::new(),
        looked_at: Vec::new(),
        pulled_out: Vec::new(),
        parked: Vec::new(),
        written: Vec::new(),
        sign_outs: 0,
        is_over: false,
    },
);
/// Whoever looks at the disks has this. Others who want to know what is there wait for it.
static LOOKING: Mutex<()> = Mutex::new("volume-look", ());
/// The number of the next volume. None is given out twice.
static NEXT_ID: AtomicU32 = AtomicU32::new(1);
/// How many volumes are open. For the many calls that have nothing to do with any.
static OPEN: AtomicU32 = AtomicU32::new(0);
/// The tasks that were to close a volume and were not waited for to their end ([`lock_all`]).
/// What a task has is only given back when somebody asks whether it is over.
static CLOSERS: Mutex<Vec<TaskId>> = Mutex::new("volume-closers", Vec::new());
/// The task that looks after the volumes. It begins with the first that is opened.
static TASK: Mutex<Option<TaskId>> = Mutex::new("volume-task", None);
/// What it does besides, for somebody who must not wait for a disk ([`run_aside`]).
static ERRANDS: Mutex<Vec<Errand>> = Mutex::new("volume-errands", Vec::new());
/// How often it has synced one, and marked it as clean as well.
static SYNCS: AtomicU64 = AtomicU64::new(0);
static SETTLES: AtomicU64 = AtomicU64::new(0);

type Errand = Box<dyn FnOnce() + Send>;

/// What a program hears that was at work on a volume whose disk was pulled out.
pub const PULLED_OUT: FsError = FsError::Disk(BlockError::Removed);
/// What comes of a volume that the disk cannot read the beginning of, nor a copy of that.
const UNREADABLE: FsError = FsError::Disk(BlockError::DeviceError);

impl Table {
    /// Whether the volume is still one of those that there are.
    fn has(&self, volume: &Arc<Volume>) -> bool {
        self.volumes.iter().any(|known| Arc::ptr_eq(known, volume))
    }

    /// What came of looking at a disk, if somebody has.
    fn seen(&self, disk: &DiskRef) -> Option<Result<(), FsError>> {
        self.looked_at.iter().find(|(serial, _)| *serial == disk.serial()).map(|(_, result)| *result)
    }

    /// Whether somebody who was at work on a volume that is gone may still ask for it by this
    /// name, and it is not the one in `part`.
    fn is_asked_for(&self, name: &str, part: &Part) -> bool {
        let now = time::uptime_ms();
        let is_at_work = |gone: &PulledOut| gone.asked_ms.is_some_and(|asked| now.saturating_sub(asked) < AT_WORK_MS);
        let mut gone = self.pulled_out.iter().filter(|gone| names_equal(&gone.name, name));
        gone.any(|gone| is_at_work(gone) && !gone.part.is_same_volume(part))
    }

    /// Nobody has looked at the disk from here on.
    fn forget(&mut self, disk: &DiskRef) {
        self.looked_at.retain(|(serial, _)| *serial != disk.serial());
    }

    /// The same, if a program has written to the disk since somebody has looked.
    fn forget_what_is_old(&mut self, disk: &DiskRef) {
        if self.written.contains(&disk.serial()) {
            self.forget(disk);
        }
    }

    /// The disk is gone, and nothing on it comes back.
    fn give_up(&mut self, disk: &DiskRef) {
        self.forget(disk);
        self.parked.retain(|parked| !parked.is_on(disk));
        self.written.retain(|serial| *serial != disk.serial());
    }

    /// Nobody opens this volume again without its password.
    fn forget_key(&mut self, volume: &Volume) {
        self.parked.iter_mut().filter(|parked| parked.is_place_of(volume)).for_each(Parked::forget_key);
    }
}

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
    /// To one whose disk was pulled out.
    PulledOut,
}

impl At {
    /// The number of the volume, which is 0 for the root and wherever there is none.
    pub fn number(&self) -> u32 {
        match self {
            At::Volume(volume, _) => volume.id,
            _ => 0,
        }
    }

    /// The number of the volume that `path` has led to, and where on it that is. The one that
    /// the system runs from is number zero, which no other ever is. The folder that the others
    /// are in is on none; it goes by the name that is kept free for it there.
    pub fn place<'a>(&'a self, path: &'a str) -> Option<(u32, &'a str)> {
        match self {
            Self::Root | Self::Reserved | Self::Folder => Some((0, path)),
            Self::Volume(volume, inside) => Some((volume.id, inside)),
            Self::Nothing | Self::PulledOut => None,
        }
    }
}

/// Where the file is that somebody has open on the volume with this number, which knows it by
/// the path `inside`. As long as he has it open nobody closes the volume, so if it is not there
/// its disk was pulled out, or could not be read any more when it turned out to be write-protected
/// and the volume was opened anew.
pub fn at(id: u32, inside: &str) -> At {
    if id == 0 {
        return At::Root;
    }
    let table = TABLE.lock();
    match table.volumes.iter().find(|volume| volume.id == id && volume.is_open()) {
        Some(volume) => At::Volume(volume.clone(), inside.into()),
        None => At::PulledOut,
    }
}

/// Finds the volume that a normalized path leads to. Asks no disk.
pub fn find(path: &str) -> At {
    let mut components = path::components(path);
    if !components.next().is_some_and(|first| names_equal(first, FOLDER)) {
        return At::Root;
    }
    let nowhere = if are_open() { At::Nothing } else { At::Reserved };
    let Some(name) = components.next() else {
        return if are_open() { At::Folder } else { At::Reserved };
    };
    let volume = {
        let mut table = TABLE.lock();
        if let Some(gone) = table.pulled_out.iter_mut().find(|gone| names_equal(&gone.name, name)) {
            gone.asked_ms = Some(time::uptime_ms());
            return At::PulledOut;
        }
        table.volumes.iter().find(|volume| volume.is_open() && names_equal(&volume.name, name)).cloned()
    };
    let Some(volume) = volume else {
        return nowhere;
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
pub fn names() -> Result<Vec<String>, NoMemory> {
    room::gather(TABLE.lock().volumes.iter().filter(|volume| volume.is_open()).map(|volume| volume.name.clone()))
}

/// The volumes there are, without the root. Looks at the disks that nobody has looked at yet.
pub fn list() -> Result<Vec<Info>, NoMemory> {
    look();
    let volumes = room::gather(TABLE.lock().volumes.iter().cloned())?;
    room::gather(volumes.iter().map(|volume| volume.info()))
}

/// The volume with this number, if it is still what is on its disk.
fn by_id(id: u32) -> Result<Arc<Volume>, FsError> {
    let table = TABLE.lock();
    let Some(volume) = table.volumes.iter().find(|volume| volume.id == id) else {
        let is_pulled_out = table.pulled_out.iter().any(|gone| gone.id == id);
        return Err(if is_pulled_out { PULLED_OUT } else { FsError::NotFound });
    };
    if !volume.is_held() && table.seen(&volume.disk).is_none() {
        return Err(FsError::NotFound);
    }
    Ok(volume.clone())
}

/// Forgets what is known about this disk, or about all of them, but for the volumes that are
/// open: a program has divided it anew, or put a volume on it.
pub fn disk_has_changed(disk: Option<&DiskRef>) {
    {
        let mut table = TABLE.lock();
        match disk {
            Some(disk) => table.forget(disk),
            None => table.looked_at.clear(),
        }
    }
    fs::note_change();
}

/// Whether any volume is being checked.
fn is_any_busy() -> bool {
    TABLE.lock().volumes.iter().any(|volume| volume.is_busy())
}

/// Whether the volume with this number is being checked.
pub fn is_busy(id: u32) -> bool {
    by_id(id).is_ok_and(|volume| volume.is_busy())
}

/// Finds out what is on the disks that nobody has looked at yet.
fn look() {
    let _turn = LOOKING.lock();
    for disk in (0..disk::count()).filter_map(disk::open) {
        // Whoever wants to know what is there does not hear of one that says nothing. Why
        // is in the log.
        let _ = look_at(&disk);
    }
}

/// Finds out what is on a disk, if nobody has yet. Whoever calls this has [`LOOKING`]. Fails
/// if the disk did not say which volumes it has, whoever has asked it.
fn look_at(disk: &DiskRef) -> Result<(), FsError> {
    let number = disk.number();
    {
        let mut table = TABLE.lock();
        if disk.is_gone() || table.is_over {
            return Ok(());
        }
        if let Some(result) = table.seen(disk) {
            return result;
        }
        // What is written from here on this may not see.
        table.written.retain(|serial| *serial != disk.serial());
    }
    let (mut found, result) = match parts::find(&mut disk.clone()) {
        Ok(found) => (found, Ok(())),
        Err(error) => {
            // That one was pulled out meanwhile is there already.
            if !disk.is_gone() {
                log_warn!("Disk {number} — nobody can tell which volumes it has: {error}");
            }
            (Vec::new(), Err(error))
        }
    };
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
    add(disk, found, result);
    result
}

/// Puts what was found on a disk into the table, in the place of what was known before.
fn add(disk: &DiskRef, found: Vec<Part>, result: Result<(), FsError>) {
    let number = disk.number();
    // Whoever calls a volume by its name is not to get the root in its place.
    let root_label = &fs::info().map(|info| info.label).unwrap_or_default();
    let mut table = TABLE.lock();
    // Whoever says that a disk is gone does so before the table is cleared of it.
    if disk.is_gone() {
        return;
    }
    table.volumes.retain(|volume| volume.disk.number() != number || volume.is_held());
    for part in found {
        if table.volumes.iter().any(|volume| volume.disk.number() == number && volume.part.first == part.first) {
            continue;
        }
        let is_taken = |name: &str| {
            names_equal(root_label, name)
                || table.volumes.iter().any(|volume| names_equal(&volume.name, name))
                || table.is_asked_for(name, &part)
        };
        let name = parts::name_of(&part.label, number, part.partition, is_taken);
        table.volumes.push(Arc::new(Volume::new(disk.clone(), part, name)));
    }
    table.volumes.sort_by_key(|volume| (volume.disk.number(), volume.part.first));
    table.looked_at.push((disk.serial(), result));
}

/// The volumes that are on a disk, as far as anybody has looked.
fn on(disk: &DiskRef) -> Vec<Arc<Volume>> {
    TABLE.lock().volumes.iter().filter(|volume| volume.disk.number() == disk.number()).cloned().collect()
}

/// A disk was plugged in while the system runs: finds out what is on it, opens the volumes
/// that are for files, and tells the user. For the task that has set the disk up, which may
/// have to wait for it.
pub fn disk_came(disk: &DiskRef) {
    let seen = {
        let _turn = LOOKING.lock();
        look_at(disk)
    };
    fs::note_change();
    if !settings::get().open_removable_disks {
        log_info!("The user does not want disk {} to be opened by itself", disk.number());
        return;
    }
    let volumes = on(disk);
    let mut is_told = false;
    for volume in volumes.iter().filter(|volume| volume.is_for_files()) {
        let opened = open_volume(volume, None);
        // Nobody wants to hear of a disk that was pulled out meanwhile, or that the
        // shutdown was quicker.
        if disk.is_gone() || TABLE.lock().is_over {
            return;
        }
        match opened {
            Ok(()) => {
                volume.tell_that_it_came();
                // Whoever closes it takes that back, but only what was told by then.
                if !volume.is_open() {
                    desktop::withdraw_about(&volume.path());
                }
            }
            Err(FsError::Locked) => volume.tell_that_it_is_locked(),
            Err(error) => volume.tell_that_it_stays_closed(&error),
        }
        is_told = true;
    }
    if is_told || disk.is_gone() || TABLE.lock().is_over {
        return;
    }
    match seen {
        Ok(()) => tell_that_nothing_can_be_opened(disk, &volumes),
        // There may be something on it all the same.
        Err(error) => desktop::notice(&tf!(
            "{name} cannot be opened: {error}.",
            name = what_it_is(disk),
            error = shown(&error)
        )),
    }
}

/// What the user is told that a disk is called on which no volume with a name was found. Not
/// every one says what it is.
fn what_it_is(disk: &DiskRef) -> String {
    match disk.about().model.trim() {
        "" => parts::name_of("", disk.number(), 0, |_| false),
        model => model.into(),
    }
}

/// Tells the user why nothing comes of a disk that was plugged in.
fn tell_that_nothing_can_be_opened(disk: &DiskRef, volumes: &[Arc<Volume>]) {
    let number = disk.number();
    if let Some(volume) = volumes.iter().find(|volume| volume.part.is_unreadable) {
        log_warn!("Disk {number} — nothing on it can be opened: it cannot read what would say what is on partition {}", volume.part.partition);
        return volume.tell_that_it_stays_closed(&UNREADABLE);
    }
    let foreign = volumes.iter().find(|volume| !volume.part.is_system && volume.part.content.is_foreign());
    let (name, text) = match foreign {
        Some(volume) => {
            let format = volume.part.content;
            log_info!("Disk {number}: nothing on it can be opened ({format})");
            (volume.name.clone(), tf!("Its format is {format}, which DuffOS cannot read.", format = format))
        }
        None => {
            log_info!("Disk {number}: nothing on it can be opened");
            (what_it_is(disk), tr("There is nothing on it that DuffOS can open.").into())
        }
    };
    desktop::notify(Notification {
        title: &tf!("{name} cannot be opened", name = name),
        text: &text,
    });
}

/// A disk is not there any more, or not the one that it was: every request to it fails from
/// now on, and its volumes are gone when this comes back. `how` says in the log what has become of
/// it. Whoever has the driver of the disk calls this, and must not wait for anybody: nor does this.
pub fn disk_lost(disk: &DiskRef, how: &str) {
    // Nothing is lost with one that was stopped before it was pulled out.
    if disk.mark_gone() {
        log_warn!("Disk {} — {how}; what was not written to it yet is lost", disk.number());
    }
    disk_went(disk);
}

/// A disk was said to be gone ([`DiskRef::mark_gone`]). Its volumes are
/// not there any more when this comes back. For the task that looks after the USB ports,
/// which must not wait: whoever is in the middle of something on such a volume is only told
/// after this that it fails. So somebody else closes them.
fn disk_went(disk: &DiskRef) {
    let (volumes, is_any_open) = {
        let mut table = TABLE.lock();
        table.give_up(disk);
        // The shutdown closes what is open, whatever the disk does.
        if table.is_over {
            return;
        }
        let volumes: Vec<_> = table.volumes.extract_if(.., |volume| volume.disk.number() == disk.number()).collect();
        let before = table.pulled_out.len();
        for volume in &volumes {
            if volume.is_open.swap(false, Ordering::AcqRel) {
                OPEN.fetch_sub(1, Ordering::Release);
                let used_ms = volume.used_ms.load(Ordering::Acquire);
                table.pulled_out.push(PulledOut {
                    id: volume.id,
                    name: volume.name.clone(),
                    part: volume.part.clone(),
                    asked_ms: (used_ms > 0).then_some(used_ms),
                });
            }
        }
        let is_any_open = table.pulled_out.len() > before;
        let too_many = table.pulled_out.len().saturating_sub(REMEMBERED);
        table.pulled_out.drain(..too_many);
        (volumes, is_any_open)
    };
    let paths: Vec<String> = volumes.iter().map(|volume| volume.path()).collect();
    fs::note_change();
    // Nobody has to say the password of something that is gone.
    guard::ask_whether_it_is_over();
    // Without the task there was no room for one more of them. Whoever uses a volume last
    // closes it then, without a word.
    if is_any_open && TASK.lock().is_some() {
        run_aside(move || volumes.iter().for_each(|volume| volume.let_go()));
    }
    // What was said about them can wait until their closing was arranged for.
    paths.iter().for_each(|path| desktop::withdraw_about(path));
}

/// Somebody was told right now that the disk of this volume is gone, and may go on with the
/// next thing there.
fn note_work_on(id: u32) {
    if let Some(gone) = TABLE.lock().pulled_out.iter_mut().find(|gone| gone.id == id) {
        gone.asked_ms = Some(time::uptime_ms());
    }
}

/// Opens a volume. It is no error if it is open already.
///
/// If it was not unmounted, it is put in order first, which can take a while. Damage is not
/// repaired without being asked for ([`check`]): the volume can be read then and not changed.
///
/// One that is encrypted stays closed ([`FsError::Locked`]): that takes somebody who knows
/// its password ([`unlock`]).
pub fn open(id: u32) -> Result<(), FsError> {
    open_volume(&by_id(id)?, None)
}

/// Opens a volume, with what is `ready` for that if somebody has taken its place before.
fn open_volume(volume: &Arc<Volume>, ready: Option<Ready>) -> Result<(), FsError> {
    if volume.part.is_system {
        return Err(FsError::NotAllowed(words::NOT_FOR_FILES));
    }
    if volume.part.is_unreadable {
        return Err(UNREADABLE);
    }
    if !volume.is_for_files() {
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
        if volume.is_encrypted() && ready.as_ref().is_none_or(|ready| ready.encryption.is_none()) {
            return Err(FsError::Locked);
        }
        {
            let table = TABLE.lock();
            if table.is_over || !table.has(volume) {
                return Err(if volume.disk.is_gone() { PULLED_OUT } else { FsError::NotFound });
            }
            // Whoever has said the password has gone since.
            if volume.is_encrypted() && ready.as_ref().is_some_and(|ready| ready.sign_outs != table.sign_outs) {
                return Err(FsError::Locked);
            }
            volume.is_held.store(true, Ordering::Release);
        }
        let opened = match ready {
            Some(Ready { encryption, in_use, .. }) => volume.mount(encryption, in_use),
            None => volume.claim().and_then(|in_use| volume.mount(None, in_use)),
        };
        match opened {
            Ok(opened) => *mounted = Some(opened),
            Err(error) => {
                volume.leave();
                log_warn!("{} was not opened: {error}", volume.path());
                return Err(error);
            }
        }
        // Before anybody can reach the volume: if its disk is pulled out right after that,
        // there has to be somebody who closes it.
        start_task();
        let (is_over, is_there) = {
            let mut table = TABLE.lock();
            let is_there = table.has(volume);
            if is_there {
                volume.is_open.store(true, Ordering::Release);
                OPEN.fetch_add(1, Ordering::Release);
                table.pulled_out.retain(|gone| !names_equal(&gone.name, &volume.name));
                table.parked.retain(|parked| !parked.is_place_of(volume));
            }
            (table.is_over, is_there)
        };
        if !is_there {
            // The disk was pulled out meanwhile, after the last thing that was read from it.
            volume.close_pulled_out(&mut mounted);
            return Err(PULLED_OUT);
        }
        if is_over {
            // The shutdown has begun meanwhile, and does not know of it.
            let _ = volume.close(&mut mounted, true);
            return Err(FsError::NotFound);
        }
    }
    fs::note_change();
    Ok(())
}

/// Closes a volume: everything is written out, and it is marked as clean. Its disk stays, for
/// a program that goes on to write to it. Fails if it was pulled out before everything was
/// written.
pub fn close(id: u32) -> Result<(), FsError> {
    closed(id).map(|_| ())
}

/// Closes a volume ([`close`]). If it is on a disk that is meant to be taken out, and nobody
/// has anything on that disk any more, the disk is stopped as well, and can be taken out.
pub fn eject(id: u32) -> Result<(), FsError> {
    let volume = closed(id)?;
    if volume.disk.can_be_taken_out() && stop_disk(&volume.disk)? {
        desktop::notice(&tf!("{name} can be taken out now.", name = volume.name));
    }
    Ok(())
}

/// The volume with this number, once it is closed.
fn closed(id: u32) -> Result<Arc<Volume>, FsError> {
    let volume = by_id(id)?;
    {
        let mut mounted = volume.take()?;
        // Whoever opens a file has the volume locked, too.
        if files::open_on(id).is_some() {
            return Err(FsError::InUse);
        }
        if mounted.is_none() {
            // It is closed already. If somebody has done that while this waited for it, that
            // may have been because its disk was pulled out.
            by_id(id)?;
        }
        volume.close(&mut mounted, false)?;
        // Nor is it opened again for whoever had it closed for a program.
        TABLE.lock().parked.retain(|parked| !parked.is_place_of(&volume));
    }
    volume.forget_report();
    fs::note_change();
    Ok(volume)
}

/// Closes every encrypted volume but that of the system, and forgets their keys. For the moment
/// at which a user has signed out: his programs have ended, and the next one is not to find open
/// what somebody else has said the password of. Their disks stay where they are, and whoever knows
/// the password opens them again.
///
/// Every volume is closed by a task of its own, and all together are waited for as long as one
/// disk may take for an answer. The answer has the names of those that are open all the same.
pub fn lock_all() -> Vec<String> {
    let encrypted: Vec<_> = {
        let mut table = TABLE.lock();
        // Nor is one opened from here on that a program had closed.
        table.sign_outs += 1;
        table.parked.iter_mut().for_each(Parked::forget_key);
        table.volumes.iter().filter(|volume| volume.is_encrypted() && volume.is_held()).cloned().collect()
    };
    CLOSERS.lock().retain(|task| !task::join(*task, 0));
    let end = time::uptime_ms() + CLOSE_TIMEOUT_MS;
    let mut closing = Vec::new();
    for volume in encrypted {
        let own = volume.clone();
        let task = task::spawn("closing", move || own.close_behind_its_user());
        if task.is_err() {
            volume.close_behind_its_user();
        }
        closing.push((volume, task.ok()));
    }
    let mut open = Vec::new();
    for (volume, task) in closing {
        if let Some(task) = task
            && !task::join(task, end.saturating_sub(time::uptime_ms()))
        {
            log_warn!("Closing {} — its disk does not answer; it is closed when it does", volume.path());
            CLOSERS.lock().push(task);
        }
        // Nobody gets to one that is being checked, and it is closed before anybody could. If that
        // does not work the check says so.
        if !volume.is_busy() && volume.is_held() {
            open.push(volume.name.clone());
        }
    }
    open
}

/// Stops a disk that nobody uses, so that it can be taken out. The result is whether that was
/// done: nothing happens if somebody uses it, or if it is the one of the system, which may
/// be read from again although nothing on it is in use at this moment.
fn stop_disk(disk: &DiskRef) -> Result<bool, FsError> {
    let number = disk.number();
    if disk.is_gone() || origin::is_of_the_system(number) {
        return Ok(false);
    }
    // Nobody can begin to use it as long as this is kept.
    let Some(_whole) = disk.set_in_use(0, disk.sector_count()) else {
        return Ok(false);
    };
    let stopped = disk.take_out(CLOSE_TIMEOUT_MS);
    // Whatever the disk has made of it, it is not used any more, and nor is what is on it.
    if disk.is_gone() {
        let _on_it: Vec<_> = {
            let mut table = TABLE.lock();
            table.give_up(disk);
            table.volumes.extract_if(.., |volume| volume.disk.number() == number).collect()
        };
    }
    match stopped {
        Ok(done) => {
            log_ok!("Disk {number} can be taken out ({done})");
            Ok(true)
        }
        Err(error) => {
            log_warn!("Disk {number} — it was not stopped before it is taken out: {error}");
            // Everything was on it by then, so it does not matter that it was too quick.
            if error == StopError::Disk(BlockError::Removed) { Ok(false) } else { Err(FsError::Disk(BlockError::DeviceError)) }
        }
    }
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
        // Whatever an errand waits for may use up that this task was woken for something else
        // meanwhile. So it looks once more after one.
        let again = (!errands.is_empty()).then_some(0);
        errands.into_iter().for_each(|work| work());
        let next = volumes.iter().filter_map(|volume| volume.tick()).chain(again).min();
        // While this waits nobody is to have a volume because of it, or a disk that was taken
        // out keeps its number for as long.
        drop(volumes);
        match next {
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
        table.parked.clear();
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
