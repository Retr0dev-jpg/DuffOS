//! Looking for damage on a volume that is open, and repairing it. That can take minutes, so
//! a task does it, and whoever has asked for it sees how far it is ([`super::Info`]) and
//! reads in the end what was found ([`report`]).
//!
//! One volume is checked at a time: a check takes much memory, and what it is about is
//! mostly the disk.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use core::sync::atomic::Ordering;

use duffos_abi::volume::MAX_REPORT_BYTES;
use duffos_fs::duff::Paths;
use duffos_fs::fat32::{CheckReport, Repair, Rescue, report_text};
use duffos_fs::findings::Findings;
use duffos_fs::FsError;
use duffos_guard::view::is_of_a_user;
use duffos_lang::{Word, locale, shown, tf, tr};

use super::{PULLED_OUT, Volume, by_id};
use crate::fs;
use crate::fs::open::{Called, has_users, leave_report, log_findings, report_of_repair};
use crate::klog::{log_fail, log_info, log_ok};
use crate::lang;
use crate::sync::Mutex;
use crate::task::{self, TaskId};
use crate::user::files;
use crate::users;

/// How long the task of the check before is waited for. It has nothing left to do by then.
const TASK_END_MS: u64 = 1_000;
/// The folder that a repair makes for what has lost its own.
const RECOVERED: &str = "/Recovered";
/// Room that is kept at the end of a report for how much there is that it does not say.
const ROOM_FOR_MORE: usize = 200;

/// What came of a check.
pub struct Report {
    result: Result<Findings, FsError>,
    /// The report that a repair has left on the volume, if it has.
    left: Option<String>,
    /// Whether it was to repair the volume.
    repairs: bool,
}

impl Report {
    /// Whether it names damaged files that a repair would delete to have room. Whoever has a
    /// volume repaired after he was told that has agreed to it.
    fn names_what_has_to_go(&self) -> bool {
        matches!(&self.result, Ok(Findings::Duff { report, is_repaired: false }) if report.left_out.count > 0)
    }
}

/// The task that makes a check, or has made the last one.
static CHECKER: Mutex<Option<TaskId>> = Mutex::new("volume-checker", None);

/// Begins to look for damage on a volume that is open, and with `repair` to repair it.
/// Returns at once.
pub fn check(id: u32, repair: bool) -> Result<(), FsError> {
    let volume = by_id(id)?;
    if !volume.is_open() {
        return Err(FsError::NotMounted);
    }
    if repair && volume.disk.is_write_protected() {
        return Err(fs::WRITE_PROTECTED);
    }
    let mut checker = CHECKER.lock();
    if let Some(before) = *checker
        && !task::join(before, 0)
        && (super::is_any_busy() || !task::join(before, TASK_END_MS))
    {
        return Err(FsError::InUse);
    }
    *checker = None;
    let may_leave_out = repair && volume.report.lock().as_ref().is_some_and(Report::names_what_has_to_go);
    volume.progress.store(0, Ordering::Relaxed);
    // From here on nobody waits for the volume any more. Whoever does already has it first.
    volume.is_busy.store(true, Ordering::Release);
    // A repair may cost a file its end, its name or its folder.
    if repair && files::open_on(id).is_some() {
        volume.is_busy.store(false, Ordering::Release);
        return Err(FsError::InUse);
    }
    let own = volume.clone();
    match task::spawn("check", move || look_for_damage(&own, repair, may_leave_out)) {
        Ok(task) => {
            *checker = Some(task);
            // Whoever shows the volume is to show that, and nothing of what is on it.
            fs::note_change();
        }
        Err(_) => {
            drop(checker);
            volume.is_checked();
            return Err(FsError::NoMemory);
        }
    }
    Ok(())
}

/// The task that checks a volume.
fn look_for_damage(volume: &Arc<Volume>, repair: bool, may_leave_out: bool) {
    let path = volume.path();
    log_info!("{} {path}", if repair { "Repairing" } else { "Checking" });
    let result = {
        let mut mounted = volume.mounted.lock();
        match mounted.as_mut() {
            // Somebody stood in line for it already, and has closed it.
            None => None,
            // Somebody was about to open a file when the repair was asked for.
            Some(_) if repair && files::open_on(volume.id).is_some() => Some(Err(FsError::InUse)),
            Some(mounted) => {
                let mut say = |now| volume.progress.store(now, Ordering::Relaxed);
                let when = lang::date_and_time(locale());
                let write_report = |repair: &Repair| report_text(repair, &when, &|text| tr(text));
                let (result, _) = mounted.look_into(|volume| {
                    if may_leave_out {
                        volume.may_leave_out();
                    }
                    let was_cut_off = volume.was_repair_cut_off();
                    let result = volume.inspect(if repair { Some(&write_report) } else { None }, &mut say);
                    let left = match &result {
                        Ok(Findings::DamagedFat32 { repair: Ok(repair), is_repaired: true, .. }) => {
                            report_of_repair(volume, repair)
                        }
                        Ok(Findings::Duff { report, is_repaired: true }) if report.damage.is_some() => {
                            leave_report(volume, report, was_cut_off, &when, &|text| tr(text))
                        }
                        _ => None,
                    };
                    result.map(|findings| (findings, left, has_users(volume)))
                });
                // What could not be read is no damage if the disk was pulled out meanwhile.
                let result = if volume.disk.is_gone() { Err(PULLED_OUT) } else { result };
                // What it has found the one who has asked for it is told.
                mounted.damage_is_told();
                volume.note_facts(mounted);
                Some(result)
            }
        }
    };
    match &result {
        Some(Ok((findings, left, has_users))) => {
            log_findings(findings, Called { first: &path, inside: &path }, *has_users);
            if let Some(left) = left {
                log_ok!("Wrote a report of the repair ({path}{left})");
            }
        }
        Some(Err(error)) => log_fail!("{path} check — {error}"),
        None => log_info!("{path} was closed before the check of it has begun"),
    }
    *volume.report.lock() = result.map(|result| match result {
        Ok((findings, left, _)) => Report { result: Ok(findings), left, repairs: repair },
        Err(error) => Report { result: Err(error), left: None, repairs: repair },
    });
    volume.is_checked();
    fs::note_change();
    super::wake_task();
}

/// What the last check of a volume has found, a line for each thing, in the language of the
/// user. Fails if there was none since it was opened.
pub fn report(id: u32) -> Result<String, FsError> {
    let volume = by_id(id)?;
    let report = volume.report.lock();
    let report = report.as_ref().ok_or(FsError::NotFound)?;
    let mut lines = Lines::new();
    match report.result {
        Err(FsError::NoSpace) if report.repairs => {
            lines.add(tr("There is not enough room on the volume for the repair, and nothing was changed."));
            lines.add(tr("A check says whether damaged files can be deleted to make room. Another repair does it then."));
        }
        _ => tell(&mut lines, &report.result),
    }
    if let Some(left) = &report.left {
        lines.add(&tf!("A report of the repair is in the file {path}.", path = format!("{}{left}", volume.path())));
    }
    Ok(lines.finish())
}

/// The same for the volume of the system, which was checked and repaired when the system
/// started. This goes into a file that everybody can read, and what the files of a user are
/// called is his own affair.
pub fn in_words(result: &Result<Findings, FsError>) -> String {
    let mut lines = Lines { hides_users: true, ..Lines::new() };
    match result {
        Err(FsError::NoSpace) => {
            lines.add(tr("There is not enough room on the volume for the repair, and nothing was changed."));
            lines.add(tr("Copy the files that can still be read to another disk."));
        }
        _ => tell(&mut lines, result),
    }
    lines.finish()
}

fn tell(lines: &mut Lines, result: &Result<Findings, FsError>) {
    match result {
        Err(error) => lines.add(&tf!("The check was broken off: {error}.", error = shown(error))),
        Ok(Findings::Fat32(found)) => tell_what_was_cleaned_up(lines, found),
        Ok(Findings::DamagedFat32 { damage, repair: Err(error), .. }) => {
            tell_that_it_is_damaged(lines, damage);
            lines.add(&tf!("It cannot be repaired: {error}.", error = shown(error)));
            lines.add(tr("Copy the files that can still be read to another disk."));
        }
        Ok(Findings::DamagedFat32 { damage, repair: Ok(repair), is_repaired, .. }) => {
            tell_what_is_done(lines, damage, *is_repaired, &Changes {
                shortened: &repair.shortened,
                lost: &repair.lost,
                left_out: &Paths::default(),
                copied: &repair.copied,
                recovered: &repair.recovered,
                folder: repair.folder.as_deref().unwrap_or(RECOVERED),
                renamed: &repair.renamed,
            });
        }
        Ok(Findings::Duff { report: found, is_repaired }) => match found.damage {
            None => tell_that_it_is_sound(lines, found.files, found.folders),
            Some(damage) if found.has_no_room => {
                tell_that_it_is_damaged(lines, damage);
                lines.add(tr("There is not enough room on it for a repair."));
                lines.add(tr("Copy the files that can still be read to another disk."));
            }
            Some(damage) => tell_what_is_done(lines, damage, *is_repaired, &Changes {
                shortened: &found.shortened,
                lost: &found.lost,
                left_out: &found.left_out,
                copied: &Paths::default(),
                recovered: &found.recovered,
                folder: found.folder.as_deref().unwrap_or(RECOVERED),
                renamed: &found.renamed,
            }),
        },
    }
}

/// The text of a report, which has an end.
struct Lines {
    text: String,
    left_out: u32,
    /// The files of users are not named.
    hides_users: bool,
}

impl Lines {
    fn new() -> Self {
        Self { text: String::new(), left_out: 0, hides_users: false }
    }

    fn add(&mut self, line: &str) {
        if self.left_out > 0 || self.text.len() + line.len() + 1 > MAX_REPORT_BYTES - ROOM_FOR_MORE {
            self.left_out += 1;
            return;
        }
        self.text += line;
        self.text.push('\n');
    }

    /// Adds a line for each path, and one for how many more there are.
    fn add_paths(&mut self, paths: &Paths, line: fn(&str) -> String, more: impl Fn(u32) -> String) {
        for path in &paths.first {
            let path = if self.hides_users && is_of_a_user(path, users::has_accounts()) { tr("a file of a user") } else { path };
            self.add(&line(path));
        }
        match paths.count - paths.first.len() as u32 {
            0 => {}
            count => self.add(&more(count)),
        }
    }

    fn finish(mut self) -> String {
        if self.left_out > 0 {
            self.text += &tf!("There are {count} lines more than fit here.", count = self.left_out);
            self.text.push('\n');
        }
        self.text
    }
}

/// How much was looked at, if nothing is wrong with it.
fn tell_that_it_is_sound(lines: &mut Lines, files: u32, folders: u32) {
    lines.add(&tf!("No errors were found (files: {files}, folders: {folders}).", files = files, folders = folders));
}

fn tell_that_it_is_damaged(lines: &mut Lines, damage: &'static str) {
    lines.add(&tf!("The volume is damaged ({what}).", what = shown(&Word(damage))));
}

/// What was done on a FAT32 volume that is in order now.
fn tell_what_was_cleaned_up(lines: &mut Lines, found: &CheckReport) {
    match found.rescue {
        None => tell_that_it_is_sound(lines, found.files, found.folders),
        Some(Rescue { boot_sector, not_put_back, .. }) => {
            if let Some(error) = not_put_back {
                let text = tf!(
                    "The volume is damaged. The copy of what is damaged is used, but it could not be put in its place: {error}.",
                    error = shown(&error)
                );
                lines.add(&text);
            } else {
                lines.add(tr("The volume was damaged and has been repaired."));
            }
            if boot_sector {
                lines.add(tr("Its first sector was lost. There is a copy of it."));
            }
            lines.add(tr("No file is concerned."));
        }
    }
    if found.reclaimed_clusters > 0 {
        lines.add(&tf!("Room that belonged to no file is free again (clusters: {count}).", count = found.reclaimed_clusters));
    }
    let leftovers = found.orphaned_slots + found.second_names;
    if leftovers > 0 {
        lines.add(&tf!("Names that led to nothing, or to a file with another name, are gone ({count}).", count = leftovers));
    }
    if found.mirrored_sectors > 0 || found.rescue.is_some_and(|rescue| rescue.fat) {
        lines.add(tr("The copies of the file allocation table were not the same, and are now."));
    }
}

/// What a repair changes, whichever file system it is for.
struct Changes<'a> {
    shortened: &'a Paths,
    lost: &'a Paths,
    /// What has to go to make room for the rest.
    left_out: &'a Paths,
    copied: &'a Paths,
    recovered: &'a Paths,
    /// Where that is.
    folder: &'a str,
    renamed: &'a Paths,
}

/// What a repair has done about damage, or would do.
fn tell_what_is_done(lines: &mut Lines, damage: &'static str, is_repaired: bool, changes: &Changes<'_>) {
    if is_repaired {
        lines.add(tr("The volume was damaged and has been repaired."));
    } else {
        tell_that_it_is_damaged(lines, damage);
        lines.add(tr("Nothing can be saved on it until it was repaired. A repair would do this:"));
    }
    let Changes { shortened, lost, left_out, copied, recovered, folder, renamed } = *changes;
    lines.add_paths(shortened, |path| tf!("{path}: the end is lost.", path = path), |count| {
        tf!("The end is also lost of files without a name here: {count}.", count = count)
    });
    lines.add_paths(lost, |path| tf!("{path}: something that was in it is lost.", path = path), |count| {
        tf!("Also lost, and nobody knows from where: {count}.", count = count)
    });
    let is_deleted: fn(&str) -> String = match is_repaired {
        true => |path| tf!("{path}: was damaged and is deleted, for the repair needed its room.", path = path),
        false => |path| tf!("{path}: is damaged and would be deleted, for the repair needs its room.", path = path),
    };
    lines.add_paths(left_out, is_deleted, |count| tf!("More damaged files that have to go for the repair: {count}.", count = count));
    lines.add_paths(copied, |path| tf!("{path}: another file had the same part. In one of the two it is wrong.", path = path), |count| {
        tf!("More files that had a part in common with another one: {count}.", count = count)
    });
    lines.add_paths(recovered, |path| tf!("{path}: is here because its folder is gone.", path = path), |count| {
        tf!("More things in {folder}: {count}.", folder = folder, count = count)
    });
    lines.add_paths(renamed, |path| tf!("{path}: has this name now.", path = path), |count| {
        tf!("More things with another name: {count}.", count = count)
    });
    if [shortened, lost, left_out, copied, recovered, renamed].iter().all(|paths| paths.count == 0) {
        lines.add(tr("No file is concerned."));
    }
}
