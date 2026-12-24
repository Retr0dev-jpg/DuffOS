//! Reading a language from its files, for whoever has a way to read files.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{BadLine, Catalogue, Locale, catalogue, english, files, set};

/// How many of the lines that say nothing are kept, for the log to name. A
/// file that is something else altogether has a hundred thousand of them, and
/// nobody reads so many; a computer with little memory could not even hold them.
const KEPT_LINES: usize = 5;

/// A language as its files have it.
#[derive(Debug)]
pub struct Loaded {
    texts: Catalogue,
    locale: Locale,
    /// The first lines that say nothing, each with the path of its file. The
    /// others around them count.
    pub bad: Vec<(String, BadLine)>,
    /// How many such lines there are in all.
    pub bad_lines: usize,
}

impl Loaded {
    /// Reads the language with this tag. `read` gives the text of the file at a
    /// path, if there is one. `files` are the paths of the files with texts;
    /// where two of them have the same text, the later one counts, and one that
    /// is not there has none. A language is there if the file that describes it
    /// is.
    pub fn read(tag: &str, files: &[String], mut read: impl FnMut(&str) -> Option<String>) -> Option<Self> {
        let (mut bad, mut bad_lines) = (Vec::new(), 0);
        let mut passed_over = |path: &str, line| {
            bad_lines += 1;
            if bad.len() < KEPT_LINES {
                bad.push((String::from(path), line));
            }
        };
        let described = files::path(tag, files::LANGUAGE);
        let locale = Locale::read(&read(&described)?, &mut |line| passed_over(&described, line));
        let mut texts = Vec::new();
        for path in files {
            if let Some(text) = read(path) {
                catalogue::read(&text, &mut texts, &mut |line| passed_over(path, line));
            }
        }
        Some(Self { texts: Catalogue::new(texts), locale, bad, bad_lines })
    }

    /// What the language calls itself.
    pub fn name(&self) -> &str {
        self.locale.name()
    }

    /// How many texts it has a translation of.
    pub fn texts(&self) -> usize {
        self.texts.len()
    }

    /// A text in this language, for somebody who says a few things in it and goes on in the
    /// one in use.
    pub fn tr<'a>(&'a self, text: &'a str) -> &'a str {
        self.texts.get(text).unwrap_or_else(|| english(text))
    }

    /// How it writes dates and numbers.
    pub fn locale(&self) -> &Locale {
        &self.locale
    }

    /// From now on, this is the language in use, for good ([`set`]).
    pub fn use_from_now_on(self) {
        set(Some(Box::leak(Box::new(self.texts))), Box::leak(Box::new(self.locale)));
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    #[test]
    fn a_language_is_read_from_its_files() {
        let read = |path: &str| {
            let text = match path {
                "/System/Languages/it/language.txt" => "name = Italiano\ndecimal = ,\nnonsense",
                "/System/Languages/it/common.txt" => "\"Close\" = \"Chiudi\"\n\"Open\" = \"Apri\"",
                "/mine/it.txt" => "\"Open\" = \"Avvia\"\nClose",
                _ => return None,
            };
            Some(String::from(text))
        };
        let files = |tag| [files::path(tag, files::COMMON), files::path(tag, "nothing"), String::from("/mine/it.txt")];
        let loaded = Loaded::read("it", &files("it"), read).expect("it is there");
        assert_eq!((loaded.name(), loaded.texts()), ("Italiano", 2));
        assert_eq!((loaded.texts.get("Open"), loaded.texts.get("Close")), (Some("Avvia"), Some("Chiudi")));
        assert_eq!((loaded.tr("Open"), loaded.tr("Print"), loaded.tr("Open|state")), ("Avvia", "Print", "Open"));
        assert_eq!(loaded.locale().name(), "Italiano");
        let bad: Vec<_> = loaded.bad.iter().map(|(path, line)| format!("{path}, {line}")).collect();
        assert_eq!((bad.len(), loaded.bad_lines), (2, 2), "{bad:?}");
        assert!(bad[0].starts_with("/System/Languages/it/language.txt, line 3: "), "{bad:?}");
        assert!(bad[1].starts_with("/mine/it.txt, line 2: "), "{bad:?}");
        assert!(Loaded::read("fr", &files("fr"), read).is_none(), "nothing describes it");
    }

    #[test]
    fn of_files_that_are_something_else_a_few_lines_are_kept() {
        let read = |path: &str| {
            Some(if path == "/last" { String::from("\"Close\" = \"Chiudi\"") } else { "what is this\n".repeat(20_000) })
        };
        let loaded = Loaded::read("it", &[files::path("it", files::COMMON), String::from("/last")], read).expect("it is there");
        assert_eq!(loaded.bad_lines, 40_000);
        let lines: Vec<_> = loaded.bad.iter().map(|(path, bad)| (path.as_str(), bad.line)).collect();
        assert_eq!(lines, [1, 2, 3, 4, 5].map(|line| ("/System/Languages/it/language.txt", line)));
        // What says something is found among all that.
        assert_eq!((loaded.texts(), loaded.texts.get("Close")), (1, Some("Chiudi")));
    }
}
