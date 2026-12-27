//! The variables of the shell.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_lang::{Say, Speaker, say};

use crate::memory::{Memory, Room, size_of_words};

/// The most one variable, and everything else that is made of words, can
/// hold: a loop that doubles a variable gets an error with words, and not
/// all the memory there is.
pub(crate) const MAX_TEXT: usize = 1024 * 1024;
/// The most all variables together can hold.
const MAX_ALL: usize = 4 * MAX_TEXT;
/// The variable that has the current folder as its value as long as nothing
/// else is stored in it.
pub(crate) const FOLDER: &str = "PWD";
/// What a variable takes in memory beyond its name and its value.
const VARIABLE_BYTES: usize = 128;

#[derive(Clone, Debug)]
pub(crate) struct Variable {
    value: String,
    /// Scripts that are started get it too.
    exported: bool,
}

/// The variables by their names. Capital and small letters are different
/// ones, unlike in the names of commands and files.
#[derive(Clone, Debug)]
pub(crate) struct Variables {
    all: BTreeMap<String, Variable>,
    /// How much is in them, names included.
    bytes: usize,
    room: Room,
}

/// `$1`, `$2`...
#[derive(Clone)]
pub(crate) struct Arguments {
    pub words: Vec<String>,
    _room: Room,
}

impl Arguments {
    pub fn new(words: Vec<String>, memory: &Memory) -> Self {
        Self {
            _room: memory.hold(size_of_words(&words)),
            words,
        }
    }
}

impl Variable {
    /// What it takes while it is not among the others.
    pub fn bytes(&self) -> usize {
        self.value.len() + VARIABLE_BYTES
    }
}

/// A value was not stored because there would be too much in the variables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TooLong;

impl Say for TooLong {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        say!(to, "there is no room for a value of this length")
    }
}

impl Variables {
    pub fn new(memory: &Memory) -> Self {
        Self {
            all: BTreeMap::new(),
            bytes: 0,
            room: memory.hold(0),
        }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.all.get(name).map(|variable| variable.value.as_str())
    }

    pub fn set(&mut self, name: &str, value: String) -> Result<(), TooLong> {
        let before = self.all.get(name);
        let count = self.all.len() + usize::from(before.is_none());
        let before = before.map_or(0, |variable| name.len() + variable.value.len());
        let bytes = self.bytes - before + name.len() + value.len();
        if value.len() > MAX_TEXT || bytes > MAX_ALL || !self.room.resize(bytes + count * VARIABLE_BYTES) {
            return Err(TooLong);
        }
        self.bytes = bytes;
        match self.all.get_mut(name) {
            Some(variable) => variable.value = value,
            None => {
                self.all.insert(name.into(), Variable { value, exported: false });
            }
        }
        Ok(())
    }

    /// Takes a variable away and answers what it was.
    pub fn remove(&mut self, name: &str) -> Option<Variable> {
        let variable = self.all.remove(name)?;
        self.bytes -= name.len() + variable.value.len();
        self.count_anew();
        Some(variable)
    }

    /// Counts the room after something was put in or taken out that is
    /// there in any case.
    fn count_anew(&mut self) {
        self.room = self.room.memory().hold(self.bytes + self.all.len() * VARIABLE_BYTES);
    }

    /// Makes a variable what it was before, or takes it away if there was
    /// none.
    pub fn restore(&mut self, name: &str, before: Option<Variable>) {
        self.remove(name);
        if let Some(variable) = before {
            self.bytes += name.len() + variable.value.len();
            self.all.insert(name.into(), variable);
            self.count_anew();
        }
    }

    /// Hands a variable on to the scripts that are started from now on. One
    /// that has no value gets an empty one.
    pub fn export(&mut self, name: &str) -> Result<(), TooLong> {
        if self.get(name).is_none() {
            self.set(name, String::new())?;
        }
        if let Some(variable) = self.all.get_mut(name) {
            variable.exported = true;
        }
        Ok(())
    }

    /// The variables a script is started with.
    pub fn exported(&self) -> Self {
        let mut exported = Self::new(self.room.memory());
        for (name, variable) in self.all.iter().filter(|(_, variable)| variable.exported) {
            exported.bytes += name.len() + variable.value.len();
            exported.all.insert(name.clone(), variable.clone());
        }
        exported.count_anew();
        exported
    }

    /// Every variable in the order of their names: the name, the value, and
    /// whether scripts get it.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str, bool)> {
        self.all
            .iter()
            .map(|(name, variable)| (name.as_str(), variable.value.as_str(), variable.exported))
    }
}

/// A text the way it can be typed to stand for itself.
pub(crate) fn in_quotes(text: &str) -> String {
    let mut quoted = String::from("'");
    quoted.push_str(&text.replace('\'', "'\\''"));
    quoted.push('\'');
    quoted
}

/// What takes a word apart, or is replaced by something else, unless it is
/// in quotes. Signs that only count at the beginning of a word are not
/// among them: a path begins with a `/`.
const NOT_WITHOUT_QUOTES: &str = " \t\n'\"\\$`|&;<>()*?[";

/// A path the way it is typed on a command line: as it is, or in quotes if
/// it would not stay one word that means itself. The same goes for any other word.
pub fn typed_path(path: &str) -> String {
    // The first of them begins a remark, the other one is the folder of the user.
    let means_more = path.starts_with(['#', '~']) || path.contains(|ch| NOT_WITHOUT_QUOTES.contains(ch));
    if !path.is_empty() && !means_more {
        return path.into();
    }
    let mut typed = String::from("\"");
    for ch in path.chars() {
        // These keep their meaning in quotes.
        if matches!(ch, '"' | '\\' | '$' | '`') {
            typed.push('\\');
        }
        typed.push(ch);
    }
    typed.push('"');
    typed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_is_given_back() {
        let memory = Memory::with_most(8 * MAX_ALL);
        let mut variables = Variables::new(&memory);
        for _ in 0..100 {
            variables.set("a", "x".repeat(MAX_TEXT)).unwrap();
            assert_eq!(variables.set("a", "x".repeat(MAX_TEXT + 1)), Err(TooLong));
            variables.set("b", "x".repeat(MAX_TEXT)).unwrap();
            let before = variables.remove("b");
            assert!(variables.remove("b").is_none());
            variables.set("b", "short".into()).unwrap();
            variables.restore("b", before);
            assert_eq!(variables.get("b").map(str::len), Some(MAX_TEXT));
            variables.restore("b", None);
        }
        for name in ["b", "c"] {
            variables.set(name, "x".repeat(MAX_TEXT)).unwrap();
        }
        // The names count too.
        assert_eq!(variables.set("d", "x".repeat(MAX_TEXT)), Err(TooLong));
        assert_eq!(variables.get("d"), None);
        variables.set("d", "x".repeat(MAX_TEXT - 4)).unwrap();
        assert_eq!(variables.bytes, MAX_ALL);
        for name in ["a", "b", "c", "d"] {
            variables.remove(name);
        }
        assert_eq!((variables.bytes, variables.room.taken()), (0, 0));
    }

    #[test]
    fn many_small_ones_take_room_too() {
        let memory = Memory::with_most(MAX_TEXT);
        let mut variables = Variables::new(&memory);
        let stored = (0..).take_while(|number| variables.set(&alloc::format!("x{number}"), String::new()).is_ok()).count();
        assert!((MAX_TEXT / 2 / VARIABLE_BYTES..MAX_TEXT / VARIABLE_BYTES).contains(&stored), "{stored}");
        assert!(!memory.is_full());
        // A value can be made shorter, a copy counts, and it all comes back.
        let copy = variables.clone();
        assert!(memory.is_full());
        drop(copy);
        variables.set("x0", String::new()).unwrap();
        assert_eq!(variables.set("x", String::new()), Err(TooLong));
        for number in 0..stored {
            assert_eq!(variables.remove(&alloc::format!("x{number}")).map(|variable| variable.bytes()), Some(VARIABLE_BYTES));
        }
        assert_eq!(variables.room.taken(), 0);
    }

    #[test]
    fn what_is_exported_is_handed_on() {
        let mut variables = Variables::new(&Memory::new());
        variables.set("a", "1".into()).unwrap();
        variables.set("b", "2".into()).unwrap();
        variables.export("b").unwrap();
        variables.export("c").unwrap();
        // It stays so with another value.
        variables.set("b", "3".into()).unwrap();
        let exported = variables.exported();
        assert_eq!(exported.iter().collect::<Vec<_>>(), [("b", "3", true), ("c", "", true)]);
        assert_eq!(exported.bytes, 3);
    }

    #[test]
    fn quotes_in_quotes() {
        assert_eq!(in_quotes("it's $1"), r"'it'\''s $1'");
        assert_eq!(in_quotes(""), "''");
    }
}
