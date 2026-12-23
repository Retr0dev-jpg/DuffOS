//! The words of this crate in the language of the user.
//!
//! The files of the languages are on the volume of the system, and nothing can read
//! them yet. So the few words that are needed are built in: `languages/<tag>/boot.txt`,
//! which `cargo xtask words` holds against the sources like the others.

/// The languages that have such a file, by their tags.
const FILES: [(&str, &str); 1] = [("it", include_str!("../../../languages/it/boot.txt"))];

/// A language that something is said in.
#[derive(Clone, Copy)]
pub struct Words {
    /// The lines of its file; none for English.
    file: &'static str,
}

impl Words {
    /// The language with this tag, or English if there is no file for it.
    pub fn of(tag: &str) -> Self {
        let file = FILES.iter().find(|(of, _)| *of == tag).map_or("", |(_, file)| file);
        Self { file }
    }

    /// A text of this crate in this language.
    pub fn say(self, text: &'static str) -> &'static str {
        duffos_lang::find(self.file, text).unwrap_or(text)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn every_language_with_a_file_is_built_in() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../languages");
        let mut tags = Vec::new();
        for entry in std::fs::read_dir(folder).unwrap().flatten().filter(|entry| entry.path().join("boot.txt").exists()) {
            tags.push(entry.file_name().into_string().unwrap());
        }
        tags.sort();
        assert_eq!(tags, FILES.map(|(tag, _)| tag));
    }

    #[test]
    fn a_language_that_is_not_there_is_english() {
        assert_eq!(Words::of("it").say("Turn off"), "Spegni");
        for tag in ["en", "de", ""] {
            assert_eq!(Words::of(tag).say("Turn off"), "Turn off", "{tag}");
        }
        assert_eq!(Words::of("it").say(""), "");
    }
}
