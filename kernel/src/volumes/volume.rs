//! One volume other than the root: what is known about it, and what is done with it while it
//! is open.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use duffos_desk::notices::Kind;
use duffos_fs::block::{BlockError, SECTOR_SIZE};
use duffos_fs::parts::Part;
use duffos_fs::probe::{self, Content};
use duffos_fs::upkeep::Upkeep;
use duffos_fs::{FileCount, FsError, VolumeKind};
use duffos_lang::{shown, tf, tr};

use super::check::Report;
use super::unlock::Unlocked;
use super::{FOLDER, NEXT_ID, OPEN, PULLED_OUT, SETTLES, SYNCS, TABLE, note_work_on, wake_task};
use crate::drivers::disk::{DiskRef, InUse};
use crate::fs::open::{self as opening, Called, Encryption};
use crate::fs::{self, BUSY_MS, Done, Mounted, WRITE_PROTECTED};
use crate::gui::desktop::{self, Notification};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::sync::{Mutex, MutexGuard, SpinLock};
use crate::time;
use crate::util::Mib;

/// What is known about a volume without asking its disk.
#[derive(Clone, Copy, Default)]
struct Facts {
    total_bytes: u64,
    free_bytes: u64,
    cluster_bytes: u32,
    files: Option<FileCount>,
    is_read_only: bool,
    is_damaged: bool,
    /// What it turned out to hold. `None` if it was never open.
    content: Option<Content>,
}

/// A volume that is there.
pub struct Volume {
    pub(super) id: u32,
    pub(super) disk: DiskRef,
    pub(super) part: Part,
    /// The name of its folder. No other one has it.
    pub(super) name: String,
    /// Whether its files can be reached. Is only changed with the table locked.
    pub(super) is_open: AtomicBool,
    /// Whether it is open or about to be, and stays in the table. The same goes for this.
    pub(super) is_held: AtomicBool,
    /// Whether it is being checked, and how far that is, in thousandths.
    pub(super) is_busy: AtomicBool,
    pub(super) progress: AtomicU32,
    /// Whether it is to be closed as soon as it was checked: whoever has said its password has
    /// gone meanwhile.
    is_to_be_closed: AtomicBool,
    /// When somebody has done something with a file on it last, in milliseconds since the start.
    pub(super) used_ms: AtomicU64,
    facts: SpinLock<Facts>,
    pub(super) report: Mutex<Option<Report>>,
    /// The volume itself, while it is open. The lock is held for as long as somebody uses it.
    pub(super) mounted: Mutex<Option<Mounted>>,
}

/// Tells whoever uses the computer now that an encrypted volume is open which another user has
/// opened, who has gone since: he knows its password, and this one may not.
pub fn tell_that_it_is_still_open(name: &str) {
    desktop::notify_as(Kind::Problem, Notification {
        title: &tf!("{name} is encrypted and still open", name = name),
        text: tr("Whoever uses this computer can read it. Shut the computer down to close it."),
    });
}

/// What there is to know about a volume.
pub struct Info {
    pub id: u32,
    pub disk: usize,
    pub partition: u32,
    /// What is on it. Of an encrypted one that is what the encryption hides, if it is open.
    pub content: Content,
    pub is_encrypted: bool,
    pub name: String,
    /// Where its files are, if it is open.
    pub path: Option<String>,
    pub is_removable: bool,
    pub is_system: bool,
    pub is_read_only: bool,
    pub is_damaged: bool,
    /// Nothing can be written to its disk.
    pub is_write_protected: bool,
    /// How far a check of it is, while there is one.
    pub progress: Option<u32>,
    pub total_bytes: u64,
    pub free_bytes: u64,
    /// Its first sector on the disk, and how many it has.
    pub first: u64,
    pub sectors: u64,
    pub cluster_bytes: u32,
    pub files: Option<FileCount>,
}

impl Volume {
    pub(super) fn new(disk: DiskRef, part: Part, name: String) -> Self {
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            disk,
            part,
            name,
            is_open: AtomicBool::new(false),
            is_held: AtomicBool::new(false),
            is_busy: AtomicBool::new(false),
            progress: AtomicU32::new(0),
            is_to_be_closed: AtomicBool::new(false),
            used_ms: AtomicU64::new(0),
            facts: SpinLock::new("volume-facts", Facts::default()),
            report: Mutex::new("volume-report", None),
            mounted: Mutex::new("volume", None),
        }
    }

    /// The number that programs know it by.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The name of its folder.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn is_open(&self) -> bool {
        self.is_open.load(Ordering::Acquire)
    }

    pub(super) fn is_held(&self) -> bool {
        self.is_held.load(Ordering::Acquire)
    }

    /// Whether it is one that DuffOS opens: for files, and in a format that it reads.
    pub(super) fn is_for_files(&self) -> bool {
        !self.part.is_system && matches!(self.part.content, Content::Fat32 | Content::Duff | Content::Encrypted)
    }

    /// Whether somebody has to say a password before anybody can read it.
    pub(super) fn is_encrypted(&self) -> bool {
        self.part.content == Content::Encrypted
    }

    /// Whether it is being checked.
    pub fn is_busy(&self) -> bool {
        self.is_busy.load(Ordering::Acquire)
    }

    /// Where its files are when it is open.
    pub fn path(&self) -> String {
        format!("/{FOLDER}/{}", self.name)
    }

    /// Takes the place on its disk for as long as the answer is kept.
    pub(super) fn claim(&self) -> Result<InUse, FsError> {
        self.disk.set_in_use(self.part.first, self.part.sectors).ok_or(FsError::InUse)
    }

    /// Opens what is on the disk. Of an encrypted volume that is `unlocked`.
    pub(super) fn mount(&self, unlocked: Option<Unlocked>) -> Result<Mounted, FsError> {
        let (encryption, in_use) = match unlocked {
            Some(Unlocked { encryption, in_use }) => (Some(encryption), in_use),
            None if self.is_encrypted() => return Err(FsError::Locked),
            None => (None, self.claim()?),
        };
        let was_known = self.disk.is_write_protected();
        let opened = self.open_on_disk(encryption.as_ref(), in_use);
        if was_known || !self.disk.is_write_protected() {
            return opened;
        }
        // The disk has said that only now, when something was to be put in order on it.
        drop(opened);
        self.open_on_disk(encryption.as_ref(), self.claim()?)
    }

    fn open_on_disk(&self, encryption: Option<&Encryption>, in_use: InUse) -> Result<Mounted, FsError> {
        let (number, part) = (self.disk.number(), &self.part);
        let path = self.path();
        let called = Called { first: &path, inside: &path };
        if self.disk.is_write_protected() {
            opening::log_write_protection(called);
        }
        let mut device = opening::device(self.disk.clone(), part.first, part.sectors, encryption)?;
        let content = if encryption.is_some() { probe::look(&mut device)? } else { part.content };
        self.facts.lock().content = Some(content);
        let (mut volume, name, units) = if content == Content::Duff {
            let volume = opening::open_duff(device, called)?;
            // What could not be read is no damage if the disk was pulled out meanwhile.
            if self.disk.is_gone() {
                return Err(PULLED_OUT);
            }
            if volume.superblock_restored() {
                opening::log_superblock(called);
            }
            if let Some(why) = volume.wants_repair() {
                log_warn!("{path} — it is damaged ({why}); it can only be read until it was repaired");
            }
            let volume: Box<fs::AnyVolume> = Box::new(volume);
            (volume, "DuffFS", "blocks")
        } else {
            let opened = opening::open_fat32(device, called, |_| false, &mut |_| {}, |volume, damage| {
                log_warn!("{path} — it is damaged ({damage}); it can only be read until it was repaired");
                volume.leave_damaged();
                None
            })?;
            // A check that got no answer any more is no reason not to open a volume, but for
            // this one.
            if self.disk.is_gone() {
                return Err(PULLED_OUT);
            }
            if let Some(why) = opened.volume.health().read_only.filter(|_| opened.is_sound) {
                log_warn!("{path} — nothing can be changed on it ({why})");
            }
            (opened.volume, opened.name, opened.units)
        };
        let info = volume.info()?;
        let place = match part.partition {
            0 => format!("disk {number}"),
            partition => format!("disk {number}, partition {partition}"),
        };
        log_ok!(
            "Opened {name} volume \"{}\" as {path} ({place}; {} total, {} free, {}-byte {units})",
            info.label,
            Mib(info.total_bytes),
            Mib(info.free_bytes),
            info.cluster_bytes
        );
        let upkeep = if self.disk.can_be_taken_out() { Upkeep::of_a_removable_disk() } else { Upkeep::new() };
        let mut mounted = Mounted::new(volume, in_use, &path, upkeep);
        mounted.encryption = encryption.cloned();
        self.note_facts(&mut mounted);
        Ok(mounted)
    }

    /// Writes everything out and closes it. If the disk does not take what there is to be
    /// written, the volume stays open: what is lost with it might still be saved. A disk that
    /// is gone takes nothing any more: then it is closed, and it is an error all the same, for
    /// whoever has asked for this is not to think that everything is on it. In the end
    /// (`is_the_end`) there is nobody left who asks, or could save anything.
    pub(super) fn close(&self, mounted: &mut Option<Mounted>, is_the_end: bool) -> Result<(), FsError> {
        let Some(open) = mounted.as_mut() else {
            return Ok(());
        };
        let path = self.path();
        // As in `with`: if the disk has gone in the middle of it, that is why it fails.
        let result = open.volume.unmount().map_err(|error| if self.disk.is_gone() { PULLED_OUT } else { error });
        match result {
            Ok(()) => {
                let health = open.health();
                if health.marked {
                    log_warn!("Closed {path} — the volume stays marked for checking");
                } else {
                    let changed = health.read_only.is_none();
                    log_ok!("Closed {path} ({})", if changed { "volume marked clean" } else { "nothing was changed on it" });
                }
            }
            Err(FsError::Disk(BlockError::Removed)) if !is_the_end => {
                self.close_pulled_out(mounted);
                return Err(PULLED_OUT);
            }
            Err(FsError::Disk(BlockError::Removed)) => {
                log_warn!("Closed {path}, whose disk was removed; what was changed last may not be on it");
            }
            // Some disks refuse to write out their cache as well, when nothing was given to them.
            Err(FsError::Disk(BlockError::WriteProtected)) if !open.volume.health().unsynced => {
                log_ok!("Closed {path} (nothing was changed on it)");
            }
            Err(FsError::Disk(BlockError::WriteProtected)) => {
                log_warn!("Closed {path}, whose disk is write-protected; what was changed last is not on it");
            }
            Err(error) if is_the_end => {
                log_fail!("Closing {path} — {error}; what was changed last may not be on it");
                return Err(error);
            }
            Err(error) => {
                log_warn!("Closing {path} — {error}; it stays open");
                return Err(error);
            }
        }
        *mounted = None;
        // While it is held nobody else has its name, and nobody tells of another one there.
        if !is_the_end {
            desktop::withdraw_about(&self.path());
        }
        self.leave();
        Ok(())
    }

    /// Nobody has the volume any more, which was open or not.
    pub(super) fn leave(&self) {
        let _table = TABLE.lock();
        if self.is_open.swap(false, Ordering::AcqRel) {
            OPEN.fetch_sub(1, Ordering::Release);
        }
        self.is_held.store(false, Ordering::Release);
    }

    /// Closes it after its disk was pulled out. Waits for whoever is in the middle of
    /// something on it, who does not get far any more.
    pub(super) fn let_go(&self) {
        self.close_pulled_out(&mut self.mounted.lock());
    }

    /// Closes it after its disk was pulled out, and says whether something is missing there.
    pub(super) fn close_pulled_out(&self, mounted: &mut Option<Mounted>) {
        self.leave();
        let Some(open) = mounted.take() else {
            return;
        };
        let (name, number) = (&self.name, self.disk.number());
        let health = open.health();
        // One that cannot be changed may have the mark for another reason.
        let is_marked = health.marked && health.read_only.is_none();
        if !health.unsynced && !is_marked {
            log_info!("Volume {name} went with disk {number}; everything on it was written");
            return;
        }
        log_warn!(
            "Volume {name} went with disk {number} while it was being changed; it will be checked when it comes back"
        );
        // With the mark alone it only looks as if something was missing.
        if health.unsynced {
            desktop::notify_as(Kind::Problem, Notification {
                title: &tf!("{name} was taken out while it was being changed", name = name),
                text: tr("What was saved on it last may be missing. It is checked when it is connected again."),
            });
        }
    }

    /// Tells the user that a disk was plugged in and this volume on it was opened.
    pub(super) fn tell_that_it_came(&self) {
        let facts = *self.facts.lock();
        let (kind, text) = if facts.is_damaged {
            (Kind::Warning, tr("It is damaged: your files can be read, but nothing can be saved on it."))
        } else if self.disk.is_write_protected() {
            (Kind::Warning, tr("It is write-protected: your files can be read, but nothing can be saved on it."))
        } else if facts.is_read_only {
            (Kind::Warning, tr("Your files can be read, but nothing can be saved on it."))
        } else {
            (Kind::Info, tr("Click here to see what is on it."))
        };
        let title = tf!("{name} was opened", name = self.name);
        desktop::notify_with_folder(kind, Notification { title: &title, text }, self.path());
    }

    /// Tells the user that a disk was plugged in and this volume on it wants its password. He
    /// is not asked for it at once: he may be typing something, and not every disk that is
    /// plugged in is meant to be opened.
    pub(super) fn tell_that_it_is_locked(&self) {
        log_info!("{} is encrypted; it stays closed until somebody opens it with its password", self.path());
        desktop::notify(Notification {
            title: &tf!("{name} is encrypted", name = self.name),
            text: tr("Open it in the File Explorer and type its password."),
        });
    }

    /// Tells the user that a disk was plugged in and this volume on it could not be opened.
    pub(super) fn tell_that_it_stays_closed(&self, error: &FsError) {
        desktop::notice(&tf!("{name} cannot be opened: {error}.", name = self.name, error = shown(error)));
    }

    /// A disk may say only when something is written to it that it is write-protected. What the
    /// file system has in memory by then is on no disk. So the volume is opened once more, to be
    /// read, and the user is told. The result is whether that was so.
    fn open_anew_if_protected(&self, mounted: &mut Option<Mounted>) -> bool {
        if !mounted.as_ref().is_some_and(|open| open.is_write_protected() && !open.is_sheltered) || self.disk.is_gone() {
            return false;
        }
        // Its sectors are free for that only when nobody has them. Whoever has said the password of an
        // encrypted one is not asked for it again.
        let encryption = mounted.take().and_then(|open| open.encryption);
        let unlocked = encryption.map(|encryption| self.claim().map(|in_use| Unlocked { encryption, in_use }));
        match unlocked.transpose().and_then(|unlocked| self.mount(unlocked)) {
            Ok(opened) => {
                *mounted = Some(opened);
                let title = tf!("{name} is write-protected", name = self.name);
                let text = tr("Your files can be read, but nothing can be saved on it.");
                desktop::notify_with_folder(Kind::Problem, Notification { title: &title, text }, self.path());
            }
            Err(error) => {
                self.leave();
                log_warn!("{} was not opened again: {error}", self.path());
                self.tell_that_it_stays_closed(&error);
            }
        }
        fs::note_change();
        true
    }

    /// Lets `f` read something on the volume.
    pub fn read<R>(&self, f: impl FnOnce(&mut fs::AnyVolume) -> Result<R, FsError>) -> Result<R, FsError> {
        self.with(|mounted| mounted.read(f))
    }

    /// Lets `f` change something on the volume.
    pub fn change(&self, f: impl FnOnce(&mut fs::AnyVolume) -> Result<(), FsError>) -> Result<(), FsError> {
        self.with(|mounted| mounted.change(f))
    }

    /// Puts every change made so far on the medium.
    pub fn sync(&self) -> Result<(), FsError> {
        self.with(|mounted| (mounted.write_out(false), false))
    }

    /// Closes it when there is nobody left who could do anything about what goes wrong.
    pub(super) fn close_at_the_end(&self) {
        // What went wrong is in the log.
        let _ = self.close(&mut self.mounted.lock(), true);
    }

    /// Closes it because the one has gone who has said its password. If it is being checked, the
    /// check closes it at its end ([`Self::is_checked`]).
    pub(super) fn close_behind_its_user(&self) {
        self.is_to_be_closed.store(true, Ordering::SeqCst);
        if self.is_busy.load(Ordering::SeqCst) {
            log_info!("{} is still being checked; it is closed after that", self.path());
            return;
        }
        self.close_if_wanted();
    }

    /// A check has come to its end, or could not begin.
    pub(super) fn is_checked(&self) {
        // Before anybody else gets to it,
        let was_still_open = self.close_if_wanted();
        self.is_busy.store(false, Ordering::SeqCst);
        // and once more for whoever has seen that it was being checked up to now.
        if self.close_if_wanted() || (was_still_open && self.is_held()) {
            tell_that_it_is_still_open(&self.name);
        }
    }

    /// Closes it if the one has gone meanwhile who has said its password. The answer is whether it
    /// is open all the same.
    fn close_if_wanted(&self) -> bool {
        if !self.is_to_be_closed.swap(false, Ordering::SeqCst) {
            return false;
        }
        // What goes wrong is in the log.
        if self.close(&mut self.mounted.lock(), false).is_ok() {
            // The next one is not to read what was found for somebody else.
            *self.report.lock() = None;
            fs::note_change();
        }
        self.is_held()
    }

    /// Waits until nobody else uses the volume, but not for a check: that takes minutes, and
    /// may begin while somebody stands in line.
    pub(super) fn take(&self) -> Result<MutexGuard<'_, Option<Mounted>>, FsError> {
        loop {
            if self.is_busy() {
                return Err(FsError::InUse);
            }
            if let Some(mounted) = self.mounted.lock_timeout(BUSY_MS) {
                return Ok(mounted);
            }
        }
    }

    /// Lets `f` do something with the volume. It says as well whether the volume has to be
    /// looked after for that.
    fn with<R>(&self, f: impl FnOnce(&mut Mounted) -> (Result<R, FsError>, bool)) -> Result<R, FsError> {
        let mut mounted = self.take()?;
        // It may have been closed since the path has led to it.
        let closed = if self.disk.is_gone() { PULLED_OUT } else { FsError::NotFound };
        let (result, wake) = f(mounted.as_mut().ok_or(closed)?);
        self.open_anew_if_protected(&mut mounted);
        drop(mounted);
        self.used_ms.store(time::uptime_ms(), Ordering::Release);
        // The volume may be out of the table by now, with an older time.
        if self.disk.is_gone() {
            note_work_on(self.id);
        }
        if wake {
            wake_task();
        }
        // If the disk goes in the middle of it that is why it fails, whatever the file system
        // took it for: what it cannot read may look like damage to it.
        result.map_err(|error| match error {
            _ if self.disk.is_gone() => PULLED_OUT,
            FsError::Disk(BlockError::WriteProtected) => WRITE_PROTECTED,
            error => error,
        })
    }

    /// Keeps what can be told about the volume while somebody else uses it.
    pub(super) fn note_facts(&self, mounted: &mut Mounted) {
        let mut facts = *self.facts.lock();
        facts.is_read_only = mounted.health().read_only.is_some();
        // Whether its disk takes anything has nothing to do with this.
        let health = mounted.volume.health();
        facts.is_damaged = match mounted.volume.kind() {
            // It says on the disk that it needs a check. If it was made by a newer version it
            // can only be read as well, and nothing is wrong with it.
            VolumeKind::Duff => health.marked,
            // It has its mark while it is changed as well.
            VolumeKind::Fat32 => health.read_only.is_some(),
        };
        if let Ok(info) = mounted.volume.info() {
            (facts.total_bytes, facts.free_bytes, facts.cluster_bytes) =
                (info.total_bytes, info.free_bytes, info.cluster_bytes);
            facts.files = info.files;
        }
        *self.facts.lock() = facts;
    }

    /// What there is to know about it, now if nobody uses it, or else as of the last time.
    pub fn info(&self) -> Info {
        if let Some(mounted) = self.mounted.try_lock().as_deref_mut().and_then(Option::as_mut) {
            self.note_facts(mounted);
        }
        let facts = if self.is_open() { *self.facts.lock() } else { Facts::default() };
        Info {
            id: self.id,
            disk: self.disk.number(),
            partition: self.part.partition,
            content: facts.content.unwrap_or(self.part.content),
            is_encrypted: self.is_encrypted(),
            name: self.name.clone(),
            path: self.is_open().then(|| self.path()),
            is_removable: self.disk.can_be_taken_out(),
            is_system: self.part.is_system,
            is_read_only: facts.is_read_only,
            is_damaged: facts.is_damaged,
            is_write_protected: self.disk.is_write_protected(),
            progress: self.is_busy().then(|| self.progress.load(Ordering::Relaxed)),
            total_bytes: if self.is_open() { facts.total_bytes } else { self.part.sectors * SECTOR_SIZE as u64 },
            free_bytes: facts.free_bytes,
            first: self.part.first,
            sectors: self.part.sectors,
            cluster_bytes: facts.cluster_bytes,
            files: facts.files,
        }
    }

    /// Does what is due for the volume, as [`fs::tick`] does for the root.
    pub(super) fn tick(&self) -> Option<u64> {
        let (done, news) = {
            let Some(mut mounted) = self.mounted.try_lock() else {
                return Some(BUSY_MS);
            };
            let open = mounted.as_mut()?;
            let (done, news) = (open.look_after(), open.take_bad_news());
            // That a write was refused may look like damage to the file system.
            let is_new = self.open_anew_if_protected(&mut mounted);
            (done, news.filter(|_| !is_new))
        };
        // What a disk that is gone could not say any more is no damage.
        if let Some(damage) = news
            && !self.disk.is_gone()
        {
            self.tell_of_damage(damage);
        }
        match done {
            Done::Nothing(wait) => return wait,
            Done::Written { is_clean } => {
                SYNCS.fetch_add(1, Ordering::Relaxed);
                SETTLES.fetch_add(u64::from(is_clean), Ordering::Relaxed);
            }
            Done::Failed => {}
        }
        Some(0)
    }

    /// Tells the user why nothing can be saved on the volume any more.
    fn tell_of_damage(&self, damage: &str) {
        log_warn!("{} — it is damaged ({damage}): nothing can be changed on it until it was repaired", self.path());
        desktop::notify_as(Kind::Problem, Notification {
            title: &tf!("{name} is damaged", name = self.name),
            text: tr("Your files can be read, but nothing can be saved on it."),
        });
    }
}
