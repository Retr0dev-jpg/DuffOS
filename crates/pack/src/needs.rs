//! What a program needs: the value of a line `needs`, in the description of a
//! package and in the catalogue of the programs that can be had.
//!
//! "At least this version" is the only thing that can be said about a version.
//! Programs share no libraries here but those of DuffOS, so what is needed is another program or
//! DuffOS itself, and a newer one does what an older one did.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use duffos_lang::{Name, Plain, Say, Speaker, say, t};
use duffos_registry::programs;

use crate::install::Installed;
use crate::{compare_versions, is_id, is_version};

/// Stands for DuffOS itself in a need. No program can have this id.
pub const SYSTEM: &str = "system";
/// The most things a program may need by itself.
pub const MAX_NEEDS: usize = 32;
/// What is said of something that is no list of needs.
pub(crate) const NO_LIST: &str = t!("what it needs is not a list like \"dictionary >= 1.0, system >= 0.8.0\"");

/// Something that has to be there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    /// The id of a program, or [`SYSTEM`].
    pub id: String,
    /// The first version that will do. Without one, each will.
    pub at_least: Option<String>,
}

impl Need {
    /// Whether this version will do.
    pub fn is_met_by(&self, version: &str) -> bool {
        self.at_least
            .as_ref()
            .is_none_or(|at_least| compare_versions(version, at_least) != Ordering::Less)
    }

    /// Reads what stands behind `needs =`: ids with commas between them, each
    /// with `>=` and a version if not every version will do. The error says what
    /// is wrong with it.
    pub fn list(text: &str) -> Result<Vec<Self>, &'static str> {
        let mut needs: Vec<Self> = Vec::new();
        if text.trim().is_empty() {
            return Ok(needs);
        }
        for part in text.split(',') {
            let (id, at_least) = match part.split_once(">=") {
                Some((id, version)) => (id.trim(), Some(version.trim())),
                None => (part.trim(), None),
            };
            if !is_id(id) || at_least.is_some_and(|version| !is_version(version)) {
                return Err(NO_LIST);
            }
            // Which of the two would count?
            if needs.iter().any(|need| need.id == id) {
                return Err(t!("it needs the same thing twice"));
            }
            if needs.len() == MAX_NEEDS {
                return Err(t!("it needs too many things"));
            }
            needs.push(Self { id: id.into(), at_least: at_least.map(String::from) });
        }
        Ok(needs)
    }

    /// The text that [`Need::list`] reads these from.
    pub fn text(needs: &[Self]) -> String {
        let mut text = String::new();
        for Self { id, at_least } in needs {
            let between = if text.is_empty() { "" } else { ", " };
            text.extend([between, id]);
            if let Some(version) = at_least {
                text.extend([" >= ", version]);
            }
        }
        text
    }
}

/// Something that is needed and is not there, or not new enough.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lack {
    /// No program with this id is installed. What it is called is not known.
    Missing(Need),
    /// The program with this name is there in the version `has`, and `needs` is the
    /// first that will do.
    TooOld { name: String, needs: String, has: String },
    /// DuffOS itself is too old: `runs` is the one that runs.
    System { needs: String, runs: String },
}

impl Say for Lack {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Lack::Missing(Need { id, at_least: None }) => Plain(format!("\"{id}\"")).say(to),
            Lack::Missing(Need { id, at_least: Some(version) }) => {
                say!(to, "\"{id}\" (version {version} or later)", id = Plain(id), version = Plain(version))
            }
            Lack::TooOld { name, needs, has } => say!(
                to,
                "{name} (version {version} or later; {has} is installed)",
                name = Name(name),
                version = Plain(needs),
                has = Plain(has)
            ),
            Lack::System { needs, runs } => say!(
                to,
                "DuffOS (version {version} or later; this is {runs})",
                version = Plain(needs),
                runs = Plain(runs)
            ),
        }
    }
}

/// Several of them, with commas between.
pub(crate) struct Lacks<'a>(pub &'a [Lack]);

impl Say for Lacks<'_> {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        for (index, lack) in self.0.iter().enumerate() {
            if index > 0 {
                Plain(", ").say(to)?;
            }
            lack.say(to)?;
        }
        Ok(())
    }
}

/// What of these needs is not met where these programs are installed and the version
/// `runs` of DuffOS runs. The programs of the system are of its version.
pub fn lacking(needs: &[Need], installed: &[Installed], runs: &str) -> Vec<Lack> {
    let lack = |need: &Need| {
        let (name, has) = if need.id == SYSTEM {
            (None, runs)
        } else if let Some(own) = programs::of_the_system(&need.id) {
            (Some(own.name), runs)
        } else {
            match installed.iter().find(|program| program.id == need.id) {
                Some(program) => (Some(program.name.as_str()), program.version.as_str()),
                None => return Some(Lack::Missing(need.clone())),
            }
        };
        if need.is_met_by(has) {
            return None;
        }
        let (needs, has) = (need.at_least.clone()?, String::from(has));
        Some(match name {
            Some(name) => Lack::TooOld { name: name.into(), needs, has },
            None => Lack::System { needs, runs: has },
        })
    };
    needs.iter().filter_map(lack).collect()
}

/// The installed programs that need the program `id` and do not have what they need
/// with `version` of it, or once it is gone. Only those that name it themselves: they
/// may need one another in a circle.
pub fn left_without<'a>(installed: &'a [Installed], id: &str, version: Option<&str>) -> Vec<&'a Installed> {
    let is_met = |need: &Need| version.is_some_and(|version| need.is_met_by(version));
    installed
        .iter()
        .filter(|program| program.id != id && program.needs().iter().any(|need| need.id == id && !is_met(need)))
        .collect()
}

#[cfg(test)]
mod tests;
