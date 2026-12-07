//! What a program says about itself: the text of its DuffOS note.
//!
//! One `key = value` on each line. Lines that are empty, that start with `#`
//! or that have no `=` say nothing and are passed over; of two lines with
//! the same key the first counts.
//!
//! ```text
//! abi = 1
//! id = notepad
//! name = Notepad
//! version = 0.4.0
//! ```

/// The text of a program's note. Reading a key walks the text; there are
/// few lines, and nothing has to be allocated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manifest<'a> {
    text: &'a str,
}

impl<'a> Manifest<'a> {
    /// Takes the text of a note as it is.
    pub fn new(text: &'a str) -> Self {
        Self { text }
    }

    /// The whole text.
    pub fn text(&self) -> &'a str {
        self.text
    }

    /// All lines that say something, as key and value, in their order.
    pub fn entries(&self) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.text.lines().filter_map(|line| {
            let line = line.trim();
            if line.starts_with('#') {
                return None;
            }
            let (key, value) = line.split_once('=')?;
            let key = key.trim();
            (!key.is_empty()).then_some((key, value.trim()))
        })
    }

    /// The value of a key. Keys are matched without regard to case.
    pub fn get(&self, key: &str) -> Option<&'a str> {
        self.entries().find(|(found, _)| found.eq_ignore_ascii_case(key)).map(|(_, value)| value)
    }

    /// The value of a key that is a number.
    pub fn number(&self, key: &str) -> Option<u32> {
        self.get(key)?.parse().ok()
    }

    /// The name the program shows: `name`, and `id` where there is none.
    pub fn name(&self) -> Option<&'a str> {
        self.get("name").or_else(|| self.get("id")).filter(|name| !name.is_empty())
    }
}
