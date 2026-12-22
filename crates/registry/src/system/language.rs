//! The language people are spoken to in.

use duffos_kcore::settings::Language;

use super::Setting;
use crate::Value;

/// The language, by its tag: `en`, `it`.
pub const LANGUAGE: &str = "system/language";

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
    use super::*;
    use crate::system::tests::{Example, check};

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
