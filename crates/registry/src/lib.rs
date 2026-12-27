//! The registry of DuffOS: one place for the settings of the system and of
//! the programs.
//!
//! * [`key`] says what a key is and which branch it belongs to,
//! * [`value`] says what a key can hold and how that is written as text,
//! * [`Registry`] keeps the values in memory, reads and writes the text of
//!   a branch, and remembers what changed, for those who wait for changes,
//! * [`TextSearch`] finds one value in a text that arrives in pieces, with
//!   no memory but its own,
//! * [`old_settings`] reads the settings file of DuffOS 0.3.
//!
//! Who may read and change which key is not decided here but with everything else that
//! programs may and may not do, in `duffos-guard`.
//!
//! Nothing here knows about files or about the kernel: the kernel's
//! registry service reads the text from the volume and hands it over, and
//! the tests of this crate do the same with texts they make up.
//!
//! # The text of a branch
//!
//! One value on a line, as `key = value`, with the key written from below
//! the branch on (`display/screen size = 1920x1080` in the file of the
//! branch `system`). Lines that begin with `#` are remarks. A line that
//! says nothing (no `=`, a key that cannot be one, a value that cannot be
//! read) is passed over and counted; it never keeps the lines around it
//! from being read. The last line is the remark [`END_MARK`]: a text
//! without it was not written to its end.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod clock;
pub mod first_start;
pub mod key;
pub mod network;
pub mod old_settings;
pub mod printers;
pub mod programs;
pub mod reset;
mod search;
pub mod system;
pub mod types;
pub mod updates;
pub mod value;

#[cfg(test)]
mod tests;

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, say};

pub use key::KeyError;
pub use search::TextSearch;
pub use value::{Value, ValueError};

/// The most values one branch can hold.
pub const MAX_BRANCH_VALUES: usize = 512;
/// A file larger than this is not the text of a branch.
pub const MAX_FILE_BYTES: usize = 256 * 1024;
/// How many changes the registry remembers for those who wait for one.
const REMEMBERED_CHANGES: usize = 64;
/// The last line of the text of a branch as the system writes it.
pub const END_MARK: &str = "# End of the branch.";

/// Whether the text of a branch was written to its end: its last line that
/// is not blank is [`END_MARK`]. The system asks this of a text that a
/// change left beside the file it was to replace.
pub fn is_complete(text: &str) -> bool {
    text.lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        == Some(END_MARK)
}

/// One line of the text of a branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'a> {
    /// Nothing but blanks.
    Blank,
    /// A remark: the line begins with `#`.
    Remark,
    /// `key = value`, both trimmed and not looked at any further.
    Value { key: &'a str, value: &'a str },
    /// Anything else.
    Nothing,
}

/// Takes one line of the text of a branch apart. Needs no memory.
pub fn split_line(line: &str) -> Line<'_> {
    let line = line.trim();
    if line.is_empty() {
        return Line::Blank;
    }
    if line.starts_with('#') {
        return Line::Remark;
    }
    match line.split_once('=') {
        Some((key, value)) if !key.trim().is_empty() => Line::Value {
            key: key.trim(),
            value: value.trim(),
        },
        _ => Line::Nothing,
    }
}

/// Looks one value up in the text of a branch without building anything:
/// for the moment at boot when the kernel has no memory to give out yet.
/// `key` is written from below the branch on. Returns the value as it
/// stands in the text, without the quotes around it if it has any; if the
/// key is there more than once, the last line counts, as it does when the
/// whole text is read.
pub fn find_in_text<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut found = None;
    for line in text.lines() {
        if let Line::Value { key: name, value } = split_line(line)
            && key::same(name, key)
        {
            let inner = value
                .strip_prefix('"')
                .and_then(|rest| rest.strip_suffix('"'));
            found = Some(match inner {
                Some(inner) if !inner.contains(['"', '\\']) => inner,
                _ => value,
            });
        }
    }
    found
}

/// One value with its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The whole key, spelled as it was first written.
    pub key: String,
    pub value: Value,
}

/// What [`Registry::set`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The key is new.
    Added,
    /// The key had another value.
    Replaced,
    /// The key had this value already: nothing changed.
    Unchanged,
}

/// Why the registry did not do what it was asked to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Key(KeyError),
    Value(ValueError),
    /// The branch holds [`MAX_BRANCH_VALUES`] values already.
    BranchFull,
}

impl From<KeyError> for Error {
    fn from(error: KeyError) -> Self {
        Error::Key(error)
    }
}

impl From<ValueError> for Error {
    fn from(error: ValueError) -> Self {
        Error::Value(error)
    }
}

impl Say for Error {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Error::Key(error) => error.say(to),
            Error::Value(error) => error.say(to),
            Error::BranchFull => say!(to, "the branch holds {most} values already", most = Plain(MAX_BRANCH_VALUES)),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// What reading the text of a branch gave.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    /// Values the branch holds now.
    pub values: usize,
    /// Lines that say nothing and were passed over: neither blank, nor a
    /// remark, nor a value that can be stored; also a line whose key comes
    /// again further down.
    pub ignored: usize,
}

/// The values of the registry, in memory.
#[derive(Default)]
pub struct Registry {
    /// The entries, by their keys in the form of [`key::lower`].
    entries: BTreeMap<String, Entry>,
    /// Counts the changes. Never zero after the first one.
    generation: u64,
    /// The last changes: the count they got and the key, in the form of
    /// [`key::lower`]. For a whole branch that was read again or removed,
    /// the key is that of the branch.
    recent: VecDeque<(u64, String)>,
}

/// Gives the memory of a value back that is not needed any more. Nothing of what was `secret`
/// is left in it.
fn forget(branch: &str, mut value: Value) {
    if branch == key::SECRET {
        value.wipe();
    }
}

impl Registry {
    pub const fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            generation: 0,
            recent: VecDeque::new(),
        }
    }

    /// Number of values in the whole registry.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The count of the last change. It only ever grows.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn changed(&mut self, key: String) {
        self.generation += 1;
        if self.recent.len() == REMEMBERED_CHANGES {
            self.recent.pop_front();
        }
        self.recent.push_back((self.generation, key));
    }

    /// Whether something at or below `prefix` (normalized; empty for the
    /// whole registry) has changed after the change with the count `since`.
    /// When more has changed since then than the registry remembers, the
    /// answer is yes: whoever asks looks again, and finds what there is.
    pub fn changed_since(&self, prefix: &str, since: u64) -> bool {
        if since >= self.generation {
            return false;
        }
        let oldest = self
            .recent
            .front()
            .map_or(self.generation + 1, |(count, _)| *count);
        if since + 1 < oldest {
            return true;
        }
        let prefix = key::lower(prefix);
        self.recent
            .iter()
            .filter(|(count, _)| *count > since)
            // A change to a whole branch counts for everything in it, and
            // for everything above it.
            .any(|(_, changed)| key::is_under(changed, &prefix) || key::is_under(&prefix, changed))
    }

    /// The value at `key`.
    pub fn get(&self, key: &str) -> Result<Option<&Entry>, KeyError> {
        let key = key::normalize(key)?;
        Ok(self.entries.get(&key::lower(&key)))
    }

    /// Stores `value` at `key`. Returns what that changed and the branch
    /// whose text is to be written again.
    pub fn set(&mut self, key: &str, value: Value) -> Result<(Change, String), Error> {
        let key = key::normalize(key)?;
        let (branch, _) = key::place(&key)?;
        value.check()?;
        let lower = key::lower(&key);
        let change = match self.entries.get_mut(&lower) {
            Some(entry) if entry.value == value => {
                forget(&branch, value);
                Change::Unchanged
            }
            Some(entry) => {
                forget(&branch, core::mem::replace(&mut entry.value, value));
                Change::Replaced
            }
            None => {
                if self.count_in(&branch) >= MAX_BRANCH_VALUES {
                    return Err(Error::BranchFull);
                }
                self.entries.insert(lower.clone(), Entry { key, value });
                Change::Added
            }
        };
        if change != Change::Unchanged {
            self.changed(lower);
        }
        Ok((change, branch))
    }

    /// Stores values that belong together, all of them in one branch, and takes those at the keys in
    /// `gone` out of it. If one of them cannot be stored, nothing is done: half of what belongs
    /// together says something that nobody has said. Returns the branch whose text is to be written
    /// again, or `None` if everything is as before.
    pub fn set_together(&mut self, values: Vec<(String, Value)>, gone: &[String]) -> Result<Option<String>, Error> {
        let lower = |key: &str| key::normalize(key).map(|key| key::lower(&key));
        let gone = gone.iter().map(|key| lower(key)).collect::<Result<BTreeSet<_>, _>>()?;
        let mut added = BTreeSet::new();
        let mut of = None;
        for (key, value) in &values {
            value.check()?;
            let (branch, _) = key::place(&key::normalize(key)?)?;
            let key = lower(key)?;
            if gone.contains(&key) || !self.entries.contains_key(&key) {
                added.insert(key);
            }
            of = Some(branch);
        }
        if let Some(branch) = of {
            let stay = self.of_branch(&branch).filter(|entry| !gone.contains(&key::lower(&entry.key))).count();
            if stay + added.len() > MAX_BRANCH_VALUES {
                return Err(Error::BranchFull);
            }
        }
        // From here on there is a place for everything.
        let mut new = None;
        for key in &gone {
            new = self.remove(key)?.or(new);
        }
        for (key, value) in values {
            let (change, branch) = self.set(&key, value)?;
            if change != Change::Unchanged {
                new = Some(branch);
            }
        }
        Ok(new)
    }

    /// Takes the value at `key` away. Returns the branch whose text is to
    /// be written again, or `None` if there was no such value.
    pub fn remove(&mut self, key: &str) -> Result<Option<String>, Error> {
        let key = key::normalize(key)?;
        let (branch, _) = key::place(&key)?;
        let lower = key::lower(&key);
        let Some(entry) = self.entries.remove(&lower) else {
            return Ok(None);
        };
        forget(&branch, entry.value);
        self.changed(lower);
        Ok(Some(branch))
    }

    /// The entries of a branch (in the form the [`key`] module gives), in
    /// the order of their keys.
    fn of_branch<'a>(&'a self, branch: &'a str) -> impl Iterator<Item = &'a Entry> + 'a {
        self.entries
            .iter()
            .filter(move |(lower, _)| key::is_under(lower, branch) && lower.len() > branch.len())
            .map(|(_, entry)| entry)
    }

    /// Number of values in a branch.
    pub fn count_in(&self, branch: &str) -> usize {
        self.of_branch(branch).count()
    }

    /// Takes a whole branch away. Returns how many values it held.
    pub fn remove_branch(&mut self, branch: &str) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|lower, _| !(key::is_under(lower, branch) && lower.len() > branch.len()));
        let removed = before - self.entries.len();
        if removed > 0 {
            self.changed(String::from(branch));
        }
        removed
    }

    /// Everything at or below `prefix`, in the order of the keys. Nothing
    /// at all as the prefix lists the whole registry.
    pub fn list(&self, prefix: &str) -> Result<impl Iterator<Item = &Entry> + Clone, KeyError> {
        let prefix = key::lower(&key::normalize_prefix(prefix)?);
        Ok(self
            .entries
            .iter()
            .filter(move |(lower, _)| key::is_under(lower, &prefix))
            .map(|(_, entry)| entry))
    }

    /// The branches that hold at least one value, in order.
    pub fn branches(&self) -> Vec<String> {
        let mut branches: Vec<String> = Vec::new();
        for entry in self.entries.values() {
            if let Ok((branch, _)) = key::place(&entry.key)
                && !branches.contains(&branch)
            {
                branches.push(branch);
            }
        }
        branches.sort();
        branches
    }

    /// Replaces what the registry holds of a branch by what `text` says.
    /// Never fails: what cannot be read is counted and passed over.
    pub fn load_branch(&mut self, branch: &str, text: &str) -> Loaded {
        let branch = key::lower(branch);
        self.entries
            .retain(|lower, _| !(key::is_under(lower, &branch) && lower.len() > branch.len()));
        let mut loaded = Loaded::default();
        for line in text.lines() {
            let (name, value) = match split_line(line) {
                Line::Blank | Line::Remark => continue,
                Line::Nothing => {
                    loaded.ignored += 1;
                    continue;
                }
                Line::Value { key, value } => (key, value),
            };
            let mut whole = String::with_capacity(branch.len() + 1 + name.len());
            whole.push_str(&branch);
            whole.push(key::SEPARATOR);
            whole.push_str(name);
            let entry = key::normalize(&whole).ok().and_then(|key| {
                // The key must lie in this very branch: the file of one
                // program says nothing about another.
                let own = key::place(&key).is_ok_and(|(place, _)| place == branch);
                let value = Value::parse(value).ok()?;
                own.then_some(Entry { key, value })
            });
            match entry {
                Some(entry) => {
                    let lower = key::lower(&entry.key);
                    if !self.entries.contains_key(&lower) && loaded.values == MAX_BRANCH_VALUES {
                        loaded.ignored += 1;
                    } else if self.entries.insert(lower, entry).is_some() {
                        // The line further up said something else.
                        loaded.ignored += 1;
                    } else {
                        loaded.values += 1;
                    }
                }
                None => loaded.ignored += 1,
            }
        }
        self.changed(branch);
        loaded
    }

    /// Writes the text of a branch: a few lines of remarks, then every
    /// value on a line of its own, in the order of the keys.
    pub fn write_branch(&self, branch: &str, out: &mut (impl fmt::Write + ?Sized)) -> fmt::Result {
        let branch = key::lower(branch);
        writeln!(out, "# The registry of DuffOS, branch \"{branch}\".")?;
        writeln!(
            out,
            "# One value on a line, as \"key = value\". Text can stand in \"quotes\", a list"
        )?;
        writeln!(
            out,
            "# in [brackets, with commas]. The system writes this file again whenever a"
        )?;
        writeln!(
            out,
            "# value of the branch changes; lines it cannot read are gone then."
        )?;
        for entry in self.of_branch(&branch) {
            // The key from below the branch on.
            let name = entry.key.get(branch.len() + 1..).unwrap_or(&entry.key);
            writeln!(out, "{name} = {}", entry.value)?;
        }
        writeln!(out, "{END_MARK}")
    }
}
