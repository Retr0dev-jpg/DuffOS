//! The settings of the system, as the registry holds them.
//!
//! The kernel acts on some values of the branch `system`. They are in
//! groups, each in a file of its own: the screen, the taskbar, the desktop,
//! the menus and the keyboard, the mouse, the windows, the notices, what things
//! look like, the language, the processors, the power, and the sound. This module is where they are named,
//! read into the one structure the kernel works with ([`Settings`]), and turned
//! back into values when a setting changes. The kernel uses it to build its view
//! of the branch, and the Settings program to show that view and to change it:
//! both read the same values in the same way.
//!
//! A value that is not what its key is for (a colour that does not exist, a
//! text where yes or no belongs) stays in the registry as it is, and what
//! holds when nothing is set is used in its place; [`read`] says which
//! values those were.
//!
//! A new key is a [`Setting`] in the file of its group, with the field of
//! [`Settings`] it is kept in; the test of the group lists the names. A new
//! group is a file and a line in [`GROUPS`]. (The settings of the network
//! are not among these: they are in [`crate::network`].)

mod appearance;
mod desktop;
mod display;
mod keyboard;
mod language;
mod mouse;
mod notifications;
mod power;
mod processors;
mod sound;
mod taskbar;
mod windows;

use alloc::vec::Vec;
use core::fmt;

pub use duffos_kcore::settings::{
    AUTOMATIC, Accent, Backdrop, DeviceName, Language, PowerAction, Scale, Settings, Sound, Theme,
};

use crate::Value;

// The keys, for those who read or write a single one.
pub use appearance::*;
pub use desktop::*;
pub use display::*;
pub use keyboard::*;
pub use language::*;
pub use mouse::*;
pub use notifications::*;
pub use power::*;
pub use processors::*;
pub use sound::*;
pub use taskbar::*;
pub use windows::*;

/// One value of the branch, and how it goes into the settings and comes out
/// of them.
struct Setting {
    key: &'static str,
    /// What the key is for, in words: the log says it about a value that is
    /// something else.
    wanted: &'static str,
    /// Puts what a value says into the settings. `None`, and nothing done,
    /// if it is not what the key is for.
    take: fn(&Value, &mut Settings) -> Option<()>,
    /// The value that stands for what the settings have.
    give: fn(&Settings) -> Value,
}

/// Every setting. The log names the values that cannot be used in this
/// order, and changes are written in it.
const GROUPS: [&[Setting]; 12] = [
    display::SETTINGS,
    taskbar::SETTINGS,
    desktop::SETTINGS,
    keyboard::SETTINGS,
    mouse::SETTINGS,
    windows::SETTINGS,
    notifications::SETTINGS,
    appearance::SETTINGS,
    language::SETTINGS,
    processors::SETTINGS,
    power::SETTINGS,
    sound::SETTINGS,
];

fn all() -> impl Iterator<Item = &'static Setting> {
    GROUPS.into_iter().flatten()
}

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
    for &Setting { key, wanted, take, .. } in all() {
        if let Some(value) = lookup(key)
            && take(&value, &mut settings).is_none()
        {
            unusable.push(Unusable { key, value, wanted });
        }
    }
    (settings, unusable)
}

/// The values to write so that the settings `before` become the settings
/// `after`: one for each setting that differs, and none for the others,
/// which stay as they are in the registry (set or not).
pub fn changes(before: &Settings, after: &Settings) -> Vec<(&'static str, Value)> {
    all()
        .map(|setting| (setting.key, (setting.give)(before), (setting.give)(after)))
        .filter(|(_, before, after)| before != after)
        .map(|(key, _, after)| (key, after))
        .collect()
}

/// Every value of the settings, as it is while nothing is stored at its
/// key: what the Registry Editor shows for such a key.
pub fn defaults() -> Vec<(&'static str, Value)> {
    all()
        .map(|setting| (setting.key, (setting.give)(&Settings::DEFAULT)))
        .collect()
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;
    use alloc::string::{String, ToString};

    use duffos_kcore::display::Size;
    use duffos_kcore::keyboard::layout::{Choice, Others, by_id};
    use duffos_kcore::mouse::Speed;

    use super::*;

    /// What the test of a group says about each of its settings, in their
    /// order.
    pub(super) struct Example {
        /// The key, written out: it is in the registry of everybody who has
        /// changed the setting, and never becomes another one.
        pub key: &'static str,
        /// A value other than the one that holds when nothing is set, and
        /// what it does to the settings.
        pub value: &'static str,
        pub does: fn(&mut Settings),
        /// A value that is not what the key is for.
        pub wrong: &'static str,
        /// What the log says about that one.
        pub told: &'static str,
    }

    /// Tries every setting of a group alone.
    pub(super) fn check(group: &[Setting], examples: &[Example]) {
        let keys: Vec<&str> = group.iter().map(|setting| setting.key).collect();
        let named: Vec<&str> = examples.iter().map(|example| example.key).collect();
        assert_eq!(keys, named);

        for &Example { key, value, does, wrong, told } in examples {
            let only = |text: &str| {
                let value = Value::parse(text).unwrap();
                read(|asked| (asked == key).then(|| value.clone()))
            };
            let mut settings = Settings::DEFAULT;
            does(&mut settings);
            assert_ne!(settings, Settings::DEFAULT, "{key}");

            // It is read from its key, and written back to it alone.
            assert_eq!(only(value), (settings, Vec::new()), "{key}");
            let written = changes(&Settings::DEFAULT, &settings);
            assert_eq!(written, [(key, Value::parse(value).unwrap())]);
            let before = defaults().into_iter().find(|(name, _)| *name == key);
            assert_eq!(changes(&settings, &Settings::DEFAULT), [before.unwrap()]);

            // What is wrong is passed over and named.
            let (settings, unusable) = only(wrong);
            assert_eq!(settings, Settings::DEFAULT, "{key}");
            let unusable: Vec<String> = unusable.iter().map(ToString::to_string).collect();
            assert_eq!(unusable, [told]);
        }
    }

    fn stored(values: &[(&str, Value)]) -> BTreeMap<String, Value> {
        values
            .iter()
            .map(|(key, value)| (key.to_string(), value.clone()))
            .collect()
    }

    #[test]
    fn the_defaults_read_back_as_what_holds_when_nothing_is_set() {
        let values = stored(&defaults());
        // No two settings have the same key.
        assert_eq!(values.len(), all().count());
        let (settings, unusable) = read(|key| values.get(key).cloned());
        assert_eq!(settings, Settings::DEFAULT);
        assert!(unusable.is_empty());
    }

    #[test]
    fn every_key_is_one_of_the_branch() {
        for Setting { key, .. } in all() {
            assert_eq!(crate::key::normalize(key).as_deref(), Ok(*key));
            assert!(key.starts_with("system/"), "{key}");
        }
    }

    #[test]
    fn nothing_stored_gives_what_holds_when_nothing_is_set() {
        let (settings, unusable) = read(|_| None);
        assert_eq!(settings, Settings::DEFAULT);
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
            desktop_icons: false,
            backdrop: Backdrop::Lilac,
            keyboard: Choice {
                layout: by_id("fr").unwrap(),
                others: Others::new([by_id("us-intl").unwrap()]).unwrap(),
            },
            shortcut_hints: false,
            snap_windows: false,
            show_notices: false,
            mouse_speed: Speed::FASTEST,
            left_handed: true,
            scale: Scale::from_percent(125),
            theme: Theme::Dark,
            accent: Accent::Graphite,
            language: Language::parse("pt-br").unwrap(),
            processors: 3,
            power_button: PowerAction::Nothing,
            lid: PowerAction::ShutDown,
            battery_percentage: true,
            brightness: Some(60),
            sound: Sound {
                volume: 0,
                headphones: 5,
                muted: true,
                output: DeviceName::new("Headphones of Intel HD Audio (2)"),
            },
            ..before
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
