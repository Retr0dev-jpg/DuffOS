//! What a person hears about the volume of a system that was damaged and is not any more.
//! Its files are put in order after that; this is about what nobody can put back.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::duff::Paths;
use duffos_fs::findings::Findings;
use duffos_fs::path;
use duffos_lang::{Plain, Said, said};

use crate::source::belongs_to_version;
use crate::words::joined;

/// Where DuffFS puts what has lost its folder, unless a file has that name.
const RECOVERED: &str = "/Recovered";
/// So many paths are read out. The log can have the others.
const MOST_READ_OUT: usize = 4;

/// What the repair of a damaged volume has come to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repaired {
    /// The first thing that was wrong.
    pub damage: &'static str,
    /// Files that have lost something, and folders that something is gone from. The files
    /// of the version are not among them: they are compared after this, and put back.
    pub damaged: Places,
    /// What has another name now, in the folder it was in.
    pub renamed: Places,
    /// The folder with everything that has lost its own.
    pub recovered_in: Option<String>,
}

/// Where something was found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    pub paths: Vec<String>,
    /// How many there are beyond these. A repair names a hundred of each kind.
    pub more: u32,
}

impl Places {
    fn add(&mut self, found: Paths) {
        self.more += found.count.saturating_sub(found.first.len() as u32);
        for path in found.first {
            if !self.paths.contains(&path) {
                self.paths.push(path);
            }
        }
    }

    /// The first of them, and how many more there are. `None` if there are none.
    fn in_words(&self) -> Option<Said> {
        let read_out = &self.paths[..self.paths.len().min(MOST_READ_OUT)];
        let more = self.more as usize + self.paths.len() - read_out.len();
        match (joined(read_out.iter().map(|path| Said::of(&Plain(path))).collect()), more) {
            (paths, 0) => paths,
            (None, more) => Some(said!("{count} without a name", count = Plain(more))),
            (Some(paths), more) => Some(said!("{paths} and {count} more", paths = paths, count = Plain(more))),
        }
    }
}

impl Repaired {
    /// `version`: the one whose files are put in order after this. `None` if nothing was
    /// wrong with the volume.
    pub(crate) fn of(findings: Findings, version: &str) -> Option<Self> {
        let (damage, damaged, renamed, recovered_in) = match findings {
            Findings::DamagedFat32 { damage, repair: Ok(repair), .. } => {
                (damage, Vec::from([repair.shortened, repair.lost, repair.copied]), repair.renamed, repair.folder)
            }
            Findings::Duff { report, .. } => {
                let folder = (report.recovered.count > 0).then(|| match report.recovered.first.first() {
                    Some(first) => first_folder(first),
                    None => RECOVERED.into(),
                });
                (report.damage?, Vec::from([report.shortened, report.lost, report.left_out]), report.renamed, folder)
            }
            Findings::Fat32(_) | Findings::DamagedFat32 { .. } => return None,
        };
        let mut found = Self { damage, damaged: Places::default(), renamed: Places::default(), recovered_in };
        damaged.into_iter().for_each(|paths| found.damaged.add(paths));
        found.renamed.add(renamed);
        for places in [&mut found.damaged, &mut found.renamed] {
            places.paths.retain(|path| !belongs_to_version(path, version));
        }
        Some(found)
    }

    /// What the person has to know, a sentence each.
    pub fn in_words(&self) -> Vec<Said> {
        let mut words = Vec::from([said!("The volume of this DuffOS was damaged, and it has been repaired.")]);
        if let Some(places) = self.damaged.in_words() {
            words.push(said!("Something is damaged or gone here: {places}.", places = places));
        }
        if let Some(folder) = &self.recovered_in {
            words.push(said!("What has lost its folder is in {folder} now.", folder = Plain(folder)));
        }
        if let Some(places) = self.renamed.in_words() {
            words.push(said!("This has another name now: {places}.", places = places));
        }
        words
    }
}

/// The folder in the root folder that this path begins with.
fn first_folder(path: &str) -> String {
    path::join("/", path.split('/').nth(1).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use duffos_fs::duff::DuffReport;

    use super::*;

    fn paths(names: &[&str], count: u32) -> Paths {
        Paths { first: names.iter().map(|name| String::from(*name)).collect(), count }
    }

    fn duff(report: DuffReport) -> Option<Repaired> {
        Repaired::of(Findings::Duff { report, is_repaired: true }, "0.7.0")
    }

    fn english(repaired: &Repaired) -> Vec<String> {
        repaired.in_words().iter().skip(1).map(|said| format!("{said}")).collect()
    }

    #[test]
    fn a_volume_that_was_in_order_is_not_spoken_of() {
        assert_eq!(duff(DuffReport::default()), None);
        assert_eq!(Repaired::of(Findings::Fat32(Default::default()), "0.7.0"), None);
    }

    #[test]
    fn what_is_put_back_is_left_out_and_everything_else_is_said() {
        let report = DuffReport {
            damage: Some("node"),
            shortened: paths(&["/System/Apps/notepad.app", "/Home/a.txt", "/Home/b.txt", "/Home/c.txt"], 5),
            lost: paths(&["/System/Versions/0.7.0", "/Home", "/System/Versions/0.6.9"], 3),
            recovered: paths(&["/Recovered (2)/folder 17/x"], 9),
            ..DuffReport::default()
        };
        let repaired = duff(report).unwrap();
        assert_eq!(repaired.damaged.paths, ["/Home/a.txt", "/Home/b.txt", "/Home/c.txt", "/Home", "/System/Versions/0.6.9"]);
        assert_eq!(repaired.damaged.more, 1);
        assert_eq!(
            english(&repaired),
            [
                "Something is damaged or gone here: /Home/a.txt, /Home/b.txt, /Home/c.txt, /Home and 2 more.",
                "What has lost its folder is in /Recovered (2) now."
            ]
        );
    }

    #[test]
    fn what_has_no_path_is_counted() {
        let report = DuffReport { damage: Some("node"), lost: paths(&[], 3), renamed: paths(&["/a"], 1), ..DuffReport::default() };
        let repaired = duff(report).unwrap();
        assert_eq!(english(&repaired), ["Something is damaged or gone here: 3 without a name.", "This has another name now: /a."]);
        // Only a file of the system was damaged, and that one is replaced.
        let report = DuffReport { damage: Some("node"), shortened: paths(&["/System/Fonts/a.ttf"], 1), ..DuffReport::default() };
        assert_eq!(english(&duff(report).unwrap()), [""; 0]);
    }
}
