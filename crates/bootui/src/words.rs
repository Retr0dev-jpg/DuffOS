//! The words in the language of the user that are needed before there is a volume of the
//! system.
//!
//! The files of the languages are on that volume, and nothing can read them yet. So what is
//! needed is built in: for this crate `languages/<tag>/boot.txt`, which `cargo xtask words`
//! holds against the sources like the others, and for the kernel, which asks for the password
//! of an encrypted disk, the file with its own texts ([`carried`]).

use duffos_lang::files;

/// What is built in of a language.
struct BuiltIn {
    tag: &'static str,
    boot: &'static str,
    /// What the kernel reads otherwise from the volume of the system.
    language: &'static str,
    system: &'static str,
}

/// The languages that have such files.
const BUILT_IN: [BuiltIn; 1] = [BuiltIn {
    tag: "it",
    boot: include_str!("../../../languages/it/boot.txt"),
    language: include_str!("../../../languages/it/language.txt"),
    system: include_str!("../../../languages/it/system.txt"),
}];

/// The file of a language at this path of the volume of the system, if it is built in.
pub fn carried(path: &str) -> Option<&'static str> {
    let is = |tag, file| files::path(tag, file) == path;
    BUILT_IN.iter().find_map(|of| match of.tag {
        tag if is(tag, files::LANGUAGE) => Some(of.language),
        tag if is(tag, files::SYSTEM) => Some(of.system),
        _ => None,
    })
}

/// A language that something is said in.
#[derive(Clone, Copy)]
pub struct Words {
    /// The lines of its file; none for English.
    file: &'static str,
}

impl Words {
    /// The language with this tag, or English if there is no file for it.
    pub fn of(tag: &str) -> Self {
        let file = BUILT_IN.iter().find(|of| of.tag == tag).map_or("", |of| of.boot);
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
        assert_eq!(tags, BUILT_IN.each_ref().map(|of| of.tag));
    }

    #[test]
    fn what_the_kernel_carries_is_enough_for_its_panel() {
        let read = |path: &str| carried(path).map(String::from);
        let loaded = duffos_lang::Loaded::read("it", &[files::path("it", files::SYSTEM)], read).unwrap();
        assert_eq!((loaded.name(), loaded.bad_lines), ("Italiano", 0));
        loaded.use_from_now_on();
        assert_eq!(duffos_lang::tr("This disk is encrypted"), "Questo disco è cifrato");
        assert!(carried(&files::path("de", files::SYSTEM)).is_none());
        assert!(carried(&files::path("it", files::COMMON)).is_none());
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
