//! Opening a volume, whichever file system it has: what the volume of the system
//! ([`crate::start`]) and all others ([`crate::volumes`]) have in common. What was done
//! stands in the log.
//!
//! Either of the two can be encrypted: then the [`Device`] it is on decrypts what is read and
//! encrypts what is written, and neither knows of it.
//!
//! **FAT32** has a mark that says it is in use. If the power went, the whole volume is
//! checked, and what a power cut leaves is cleaned up. What to do if more than that is wrong
//! says whoever opens it. **DuffFS** has a journal: opening it completes what was under way,
//! and that is all there is to do after a power cut.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;

use duffos_crypt::{Encrypted, Xts};
use duffos_fs::block::{BlockDevice, BlockError, Partition};
use duffos_fs::duff::{self, Duff, DuffReport, Paths};
use duffos_fs::fat32::{CheckReport, Fat32, Repair, Rescue};
use duffos_fs::findings::Findings;
use duffos_fs::shelter::Sheltered;
use duffos_fs::{FileSystem, FsError, path};
use duffos_guard::view::{FOLDERS_OF_USERS, is_of_a_user};

use super::AnyVolume;
use crate::drivers::disk::DiskRef;
use crate::klog::{log_fail, log_info, log_ok, log_warn};

/// Where a volume is. If its disk is write-protected, what opening the volume puts in order is so
/// in memory alone.
pub type Device = Sheltered<Place>;

/// The part of a disk that begins at the sector `first`, for a volume that is encrypted like that,
/// if it is.
pub fn device(disk: DiskRef, first: u64, sectors: u64, encryption: Option<&Encryption>) -> Result<Device, BlockError> {
    let is_write_protected = disk.is_write_protected();
    let part = Partition::new(disk, first, sectors)?;
    let place = match encryption {
        None => Place::Plain(part),
        Some(Encryption { cipher, first, sectors }) => {
            Place::Encrypted(Encrypted::with_cipher(part, cipher.clone(), (*first, *sectors))?)
        }
    };
    Ok(Sheltered::new(place, is_write_protected))
}

/// What is under the file system: a part of a disk.
pub enum Place {
    Plain(Partition<DiskRef>),
    /// What it holds is encrypted, and here is the key. That is wiped when this goes.
    Encrypted(Encrypted<Partition<DiskRef>>),
}

/// How a volume is encrypted: the cipher between the file system and the disk, and which sectors it
/// is for, counted from the beginning of the partition. The key is there as long as anybody has one
/// of these: whoever may have to open the volume once more, and the report of a panic, which is
/// written past the file system and must not be written past this.
#[derive(Clone)]
pub struct Encryption {
    pub cipher: Arc<Xts>,
    /// The first sector of what is encrypted, and how many there are.
    pub first: u64,
    pub sectors: u64,
}

impl BlockDevice for Place {
    fn sector_count(&self) -> u64 {
        match self {
            Place::Plain(part) => part.sector_count(),
            Place::Encrypted(volume) => volume.sector_count(),
        }
    }

    fn native_sector_bytes(&self) -> u32 {
        match self {
            Place::Plain(part) => part.native_sector_bytes(),
            Place::Encrypted(volume) => volume.native_sector_bytes(),
        }
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        match self {
            Place::Plain(part) => part.read(lba, buffer),
            Place::Encrypted(volume) => volume.read(lba, buffer),
        }
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        match self {
            Place::Plain(part) => part.write(lba, data),
            Place::Encrypted(volume) => volume.write(lba, data),
        }
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        match self {
            Place::Plain(part) => part.flush(),
            Place::Encrypted(volume) => volume.flush(),
        }
    }
}

/// So many of the paths that a repair is about are in the log, of each kind.
const MOST_PATHS: usize = 10;
/// What the log says of those.
const SHORTENED: &str = "was damaged and has lost its end";
const LOST: &str = "has lost something that was in it";
const RECOVERED: &str = "has lost its folder";
const RENAMED: &str = "has another name now";
const LEFT_OUT: &str = "was damaged and is deleted: there was no room for the repair without that";

/// Says in the log what is so on a disk that is write-protected, before anything on it is opened.
pub fn log_write_protection(called: Called<'_>) {
    log_info!(
        "{} — its disk is write-protected: it can be read, and what has to be put in order on it is so in memory alone",
        called.first
    );
}

/// What the log calls a volume, at the beginning of a sentence and inside of one.
#[derive(Clone, Copy)]
pub struct Called<'a> {
    pub first: &'a str,
    pub inside: &'a str,
}

/// The volume of the system.
pub const ROOT: Called<'static> = Called {
    first: "Root file system",
    inside: "root file system",
};

/// A volume that is open.
pub struct Opened {
    pub volume: Box<AnyVolume>,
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
    /// What a check of a FAT32 volume has found, if opening it was a reason for one. Not of
    /// one that is damaged and that nobody wants to be repaired.
    pub checked: Option<Result<Findings, FsError>>,
}

/// Opens a FAT32 volume, and checks it if it was not unmounted, if `look` comes across
/// damage in what it reads, or if that says that somebody wants a check in any case; `say` is
/// told how far that is, in thousandths. If the check finds damage, `mend` says what came of a
/// repair, or that there was none.
pub fn open_fat32(
    device: Device,
    called: Called<'_>,
    look: impl FnOnce(&mut Fat32<Device>) -> bool,
    say: &mut dyn FnMut(u32),
    mend: impl FnOnce(&mut Fat32<Device>, &'static str) -> Option<Result<Repair, FsError>>,
) -> Result<Opened, FsError> {
    let (mut volume, rescue) = Fat32::open(device, super::clock)?;
    // Whether the disk has done what it was told, and whether nothing is damaged
    // any more.
    let mut disk_works = rescue.as_ref().is_none_or(|rescue| report_rescue(rescue, called));
    let mut was_damaged = rescue.is_some();
    let mut sound = true;
    let mut checked = None;
    let is_wanted = !volume.was_dirty() && look(&mut volume);
    if volume.was_dirty() || volume.has_seen_damage() || is_wanted {
        if volume.is_in_repair() {
            log_warn!("{} — a repair of it was begun and not finished; checking it", called.first);
        } else if !volume.was_dirty() && volume.has_seen_damage() {
            log_warn!("{} — something on it is damaged; checking it", called.first);
        } else if is_wanted {
            log_info!("{} — somebody has asked for a check of it", called.first);
        } else if rescue.is_none() {
            log_warn!("{} — it was not unmounted cleanly; checking it", called.first);
        }
        match volume.check_and_say(say) {
            Ok(report) => {
                if let Some(rescue) = &report.rescue {
                    was_damaged = true;
                    disk_works &= report_rescue(rescue, called);
                }
                let report = CheckReport { rescue: report.rescue.or(rescue), ..report };
                match report.damage {
                    None => {
                        log_fat32_check(&report, called);
                        checked = Some(Ok(Findings::Fat32(report)));
                    }
                    Some(damage) => {
                        let repair = mend(&mut volume, damage);
                        sound = matches!(repair, Some(Ok(_)));
                        was_damaged |= sound;
                        disk_works &= sound;
                        checked = repair.map(|repair| Ok(Findings::DamagedFat32 { damage, report, repair, is_repaired: sound }));
                    }
                }
            }
            Err(error) => {
                disk_works = false;
                log_fail!("{} check — {error}", called.first);
                checked = Some(Err(error));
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
        checked,
    })
}

/// Says in the log what the check of a FAT32 volume without damage has cleaned up.
fn log_fat32_check(report: &CheckReport, called: Called<'_>) {
    log_ok!(
        "Checked {} ({} files, {} folders; freed {} lost clusters, cleared {} stray name entries, removed {} names left by renaming, repaired {} FAT sectors)",
        called.inside,
        report.files,
        report.folders,
        report.reclaimed_clusters,
        report.orphaned_slots,
        report.second_names,
        report.mirrored_sectors
    );
}

/// Whether there are, or were, accounts on the computer whose volume this is.
pub fn has_users(volume: &mut (impl FileSystem + ?Sized)) -> bool {
    FOLDERS_OF_USERS.iter().any(|folder| volume.metadata(folder).is_ok())
}

/// Says in the log what the repair of a FAT32 volume has done. If the volume [`has_users`]
/// their files are not named.
pub fn log_fat32_repair(repair: &Repair, called: Called<'_>, has_users: bool) {
    log_ok!(
        "Repaired {} ({} files, {} folders; {} shortened, {} lost, {} copied, {} moved to {}, {} renamed)",
        called.inside,
        repair.files,
        repair.folders,
        repair.shortened.count,
        repair.lost.count,
        repair.copied.count,
        repair.recovered.count,
        repair.folder.as_deref().unwrap_or("/Recovered"),
        repair.renamed.count
    );
    log_paths(&repair.shortened, SHORTENED, has_users);
    log_paths(&repair.lost, LOST, has_users);
    log_paths(&repair.copied, "had a part in common with another file; one of the two is damaged", has_users);
    log_paths(&repair.recovered, RECOVERED, has_users);
    log_paths(&repair.renamed, RENAMED, has_users);
}

/// What the report of a repair is called, in the folder with what was lost. The name is the
/// same in every language, for the log to name it.
pub const REPORT: &str = "report.txt";

/// Where the report is that a repair of a FAT32 volume has left. `None` if there was no room
/// for one.
pub fn report_of_repair(volume: &mut AnyVolume, repair: &Repair) -> Option<String> {
    let path = path::join(repair.folder.as_ref()?, REPORT);
    volume.metadata(&path).is_ok().then_some(path)
}

/// Leaves a report on a DuffFS volume that was just repaired, in the language of `tr`, and
/// returns where. `None` if nobody has lost anything, or if there was no room for one.
pub fn leave_report<'a>(
    volume: &mut AnyVolume,
    report: &DuffReport,
    was_cut_off: bool,
    when: &str,
    tr: &dyn Fn(&'static str) -> &'a str,
) -> Option<String> {
    duff::leave_report(volume, report, &duff::report_text(report, was_cut_off, when, tr))
}

/// Says in the log what was damaged on a FAT32 volume and taken from its second
/// copy. The result is whether everything is in order again.
fn report_rescue(rescue: &Rescue, called: Called<'_>) -> bool {
    let done = match rescue.not_put_back {
        None => String::from("was used and put in its place"),
        Some(error) if rescue.boot_sector && rescue.fat => {
            // The boot sector may be in its place already.
            format!("is used, but not all is in its place: {error}")
        }
        Some(error) => format!("is used, but could not be put in its place: {error}"),
    };
    if rescue.boot_sector {
        log_warn!("{} — its boot sector is damaged; the copy of it {done}", called.first);
    }
    if rescue.fat {
        log_warn!("{} — its file allocation table is damaged; the second copy {done}", called.first);
    }
    rescue.not_put_back.is_none()
}

/// Opens a DuffFS volume. Whether it is damaged is for the caller to ask it.
pub fn open_duff(device: Device, called: Called<'_>) -> Result<Duff<Device>, FsError> {
    let volume = Duff::mount(device, super::clock)?;
    match volume.replayed() {
        0 => {}
        1 => log_info!("{} — it was not unmounted cleanly; 1 change was completed from its journal", called.first),
        changes => {
            log_info!(
                "{} — it was not unmounted cleanly; {changes} changes were completed from its journal",
                called.first
            );
        }
    }
    if volume.is_newer() {
        log_warn!(
            "{} — it was made by a newer version of DuffOS: it can be read, and nothing is changed on it",
            called.first
        );
    }
    Ok(volume)
}

/// Says that a superblock was put in its place again.
pub fn log_superblock(called: Called<'_>) {
    log_warn!("{} — one of its two superblocks was damaged; it was written again from the other one", called.first);
}

/// Says in the log what a check has found and a repair has done. If the volume [`has_users`]
/// their files are not named.
pub fn log_findings(findings: &Findings, called: Called<'_>, has_users: bool) {
    let report = match findings {
        Findings::Fat32(report) => {
            if let Some(rescue) = &report.rescue {
                report_rescue(rescue, called);
            }
            return log_fat32_check(report, called);
        }
        Findings::DamagedFat32 { damage, report, repair, is_repaired } => {
            if let Some(rescue) = &report.rescue {
                report_rescue(rescue, called);
            }
            return match repair {
                Ok(repair) if *is_repaired => log_fat32_repair(repair, called, has_users),
                Ok(repair) => log_warn!(
                    "{} check — it is damaged ({damage}); a repair would shorten {} files, lose something in {} folders, copy {}, move {} things to {} and rename {}",
                    called.first,
                    repair.shortened.count,
                    repair.lost.count,
                    repair.copied.count,
                    repair.recovered.count,
                    repair.folder.as_deref().unwrap_or("/Recovered"),
                    repair.renamed.count
                ),
                Err(error) => log_fail!("{} check — it is damaged ({damage}), and cannot be repaired: {error}", called.first),
            };
        }
        Findings::Duff { report, .. } => report,
    };
    let (files, folders) = (report.files, report.folders);
    let Some(damage) = report.damage else {
        return log_ok!("Checked {} ({files} files, {folders} folders; nothing is wrong with it)", called.inside);
    };
    if findings.is_damaged() {
        if report.has_no_room {
            log_warn!("{} check — there is no room for a repair", called.first);
        } else if report.left_out.count > 0 {
            log_warn!(
                "{} check — there is only room for a repair if {} damaged files are deleted",
                called.first,
                report.left_out.count
            );
        }
        return log_warn!(
            "{} check — it is damaged ({damage}); a repair would shorten {} files, lose something in {} folders, move {} things to /Recovered and rename {}",
            called.first,
            report.shortened.count,
            report.lost.count,
            report.recovered.count,
            report.renamed.count
        );
    }
    log_ok!(
        "Repaired {} ({files} files, {folders} folders; {} shortened, {} lost, {} moved to /Recovered, {} renamed)",
        called.inside,
        report.shortened.count,
        report.lost.count,
        report.recovered.count,
        report.renamed.count
    );
    log_paths(&report.shortened, SHORTENED, has_users);
    log_paths(&report.lost, LOST, has_users);
    log_paths(&report.left_out, LEFT_OUT, has_users);
    log_paths(&report.recovered, RECOVERED, has_users);
    log_paths(&report.renamed, RENAMED, has_users);
}

/// Names in the log what a repair has done something to.
fn log_paths(paths: &Paths, what: &str, has_users: bool) {
    let named = paths.first.len().min(MOST_PATHS);
    for path in &paths.first[..named] {
        // Everybody can read the log.
        let path = if is_of_a_user(path, has_users) { "a file of a user" } else { path.as_str() };
        log_warn!("Repaired: {path} {what}");
    }
    // Of some it is not known what they were called.
    match paths.count as usize - named {
        0 => {}
        more => log_warn!("Repaired: {more} that are not named here ({what})"),
    }
}
