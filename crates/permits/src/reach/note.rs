//! The servers that the maker of a program has written into its note, for the user to allow all of them at once.
//!
//! ```text
//! reaches = api.chat.com, *.chat.com:443
//! ```
//!
//! They are servers on the Internet. What the user has at home the maker does not know, and "everything" is no
//! list. Whoever builds a program is told what is wrong with a line ([`Reaches::parse`]). A system that runs reads it
//! again without believing any of it ([`Reaches::read`]).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::asks::{Asks, Word};

use super::{About, Reach, Rule, Rules, Scope, Server, scope_of};

/// So many servers a note can name. A user reads no more, and for the rest he is asked.
pub const MOST_REACHES: usize = 16;

/// What is wrong with a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BadReach<'a> {
    /// This is no server.
    Unknown(&'a str),
    /// It is one in the network of the user.
    Local(&'a str),
    /// It stands for all there are.
    All(&'a str),
    TooMany,
}

impl fmt::Display for BadReach<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadReach::Unknown(text) => write!(f, "\"{text}\" is no server (api.example.com, *.example.com and 203.0.113.7:443 are)"),
            BadReach::Local(text) => write!(f, "\"{text}\" is in the network of whoever uses the program, who is asked about that"),
            BadReach::All(text) => write!(f, "\"{text}\" is no server but all there are, and the user is asked about each one that is not named"),
            BadReach::TooMany => write!(f, "it names more than {MOST_REACHES} servers"),
        }
    }
}

/// The servers of a note.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reaches(Vec<Reach>);

fn split(line: &str) -> impl Iterator<Item = &str> {
    line.split(',').map(str::trim).filter(|text| !text.is_empty())
}

fn one(text: &str) -> Result<Reach, BadReach<'_>> {
    let server = text.split([':', '/']).next().unwrap_or(text);
    // `*` and `*.com`: that is as good as everything.
    if server == "*" || server.strip_prefix("*.").is_some_and(|name| !name.contains('.')) {
        return Err(BadReach::All(text));
    }
    let reach = Reach::read(text).ok_or(BadReach::Unknown(text))?;
    match &reach.server {
        Server::Internet => Err(BadReach::All(text)),
        Server::Local => Err(BadReach::Local(text)),
        Server::Address(address) if scope_of(*address, &[]) == Scope::Local => Err(BadReach::Local(text)),
        Server::Address(_) | Server::Named { .. } => Ok(reach),
    }
}

impl Reaches {
    /// Reads the line of a note, for the tool that builds a program.
    pub fn parse(line: &str) -> Result<Reaches, BadReach<'_>> {
        let all = split(line).map(one).collect::<Result<Vec<_>, _>>()?;
        if all.len() > MOST_REACHES { Err(BadReach::TooMany) } else { Ok(Reaches(all)) }
    }

    /// Reads the line of a note, or that there is none, in a system that runs. What is wrong is left out.
    pub fn read(line: Option<&str>) -> Reaches {
        let mut all = Vec::new();
        for reach in line.into_iter().flat_map(split).filter_map(|text| one(text).ok()) {
            if all.len() < MOST_REACHES && !all.contains(&reach) {
                all.push(reach);
            }
        }
        Reaches(all)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Each of them, as the user is shown it: `*.chat.com:443`.
    pub fn shown(&self) -> impl Iterator<Item = String> {
        self.0.iter().map(|reach| alloc::format!("{reach}"))
    }

    /// The first ones of them, `most` at the most.
    pub fn first(mut self, most: usize) -> Reaches {
        self.0.truncate(most);
        self
    }

    /// Those that nothing was said about yet: neither did the version before name them (`had`), nor is there a rule about
    /// all of what they are. Who has said no to a server is not asked about it by the next version, and who has said no to
    /// a part of all servers (`block internet:80`) not about one of them with that part in it: he is asked when the
    /// program wants to go there, by which port.
    pub fn beyond(&self, had: &Reaches, said: &Rules) -> Reaches {
        let is_new = |reach: &&Reach| !had.0.iter().any(|known| known.covers(reach)) && !said.settle(reach);
        Reaches(self.0.iter().filter(is_new).cloned().collect())
    }

    /// The rules that a yes to all of them is, behind those there are. One that there is no room for the user is asked
    /// about when the program wants to go there.
    pub fn allowed(&self, said: &Rules) -> Rules {
        let mut rules = said.clone();
        for reach in self.0.iter().filter(|reach| !said.settle(reach)) {
            let _ = rules.say(Rule { allows: true, about: About::Out(reach.clone()) });
        }
        rules
    }
}

/// Holds what a note says of the permissions and the servers of its program against what there can be, for the tools that build
/// programs. What is wrong is a sentence.
pub fn check_note(asks: Option<&str>, reaches: Option<&str>) -> Result<(), String> {
    // A system that runs gives nothing for a word that it does not know, without saying so.
    let asks = Asks::parse(asks.unwrap_or("")).map_err(|error| format!("its note says wrong what it asks for: {error}"))?;
    let Some(servers) = reaches else {
        return Ok(());
    };
    if !asks.has(Word::Network) {
        return Err(String::from("its note names servers (reaches) and does not ask for the network (asks: \"network\")"));
    }
    Reaches::parse(servers).map(drop).map_err(|error| format!("its note says wrong which servers it reaches: {error}"))
}

/// The line that [`Reaches::parse`] reads.
impl fmt::Display for Reaches {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, reach) in self.0.iter().enumerate() {
            write!(f, "{}{reach}", if index == 0 { "" } else { ", " })?;
        }
        Ok(())
    }
}
