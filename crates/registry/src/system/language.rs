//! The language people are spoken to in.

use duffos_kcore::settings::Language;

use super::Setting;
use crate::Value;

/// What the language is called inside the branch `system`.
macro_rules! language_in_branch {
    () => {
        "language"
    };
}

/// The language, by its tag: `en`, `it`.
pub const LANGUAGE: &str = concat!("system/", language_in_branch!());
/// The same key as the file of the branch has it, from below the branch on. What a
/// start shows before there is a disk is in that language too, so the kernel looks
/// for it there while the firmware can still read files.
pub const LANGUAGE_IN_FILE: &str = language_in_branch!();

pub(super) const SETTINGS: &[Setting] = &[Setting {
    key: LANGUAGE,
    wanted: "the tag of a language",
    take: |value, settings| {
        settings.language = value.as_text().and_then(Language::parse)?;
        Some(())
    },
    give: |settings| Value::from(settings.language.tag()),
}];

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;
    use crate::TextSearch;
    use crate::system::tests::{Example, check};

    #[test]
    fn it_is_found_in_the_file_of_the_branch() {
        for (line, tag) in [("language = it", Some("it")), ("language = \"pt-br\"", Some("pt-br")), ("languages = it", None)] {
            let mut search = TextSearch::new(LANGUAGE_IN_FILE);
            search.push(format!("desktop/icons = yes\n{line}\ntaskbar/date = no\n").as_bytes());
            let found = search.finish().and_then(Language::parse);
            assert_eq!(found, tag.and_then(Language::parse), "{line}");
        }
        assert_eq!(LANGUAGE, format!("system/{LANGUAGE_IN_FILE}"));
    }

    #[test]
    fn the_names_and_what_they_do() {
        check(
            SETTINGS,
            &[
                Example {
                    key: "system/language",
                    value: "it",
                    does: |settings| settings.language = Language::parse("it").unwrap(),
                    wrong: "../it",
                    told: "system/language = ../it is not the tag of a language",
                },
            ],
        );
    }
}
