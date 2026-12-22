//! The keyboard, and what the menus say about it.

use super::Setting;
use crate::Value;

/// The keys that do the same as an item of a menu, named beside it: yes or
/// no. One value for the menus of the system and of every program.
pub const SHORTCUT_HINTS: &str = "system/keyboard/shortcut hints";

pub(super) const SETTINGS: &[Setting] = &[
    Setting {
        key: SHORTCUT_HINTS,
        wanted: "yes or no",
        take: |value, settings| {
            settings.shortcut_hints = value.as_yes_no()?;
            Some(())
        },
        give: |settings| Value::YesNo(settings.shortcut_hints),
    },
];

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
                    key: "system/keyboard/shortcut hints",
                    value: "no",
                    does: |settings| settings.shortcut_hints = false,
                    wrong: "some",
                    told: "system/keyboard/shortcut hints = some is not yes or no",
                },
            ],
        );
    }
}
