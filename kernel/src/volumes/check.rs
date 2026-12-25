//! Looking for damage on a volume that is open, and repairing it. That can take minutes, so
//! a task does it, and whoever has asked for it sees how far it is ([`super::Info`]) and
//! reads in the end what was found ([`report`]).
//!
//! One volume is checked at a time: a check takes much memory, and what it is about is
//! mostly the disk.

use alloc::string::String;
use alloc::sync::Arc;
use core::sync::atomic::Ordering;

use duffos_abi::volume::MAX_REPORT_BYTES;
use duffos_fs::duff::{DuffReport, Paths};
use duffos_fs::fat32::CheckReport;
use duffos_fs::findings::Findings;
use duffos_fs::FsError;
use duffos_lang::{Word, shown, tf, tr};

use super::{PULLED_OUT, Volume, by_id};
use crate::fs;
use crate::fs::open::{Called, log_findings};
use crate::klog::{log_fail, log_info};
use crate::sync::Mutex;
use crate::task::{self, TaskId};

/// How long the task of the check before is waited for. It has nothing left to do by then.
const TASK_END_MS: u64 = 1_000;
/// Room that is kept at the end of a report for how much there is that it does not say.
const ROOM_FOR_MORE: usize = 200;

/// What came of a check.
pub struct Report {
    /// Whether it was to repair what it finds.
    repair: bool,
    result: Result<Findings, FsError>,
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
    let mut checker = CHECKER.lock();
    if let Some(before) = *checker
        && !task::join(before, 0)
        && (super::is_any_busy() || !task::join(before, TASK_END_MS))
    {
        return Err(FsError::InUse);
    }
    *checker = None;
    volume.progress.store(0, Ordering::Relaxed);
    // From here on nobody waits for the volume any more. Whoever does already has it first.
    volume.is_busy.store(true, Ordering::Release);
    let own = volume.clone();
    match task::spawn("check", move || look_for_damage(&own, repair)) {
        Ok(task) => {
            *checker = Some(task);
            // Whoever shows the volume is to show that, and nothing of what is on it.
            fs::note_change();
        }
        Err(_) => {
            volume.is_busy.store(false, Ordering::Release);
            return Err(FsError::NoMemory);
        }
    }
    Ok(())
}

/// The task that checks a volume.
fn look_for_damage(volume: &Arc<Volume>, repair: bool) {
    let path = volume.path();
    log_info!("{} {path}", if repair { "Repairing" } else { "Checking" });
    let result = {
        let mut mounted = volume.mounted.lock();
        match mounted.as_mut() {
            // Somebody stood in line for it already, and has closed it.
            None => None,
            Some(mounted) => {
                let mut say = |now| volume.progress.store(now, Ordering::Relaxed);
                let (result, _) = mounted.change(|volume| volume.inspect(repair, &mut say));
                // What could not be read is no damage if the disk was pulled out meanwhile.
                let result = if volume.disk.is_gone() { Err(PULLED_OUT) } else { result };
                // What it has found the one who has asked for it is told.
                mounted.damage_is_told();
                if let Ok(findings) = &result {
                    volume.has_damage.store(findings.is_damaged(), Ordering::Relaxed);
                }
                volume.note_facts(mounted);
                Some(result)
            }
        }
    };
    match &result {
        Some(Ok(findings)) => log_findings(findings, Called { first: &path, inside: &path }),
        Some(Err(error)) => log_fail!("{path} check — {error}"),
        None => log_info!("{path} was closed before the check of it has begun"),
    }
    *volume.report.lock() = result.map(|result| Report { repair, result });
    volume.is_busy.store(false, Ordering::Release);
    fs::note_change();
    super::wake_task();
}

/// What the last check of a volume has found, a line for each thing, in the language of the
/// user. Fails if there was none since it was opened.
pub fn report(id: u32) -> Result<String, FsError> {
    let volume = by_id(id)?;
    let report = volume.report.lock();
    let report = report.as_ref().ok_or(FsError::NotFound)?;
    let mut lines = Lines { text: String::new(), left_out: 0 };
    match &report.result {
        Err(error) => lines.add(&tf!("The check was broken off: {error}.", error = shown(error))),
        Ok(Findings::Fat32(found)) => tell_fat32(&mut lines, found, report.repair),
        Ok(Findings::Duff { report, is_repaired }) => tell_duff(&mut lines, report, *is_repaired),
    }
    Ok(lines.finish())
}

/// The text of a report, which has an end.
struct Lines {
    text: String,
    left_out: u32,
}

impl Lines {
    fn add(&mut self, line: &str) {
        if self.left_out > 0 || self.text.len() + line.len() + 1 > MAX_REPORT_BYTES - ROOM_FOR_MORE {
            self.left_out += 1;
            return;
        }
        self.text += line;
        self.text.push('\n');
    }

    /// Adds a line for each path, and one for how many more there are.
    fn add_paths(&mut self, paths: &Paths, line: fn(&str) -> String, more: fn(u32) -> String) {
        for path in &paths.first {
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

fn tell_fat32(lines: &mut Lines, found: &CheckReport, repair: bool) {
    if let Some(damage) = found.damage {
        lines.add(&tf!("The volume is damaged ({what}).", what = shown(&Word(damage))));
        lines.add(if repair {
            tr("DuffOS cannot repair a volume of this format. Copy the files that can still be read to another disk.")
        } else {
            tr("Nothing was changed on it. Copy the files that can still be read to another disk.")
        });
        return;
    }
    tell_that_it_is_sound(lines, found.files, found.folders);
    if found.reclaimed_clusters > 0 {
        lines.add(&tf!("Room that belonged to no file is free again (clusters: {count}).", count = found.reclaimed_clusters));
    }
    let leftovers = found.orphaned_slots + found.second_names;
    if leftovers > 0 {
        lines.add(&tf!("Names that led to nothing, or to a file with another name, are gone ({count}).", count = leftovers));
    }
    if found.mirrored_sectors > 0 || found.rescue.is_some() {
        lines.add(tr("The copies of the file allocation table were not the same, and are now."));
    }
}

fn tell_duff(lines: &mut Lines, found: &DuffReport, is_repaired: bool) {
    let Some(damage) = found.damage else {
        return tell_that_it_is_sound(lines, found.files, found.folders);
    };
    if is_repaired {
        lines.add(tr("The volume was damaged and has been repaired."));
    } else {
        lines.add(&tf!("The volume is damaged ({what}).", what = shown(&Word(damage))));
        lines.add(tr("Nothing can be saved on it until it was repaired. A repair would do this:"));
    }
    lines.add_paths(&found.shortened, |path| tf!("{path}: the end is lost.", path = path), |count| {
        tf!("The end is also lost of files without a name here: {count}.", count = count)
    });
    lines.add_paths(&found.lost, |path| tf!("{path}: something that was in it is lost.", path = path), |count| {
        tf!("Also lost, and nobody knows from where: {count}.", count = count)
    });
    lines.add_paths(&found.recovered, |path| tf!("{path}: is here because its folder is gone.", path = path), |count| {
        tf!("More things in /Recovered: {count}.", count = count)
    });
    lines.add_paths(&found.renamed, |path| tf!("{path}: has this name now.", path = path), |count| {
        tf!("More things with another name: {count}.", count = count)
    });
    if [&found.shortened, &found.lost, &found.recovered, &found.renamed].iter().all(|paths| paths.count == 0) {
        lines.add(tr("No file is concerned."));
    }
}
