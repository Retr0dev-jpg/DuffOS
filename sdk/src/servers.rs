//! Where the programs may go on the network, and who may come to them: for the page Firewall of Settings.
//!
//! Each program has its rules in the registry, one list of the user and one of the administrators, for everybody
//! ([`duffos_permits::reach`]). The kernel goes by them as soon as they are written. What it knows besides, such as how much a
//! program has sent, is in [`crate::firewall`].

use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::Error;
use duffos_net::traffic::Traffic;
use duffos_permits::asks::Word;
use duffos_permits::firewall::below_the_system;
pub use duffos_permits::firewall::{ANSWER_PINGS, Decision, MODE, Mode};
use duffos_permits::identity::Whose;
pub use duffos_permits::reach::{
    About, Asked, Choice, Host, NoRoom, Ports, Protocol, Reach, Rule, Rules, Said, Scope, Server, Subnet, judge_entrance,
    port_shown, stand_of,
};
use duffos_permits::records::{self, Changes, OfTheSystem, Record, Stand};

use crate::permissions::{Programs, held, write};
use crate::programs;
use crate::registry::{self, Value};

/// The folder of the programs of the system, and that of the samples.
const FOLDERS: [&str; 2] = ["/System/Apps", "/samples"];
/// Programs of the system that go to servers of others. They are in the list before they have done so, for whoever does
/// not want them to.
const GO_OUT: [&str; 2] = ["curl.app", "update.app"];

/// Who a program is, by where its rules lie.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Who {
    /// One with a record of its own, beside the answers about its permissions.
    Known(Record),
    /// One of the system.
    OfTheSystem(OfTheSystem),
}

/// A program that uses the network, or that something was said about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub name: String,
    /// Where its rules lie, below the branch of the user as below that of the computer.
    pub place: String,
    /// The version, if it was installed.
    pub version: Option<String>,
    /// What it has sent and received since the start of the computer, if it has.
    pub traffic: Option<Traffic>,
    /// It may go where nobody has said that it may not.
    pub comes_with_the_system: bool,
    who: Who,
}

impl Program {
    pub fn rules_of(&self, whose: Whose) -> &Rules {
        match (&self.who, whose) {
            (Who::Known(record), _) => record.rules_of(whose),
            (Who::OfTheSystem(program), Whose::User) => &program.own_rules,
            (Who::OfTheSystem(program), Whose::Computer) => &program.common_rules,
        }
    }

    /// Whether it has a permission that it needs for the network. The programs of the system have no permissions.
    pub fn stand(&self, word: Word) -> Stand {
        match &self.who {
            Who::Known(record) if !self.comes_with_the_system => record.stand(word),
            _ => Stand::Yes,
        }
    }
}

/// Everything that is written down about the programs of the system.
fn held_of_the_system() -> Vec<(String, Value)> {
    let below = |whose: Whose| registry::list(&below_the_system(whose)).unwrap_or_default();
    [Whose::User, Whose::Computer].into_iter().flat_map(below).collect()
}

/// What a program of the system calls itself.
fn name_of(file: &str) -> String {
    let about = FOLDERS.iter().find_map(|folder| programs::about(&alloc::format!("{folder}/{file}")).ok());
    about.map_or_else(|| String::from(file), |about| about.name)
}

/// The programs that use the network, or that something was said about, those that come with the system behind the
/// others.
#[derive(Default)]
pub struct Ruled {
    all: Vec<Program>,
    known: Programs,
    /// What was written down about the programs of the system when they were read.
    held: Vec<(String, Value)>,
}

impl Ruled {
    pub fn all(&self) -> &[Program] {
        &self.all
    }

    /// Whether the rules, or the programs, are others than when they were read.
    pub fn is_out_of_date(&self) -> bool {
        self.known.is_out_of_date() || held_of_the_system() != self.held
    }

    /// Takes in what the programs have sent and received since. Returns `false` if one of them is not in the list yet:
    /// then all of it is to be read again.
    pub fn take(&mut self, traffic: &[Traffic]) -> bool {
        for program in &mut self.all {
            program.traffic = traffic.iter().find(|traffic| traffic.place.eq_ignore_ascii_case(&program.place)).cloned();
        }
        self.all.iter().filter(|program| program.traffic.is_some()).count() == traffic.len()
    }

    /// Reads again which there are, and what holds for them.
    pub fn read(&mut self, traffic: Vec<Traffic>) {
        self.known.read();
        self.held = held_of_the_system();
        let mut all = Vec::new();
        for program in self.known.all() {
            let record = &program.record;
            let uses_the_network = program.asks.has(Word::Network) || program.asks.has(Word::NetworkListen);
            let has_rules = !record.own_rules.is_empty() || !record.common_rules.is_empty();
            let has_used_it = traffic.iter().any(|traffic| traffic.place.eq_ignore_ascii_case(&record.place));
            if uses_the_network || has_rules || has_used_it {
                let is_sample = record.from.as_deref().is_some_and(|from| from.starts_with("/samples/"));
                all.push(Program {
                    name: record.name.clone(),
                    place: record.place.clone(),
                    version: program.version.clone(),
                    traffic: None,
                    comes_with_the_system: is_sample,
                    who: Who::Known(record.clone()),
                });
            }
        }
        let mut of_the_system = records::of_the_system(&self.held);
        for file in GO_OUT {
            if !of_the_system.iter().any(|program| program.file.eq_ignore_ascii_case(file)) {
                of_the_system.push(OfTheSystem { file: String::from(file), own_rules: Rules::default(), common_rules: Rules::default() });
            }
        }
        all.extend(of_the_system.into_iter().map(|program| Program {
            name: name_of(&program.file),
            place: place_of(&program.file),
            version: None,
            traffic: None,
            comes_with_the_system: true,
            who: Who::OfTheSystem(program),
        }));
        for traffic in traffic {
            let known = all.iter().position(|program| program.place.eq_ignore_ascii_case(&traffic.place)).unwrap_or_else(|| {
                all.push(of_place(&traffic.place, &traffic.name, traffic.is_of_the_system));
                all.len() - 1
            });
            all[known].comes_with_the_system |= traffic.is_of_the_system;
            all[known].traffic = Some(traffic);
        }
        all.sort_by_key(|program| (program.comes_with_the_system, program.name.to_lowercase(), program.place.clone()));
        self.all = all;
    }

    /// The program with its rules at `place`. One that nobody has said anything about, and that has not used the network,
    /// is not in the list: `name` is what it is called.
    pub fn at(&self, place: &str, name: &str) -> Program {
        let known = self.all.iter().find(|program| program.place.eq_ignore_ascii_case(place));
        known.cloned().unwrap_or_else(|| of_place(place, name, false))
    }
}

/// Where the rules of a program of the system lie, by the name of its file.
fn place_of(file: &str) -> String {
    let below = below_the_system(Whose::User);
    let below = below.split_once('/').map_or(below.as_str(), |(_, below)| below);
    alloc::format!("{below}/{file}")
}

/// A program that nobody has said anything about.
fn of_place(place: &str, name: &str, comes_with_the_system: bool) -> Program {
    let below = place_of("");
    let is_of_the_system = place.get(..below.len()).is_some_and(|start| start.eq_ignore_ascii_case(&below));
    let who = if is_of_the_system {
        let file = String::from(&place[below.len()..]);
        Who::OfTheSystem(OfTheSystem { file, own_rules: Rules::default(), common_rules: Rules::default() })
    } else {
        Who::Known(Record { name: String::from(name), ..Record::of(place) })
    };
    let comes_with_the_system = comes_with_the_system || is_of_the_system;
    Program { name: String::from(name), place: String::from(place), version: None, traffic: None, comes_with_the_system, who }
}

/// Changes the rules of one of the two about a program. `how` gets them as they are now, for the user can have answered
/// the system since the programs were read, and those that hold besides: for the user what the administrators say. If it
/// allows something, `needs` is the permission that the program needs for that ([`Rule::needs`]): it gets that one as well
/// if nobody has said anything about it yet. If there is no room for it nothing is written.
pub fn change(
    whose: Whose,
    program: &Program,
    needs: Option<Word>,
    how: impl FnOnce(&mut Rules, &Rules) -> Result<(), NoRoom>,
) -> Result<Result<(), NoRoom>, Error> {
    let is_it = |place: &str| place.eq_ignore_ascii_case(&program.place);
    let changes = match &program.who {
        Who::OfTheSystem(program) => {
            let now = records::of_the_system(&held_of_the_system()).into_iter().find(|now| now.file.eq_ignore_ascii_case(&program.file));
            let (own, common) = now.map(|now| (now.own_rules, now.common_rules)).unwrap_or_default();
            let (mut rules, besides) = if whose == Whose::User { (own, common) } else { (common, Rules::default()) };
            if let Err(NoRoom) = how(&mut rules, &besides) {
                return Ok(Err(NoRoom));
            }
            records::change_rules_of_the_system(whose, &program.file, &rules)
        }
        Who::Known(record) => {
            let now = records::records(&held()).into_iter().find(|record| is_it(&record.place));
            let (name, from, id) = (record.name.clone(), record.from.clone(), record.id.clone());
            let now = now.unwrap_or_else(|| Record::of(&record.place));
            let now = Record { name, from: from.or(now.from), id: id.or(now.id), ..now };
            let mut rules = now.rules_of(whose).clone();
            let besides = if whose == Whose::User { now.common_rules.clone() } else { Rules::default() };
            if let Err(NoRoom) = how(&mut rules, &besides) {
                return Ok(Err(NoRoom));
            }
            records::change_rules(whose, &now, &rules, needs.filter(|_| !program.comes_with_the_system))
        }
    };
    let Changes { values, gone } = changes;
    write(&values)?;
    gone.iter().try_for_each(|key| registry::remove(key).map(drop))?;
    Ok(Ok(()))
}

/// What the registry says that is done where no rule says anything.
pub fn mode() -> Mode {
    let kept = registry::read(MODE).ok().flatten();
    kept.as_ref().and_then(Value::as_text).and_then(Mode::read).unwrap_or_default()
}

/// Whether a device at home gets an answer to a ping.
pub fn answers_pings() -> bool {
    registry::read(ANSWER_PINGS).ok().flatten().and_then(|value| value.as_yes_no()).unwrap_or(true)
}
