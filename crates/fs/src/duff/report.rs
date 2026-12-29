//! The report that stays on a volume after a repair, for whoever has lost something. The log
//! names ten of the things a repair is about at most, and no file of a user.

use alloc::format;
use alloc::string::String;

use duffos_lang::t;

use super::DuffReport;
use crate::path::{self, RECOVERED};
use crate::repaired::{Repaired, text};
use crate::{Access, FileSystem, FsError, WriteMode};

/// The report in the folder [`RECOVERED`]: this, or `report 2.txt` and so on.
const NAME: &str = "report";
const ENDING: &str = "txt";
/// So many names are tried for the folder and for the report.
const TRIES: u32 = 99;

impl DuffReport {
    /// Whether there is something that somebody could miss, or look for in vain.
    pub fn has_changed_something(&self) -> bool {
        [&self.shortened, &self.lost, &self.left_out, &self.recovered, &self.renamed].iter().any(|paths| paths.count > 0)
    }
}

/// The text of the report. `when` says when the repair was made, and `tr` gives a text in the
/// language of the reader, as `when` is. `was_cut_off` says that an earlier repair had begun
/// and not come to its end.
pub fn report_text<'a>(
    report: &DuffReport,
    was_cut_off: bool,
    when: &str,
    tr: &dyn Fn(&'static str) -> &'a str,
) -> String {
    let lists = [
        (&report.shortened, t!("These files have lost their end, or everything that was in them:")),
        (&report.lost, t!("Something that was in these folders is not in them any more:")),
        (&report.left_out, t!("These files were damaged and are deleted, for the repair needed their room:")),
        (&report.recovered, t!("The folder of these is gone. They are here now:")),
        (&report.renamed, t!("These had a name that cannot be used, or that something else has. This is the new one:")),
    ];
    let advice = t!("What you still need of that can go back to its place; the rest can be deleted.");
    let repaired = Repaired {
        damage: report.damage,
        was_cut_off,
        lists: &lists,
        advice: (report.recovered.count > 0).then_some(advice),
    };
    text(&repaired, when, tr)
}

/// Writes a report on a volume that was repaired, into the folder with what has lost its own;
/// one is made if there is none. Returns where it is. `None` if there is no room for it, or if
/// the repair has done nothing that somebody has to know of.
pub fn leave_report(volume: &mut dyn FileSystem, report: &DuffReport, text: &str) -> Option<String> {
    if !report.has_changed_something() {
        return None;
    }
    let (folder, is_new) = match &report.folder {
        Some(folder) => (folder.clone(), false),
        None => folder_for(volume)?,
    };
    let file = (1..=TRIES).find_map(|number| {
        let path = path::join(&folder, &numbered(NAME, number, ENDING));
        is_free(volume, &path).then_some(path)
    });
    let is_written = file.as_ref().is_some_and(|file| volume.write(file, text.as_bytes(), WriteMode::Replace).is_ok());
    if is_written {
        return file;
    }
    // Nothing half is left of it.
    if let Some(file) = file {
        let _ = volume.remove(&file);
    }
    if is_new {
        let _ = volume.remove(&folder);
    }
    None
}

fn numbered(name: &str, number: u32, ending: &str) -> String {
    let dot = if ending.is_empty() { "" } else { "." };
    match number {
        1 => format!("{name}{dot}{ending}"),
        number => format!("{name} {number}{dot}{ending}"),
    }
}

fn is_free(volume: &mut dyn FileSystem, path: &str) -> bool {
    matches!(volume.metadata(path), Err(FsError::NotFound))
}

/// The folder of an earlier repair, or a new one, and whether it is new.
fn folder_for(volume: &mut dyn FileSystem) -> Option<(String, bool)> {
    for number in 1..=TRIES {
        let folder = path::join(path::ROOT, &numbered(RECOVERED, number, ""));
        match volume.metadata(&folder) {
            Ok(found) if found.is_dir => return Some((folder, false)),
            Ok(_) => {}
            Err(FsError::NotFound) => {
                volume.create_dir(&folder).ok()?;
                // As the repair makes it: what is said here is about the files of every user.
                let access = Access { owner: 0, mode: Access::OWNER_READS | Access::OWNER_WRITES };
                if volume.set_access(&folder, access).is_err() {
                    let _ = volume.remove(&folder);
                    return None;
                }
                return Some((folder, true));
            }
            Err(_) => return None,
        }
    }
    None
}
