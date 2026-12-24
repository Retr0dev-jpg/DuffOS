//! Opening the volume of the system, whichever file system it has, and putting it
//! in order where it needs that.
//!
//! **FAT32** has a mark that says it is in use. If the power went, the whole volume
//! is checked. **DuffFS** has a journal: opening it completes what was under way,
//! and that is all there is to do after a power cut. It is only checked, and
//! repaired, if damage was found, now or by an earlier start.
//!
//! What was done stands in the log. The user hears of damage as well, once it is
//! known in which language ([`tell_the_user`]).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicU8, Ordering};

use duffos_desk::notices::Kind;
use duffos_fs::block::Partition;
use duffos_fs::duff::{Duff, Paths};
use duffos_fs::fat32::{Fat32, Rescue};
use duffos_fs::gpt::Guid;
use duffos_fs::{FileSystem, FsError, VolumeKind, probe};
use duffos_lang::tr;

use crate::drivers::disk::DiskRef;
use crate::fs::{self, RootVolume};
use crate::gui::desktop::{self, Notification};
use crate::klog::{log_fail, log_info, log_ok, log_warn};

type Device = Partition<DiskRef>;

/// What the user is to hear about the volume of the system: these, added up.
static NEWS: AtomicU8 = AtomicU8::new(0);
/// Something was damaged and is in order again.
const REPAIRED: u8 = 1;
/// Not every file could be saved, or not all of it.
const SOME_LOST: u8 = 2;
/// There are things in `/Recovered` that have lost their folder.
const RECOVERED: u8 = 4;
/// It is damaged, and could not be repaired.
const DAMAGED: u8 = 8;
/// It was made by a newer version, and can only be read,
const NEWER: u8 = 16;
/// or not even that.
const NEWER_UNREADABLE: u8 = 32;
/// An earlier start had begun to repair it and was cut off. What that one has made
/// shorter or found to be gone nobody can say any more.
const CUT_OFF: u8 = 64;

/// So many of the paths that a repair is about are in the log, of each kind.
const MOST_PATHS: usize = 10;
/// A block of DuffFS, in sectors.
const BLOCK_SECTORS: u64 = 8;
/// What a DuffFS volume says that this version cannot even read.
const TOO_NEW: FsError = FsError::Unsupported("made by a newer version of DuffOS");

/// The folders that a start goes into by itself. Without some of them nobody would come
/// to a desktop, where the user is told that the disk is damaged. With the others that
/// would be the first thing they hear, and nothing could be saved until they have
/// restarted the computer.
const FOLDERS_OF_THE_START: [&str; 9] = [
    "/",
    "/Home",
    "/Home/Desktop",
    "/System",
    "/System/Apps",
    "/System/Fonts",
    "/System/Languages",
    "/System/Logs",
    "/System/Registry",
];

/// A volume that is open.
pub struct Opened {
    pub volume: Box<RootVolume>,
    /// What to call its file system.
    pub name: &'static str,
    /// What it counts its room in.
    pub units: &'static str,
    /// Whether something was damaged on it,
    pub was_damaged: bool,
    /// whether everything on it is in order now,
    pub is_sound: bool,
    /// and whether the disk has done what it was told.
    pub disk_works: bool,
}

/// Something that the user is to hear, once there is a desktop to say it on.
fn hear(news: u8) {
    NEWS.fetch_or(news, Ordering::Relaxed);
}

/// The volume, or the partition table in front of it, was damaged and is in order
/// again.
pub fn was_repaired() {
    hear(REPAIRED);
}

/// Tells the user what there is to know about the disk. The language they have
/// chosen stands on that very disk: so this is said once it is known, and not
/// where the repair is made.
pub fn tell_the_user() {
    let news = NEWS.swap(0, Ordering::Relaxed);
    let has = |what: u8| news & what != 0;
    let read_only = tr("Your files can be read, but nothing can be saved on it.");
    let (title, text) = if has(NEWER_UNREADABLE) {
        let text = tr("This version cannot read it. Start the newer one.");
        (tr("The disk was made by a newer version of DuffOS"), String::from(text))
    } else if has(NEWER) {
        (tr("The disk was made by a newer version of DuffOS"), String::from(read_only))
    } else if has(DAMAGED) {
        (tr("The disk is damaged"), format!("{read_only} {}", tr("Copy them to another disk.")))
    } else if has(REPAIRED | SOME_LOST | RECOVERED | CUT_OFF) {
        let mut text = String::new();
        if has(SOME_LOST) {
            text += tr("Some files are damaged or gone. The file /System/Logs/log.txt says which.");
        } else if has(CUT_OFF) {
            text += tr("The repair was interrupted once. Some files may be damaged or gone.");
        }
        if has(RECOVERED) {
            text += if text.is_empty() { "" } else { " " };
            text += tr("What has lost its folder is in the folder /Recovered.");
        }
        if text.is_empty() {
            text += tr("Your files are still there. If this happens again, copy them to another disk.");
        }
        (tr("The disk was damaged and has been repaired"), text)
    } else {
        return;
    };
    desktop::notify_as(Kind::Warning, Notification { title, text: &text });
}

/// Opens the volume on `device`, which begins at the sector `first` of its disk, in
/// a partition of the type `declared`.
pub fn open(mut device: Device, declared: Guid, first: u64) -> Result<Opened, FsError> {
    let declared = if declared == Guid::DUFFOS_DATA { VolumeKind::Duff } else { VolumeKind::Fat32 };
    match probe::kind_to_open(&mut device, declared) {
        VolumeKind::Fat32 => open_fat32(device),
        VolumeKind::Duff => {
            if !first.is_multiple_of(BLOCK_SECTORS) {
                log_warn!(
                    "Root file system — its partition does not begin at a multiple of 4096 bytes: writing is slow, and a power cut may damage more than it should"
                );
            }
            open_duff(device)
        }
    }
}

fn open_fat32(device: Device) -> Result<Opened, FsError> {
    let (mut volume, rescue) = Fat32::open(device, fs::clock)?;
    // Whether the disk has done what it was told, and whether nothing is damaged
    // any more.
    let mut disk_works = rescue.as_ref().is_none_or(report_rescue);
    let mut was_damaged = rescue.is_some();
    let mut sound = true;
    if volume.was_dirty() {
        if rescue.is_none() {
            log_warn!("Root file system — it was not unmounted cleanly; checking it");
        }
        match volume.check() {
            Ok(report) => {
                if let Some(rescue) = &report.rescue {
                    was_damaged = true;
                    disk_works &= report_rescue(rescue);
                }
                sound = report.damage.is_none();
                match report.damage {
                    None => log_ok!(
                        "Checked root file system ({} files, {} folders; freed {} lost clusters, cleared {} stray name entries, removed {} names left by renaming, repaired {} FAT sectors)",
                        report.files,
                        report.folders,
                        report.reclaimed_clusters,
                        report.orphaned_slots,
                        report.second_names,
                        report.mirrored_sectors
                    ),
                    Some(damage) => log_warn!(
                        "Root file system check — {damage}; nothing was repaired and the volume stays marked for checking"
                    ),
                }
            }
            Err(error) => {
                disk_works = false;
                log_fail!("Root file system check — {error}");
            }
        }
    }
    Ok(Opened {
        volume: Box::new(volume),
        name: "FAT32",
        units: "clusters",
        was_damaged,
        is_sound: sound,
        disk_works,
    })
}

/// Says in the log what was damaged on the root file system and taken from its
/// second copy. The result is whether everything is in order again.
fn report_rescue(rescue: &Rescue) -> bool {
    let done = match rescue.not_put_back {
        None => String::from("was used and put in its place"),
        Some(error) if rescue.boot_sector && rescue.fat => {
            // The boot sector may be in its place already.
            format!("is used, but not all is in its place: {error}")
        }
        Some(error) => format!("is used, but could not be put in its place: {error}"),
    };
    if rescue.boot_sector {
        log_warn!("Root file system — its boot sector is damaged; the copy of it {done}");
    }
    if rescue.fat {
        log_warn!("Root file system — its file allocation table is damaged; the second copy {done}");
    }
    rescue.not_put_back.is_none()
}

fn open_duff(device: Device) -> Result<Opened, FsError> {
    let mut volume = Duff::mount(device, fs::clock).inspect_err(|error| {
        if *error == TOO_NEW {
            hear(NEWER_UNREADABLE);
        }
    })?;
    match volume.replayed() {
        0 => {}
        1 => log_info!("Root file system — it was not unmounted cleanly; 1 change was completed from its journal"),
        changes => {
            log_info!("Root file system — it was not unmounted cleanly; {changes} changes were completed from its journal");
        }
    }
    if volume.is_newer() {
        log_warn!("Root file system — it was made by a newer version of DuffOS: it can be read, and nothing is changed on it");
        hear(NEWER);
    }
    // DuffFS comes across damage where somebody looks. If it is in one of these, the
    // start that finds it is the one to repair it. What is wrong the volume says
    // itself then; that a folder is not there is no fault of it.
    for folder in FOLDERS_OF_THE_START {
        let _ = volume.list(folder);
    }
    let was_damaged = volume.wants_repair().is_some_and(|why| repair(&mut volume, why)) | volume.superblock_restored();
    if volume.superblock_restored() {
        log_warn!("Root file system — one of its two superblocks was damaged; it was written again from the other one");
    }
    // A newer version is no fault of the volume. For everything else there would
    // have been a repair, if the disk had let it.
    let trouble = volume.health().read_only.filter(|_| !volume.is_newer());
    if let Some(why) = trouble {
        log_warn!("Root file system — nothing can be changed on it ({why})");
        hear(DAMAGED);
    }
    Ok(Opened {
        volume: Box::new(volume),
        name: "DuffFS",
        units: "blocks",
        was_damaged,
        is_sound: trouble.is_none(),
        disk_works: trouble.is_none(),
    })
}

/// Repairs a volume that says it is damaged. The result is whether something was
/// wrong and is in order again.
fn repair(volume: &mut Duff<Device>, why: &str) -> bool {
    let was_cut_off = volume.is_in_repair();
    if was_cut_off {
        log_warn!("Root file system check — a repair of it was begun and not finished; what that has found is not named here once more");
    } else {
        log_warn!("Root file system — it is damaged ({why}); repairing it");
    }
    let report = match volume.check(true, &mut |_| {}) {
        Ok(report) => report,
        Err(error) => {
            log_fail!("Root file system check — {error}; it was not repaired");
            return false;
        }
    };
    if was_cut_off {
        hear(CUT_OFF);
    }
    let (files, folders) = (report.files, report.folders);
    if report.damage.is_none() {
        log_ok!("Checked root file system ({files} files, {folders} folders; nothing is wrong with it)");
        // The repair that was cut off may have come to its end but for saying so.
        return was_cut_off;
    }
    log_ok!(
        "Repaired root file system ({files} files, {folders} folders; {} shortened, {} lost, {} moved to /Recovered, {} renamed)",
        report.shortened.count,
        report.lost.count,
        report.recovered.count,
        report.renamed.count
    );
    name_paths(&report.shortened, "was damaged and has lost its end");
    name_paths(&report.lost, "has lost something that was in it");
    name_paths(&report.recovered, "has lost its folder");
    name_paths(&report.renamed, "has another name now");
    if report.shortened.count + report.lost.count > 0 {
        hear(SOME_LOST);
    }
    if report.recovered.count > 0 {
        hear(RECOVERED);
    }
    true
}

/// Names in the log what a repair has done something to.
fn name_paths(paths: &Paths, what: &str) {
    let named = paths.first.len().min(MOST_PATHS);
    for path in &paths.first[..named] {
        log_warn!("Repaired: {path} {what}");
    }
    // Of some it is not known what they were called.
    match paths.count as usize - named {
        0 => {}
        more => log_warn!("Repaired: {more} that are not named here ({what})"),
    }
}
