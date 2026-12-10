//! The settings of the system, as the registry holds them.
//!
//! The kernel acts on six values of the branch `system`: the size of the
//! screen for the next start, two things about the taskbar, two about the
//! desktop and one about the menus. This module is where they are named, read into the one
//! structure the kernel works with ([`Settings`]), and turned back into
//! values when a setting changes. The kernel uses it to build its view of
//! the branch, and the Settings program to show that view and to change
//! it: both read the same values in the same way.
//!
//! A value that is not what its key is for (a colour that does not exist, a
//! text where yes or no belongs) stays in the registry as it is, and what
//! holds when nothing is set is used in its place; [`read`] says which
//! values those were.

use alloc::format;
use alloc::vec::Vec;
use core::fmt;

use duffos_kcore::display::Size;
pub use duffos_kcore::settings::{AUTOMATIC, Backdrop, Settings};

use crate::Value;

/// What the size of the screen is called inside the branch `system`.
macro_rules! screen_size_in_branch {
    () => {
        "display/screen size"
    };
}

/// The size of the screen for the next start: `1920x1080`, or `automatic`.
pub const SCREEN_SIZE: &str = concat!("system/", screen_size_in_branch!());
/// The same key as the file of the branch has it, from below the branch
/// on. The kernel looks for it there at boot, while only the firmware can
/// read files and the registry is not there yet.
pub const SCREEN_SIZE_IN_FILE: &str = screen_size_in_branch!();
/// One button on the taskbar for all windows of a program: yes or no.
pub const GROUP_WINDOWS: &str = "system/taskbar/group windows";
/// The date beside the clock on the taskbar: yes or no.
pub const SHOW_DATE: &str = "system/taskbar/date";
/// The icons on the desktop: yes or no.
pub const DESKTOP_ICONS: &str = "system/desktop/icons";
/// The colour of the desktop, by its name.
pub const BACKDROP: &str = "system/desktop/colour";
/// The keys that do the same as an item of a menu, named beside it: yes or
/// no. One value for the menus of the system and of every program.
pub const SHORTCUT_HINTS: &str = "system/keyboard/shortcut hints";

/// A value of the system's branch that is not what its key is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unusable {
    pub key: &'static str,
    pub value: Value,
    /// What the key is for, in words.
    pub wanted: &'static str,
}

impl fmt::Display for Unusable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} = {} is not {}", self.key, self.value, self.wanted)
    }
}

/// The settings that the values of the registry stand for. `lookup` gives
/// the value at a key, if one is stored there. Also returns the values
/// that could not be used.
pub fn read(mut lookup: impl FnMut(&str) -> Option<Value>) -> (Settings, Vec<Unusable>) {
    let mut settings = Settings::DEFAULT;
    let mut unusable = Vec::new();
    let mut pass_over = |key, value, wanted| unusable.push(Unusable { key, value, wanted });

    if let Some(value) = lookup(SCREEN_SIZE) {
        let size = value.as_text().and_then(|text| {
            if text.eq_ignore_ascii_case(AUTOMATIC) {
                Some(None)
            } else {
                Size::parse(text).map(Some)
            }
        });
        match size {
            Some(size) => settings.screen = size,
            None => pass_over(SCREEN_SIZE, value, "a size of the screen"),
        }
    }
    for (key, flag) in [
        (GROUP_WINDOWS, &mut settings.group_windows),
        (SHOW_DATE, &mut settings.show_date),
        (DESKTOP_ICONS, &mut settings.desktop_icons),
        (SHORTCUT_HINTS, &mut settings.shortcut_hints),
    ] {
        if let Some(value) = lookup(key) {
            match value.as_yes_no() {
                Some(yes) => *flag = yes,
                None => pass_over(key, value, "yes or no"),
            }
        }
    }
    if let Some(value) = lookup(BACKDROP) {
        match value.as_text().and_then(Backdrop::parse) {
            Some(backdrop) => settings.backdrop = backdrop,
            None => pass_over(BACKDROP, value, "a colour of the desktop"),
        }
    }
    (settings, unusable)
}

/// The values to write so that the settings `before` become the settings
/// `after`: one for each setting that differs, and none for the others,
/// which stay as they are in the registry (set or not).
pub fn changes(before: &Settings, after: &Settings) -> Vec<(&'static str, Value)> {
    let mut changes = Vec::new();
    if before.screen != after.screen {
        let value = match after.screen {
            Some(size) => Value::Text(format!("{size}")),
            None => Value::from(AUTOMATIC),
        };
        changes.push((SCREEN_SIZE, value));
    }
    for (key, before, after) in [
        (GROUP_WINDOWS, before.group_windows, after.group_windows),
        (SHOW_DATE, before.show_date, after.show_date),
        (DESKTOP_ICONS, before.desktop_icons, after.desktop_icons),
        (SHORTCUT_HINTS, before.shortcut_hints, after.shortcut_hints),
    ] {
        if before != after {
            changes.push((key, Value::YesNo(after)));
        }
    }
    if before.backdrop != after.backdrop {
        changes.push((BACKDROP, Value::from(after.backdrop.name())));
    }
    changes
}

/// Every value of the settings, as it is while nothing is stored at its
/// key: what the Registry Editor shows for such a key.
pub fn defaults() -> Vec<(&'static str, Value)> {
    let default = Settings::DEFAULT;
    let screen = match default.screen {
        Some(size) => Value::Text(format!("{size}")),
        None => Value::from(AUTOMATIC),
    };
    alloc::vec![
        (SCREEN_SIZE, screen),
        (GROUP_WINDOWS, Value::YesNo(default.group_windows)),
        (SHOW_DATE, Value::YesNo(default.show_date)),
        (DESKTOP_ICONS, Value::YesNo(default.desktop_icons)),
        (BACKDROP, Value::from(default.backdrop.name())),
        (SHORTCUT_HINTS, Value::YesNo(default.shortcut_hints)),
    ]
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;
    use alloc::string::{String, ToString};

    use super::*;

    fn stored(values: &[(&str, Value)]) -> BTreeMap<String, Value> {
        values
            .iter()
            .map(|(key, value)| (key.to_string(), value.clone()))
            .collect()
    }

    #[test]
    fn the_defaults_read_back_as_what_holds_when_nothing_is_set() {
        let values = stored(&defaults());
        assert_eq!(values.len(), 6);
        let (settings, unusable) = read(|key| values.get(key).cloned());
        assert_eq!(settings, Settings::DEFAULT);
        assert!(unusable.is_empty());
    }

    #[test]
    fn the_key_in_the_file_is_the_key_without_its_branch() {
        assert_eq!(SCREEN_SIZE, format!("system/{SCREEN_SIZE_IN_FILE}"));
    }

    #[test]
    fn nothing_stored_gives_what_holds_when_nothing_is_set() {
        let (settings, unusable) = read(|_| None);
        assert_eq!(settings, Settings::DEFAULT);
        assert!(unusable.is_empty());
    }

    #[test]
    fn every_setting_is_read_from_its_key() {
        let values = stored(&[
            (SCREEN_SIZE, Value::from("1920x1080")),
            (GROUP_WINDOWS, Value::YesNo(false)),
            (SHOW_DATE, Value::YesNo(false)),
            (DESKTOP_ICONS, Value::YesNo(false)),
            (BACKDROP, Value::from("sage")),
            (SHORTCUT_HINTS, Value::YesNo(false)),
        ]);
        let (settings, unusable) = read(|key| values.get(key).cloned());
        assert_eq!(
            settings,
            Settings {
                screen: Some(Size::new(1920, 1080)),
                group_windows: false,
                show_date: false,
                desktop_icons: false,
                backdrop: Backdrop::Sage,
                shortcut_hints: false,
            }
        );
        assert!(unusable.is_empty());

        let values = stored(&[(SCREEN_SIZE, Value::from("Automatic"))]);
        let (settings, unusable) = read(|key| values.get(key).cloned());
        assert_eq!(settings.screen, None);
        assert!(unusable.is_empty());
    }

    #[test]
    fn a_value_of_the_wrong_kind_is_passed_over_and_named() {
        let values = stored(&[
            (SCREEN_SIZE, Value::from("large")),
            (GROUP_WINDOWS, Value::from("maybe")),
            (SHOW_DATE, Value::YesNo(false)),
            (DESKTOP_ICONS, Value::Number(1)),
            (BACKDROP, Value::from("black")),
            (SHORTCUT_HINTS, Value::from("some")),
        ]);
        let (settings, unusable) = read(|key| values.get(key).cloned());
        // The one value that can be used is; the rest is as if not set.
        assert_eq!(
            settings,
            Settings {
                show_date: false,
                ..Settings::DEFAULT
            }
        );
        let told: Vec<String> = unusable.iter().map(ToString::to_string).collect();
        assert_eq!(
            told,
            [
                "system/display/screen size = large is not a size of the screen",
                "system/taskbar/group windows = maybe is not yes or no",
                "system/desktop/icons = 1 is not yes or no",
                "system/keyboard/shortcut hints = some is not yes or no",
                "system/desktop/colour = black is not a colour of the desktop",
            ]
        );
    }

    #[test]
    fn only_what_differs_is_written() {
        let before = Settings::DEFAULT;
        assert!(changes(&before, &before).is_empty());

        let after = Settings {
            screen: Some(Size::new(1024, 768)),
            backdrop: Backdrop::Slate,
            ..before
        };
        assert_eq!(
            changes(&before, &after),
            [
                (SCREEN_SIZE, Value::from("1024x768")),
                (BACKDROP, Value::from("Slate"))
            ]
        );
        assert_eq!(
            changes(&after, &before),
            [
                (SCREEN_SIZE, Value::from("automatic")),
                (BACKDROP, Value::from("Mist"))
            ]
        );

        let after = Settings {
            group_windows: false,
            show_date: false,
            desktop_icons: false,
            shortcut_hints: false,
            ..before
        };
        assert_eq!(
            changes(&before, &after),
            [
                (GROUP_WINDOWS, Value::YesNo(false)),
                (SHOW_DATE, Value::YesNo(false)),
                (DESKTOP_ICONS, Value::YesNo(false)),
                (SHORTCUT_HINTS, Value::YesNo(false)),
            ]
        );
    }

    #[test]
    fn what_was_written_is_read_back() {
        let before = Settings::DEFAULT;
        let after = Settings {
            screen: Some(Size::new(800, 600)),
            group_windows: false,
            show_date: true,
            desktop_icons: false,
            backdrop: Backdrop::Lilac,
            shortcut_hints: false,
        };
        let mut values = BTreeMap::new();
        for (key, value) in changes(&before, &after) {
            // As the registry does it: by way of the text of the value.
            values.insert(key, Value::parse(&value.to_string()).unwrap());
        }
        let (read_back, unusable) = read(|key| values.get(key).cloned());
        assert_eq!(read_back, after);
        assert!(unusable.is_empty());
    }
}
