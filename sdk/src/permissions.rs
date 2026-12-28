//! What the programs may do that are not of the system, for the two programs that deal with it: the Installer,
//! where the user agrees to what a new program asks for, and Settings, where he looks through all of it
//! and changes his mind.
//!
//! What was said lies in the registry, and the kernel reads it there whenever a program wants something: a change
//! holds at once, for programs that are running as well. What the records are is in `duffos_permits::identity`
//! and `duffos_permits::records`. What the user says for himself lies in his branch. What is said for everybody
//! lies in that of the system and needs an administrator ([`crate::rights`]).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::{DateTime, Error};
pub use duffos_permits::asks::{Answered, Asks, WORDS, Word};
use duffos_permits::identity::{Identity, Unsigned};
pub use duffos_permits::identity::Whose;
use duffos_permits::reach::{Reaches, Rules};
use duffos_permits::records::{self, Changes};
pub use duffos_permits::records::{Agreed, Record, Stand, stand};
use duffos_lang::tr;
use duffos_pack::Sha256;
use duffos_pack::sign::read_key;

use crate::packages::{self, Head, Installed, Plan};
use crate::programs::{self, About};
use crate::registry::{self, Value};
use crate::fs;

/// Bytes that are read of a file at a time, for its sum.
const PIECE: usize = 64 * 1024;

/// What a permission allows, as a sentence without its full stop: "Use the network".
pub fn sentence(word: Word) -> String {
    let words = tr(word.shown());
    let mut letters = words.chars();
    let first = letters.next().map(|first| first.to_uppercase().collect::<String>()).unwrap_or_default();
    format!("{first}{}", letters.as_str())
}

/// Everything that is written down about programs, by the user and for everybody.
pub(crate) fn held() -> Vec<(String, Value)> {
    let below = |whose: Whose| registry::list(&records::all_of(whose)).unwrap_or_default();
    [Whose::User, Whose::Computer].into_iter().flat_map(below).collect()
}

pub(crate) fn write(values: &[(String, Value)]) -> Result<(), Error> {
    values.iter().try_for_each(|(key, value)| registry::write(key, value).map(drop))
}

/// A program that the user, or an administrator, can say something about.
#[derive(Clone, Debug)]
pub struct Program {
    /// Who it is, and what was said about it. For one that nobody has said anything about yet there is none
    /// in the registry.
    pub record: Record,
    /// What it asks for. Of a program that was not installed only what it has asked for already is known.
    pub asks: Asks,
    /// The version, of one that was installed.
    pub version: Option<String>,
}

impl Program {
    /// The permissions that something can be said about: those it asks for, and what it has of one that it does not
    /// have as a whole. (It asks for all files, and may read them.)
    pub fn words(&self) -> Vec<Word> {
        let has = |word: &Word| self.record.stand(*word) == Stand::Yes;
        let asked: Vec<Word> = self.asks.words().collect();
        let has_all_of = |word: Word| asked.iter().any(|asked| has(asked) && Asks::of(&[*asked]).has(word));
        let is_left = |word: Word| has(&word) && self.asks.has(word) && !has_all_of(word);
        WORDS.into_iter().filter(|word| asked.contains(word) || is_left(*word)).collect()
    }
}

/// The sum of a file that was looked at, and what the file was like then.
struct Sum {
    file: String,
    size: u64,
    modified: Option<DateTime>,
    sum: [u8; 32],
}

/// The programs that are not of the system, as far as anything is known of them: those that were installed, and
/// behind them the others that something was said about.
#[derive(Default)]
pub struct Programs {
    all: Vec<Program>,
    /// What was written down when they were read.
    held: Vec<(String, Value)>,
    /// It takes a while to make them.
    sums: Vec<Sum>,
}

impl Programs {
    pub fn all(&self) -> &[Program] {
        &self.all
    }

    /// Whether something was said about a program since: the user can have answered the system.
    pub fn is_out_of_date(&self) -> bool {
        held() != self.held
    }

    /// Reads again which there are, and what holds for them.
    pub fn read(&mut self) {
        self.held = held();
        let mut others = records::records(&self.held);
        let mut all = Vec::new();
        for program in packages::installed() {
            let about = programs::about(&program.program).ok();
            let Some(identity) = self.identity(&program, about.as_ref()) else {
                continue;
            };
            let place = identity.place();
            let at = others.iter().position(|record| record.place.eq_ignore_ascii_case(&place));
            let from = || matches!(identity, Identity::File(_)).then(|| program.program.clone());
            let mut record = at.map(|at| others.remove(at)).unwrap_or_else(|| Record { from: from(), ..Record::of(&place) });
            record.name = program.name;
            record.id = record.from.is_some().then_some(program.id);
            all.push(Program {
                record,
                asks: Asks::of_note(about.as_ref().and_then(|about| about.asks.as_deref())),
                version: Some(program.version),
            });
        }
        all.extend(others.into_iter().map(|record| {
            // Whoever has said where it may go was asked because it uses the network.
            let about = |whose: Whose| {
                let network = if record.rules_of(whose).is_empty() { Asks::NONE } else { Asks::of(&[Word::Network]) };
                record.said_by(whose).map_or(Asks::NONE, |said| said.about).with(network)
            };
            Program { asks: about(Whose::User).with(about(Whose::Computer)), record, version: None }
        }));
        self.all = all;
    }

    /// Who an installed program is, as the kernel finds it out when it starts. `about` is what its file says.
    fn identity(&mut self, program: &Installed, about: Option<&About>) -> Option<Identity> {
        let key = program.key.as_deref().and_then(read_key);
        match key.filter(|_| about.is_some_and(|about| about.id.eq_ignore_ascii_case(&program.id))) {
            Some(key) => Some(Identity::Signed { id: program.id.clone(), key }),
            None => self.sum_of(&program.program).map(Identity::File),
        }
    }

    /// The sum of a file. It is made again when the file has changed.
    fn sum_of(&mut self, file: &str) -> Option<[u8; 32]> {
        let found = fs::metadata(file).ok()?;
        self.sums.retain(|known| known.file != file || (known.size, known.modified) == (found.size, found.modified));
        if let Some(known) = self.sums.iter().find(|known| known.file == file) {
            return Some(known.sum);
        }
        let (mut sum, mut at, mut piece) = (Sha256::new(), 0, alloc::vec![0; PIECE]);
        loop {
            match fs::read_at(file, at, &mut piece).ok()? {
                0 => break,
                count => {
                    sum.update(&piece[..count]);
                    at += count as u64;
                }
            }
        }
        let sum = sum.finish();
        self.sums.push(Sum { file: String::from(file), size: found.size, modified: found.modified, sum });
        Some(sum)
    }
}

/// Says whether a program may do something from now on: the user for himself, or an administrator for everybody.
pub fn say(whose: Whose, program: &Program, word: Word, on: bool) -> Result<(), Error> {
    // The user can have answered the system since the programs were read.
    let now = records::records(&held()).into_iter().find(|record| record.place.eq_ignore_ascii_case(&program.record.place));
    let (name, from, id) = (program.record.name.clone(), program.record.from.clone(), program.record.id.clone());
    let record = match now {
        Some(now) => Record { name, from, id, ..now },
        None => Record { name, from, id, ..Record::of(&program.record.place) },
    };
    let written = write(&records::change(whose, &record, word, on));
    if written.is_err() && !record.has_said(whose) {
        // There was no room for the last value of it, and the others say nothing by themselves.
        let _ = forget(whose, program);
    }
    written
}

/// Takes back all that was said about a program. The system asks the user when the program needs something.
pub fn forget(whose: Whose, program: &Program) -> Result<(), Error> {
    records::keys_of(whose, &program.record.place).iter().try_for_each(|key| registry::remove(key).map(drop))
}

/// What the user agrees to when he installs the program of a package.
#[derive(Clone, Debug)]
pub struct Agreement {
    /// All that the program asks for.
    pub asks: Asks,
    /// It says which servers it uses. About any other one the user is asked.
    pub names_servers: bool,
    /// Its file does not say what it asks for, because it was made before there were permissions.
    pub is_old: bool,
    pub agreed: Agreed,
    place: String,
    id: String,
    name: String,
    /// Where the program will be, and whether that is what it is known by.
    file: String,
    is_a_file: bool,
    /// Where the version is that it replaces. Under another name of the program that is another place.
    file_before: Option<String>,
}

impl Agreement {
    /// The one about the package at `path`: `head` and `plan` are what [`packages::check_file`] has returned for it.
    /// `None` if the file of its program cannot be read.
    pub fn to(path: &str, head: &Head, plan: &Plan) -> Option<Self> {
        let about = packages::program_in(path, head).ok()?;
        let description = &head.description;
        let identity = match plan.maker.key() {
            Some(key) if about.id.eq_ignore_ascii_case(&description.id) => Identity::Signed { id: description.id.clone(), key: *key },
            _ => Identity::File(head.program().sum),
        };
        let (asks, reaches) = (about.asks.as_deref(), about.reaches.as_deref());
        Some(Self {
            asks: Asks::of_note(asks),
            names_servers: !servers_of(asks, reaches).is_empty(),
            is_old: about.asks.is_none(),
            agreed: agreed(asks, reaches, plan.replaces.as_ref()),
            place: identity.place(),
            id: description.id.clone(),
            name: description.name.clone(),
            file: plan.program.clone(),
            is_a_file: matches!(identity, Identity::File(_)),
            file_before: plan.replaces.as_ref().map(|old| old.program.clone()),
        })
    }

    /// What is new in it, for the log. Which servers it is about, nobody is to read there. Empty if nothing is new.
    pub fn told(&self) -> String {
        let mut words: Vec<String> = self.agreed.new.words().map(|word| String::from(word.shown())).collect();
        match self.agreed.new_servers.shown().count() {
            0 => {}
            1 => words.push(String::from("1 server")),
            servers => words.push(format!("{servers} servers")),
        }
        words.join(", ")
    }

    /// Writes it down, once the program is there. If that cannot be done the user is asked when the program
    /// needs something.
    pub fn keep(&self) -> Result<(), Error> {
        let file = self.is_a_file.then_some(self.file.as_str());
        let files: Vec<&str> = [Some(self.file.as_str()), self.file_before.as_deref()].into_iter().flatten().collect();
        // The version before was another program if nobody has signed it. What this user has refused to it comes
        // first, so that nothing of that is ever allowed; the system does the same for everybody else.
        let taken_over = records::taken_over(&files, &self.id, &self.place, file, &held());
        let Changes { values, gone } = taken_over.unwrap_or_default();
        write(&values)?;
        if self.agreed.is_something() {
            write(&self.agreed.values(&self.place, &self.name, file.map(|file| Unsigned { file, id: &self.id })))?;
        }
        // The version before can be running: with his no gone first it would have all that was said for everybody.
        let gone_for_everybody = records::gone_with(&files, &self.place, &held());
        gone_for_everybody.iter().chain(&gone).try_for_each(|key| registry::remove(key).map(drop))
    }
}

/// What the user agrees to when he installs a program whose note has these lines, over the version `old` if there is
/// one. [`Agreement::to`] is the same for a package that is there: a catalogue has the lines before that.
pub fn agreed(asks: Option<&str>, reaches: Option<&str>, old: Option<&Installed>) -> Agreed {
    let (answered, rules) = old.map(said_for_everybody).unwrap_or_default();
    // What cannot be read any more has asked for nothing that anybody knows of.
    let about_before = old.and_then(|old| programs::about(&old.program).ok());
    let had = about_before.as_ref().map(|about| servers_of(about.asks.as_deref(), about.reaches.as_deref())).unwrap_or_default();
    let asked_before = about_before.map_or(Asks::NONE, |about| Asks::of_note(about.asks.as_deref()));
    let before = old.map(|_| (asked_before, answered));
    Agreed::to(Asks::of_note(asks), before).reaching(&servers_of(asks, reaches), &had, &rules)
}

/// The servers that a program names. Without the permission for the network they are of no use to it.
fn servers_of(asks: Option<&str>, reaches: Option<&str>) -> Reaches {
    let uses_the_network = Asks::of_note(asks).has(Word::Network);
    Reaches::read(reaches.filter(|_| uses_the_network))
}

/// What was said for everybody about a program that is installed, and about where it may go.
fn said_for_everybody(program: &Installed) -> (Option<Answered>, Rules) {
    let records = records::records(&held());
    let is_signed_so = |record: &Record| {
        let identity = program.key.as_deref().and_then(read_key).map(|key| Identity::Signed { id: program.id.clone(), key });
        identity.is_some_and(|identity| record.place.eq_ignore_ascii_case(&identity.place()))
    };
    let was_there = |record: &Record| record.from.as_deref().is_some_and(|from| from.eq_ignore_ascii_case(&program.program));
    let mut answered = None;
    let mut rules = Rules::default();
    for record in records.iter().filter(|record| is_signed_so(record) || was_there(record)) {
        answered = answered.or(record.common);
        rules = if rules.is_empty() { record.common_rules.clone() } else { rules };
    }
    (answered, rules)
}
