//! The variables of the shell.

use alloc::collections::BTreeMap;
use alloc::string::String;
use core::fmt;

/// The most one variable, and everything else that is made of words, can
/// hold: a loop that doubles a variable gets an error with words, and not
/// all the memory there is.
pub(crate) const MAX_TEXT: usize = 1024 * 1024;
/// The most all variables together can hold.
const MAX_ALL: usize = 4 * MAX_TEXT;

#[derive(Clone)]
pub(crate) struct Variable {
    value: String,
    /// Scripts that are started get it too.
    exported: bool,
}

/// The variables by their names. Capital and small letters are different
/// ones, unlike in the names of commands and files.
#[derive(Clone, Default)]
pub(crate) struct Variables {
    all: BTreeMap<String, Variable>,
    /// How much is in them, names included.
    bytes: usize,
}

/// A value was not stored because there would be too much in the variables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TooLong;

impl fmt::Display for TooLong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("there is no room for a value of this length")
    }
}

impl Variables {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.all.get(name).map(|variable| variable.value.as_str())
    }

    pub fn set(&mut self, name: &str, value: String) -> Result<(), TooLong> {
        let before = self.all.get(name).map_or(0, |variable| name.len() + variable.value.len());
        let bytes = self.bytes - before + name.len() + value.len();
        if value.len() > MAX_TEXT || bytes > MAX_ALL {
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
        Some(variable)
    }

    /// Makes a variable what it was before, or takes it away if there was
    /// none.
    pub fn restore(&mut self, name: &str, before: Option<Variable>) {
        self.remove(name);
        if let Some(variable) = before {
            self.bytes += name.len() + variable.value.len();
            self.all.insert(name.into(), variable);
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
        let mut exported = Self::default();
        for (name, variable) in self.all.iter().filter(|(_, variable)| variable.exported) {
            exported.bytes += name.len() + variable.value.len();
            exported.all.insert(name.clone(), variable.clone());
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_is_given_back() {
        let mut variables = Variables::default();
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
        assert_eq!(variables.bytes, 0);
    }

    #[test]
    fn what_is_exported_is_handed_on() {
        let mut variables = Variables::default();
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
