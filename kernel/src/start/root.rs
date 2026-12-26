//! Opening the volume of the system, whichever file system it has, and putting it
//! in order where it needs that.
//!
//! **FAT32** has a mark that says it is in use. If the power went, the whole volume
//! is checked, and what a power cut leaves is cleaned up. If more than that is wrong it is
//! repaired as far as nothing has to be guessed, and a report of that is left in the
//! folder `/Recovered`, in the language of the user. **DuffFS** has a journal: opening it
//! completes what was under way, and that is all there is to do after a power cut. It is
//! only checked, and repaired, if damage was found, now or by an earlier start.
//!
//! A volume that cannot be repaired can only be read: what is written to it could take the
//! place of something that is still to be found.
//!
//! What was done stands in the log. The user hears of damage as well, once it is
//! known in which language ([`tell_the_user`]).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicU8, Ordering};

use duffos_desk::notices::Kind;
use duffos_desk::standard;
use duffos_fs::duff::Duff;
use duffos_fs::fat32::{Fat32, report_text};
use duffos_fs::findings::Findings;
use duffos_fs::gpt::Guid;
use duffos_fs::{FileSystem, FsError, VolumeKind, path, probe};
use duffos_guard::view::{HOMES, KEPT, KEPT_REGISTRY};
use duffos_kcore::settings::Language;
use duffos_lang::{ENGLISH, Loaded, tf, tr};

use crate::fs::open::{self, Device, Opened};
use crate::gui::desktop::{self, Notification};
use crate::klog::{log_fail, log_ok, log_warn};
use crate::lang;
use crate::sync::Mutex;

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
/// Something has another name now.
const RENAMED: u8 = 128;

/// The folder that a repair has made for what has lost its own, and the report in it: there
/// may have been no room for that.
static RECOVERED_IN: Mutex<Option<(String, Option<String>)>> = Mutex::new("report of a repair", None);
/// Where a repair of DuffFS says what it has done, or one that had no room for a report.
const LOG: &str = "/System/Logs/log.txt";

/// A block of DuffFS, in sectors.
const BLOCK_SECTORS: u64 = 8;
/// What a DuffFS volume says that this version cannot even read.
const TOO_NEW: FsError = FsError::Unsupported("made by a newer version of DuffOS");

/// The folders that a start goes into by itself. Without some of them nobody would come
/// to a desktop, where the user is told that the disk is damaged. With the others that
/// would be the first thing they hear, and nothing could be saved until they have
/// restarted the computer.
const FOLDERS_OF_THE_START: [&str; 11] = [
    "/",
    "/Home",
    "/Home/Desktop",
    "/System",
    "/System/Apps",
    "/System/Fonts",
    "/System/Languages",
    "/System/Libraries",
    "/System/Logs",
    "/System/Registry",
    "/System/Versions",
];
/// Where each user has a folder of his own, and the one in there that is looked into when he
/// signs in. The list of the users lies in the second: if that cannot be read, nobody is let in.
const FOLDERS_OF_USERS: [(&str, &str); 2] = [(HOMES, standard::FOLDER_NAME), (KEPT, KEPT_REGISTRY)];

/// Looks into the folders that the start and the users go into first. Both file systems come
/// across damage where somebody looks. If it is in one of these, the start that finds it is
/// the one to repair it. What is wrong the volume says itself then; that a folder is not
/// there is no fault of it.
fn look_around(volume: &mut impl FileSystem) {
    for folder in FOLDERS_OF_THE_START {
        let _ = volume.list(folder);
    }
    for (folder, inside) in FOLDERS_OF_USERS {
        for user in volume.list(folder).unwrap_or_default().into_iter().filter(|entry| entry.is_dir) {
            let own = path::join(folder, &user.name);
            let _ = volume.list(&own);
            let _ = volume.list(&path::join(&own, inside));
        }
    }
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
    } else if has(REPAIRED | SOME_LOST | RECOVERED | CUT_OFF | RENAMED) {
        let (folder, report) = RECOVERED_IN.lock().take().unwrap_or((String::from("/Recovered"), None));
        let report = report.unwrap_or_else(|| String::from(LOG));
        let mut text = String::new();
        if has(SOME_LOST) {
            text += &tf!("Some files are damaged or gone. The file {path} says which.", path = report);
        } else if has(CUT_OFF) {
            text += tr("The repair was interrupted once. Some files may be damaged or gone.");
        } else if has(RENAMED) {
            text += &tf!("Some files have a new name. The file {path} says which.", path = report);
        }
        if has(RECOVERED) {
            text += if text.is_empty() { "" } else { " " };
            text += &tf!("What has lost its folder is in the folder {folder}.", folder = folder);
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
/// a partition of the type `declared`. What is written for the user is in `language`.
pub fn open(mut device: Device, declared: Guid, first: u64, language: Language) -> Result<Opened, FsError> {
    let declared = if declared == Guid::DUFFOS_DATA { VolumeKind::Duff } else { VolumeKind::Fat32 };
    match probe::kind_to_open(&mut device, declared) {
        VolumeKind::Fat32 => {
            let mend = |volume: &mut _, damage| repair_fat32(volume, damage, language);
            let opened = open::open_fat32(device, open::ROOT, |volume| look_around(volume), mend)?;
            if opened.volume.health().read_only.is_some() {
                log_warn!("Root file system — nothing can be changed on it; the next start tries again to put it in order");
                hear(DAMAGED);
            }
            Ok(opened)
        }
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

/// Repairs a volume on which a check has found `damage`, and leaves a report on it. The
/// result is whether it is in order again; if not, nothing can be changed on it.
fn repair_fat32(volume: &mut Fat32<Device>, damage: &'static str, language: Language) -> bool {
    let was_cut_off = volume.is_in_repair();
    log_warn!("Root file system check — {damage}; repairing it");
    let loaded = lang::read_from(volume, language);
    let locale = loaded.as_ref().map_or(&ENGLISH, Loaded::locale);
    let when = lang::date_and_time(locale);
    let tr = |text: &'static str| loaded.as_ref().map_or(text, |loaded| loaded.tr(text));
    let repair = match volume.repair(damage, &|repair| report_text(repair, &when, &tr), &mut |_| {}) {
        Ok(repair) => repair,
        Err(error) => {
            log_fail!("Root file system check — {error}; it was not repaired");
            return false;
        }
    };
    if was_cut_off {
        hear(CUT_OFF);
    }
    open::log_fat32_repair(&repair, open::ROOT);
    if repair.shortened.count + repair.lost.count + repair.copied.count > 0 {
        hear(SOME_LOST);
    }
    if repair.recovered.count > 0 {
        hear(RECOVERED);
    }
    if repair.renamed.count > 0 {
        hear(RENAMED);
    }
    let report = open::report_of_repair(volume, &repair);
    if let Some(report) = &report {
        log_ok!("Wrote a report of the repair ({report})");
    }
    *RECOVERED_IN.lock() = repair.folder.map(|folder| (folder, report));
    true
}

fn open_duff(device: Device) -> Result<Opened, FsError> {
    let mut volume = open::open_duff(device, open::ROOT).inspect_err(|error| {
        if *error == TOO_NEW {
            hear(NEWER_UNREADABLE);
        }
    })?;
    if volume.is_newer() {
        hear(NEWER);
    }
    look_around(&mut volume);
    let was_damaged = volume.wants_repair().is_some_and(|why| repair(&mut volume, why)) | volume.superblock_restored();
    if volume.superblock_restored() {
        open::log_superblock(open::ROOT);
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
    let (lost, recovered) = (report.shortened.count + report.lost.count, report.recovered.count);
    let found_nothing = report.damage.is_none();
    open::log_findings(&Findings::Duff { report, is_repaired: true }, open::ROOT);
    if found_nothing {
        // The repair that was cut off may have come to its end but for saying so.
        return was_cut_off;
    }
    if lost > 0 {
        hear(SOME_LOST);
    }
    if recovered > 0 {
        hear(RECOVERED);
    }
    true
}
