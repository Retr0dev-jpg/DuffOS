//! Sound: how loud everything together is.

use super::Setting;
use crate::Value;

/// How loud it is, 0 to 100. Each program has a level of its own below this one.
pub const VOLUME: &str = "system/sound/volume";
/// Nothing is heard: yes or no. The volume stays what it is and holds again
/// afterwards.
pub const MUTED: &str = "system/sound/muted";

pub(super) const SETTINGS: &[Setting] = &[
    Setting {
        key: VOLUME,
        wanted: "a number from 0 to 100",
        take: |value, settings| {
            settings.volume = match value {
                Value::Number(number) => u8::try_from(*number).ok(),
                // The Registry Editor keeps what was a text a text.
                Value::Text(text) => text.parse().ok(),
                _ => None,
            }
            .filter(|&percent| percent <= 100)?;
            Some(())
        },
        give: |settings| Value::Number(settings.volume.into()),
    },
    Setting {
        key: MUTED,
        wanted: "yes or no",
        take: |value, settings| {
            settings.muted = value.as_yes_no()?;
            Some(())
        },
        give: |settings| Value::YesNo(settings.muted),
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
                    key: "system/sound/volume",
                    value: "100",
                    does: |settings| settings.volume = 100,
                    wrong: "101",
                    told: "system/sound/volume = 101 is not a number from 0 to 100",
                },
                Example {
                    key: "system/sound/muted",
                    value: "yes",
                    does: |settings| settings.muted = true,
                    wrong: "quiet",
                    told: "system/sound/muted = quiet is not yes or no",
                },
            ],
        );
    }

    #[test]
    fn a_volume_is_a_number_or_the_same_in_letters() {
        let read = |value: Value| crate::system::read(|key| (key == VOLUME).then(|| value.clone()));
        for (value, volume) in [(Value::Number(0), 0), (Value::Number(100), 100), (Value::from("35"), 35)] {
            let (settings, unusable) = read(value);
            assert_eq!((settings.volume, unusable.len()), (volume, 0));
        }
        for value in [Value::Number(-1), Value::Number(356), Value::from("35 %"), Value::YesNo(false)] {
            let (settings, unusable) = read(value);
            assert_eq!((settings.volume, unusable.len()), (60, 1));
        }
    }
}
