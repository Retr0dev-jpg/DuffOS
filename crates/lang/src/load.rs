//! Reading a language from its files, for whoever has a way to read files.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{BadLine, Catalogue, Locale, files, parse, set};

/// A language as its files have it.
#[derive(Debug)]
pub struct Loaded {
    texts: Catalogue,
    locale: Locale,
    /// The lines that say nothing, each with the path of its file. The others
    /// around them count.
    pub bad: Vec<(String, BadLine)>,
}

impl Loaded {
    /// Reads the language with this tag. `read` gives the text of the file at a
    /// path, if there is one. `files` are the paths of the files with texts;
    /// where two of them have the same text, the later one counts, and one that
    /// is not there has none. A language is there if the file that describes it
    /// is.
    pub fn read(tag: &str, files: &[String], mut read: impl FnMut(&str) -> Option<String>) -> Option<Self> {
        let described = files::path(tag, files::LANGUAGE);
        let (locale, bad) = Locale::parse(&read(&described)?);
        let mut bad: Vec<_> = bad.into_iter().map(|line| (described.clone(), line)).collect();
        let mut texts = Vec::new();
        for path in files {
            if let Some(text) = read(path) {
                let (more, wrong) = parse(&text);
                texts.extend(more);
                bad.extend(wrong.into_iter().map(|line| (path.clone(), line)));
            }
        }
        Some(Self { texts: Catalogue::new(texts), locale, bad })
    }

    /// What the language calls itself.
    pub fn name(&self) -> &str {
        self.locale.name()
    }

    /// How many texts it has a translation of.
    pub fn texts(&self) -> usize {
        self.texts.len()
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
        let bad: Vec<_> = loaded.bad.iter().map(|(path, line)| format!("{path}, {line}")).collect();
        assert_eq!(bad.len(), 2, "{bad:?}");
        assert!(bad[0].starts_with("/System/Languages/it/language.txt, line 3: "), "{bad:?}");
        assert!(bad[1].starts_with("/mine/it.txt, line 2: "), "{bad:?}");
        assert!(Loaded::read("fr", &files("fr"), read).is_none(), "nothing describes it");
    }
}
