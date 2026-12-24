//! What has to be installed, and in which order.
//!
//! What is installed is told as pairs of an id and a version. Whatever stands
//! there, the answers hold: a version from the registry can be any text.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, say};
use duffos_pack::compare_versions;
use duffos_pack::needs::{Need, SYSTEM};

use crate::read::{Catalogue, Program};

/// Something that has to be installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item<'a> {
    pub program: &'a Program,
    /// The version that is installed now, if one is.
    pub replaces: Option<&'a str>,
}

/// An installed program with a newer version in the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Update<'a> {
    pub program: &'a Program,
    /// The version that is installed.
    pub installed: &'a str,
}

/// Why a program cannot be installed, as a sentence. `of` is the name of the
/// program that needs what is not there: the one that was asked for, or one that
/// it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// The catalogue does not have the program with this id, or not any more.
    Unknown(String),
    /// The catalogue does not have what is needed. `installed` is there of it, and
    /// is too old.
    NotFound { of: String, need: Need, installed: Option<String> },
    /// The catalogue has it, but in no version that will do.
    TooOld { of: String, need: Need, has: String },
    /// These programs need one another, the last one the first: none of them can
    /// be the first to be installed.
    Circle(Vec<String>),
    /// It needs a later DuffOS than the one that runs, which is `runs`. The
    /// catalogue has one that will do, if `offered` says so.
    System { of: String, needs: String, runs: String, offered: bool },
}

impl Say for Trouble {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Trouble::Unknown(id) => say!(to, "{program} is not in the catalogue.", program = Plain(id)),
            Trouble::NotFound { of, need: Need { id, at_least: Some(version) }, installed: Some(installed) } => say!(
                to,
                "{program} needs at least version {version} of \"{needed}\". Version {installed} is installed, and the catalogue does not have that program.",
                program = Plain(of),
                version = Plain(version),
                needed = Plain(id),
                installed = Plain(installed)
            ),
            Trouble::NotFound { of, need, .. } => say!(
                to,
                "{program} needs \"{needed}\", which is not installed and not in the catalogue.",
                program = Plain(of),
                needed = Plain(&need.id)
            ),
            Trouble::TooOld { of, need, has } => say!(
                to,
                "{program} needs at least version {version} of \"{needed}\", and the catalogue only has version {has}.",
                program = Plain(of),
                version = Plain(need.at_least.as_deref().unwrap_or_default()),
                needed = Plain(&need.id),
                has = Plain(has)
            ),
            Trouble::Circle(names) => say!(
                to,
                "These programs need one another, so that none of them can be installed: {names}.",
                names = Plain(names.join(", "))
            ),
            Trouble::System { of, needs, runs, offered: true } => say!(
                to,
                "{program} needs at least DuffOS {needs}, and this is DuffOS {runs}. Update DuffOS first.",
                program = Plain(of),
                needs = Plain(needs),
                runs = Plain(runs)
            ),
            Trouble::System { of, needs, runs, offered: false } => say!(
                to,
                "{program} needs at least DuffOS {needs}, which is not there yet. This is DuffOS {runs}.",
                program = Plain(of),
                needs = Plain(needs),
                runs = Plain(runs)
            ),
        }
    }
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// A list of what is to be installed that grows program by program.
struct Order<'a> {
    catalogue: &'a Catalogue,
    system: &'a str,
    items: Vec<Item<'a>>,
    /// The versions that will be there when everything that is on the list so far
    /// has been installed.
    there: BTreeMap<&'a str, &'a str>,
}

impl<'a> Order<'a> {
    fn new(catalogue: &'a Catalogue, installed: &'a [(String, String)], system: &'a str) -> Self {
        let there = installed.iter().map(|(id, version)| (id.as_str(), version.as_str())).collect();
        Self { catalogue, system, items: Vec::new(), there }
    }

    /// Looks for what `of` needs. `None` if it is there, otherwise the program that
    /// has to be installed for it.
    fn missing(&self, of: &Program, need: &Need) -> Result<Option<&'a Program>, Trouble> {
        let of = || of.name.clone();
        if need.id == SYSTEM {
            if need.is_met_by(self.system) {
                return Ok(None);
            }
            let offered = self.catalogue.system.as_ref().is_some_and(|system| need.is_met_by(&system.version));
            let needs = need.at_least.clone().unwrap_or_default();
            return Err(Trouble::System { of: of(), needs, runs: self.system.into(), offered });
        }
        let there = self.there.get(need.id.as_str()).copied();
        if there.is_some_and(|version| need.is_met_by(version)) {
            return Ok(None);
        }
        match self.catalogue.get(&need.id) {
            Some(found) if need.is_met_by(&found.version) => Ok(Some(found)),
            Some(found) => Err(Trouble::TooOld { of: of(), need: need.clone(), has: found.version.clone() }),
            None => Err(Trouble::NotFound { of: of(), need: need.clone(), installed: there.map(String::from) }),
        }
    }

    /// Puts a program on the list, and in front of it what it needs. If that cannot
    /// be, the list stays as it was.
    fn add(&mut self, wanted: &'a Program) -> Result<(), Trouble> {
        let there = self.there.get(wanted.id.as_str());
        if there.is_some_and(|version| compare_versions(version, &wanted.version) != Ordering::Less) {
            return Ok(());
        }
        let before = self.items.len();
        let result = self.follow(wanted);
        if result.is_err() {
            for Item { program, replaces } in self.items.drain(before..) {
                match replaces {
                    Some(version) => self.there.insert(&program.id, version),
                    None => self.there.remove(program.id.as_str()),
                };
            }
        }
        result
    }

    fn follow(&mut self, wanted: &'a Program) -> Result<(), Trouble> {
        // The way from the program that is wanted to the one that is looked at,
        // each with the number of its needs that are settled. A list and no calls
        // of itself: a catalogue may have a chain of thousands.
        let mut way: Vec<(&Program, usize)> = Vec::from([(wanted, 0)]);
        // Every program that was ever on the way. One that has left it is on the list
        // and is not missing any more, so nobody is met twice but in a circle.
        let mut met = BTreeSet::from([wanted.id.as_str()]);
        while let Some((program, settled)) = way.last_mut() {
            let program: &'a Program = program;
            let Some(need) = program.needs.get(*settled) else {
                let replaces = self.there.insert(&program.id, &program.version);
                self.items.push(Item { program, replaces });
                way.pop();
                continue;
            };
            *settled += 1;
            let Some(missing) = self.missing(program, need)? else {
                continue;
            };
            if !met.insert(&missing.id) {
                let circle = way.iter().skip_while(|(program, _)| program.id != missing.id);
                return Err(Trouble::Circle(circle.map(|(program, _)| program.name.clone()).collect()));
            }
            way.push((missing, 0));
        }
        Ok(())
    }
}

/// What has to be installed so that `wanted` is there in the version of the
/// catalogue: what it needs first, itself last. What is there and new enough is
/// not on the list, so it is empty if there is nothing to do.
///
/// `system` is the version of the DuffOS that runs.
pub fn resolve<'a>(
    catalogue: &'a Catalogue,
    installed: &'a [(String, String)],
    system: &'a str,
    wanted: &str,
) -> Result<Vec<Item<'a>>, Trouble> {
    let program = catalogue.get(wanted).ok_or_else(|| Trouble::Unknown(wanted.into()))?;
    let mut order = Order::new(catalogue, installed, system);
    order.add(program)?;
    Ok(order.items)
}

/// What has to be installed so that every program is the newest, in the order of
/// installing, and which ones have to stay as they are, with the reason. One that
/// cannot be brought up to date does not keep the others from it.
pub fn update_all<'a>(
    catalogue: &'a Catalogue,
    installed: &'a [(String, String)],
    system: &'a str,
) -> (Vec<Item<'a>>, Vec<(Update<'a>, Trouble)>) {
    let mut order = Order::new(catalogue, installed, system);
    let mut stay = Vec::new();
    for update in catalogue.updates(installed) {
        if let Err(trouble) = order.add(update.program) {
            stay.push((update, trouble));
        }
    }
    (order.items, stay)
}

impl Catalogue {
    /// The installed programs of which the catalogue has a newer version.
    pub fn updates<'a>(&'a self, installed: &'a [(String, String)]) -> Vec<Update<'a>> {
        installed
            .iter()
            .filter_map(|(id, version)| Some(Update { program: self.get(id)?, installed: version }))
            .filter(|update| compare_versions(update.installed, &update.program.version) == Ordering::Less)
            .collect()
    }

    /// The ids of the installed programs that the catalogue does not have: nobody
    /// says any more whether there is a newer version. They stay as they are.
    pub fn gone<'a>(&self, installed: &'a [(String, String)]) -> Vec<&'a str> {
        installed.iter().map(|(id, _)| id.as_str()).filter(|id| self.get(id).is_none()).collect()
    }
}
