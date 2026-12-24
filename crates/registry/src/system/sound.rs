//! Sound: how loud everything together is, and what it comes out of.

use alloc::vec::Vec;

use duffos_kcore::settings::{AUTOMATIC, DeviceName, Settings, Sound};

use super::Setting;
use crate::Value;

/// How loud it is, 0 to 100. Each program has a level of its own below this one.
pub const VOLUME: &str = "system/sound/volume";
/// The same for headphones, which are nearer to the ear.
pub const VOLUME_HEADPHONES: &str = "system/sound/volume headphones";
/// Nothing is heard: yes or no. The volume stays what it is and holds again
/// afterwards.
pub const MUTED: &str = "system/sound/muted";
/// What the sound comes out of: `automatic`, or the name of a device, "Speaker of Intel HD
/// Audio". If there is no device with this name, or nothing is plugged into its socket, the
/// system chooses.
pub const OUTPUT: &str = "system/sound/output";

const PERCENT: &str = "a number from 0 to 100";

fn percent(value: &Value) -> Option<u8> {
    match value {
        Value::Number(number) => u8::try_from(*number).ok(),
        // The Registry Editor keeps what was a text a text.
        Value::Text(text) => text.parse().ok(),
        _ => None,
    }
    .filter(|&percent| percent <= 100)
}

pub(super) const SETTINGS: &[Setting] = &[
    Setting {
        key: VOLUME,
        wanted: PERCENT,
        take: |value, settings| {
            settings.sound.volume = percent(value)?;
            Some(())
        },
        give: |settings| Value::Number(settings.sound.volume.into()),
    },
    Setting {
        key: VOLUME_HEADPHONES,
        wanted: PERCENT,
        take: |value, settings| {
            settings.sound.headphones = percent(value)?;
            Some(())
        },
        give: |settings| Value::Number(settings.sound.headphones.into()),
    },
    Setting {
        key: MUTED,
        wanted: "yes or no",
        take: |value, settings| {
            settings.sound.muted = value.as_yes_no()?;
            Some(())
        },
        give: |settings| Value::YesNo(settings.sound.muted),
    },
    Setting {
        key: OUTPUT,
        wanted: "automatic or the name of a device for sound",
        take: |value, settings| {
            settings.sound.output = match value {
                Value::Text(text) if text.trim().eq_ignore_ascii_case(AUTOMATIC) => None,
                Value::Text(text) => Some(DeviceName::new(text)?),
                _ => return None,
            };
            Some(())
        },
        give: |settings| Value::from(settings.sound.output.as_ref().map_or(AUTOMATIC, DeviceName::as_str)),
    },
];

/// What has to be written so that the registry says `now` instead of `before`: only what is
/// different, so that nothing is set that nobody has set.
pub fn sound_changes(before: Sound, now: Sound) -> Vec<(&'static str, Value)> {
    let [before, now] = [before, now].map(|sound| Settings { sound, ..Settings::DEFAULT });
    let changes = SETTINGS.iter().map(|setting| (setting.key, (setting.give)(&before), (setting.give)(&now)));
    changes.filter(|(_, before, now)| before != now).map(|(key, _, now)| (key, now)).collect()
}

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
                    does: |settings| settings.sound.volume = 100,
                    wrong: "101",
                    told: "system/sound/volume = 101 is not a number from 0 to 100",
                },
                Example {
                    key: "system/sound/volume headphones",
                    value: "35",
                    does: |settings| settings.sound.headphones = 35,
                    wrong: "loud",
                    told: "system/sound/volume headphones = loud is not a number from 0 to 100",
                },
                Example {
                    key: "system/sound/muted",
                    value: "yes",
                    does: |settings| settings.sound.muted = true,
                    wrong: "quiet",
                    told: "system/sound/muted = quiet is not yes or no",
                },
                Example {
                    key: "system/sound/output",
                    value: "Speaker of Intel HD Audio",
                    does: |settings| settings.sound.output = DeviceName::new("Speaker of Intel HD Audio"),
                    wrong: "2",
                    told: "system/sound/output = 2 is not automatic or the name of a device for sound",
                },
            ],
        );
    }

    #[test]
    fn a_volume_is_a_number_or_the_same_in_letters() {
        let read = |value: Value| crate::system::read(|key| (key == VOLUME).then(|| value.clone()));
        for (value, volume) in [(Value::Number(0), 0), (Value::Number(100), 100), (Value::from("35"), 35)] {
            let (settings, unusable) = read(value);
            assert_eq!((settings.sound.volume, unusable.len()), (volume, 0));
        }
        for value in [Value::Number(-1), Value::Number(356), Value::from("35 %"), Value::YesNo(false)] {
            let (settings, unusable) = read(value);
            assert_eq!((settings.sound.volume, unusable.len()), (60, 1));
        }
    }

    #[test]
    fn only_what_is_different_is_written() {
        let before = Settings::DEFAULT.sound;
        assert_eq!(sound_changes(before, before), []);
        let now = Sound { headphones: 40, output: DeviceName::new("Line output of A"), ..before };
        assert_eq!(sound_changes(before, now), [(VOLUME_HEADPHONES, Value::Number(40)), (OUTPUT, Value::from("Line output of A"))]);
        assert_eq!(sound_changes(now, before), [(VOLUME_HEADPHONES, Value::Number(60)), (OUTPUT, Value::from("automatic"))]);
    }

    #[test]
    fn whoever_has_chosen_no_device_leaves_it_to_the_system() {
        let read = |text: &str| crate::system::read(|key| (key == OUTPUT).then(|| Value::from(text)));
        for (text, unusable) in [("automatic", 0), ("Automatic", 0), ("", 1), ("  ", 1)] {
            let (settings, wrong) = read(text);
            assert_eq!((settings.sound.output, wrong.len()), (None, unusable), "{text}");
        }
    }
}
