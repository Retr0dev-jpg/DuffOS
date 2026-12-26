//! What is played one after the other, and what comes next.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

/// What happens behind the last one, or behind each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    /// It is over.
    #[default]
    Off,
    /// It begins again with the first.
    All,
    /// The same one is played again.
    One,
}

impl Repeat {
    /// The one that a click on the button changes to.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    /// The word for it in the registry and for the tests.
    pub fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::All => "all",
            Self::One => "one",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        [Self::Off, Self::All, Self::One].into_iter().find(|repeat| repeat.word() == word)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    path: String,
    /// It was tried and cannot be played.
    is_bad: bool,
}

/// The files, in the order in which they are played.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    entries: Vec<Entry>,
    current: Option<usize>,
    pub repeat: Repeat,
}

impl List {
    /// Puts other files into the list. The one that is played stays the one that is played,
    /// if it is among them, and what could not be played is known on. A file is there once,
    /// however often it is given: files are told apart by their paths, and behind the second
    /// of two that are the same would come what comes behind the first.
    pub fn set(&mut self, paths: impl IntoIterator<Item = String>) {
        let before = core::mem::take(&mut self.entries);
        let was_bad = |path: &str| before.iter().any(|entry| entry.is_bad && entry.path == path);
        let current = self.current.and_then(|at| before.get(at)).map(|entry| entry.path.as_str());
        let mut known = BTreeSet::new();
        let paths = paths.into_iter().filter(|path| known.insert(path.clone()));
        self.entries = paths.map(|path| Entry { is_bad: was_bad(&path), path }).collect();
        self.current = current.and_then(|current| self.find(current));
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn path(&self, at: usize) -> Option<&str> {
        self.entries.get(at).map(|entry| entry.path.as_str())
    }

    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| entry.path.as_str())
    }

    pub fn find(&self, path: &str) -> Option<usize> {
        self.entries.iter().position(|entry| entry.path == path)
    }

    /// The place of the one that is played.
    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// This one is played now. If it could not be played before, it is tried again.
    pub fn go_to(&mut self, at: usize) {
        self.current = (at < self.entries.len()).then_some(at);
        self.set_bad(at, false);
    }

    /// This one is heard now, because it came behind the one before.
    pub fn has_come_to(&mut self, at: usize) {
        self.current = Some(at);
    }

    /// Whether it was tried and cannot be played.
    pub fn is_bad(&self, at: usize) -> bool {
        self.entries.get(at).is_some_and(|entry| entry.is_bad)
    }

    pub fn set_bad(&mut self, at: usize, is_bad: bool) {
        if let Some(entry) = self.entries.get_mut(at) {
            entry.is_bad = is_bad;
        }
    }

    /// Nothing is known any more of those that could not be played.
    pub fn try_all_again(&mut self) {
        for entry in &mut self.entries {
            entry.is_bad = false;
        }
    }

    /// The one behind the one that is played, for whoever asks for it.
    pub fn next(&self) -> Option<usize> {
        let next = self.current.map_or(0, |at| at + 1);
        match next < self.len() {
            true => Some(next),
            false => self.is_round().then_some(0),
        }
    }

    /// The one in front of it.
    pub fn previous(&self) -> Option<usize> {
        match self.current? {
            0 => self.is_round().then(|| self.len() - 1),
            at => Some(at - 1),
        }
    }

    /// Whether the first one comes behind the last.
    fn is_round(&self) -> bool {
        self.repeat != Repeat::Off && !self.is_empty()
    }

    /// The one that comes by itself behind the one with this place: none of those that
    /// cannot be played, so that a list of such files comes to an end.
    pub fn follows(&self, at: usize) -> Option<usize> {
        if self.repeat == Repeat::One && !self.is_bad(at) {
            return (at < self.len()).then_some(at);
        }
        let behind = at + 1..self.len();
        let again = if self.is_round() { 0..(at + 1).min(self.len()) } else { 0..0 };
        behind.chain(again).find(|&at| !self.is_bad(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(repeat: Repeat) -> List {
        let mut list = List { repeat, ..List::default() };
        list.set(["a", "b", "c"].map(String::from));
        list
    }

    #[test]
    fn one_after_the_other_and_no_further() {
        let mut list = list(Repeat::Off);
        assert_eq!((list.current(), list.next(), list.previous()), (None, Some(0), None));
        list.go_to(0);
        assert_eq!((list.next(), list.previous(), list.follows(0)), (Some(1), None, Some(1)));
        list.go_to(2);
        assert_eq!((list.next(), list.previous(), list.follows(2)), (None, Some(1), None));
        list.go_to(3);
        assert_eq!(list.current(), None);
        let empty = List::default();
        assert_eq!((empty.next(), empty.previous(), empty.follows(0)), (None, None, None));
    }

    #[test]
    fn round_and_round() {
        let mut list = list(Repeat::All);
        list.go_to(2);
        assert_eq!((list.next(), list.follows(2)), (Some(0), Some(0)));
        list.go_to(0);
        assert_eq!(list.previous(), Some(2));
        // One alone is played again and again. Whoever asks for the next one gets it.
        list.repeat = Repeat::One;
        assert_eq!((list.next(), list.previous(), list.follows(0)), (Some(1), Some(2), Some(0)));
        let words: Vec<_> = [Repeat::Off, Repeat::All, Repeat::One].into_iter().map(|one| (one.next(), Repeat::from_word(one.word()))).collect();
        assert_eq!(words, [(Repeat::All, Some(Repeat::Off)), (Repeat::One, Some(Repeat::All)), (Repeat::Off, Some(Repeat::One))]);
        assert_eq!(Repeat::from_word("twice"), None);
    }

    #[test]
    fn what_cannot_be_played_is_passed_over_and_comes_to_an_end() {
        let mut list = list(Repeat::All);
        list.go_to(0);
        list.set_bad(1, true);
        assert_eq!((list.next(), list.follows(0)), (Some(1), Some(2)));
        list.set_bad(2, true);
        assert_eq!(list.follows(0), Some(0));
        list.set_bad(0, true);
        assert_eq!([0, 1, 2].map(|at| list.follows(at)), [None; 3]);
        list.repeat = Repeat::One;
        assert_eq!(list.follows(0), None);
        // Whoever asks for it has it tried again.
        list.go_to(1);
        assert!(!list.is_bad(1) && list.is_bad(0));
    }

    #[test]
    fn another_list_with_the_same_one_in_it() {
        let mut list = list(Repeat::Off);
        list.go_to(1);
        list.set_bad(2, true);
        list.set(["0", "a", "b", "c", "d"].map(String::from));
        assert_eq!((list.current(), list.len(), list.is_bad(3), list.is_bad(4)), (Some(2), 5, true, false));
        list.set([String::from("x")]);
        assert_eq!((list.current(), list.next()), (None, Some(0)));
    }
}
