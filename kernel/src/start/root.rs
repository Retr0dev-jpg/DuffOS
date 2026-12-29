//! Opening the volume of the system, whichever file system it has, and putting it
//! in order where it needs that.
//!
//! **FAT32** has a mark that says it is in use. If the power went, the whole volume
//! is checked, and what a power cut leaves is cleaned up. If more than that is wrong it is
//! repaired as far as nothing has to be guessed, and a report of that is left in the
//! folder `/Recovered`, in the language of the user. **DuffFS** has a journal: opening it
//! completes what was under way, and that is all there is to do after a power cut. It is
//! only checked, and repaired, if damage was found, now or by an earlier start. What that has
//! cost somebody is in a report in `/Recovered` as well.
//!
//! Both can take minutes on a large disk, and the screen says so ([`Waiting`]).
//!
//! Somebody can have asked for a check at this start (`duffos_boot::options`). Then the
//! whole volume is looked at also if it says of itself that it is in order, and what was
//! found goes into a file in the words of the user ([`REPORT`]).
//!
//! A volume that cannot be repaired can only be read: what is written to it could take the
//! place of something that is still to be found.
//!
//! What was done stands in the log. The user hears of damage as well, once it is
//! known in which language ([`tell_the_user`]).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use duffos_desk::notices::Kind;
use duffos_desk::standard;
use duffos_fs::duff::Duff;
use duffos_fs::fat32::{Fat32, Repair, report_text};
use duffos_fs::findings::Findings;
use duffos_fs::gpt::Guid;
use duffos_fs::{FileSystem, FsError, VolumeKind, WriteMode, path, probe, words};
use duffos_guard::view::{HOMES, KEPT, KEPT_REGISTRY};
use duffos_kcore::settings::Language;
use duffos_lang::{ENGLISH, Loaded, locale, shown, tf, tr};

use super::waiting::Waiting;
use crate::boot::origin;
use crate::fs::open::{self, Device, Opened};
use crate::gui::desktop::{self, Notification};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::sync::{InitCell, Mutex};
use crate::volumes::check;
use crate::{fs, lang};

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
/// Why it could not be repaired: it is too full for that.
static IS_TOO_FULL: AtomicBool = AtomicBool::new(false);

/// The folder that a repair has made for what has lost its own, and the report in it: there
/// may have been no room for that.
static RECOVERED_IN: Mutex<Option<(String, Option<String>)>> = Mutex::new("report of a repair", None);
/// Where a repair says what it has done if it had no room for a report.
const LOG: &str = "/System/Logs/log.txt";

/// What the check has found that somebody has asked for.
static FOUND: InitCell<Result<Findings, FsError>> = InitCell::new();
/// Where the user reads about it.
pub const REPORT: &str = "/System/Logs/check.txt";
/// The folder of that file.
const REPORT_FOLDER: &str = "/System/Logs";

/// Why the volume of the system could not be opened. Without it there is no file that says so.
static NOT_OPENED: Mutex<Option<NotOpened>> = Mutex::new("root-trouble", None);

struct NotOpened {
    error: FsError,
    /// It is encrypted, and somebody has unlocked it.
    was_unlocked: bool,
}

/// A block of DuffFS, in sectors.
const BLOCK_SECTORS: u64 = 8;
/// What a DuffFS volume says that this version cannot even read.
const TOO_NEW: FsError = FsError::Unsupported("made by a newer version of DuffOS");
/// The same of what is in front of an encrypted one,
const LOCKED_BY_NEWER: FsError = FsError::Unsupported(words::KEY_AREA_UNKNOWN);
/// and what is said if nothing of that is left.
const KEYS_LOST: FsError = FsError::Corrupt(words::KEY_AREA_DAMAGED);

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
        let users = volume.list_readable(folder).map(|listing| listing.entries).unwrap_or_default();
        for user in users.into_iter().filter(|entry| entry.is_dir) {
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

/// The volume is opened once more, from the beginning: what the first time has come to does not count.
pub fn hear_anew() {
    NEWS.store(0, Ordering::Relaxed);
    IS_TOO_FULL.store(false, Ordering::Relaxed);
    *RECOVERED_IN.lock() = None;
    *NOT_OPENED.lock() = None;
}

/// The volume, or the partition table in front of it, was damaged and is in order
/// again.
pub fn was_repaired() {
    hear(REPAIRED);
}

/// The volume of the system could not be opened, because of this. `was_unlocked`: it is an
/// encrypted one, and its password was right.
pub fn was_not_opened(error: FsError, was_unlocked: bool) {
    *NOT_OPENED.lock() = Some(NotOpened { error, was_unlocked });
}

/// Tells the user what there is to know about the disk. The language they have
/// chosen stands on that very disk: so this is said once it is known, and not
/// where the repair is made.
pub fn tell_the_user() {
    tell_of_the_check();
    let news = NEWS.swap(0, Ordering::Relaxed);
    let has = |what: u8| news & what != 0;
    let read_only = tr("Your files can be read, but nothing can be saved on it.");
    let not_opened = NOT_OPENED.lock().take();
    let is_write_protected = fs::only_to_read() == Some(words::WRITE_PROTECTED);
    let was_unlocked = not_opened.as_ref().is_some_and(|why| why.was_unlocked);
    let not_opened = not_opened.map(|why| why.error);
    let (title, text) = if has(NEWER_UNREADABLE) || not_opened == Some(LOCKED_BY_NEWER) {
        let text = tr("This version cannot read it. Start the newer one.");
        (tr("The disk was made by a newer version of DuffOS"), String::from(text))
    } else if has(NEWER) {
        (tr("The disk was made by a newer version of DuffOS"), String::from(read_only))
    } else if has(DAMAGED) {
        // On a disk that is write-protected no repair can make room.
        let advice = if IS_TOO_FULL.load(Ordering::Relaxed) && !is_write_protected {
            tr("There is no room on it for a repair. Recovery can have the disk checked: then damaged files may be deleted to make room.")
        } else {
            tr("Copy them to another disk.")
        };
        (tr("The disk is damaged"), format!("{read_only} {advice}"))
    } else if is_write_protected {
        // What was repaired is so in memory alone.
        (tr("The disk is write-protected"), String::from(read_only))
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
    } else if let Some(FsError::Disk(_)) = not_opened {
        let text = tr("Your files may still be on it. Have them copied before DuffOS is installed on it again.");
        (tr("The disk with DuffOS cannot be read"), String::from(text))
    } else if not_opened == Some(KEYS_LOST) {
        let text = tr("It is encrypted, and both copies of its keys are damaged. Nobody can read your files on it.");
        (tr("The disk with DuffOS cannot be opened"), String::from(text))
    } else if was_unlocked {
        // The installation repairs no DuffOS that is encrypted, so nobody is sent there for that.
        let text = tr("It was unlocked, but your files cannot be found on it. If that stays so, install DuffOS again and restore them from a backup.");
        (tr("The disk with DuffOS cannot be used"), String::from(text))
    } else if !fs::is_mounted() {
        // The window with the prompt is all there is, and nothing in it says why. The boot
        // manager is only where DuffOS was installed.
        if origin::start().is_some_and(|start| start.options.manager) {
            let text = tr("Start the computer from the medium you installed it from, and choose Repair in Install DuffOS.");
            (tr("The disk with DuffOS cannot be used"), String::from(text))
        } else {
            let text = tr("No program can be started without it. If that stays so, write the medium anew.");
            (tr("The volume with DuffOS cannot be used"), String::from(text))
        }
    } else {
        return;
    };
    desktop::notify_as(Kind::Warning, Notification { title, text: &text });
}

/// Writes down what the check has found that somebody has asked for, and tells the user where
/// it is.
fn tell_of_the_check() {
    let Some(result) = FOUND.get() else {
        return;
    };
    let is_bad = result.as_ref().map_or(true, |findings| findings.was_damaged());
    let title = if is_bad { tr("The check of the disk has found errors") } else { tr("The disk was checked, and is in order") };
    let report = format!("{title}.\n{}\n\n{}", lang::date_and_time(locale()), check::in_words(result));
    let text = match fs::create_dir(REPORT_FOLDER) {
        Ok(()) | Err(FsError::AlreadyExists) => fs::write(REPORT, report.as_bytes(), WriteMode::Replace),
        Err(error) => Err(error),
    };
    let text = match text {
        Ok(()) => {
            log_ok!("Wrote the report of the check ({REPORT})");
            tf!("The report is in the file {path}.", path = REPORT)
        }
        Err(error) => {
            log_warn!("{REPORT} — {error}");
            tf!("The report could not be written: {error}. The log says what was found.", error = shown(&error))
        }
    };
    let kind = if is_bad { Kind::Warning } else { Kind::Info };
    desktop::notify_with_folder(kind, Notification { title, text: &text }, String::from(REPORT_FOLDER));
}

/// Whether somebody has asked for a check at this start.
fn is_check_wanted() -> bool {
    origin::start().is_some_and(|start| start.options.check)
}

/// Keeps what the check has found that somebody has asked for.
fn note(result: Result<Findings, FsError>) {
    // The volume is opened once.
    let _ = FOUND.set(result);
}

/// Opens the volume on `device`, which begins at the sector `first` of its disk, in
/// a partition of the type `declared`. What is written for the user is in `language`.
pub fn open(mut device: Device, declared: Guid, first: u64, language: Language) -> Result<Opened, FsError> {
    let declared = if declared == Guid::DUFFOS_DATA { VolumeKind::Duff } else { VolumeKind::Fat32 };
    match probe::kind_to_open(&mut device, declared) {
        VolumeKind::Fat32 => {
            let look = |volume: &mut _| {
                look_around(volume);
                is_check_wanted()
            };
            let mend = |volume: &mut _, damage| Some(repair_fat32(volume, damage, language));
            let mut waiting = Waiting::for_a_check(language);
            let mut opened = open::open_fat32(device, open::ROOT, look, &mut |now| waiting.is_at(now), mend)?;
            if is_check_wanted()
                && let Some(result) = opened.checked.take()
            {
                note(result);
            }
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
            open_duff(device, language)
        }
    }
}

/// Repairs a volume on which a check has found `damage`, and leaves a report on it. After an
/// error nothing can be changed on it.
fn repair_fat32(volume: &mut Fat32<Device>, damage: &'static str, language: Language) -> Result<Repair, FsError> {
    let was_cut_off = volume.is_in_repair();
    log_warn!("Root file system check — {damage}; repairing it");
    let loaded = lang::read_from(volume, language);
    let locale = loaded.as_ref().map_or(&ENGLISH, Loaded::locale);
    let when = lang::date_and_time(locale);
    let tr = |text: &'static str| loaded.as_ref().map_or(text, |loaded| loaded.tr(text));
    let mut waiting = Waiting::for_a_repair(language);
    let write_report = |repair: &Repair| report_text(repair, &when, &tr);
    let repair = match volume.repair(damage, &write_report, &mut |now| waiting.is_at(now)) {
        Ok(repair) => repair,
        Err(error) => {
            log_fail!("Root file system check — {error}; it was not repaired");
            return Err(error);
        }
    };
    if was_cut_off {
        hear(CUT_OFF);
    }
    open::log_fat32_repair(&repair, open::ROOT, open::has_users(volume));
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
    *RECOVERED_IN.lock() = repair.folder.clone().map(|folder| (folder, report));
    Ok(repair)
}

fn open_duff(device: Device, language: Language) -> Result<Opened, FsError> {
    let mut volume = open::open_duff(device, open::ROOT).inspect_err(|error| {
        if *error == TOO_NEW {
            hear(NEWER_UNREADABLE);
        }
    })?;
    if volume.is_newer() {
        hear(NEWER);
    }
    look_around(&mut volume);
    let why = volume.wants_repair();
    let is_to_be_looked_at = why.is_some() || is_check_wanted();
    let was_damaged = (is_to_be_looked_at && repair(&mut volume, why, language)) | volume.superblock_restored();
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
        checked: None,
    })
}

/// Repairs a volume that says it is damaged, and why, or that somebody wants to be looked
/// at. What it says to the user is in `language`. The result is whether something was wrong and
/// is in order again.
fn repair(volume: &mut Duff<Device>, why: Option<&str>, language: Language) -> bool {
    let was_cut_off = volume.is_in_repair();
    match why {
        _ if was_cut_off => log_warn!(
            "Root file system check — a repair of it was begun and not finished; what that has found is not named here once more"
        ),
        Some(why) => log_warn!("Root file system — it is damaged ({why}); repairing it"),
        None => log_info!("Root file system — somebody has asked for a check of it"),
    }
    if is_check_wanted() {
        // Whoever asks for it is told that this may be, and what is deleted stands in the
        // report. A start that nobody has asked for that deletes nothing.
        volume.may_leave_out();
    }
    let mut waiting = if why.is_some() { Waiting::for_a_repair(language) } else { Waiting::for_a_check(language) };
    let report = match volume.check(true, &mut |now| waiting.is_at(now)) {
        Ok(report) => report,
        Err(error) => {
            log_fail!("Root file system check — {error}; it was not repaired");
            IS_TOO_FULL.store(error == FsError::NoSpace, Ordering::Relaxed);
            if is_check_wanted() {
                note(Err(error));
            }
            return false;
        }
    };
    if was_cut_off {
        hear(CUT_OFF);
    }
    let lost = report.shortened.count + report.lost.count + report.left_out.count;
    let (recovered, renamed) = (report.recovered.count, report.renamed.count);
    let found_nothing = report.damage.is_none();
    if !found_nothing {
        let loaded = lang::read_from(volume, language);
        let when = lang::date_and_time(loaded.as_ref().map_or(&ENGLISH, Loaded::locale));
        let tr = |text: &'static str| loaded.as_ref().map_or(text, |loaded| loaded.tr(text));
        let left = open::leave_report(volume, &report, was_cut_off, &when, &tr);
        if let Some(path) = &left {
            log_ok!("Wrote a report of the repair ({path})");
        }
        let folder = report.folder.clone().unwrap_or_else(|| String::from("/Recovered"));
        *RECOVERED_IN.lock() = Some((folder, left));
    }
    let findings = Findings::Duff { report, is_repaired: true };
    open::log_findings(&findings, open::ROOT, open::has_users(volume));
    if is_check_wanted() {
        note(Ok(findings));
    }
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
    if renamed > 0 {
        hear(RENAMED);
    }
    true
}
