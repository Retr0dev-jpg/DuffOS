//! The keyboard: its layout, and what the menus say about its keys.

use alloc::string::String;
use alloc::vec::Vec;
use core::slice;

use duffos_kcore::keyboard::layout::{Layout, Others, by_id};
use duffos_lang::t;

use super::Setting;
use crate::Value;

/// What the layout is called inside the branch `system`.
macro_rules! layout_in_branch {
    () => {
        "keyboard/layout"
    };
}

/// The layout of the keyboards, by its name: `us`, `it`.
pub const KEYBOARD_LAYOUT: &str = concat!("system/", layout_in_branch!());
/// The same key as the file of the branch has it, from below the branch on: for a
/// start that has to know it before the registry is there.
pub const KEYBOARD_LAYOUT_IN_FILE: &str = layout_in_branch!();
/// The layouts to change to with the system key and the space bar, or with the
/// sign in the taskbar: a list of names. The first is the next one.
pub const OTHER_LAYOUTS: &str = "system/keyboard/other layouts";
/// The keys that do the same as an item of a menu, named beside it: yes or
/// no. One value for the menus of the system and of every program.
pub const SHORTCUT_HINTS: &str = "system/keyboard/shortcut hints";

/// What the user calls a layout, in English: a text for `tr`.
pub fn layout_title(layout: &Layout) -> &'static str {
    match layout.id {
        "us-intl" => t!("US International"),
        "uk" => t!("UK"),
        "it" => t!("Italian"),
        "de" => t!("German"),
        "fr" => t!("French"),
        "es" => t!("Spanish"),
        _ => t!("US"),
    }
}

/// The value for a list of layouts.
pub fn other_layouts(others: &Others) -> Value {
    Value::List(others.iter().map(|layout| String::from(layout.id)).collect())
}

pub(super) const SETTINGS: &[Setting] = &[
    Setting {
        key: KEYBOARD_LAYOUT,
        wanted: "a keyboard layout",
        take: |value, settings| {
            settings.keyboard.layout = by_id(value.as_text()?)?;
            Some(())
        },
        give: |settings| Value::from(settings.keyboard.layout.id),
    },
    Setting {
        key: OTHER_LAYOUTS,
        wanted: "a list of up to 4 keyboard layouts",
        take: |value, settings| {
            // At the command prompt one is easily written without the brackets.
            let ids = match value {
                Value::List(ids) => ids.as_slice(),
                Value::Text(id) => slice::from_ref(id),
                _ => return None,
            };
            let layouts: Vec<_> = ids.iter().map(|id| by_id(id)).collect::<Option<_>>()?;
            settings.keyboard.others = Others::new(layouts)?;
            Some(())
        },
        give: |settings| other_layouts(&settings.keyboard.others),
    },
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
    use alloc::string::ToString;

    use duffos_kcore::keyboard::layout::{ALL, MOST_OTHERS};

    use super::*;
    use crate::system::tests::{Example, check};

    #[test]
    fn the_names_and_what_they_do() {
        check(
            SETTINGS,
            &[
                Example {
                    key: "system/keyboard/layout",
                    value: "it",
                    does: |settings| settings.keyboard.layout = by_id("it").unwrap(),
                    wrong: "klingon",
                    told: "system/keyboard/layout = klingon is not a keyboard layout",
                },
                Example {
                    key: "system/keyboard/other layouts",
                    value: "[it, us-intl]",
                    does: |settings| settings.keyboard.others = Others::new(["it", "us-intl"].map(|id| by_id(id).unwrap())).unwrap(),
                    wrong: "[it, klingon]",
                    told: "system/keyboard/other layouts = [it, klingon] is not a list of up to 4 keyboard layouts",
                },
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

    #[test]
    fn the_layout_is_found_in_the_file_of_the_branch() {
        let mut search = crate::TextSearch::new(KEYBOARD_LAYOUT_IN_FILE);
        search.push(b"keyboard/other layouts = [us]\nkeyboard/layout = it\nlanguage = it\n");
        assert_eq!(search.finish(), Some("it"));
        assert_eq!(KEYBOARD_LAYOUT.strip_prefix("system/"), Some(KEYBOARD_LAYOUT_IN_FILE));
    }

    #[test]
    fn one_other_layout_needs_no_brackets() {
        let read = |text: &str| {
            let value = Value::parse(text).unwrap();
            crate::system::read(|key| (key == OTHER_LAYOUTS).then(|| value.clone()))
        };
        for (text, layouts) in [("IT", 1), ("[it]", 1), ("[]", 0), ("[us, uk, it, de]", 4)] {
            let (settings, unusable) = read(text);
            assert_eq!((settings.keyboard.others.iter().count(), unusable.len()), (layouts, 0), "{text}");
        }
        for text in ["[us, uk, it, de, fr]", "it de", "yes", "5"] {
            assert_eq!(read(text).1.len(), 1, "{text}");
        }
        // The words about what is wanted have the number.
        assert!(SETTINGS[1].wanted.contains(&MOST_OTHERS.to_string()));
    }

    #[test]
    fn a_layout_has_the_same_name_everywhere() {
        for layout in &ALL {
            assert_eq!(layout_title(layout), layout.name);
        }
    }
}
