//! Who a program is, for whom an answer of the user holds, and where that is
//! kept.
//!
//! A name says nothing: every program can call itself Clock. What cannot be made
//! up is a signature, and what is in a file. So there are two kinds of
//! [`Identity`]:
//!
//! * a program that was **installed from a signed package** is the one with its id
//!   of the holder of that key. Its next version is the same program. One of
//!   somebody else is another, whatever it is called;
//! * every other is **the file it is in**, as long as nothing in that changes. A file
//!   with another byte is another program, and the user is asked anew.
//!
//! What has been said about a program is a record in the registry, below the key
//! that [`Identity::record`] makes of the two:
//!
//! ```text
//! user/permissions/files/<48 digits>/may = "network"
//! user/permissions/files/<48 digits>/asks = "network, documents"
//! user/permissions/files/<48 digits>/name = "Knock"
//! user/permissions/files/<48 digits>/from = "/Apps/Knock/knock.app"
//! user/permissions/files/<48 digits>/id = "knock"
//! user/permissions/files/<48 digits>/reaches = ["allow api.chat.com:443", "block tracker.example"]
//! user/permissions/makers/<48 digits>/clock/may = "none"
//! ```
//!
//! `asks` is what the answer was about, and `may` what of that it allows. `reaches` are the rules of the firewall
//! ([`crate::reach`]): which servers it may reach, once it may use the network. They can be there without an answer:
//! whoever says no to one server has not said that the program may never use the network. `name` is for people who
//! read it. `from` and `id` are there for a program that nobody has signed: with them its next version is
//! found, which is another file ([`crate::records::taken_over`]). An `id` has only one that was
//! installed, for nobody else has a right to it. The digits are the first ones of the SHA-256 sum of
//! the file, or of the key: as many as a name in the registry can have, and far more than
//! anybody can try out to get the answer of another program. With the key of the maker in
//! the place, nothing that was allowed to a program is there for one of another maker, and
//! nobody has to think of removing it.
//!
//! Below `system/` in the place of `user/` a record holds for everybody who uses the
//! computer. Then both count ([`Answered::and`]). The Installer writes one when the user agrees to what a new
//! program asks for, and Settings changes both kinds ([`crate::records`]).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_fs::path::{self, LeadsTo};
use duffos_registry::Value;

use crate::asks::{Answered, Asks};
use crate::reach::Rules;

/// What the records of all programs lie below, in the branch of the user and in that of the
/// computer.
pub const PERMISSIONS: &str = "permissions";
/// The two kinds of them.
pub(crate) const FILES: &str = "files";
pub(crate) const MAKERS: &str = "makers";
/// The bytes of a sum or of a key that are written into the name of a record.
const NAME_BYTES: usize = 24;
/// The names of the values of a record.
pub(crate) const MAY: &str = "may";
pub(crate) const ASKS: &str = "asks";
pub(crate) const NAME: &str = "name";
pub(crate) const FROM: &str = "from";
pub(crate) const ID: &str = "id";
pub(crate) const REACHES: &str = "reaches";
/// So many files the registry remembers an answer about. Whoever builds programs has a new
/// one each time, and there is no end to them. All of them together leave room for the rest that is in the branch of
/// a user: it has 512 values at the most, and a program has six of them.
pub const MOST_FILES: usize = 52;
/// As much of what the program calls itself, and of the path of its file, is written down. A program chooses
/// its name itself: one that is too long for the registry would keep the answer out of it, and
/// the user would be asked at every start.
const MOST_NAME_BYTES: usize = 128;
pub(crate) const MOST_PATH_BYTES: usize = 512;

/// Whose answer a record holds: the first name of its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// Of the user who is signed in, for himself.
    User,
    /// Of an administrator, for everybody.
    Computer,
}

impl Whose {
    pub(crate) fn branch(self) -> &'static str {
        match self {
            Whose::User => "user",
            Whose::Computer => "system",
        }
    }
}

/// What is written down of a program that nobody has signed, beside what is said about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unsigned<'a> {
    /// Where its file is.
    pub file: &'a str,
    /// The id that it was installed with. Empty for one that was not.
    pub id: &'a str,
}

/// Who a program is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Identity {
    /// The one with this id of the holder of this key.
    Signed { id: String, key: [u8; 32] },
    /// The one in the file with this SHA-256 sum.
    File([u8; 32]),
}

/// The first digits of a sum or a key.
fn digits(bytes: &[u8; 32]) -> String {
    bytes[..NAME_BYTES].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The beginning of a text from elsewhere, `most` bytes of it at the most, as the registry takes it.
pub(crate) fn kept(text: &str, most: usize) -> String {
    let mut kept = String::new();
    for ch in text.chars().filter(|ch| !ch.is_control()) {
        if kept.len() + ch.len_utf8() > most {
            break;
        }
        kept.push(ch);
    }
    kept
}

/// What is written into a record. What is `None` stays as it is there.
#[derive(Clone, Copy, Debug, Default)]
pub struct Written<'a> {
    /// What was said about the permissions.
    pub answered: Option<Answered>,
    /// All rules of the firewall, not only a new one.
    pub rules: Option<&'a Rules>,
}

/// The values of the record at this place, each with its key, in the order in which they are written:
/// without the last ones nothing is said. `unsigned` is there if its file is what the program is known by.
pub(crate) fn values_at(
    whose: Whose,
    place: &str,
    written: Written<'_>,
    name: &str,
    unsigned: Option<Unsigned<'_>>,
) -> Vec<(String, Value)> {
    let record = format!("{}/{place}", whose.branch());
    let text = |what: &str, text: String| (format!("{record}/{what}"), Value::Text(text));
    let mut values = Vec::new();
    if let Some(answered) = written.answered {
        values.push(text(ASKS, answered.about.to_string()));
    }
    values.push(text(NAME, kept(name, MOST_NAME_BYTES)));
    if let Some(Unsigned { file, id }) = unsigned {
        values.push(text(FROM, kept(file, MOST_PATH_BYTES)));
        if !id.is_empty() {
            values.push(text(ID, kept(id, MOST_NAME_BYTES)));
        }
    }
    if let Some(rules) = written.rules {
        values.push((format!("{record}/{REACHES}"), Value::List(rules.lines())));
    }
    if let Some(answered) = written.answered {
        values.push(text(MAY, answered.may.to_string()));
    }
    values
}

impl Identity {
    /// Where its record lies in the branch of the user, as in that of the computer.
    pub fn place(&self) -> String {
        match self {
            Identity::Signed { id, key } => format!("{PERMISSIONS}/{MAKERS}/{}/{id}", digits(key)),
            Identity::File(sum) => format!("{PERMISSIONS}/{FILES}/{}", digits(sum)),
        }
    }

    /// The key of the registry that the record about it lies below.
    pub fn record(&self, whose: Whose) -> String {
        format!("{}/{}", whose.branch(), self.place())
    }

    /// What one of the two has said about it, if he has. `text` answers the text that the
    /// registry has at a key.
    pub fn said_by(&self, whose: Whose, text: impl Fn(&str) -> Option<String>) -> Option<Answered> {
        let record = self.record(whose);
        let may = Asks::read(&text(&format!("{record}/{MAY}"))?);
        // Without what it was about, somebody has typed it in: then it is about everything.
        let about = text(&format!("{record}/{ASKS}")).map_or(Asks::ALL, |asks| Asks::read(&asks));
        Some(Answered { about, may })
    }

    /// What has been said about it by both of them.
    pub fn answered(&self, text: impl Fn(&str) -> Option<String>) -> Option<Answered> {
        match (self.said_by(Whose::User, &text), self.said_by(Whose::Computer, &text)) {
            (Some(own), Some(common)) => Some(own.and(common)),
            (own, common) => own.or(common),
        }
    }

    /// The rules of one of the two, for the firewall. `list` answers the list that the registry has at a key, and
    /// `unread` is told of each line of it that is no rule.
    pub fn rules_of(&self, whose: Whose, list: impl Fn(&str) -> Option<Vec<String>>, unread: impl FnMut(&str)) -> Rules {
        let lines = list(&format!("{}/{REACHES}", self.record(whose))).unwrap_or_default();
        Rules::read(lines.iter().map(String::as_str), unread)
    }

    /// The values of the record with an answer of the user, each with its key. `name` is what the
    /// program calls itself, and `here` where it was when he was asked.
    pub fn values(&self, written: Written<'_>, name: &str, here: Unsigned<'_>) -> Vec<(String, Value)> {
        values_at(Whose::User, &self.place(), written, name, matches!(self, Identity::File(_)).then_some(here))
    }

    /// The keys that go when the user has answered about the program in this `file`, so that the
    /// registry does not fill up with files that are no more. `held` has the keys and values of all
    /// files the registry remembers of the user ([`files_of_user`]).
    ///
    /// These are the records of what was in this file before: that program is gone. If there are as
    /// many as there may be all the same, one more goes, and its program asks again.
    pub fn to_forget(&self, file: &str, held: &[(String, Value)]) -> Vec<String> {
        let Identity::File(_) = self else {
            return Vec::new();
        };
        let (folder, file) = (files_of_user(), kept(file, MOST_PATH_BYTES));
        let own = self.record(Whose::User);
        let record_of = |key: &str| {
            let rest = key.get(folder.len()..)?.strip_prefix('/')?;
            key.get(..folder.len() + 1 + rest.find('/')?).map(String::from)
        };
        // Of the values of one record only the first one counts, before they are in a list: that would have as many
        // places as the registry has values.
        let mut records: Vec<String> = Vec::new();
        for record in held.iter().filter_map(|(key, _)| record_of(key)) {
            if !record.eq_ignore_ascii_case(&own) && records.last() != Some(&record) {
                records.push(record);
            }
        }
        let was_here = |record: &String| {
            let from = format!("{record}/{FROM}");
            held.iter().any(|(key, value)| key.eq_ignore_ascii_case(&from) && value.as_text() == Some(&file))
        };
        let (mut gone, others): (Vec<String>, Vec<String>) = records.into_iter().partition(was_here);
        let too_many = (others.len() + 1).saturating_sub(MOST_FILES);
        gone.extend(others.into_iter().take(too_many));
        let is_in = |key: &str, record: &String| {
            key.get(..record.len()).is_some_and(|start| start.eq_ignore_ascii_case(record)) && key[record.len()..].starts_with('/')
        };
        held.iter().map(|(key, _)| key).filter(|key| gone.iter().any(|record| is_in(key, record))).cloned().collect()
    }
}

/// The key that the records of the user about files lie below.
pub fn files_of_user() -> String {
    format!("{}/{PERMISSIONS}/{FILES}", Whose::User.branch())
}

/// A program that was installed, as the registry has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub id: String,
    /// The folder that is its own.
    pub folder: String,
    /// The key its package was signed with, if it was.
    pub key: Option<[u8; 32]>,
}

/// Which of the programs that were `installed` the one in `file` is, whose note says that its id
/// is `id`. It has to be both: in the folder of that one, and called like it.
pub fn installed_as<'a>(installed: &'a [Installed], file: &str, id: &str) -> Option<&'a Installed> {
    installed.iter().find(|program| {
        let mut names = path::components(file);
        let is_below =
            path::components(&program.folder).all(|name| names.next().is_some_and(|there| path::leads_to(there, name) == LeadsTo::Yes));
        is_below && names.next().is_some() && program.id.eq_ignore_ascii_case(id)
    })
}

#[cfg(test)]
mod tests;
