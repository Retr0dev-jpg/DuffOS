//! The screen.

use alloc::format;

use duffos_kcore::display::Size;
use duffos_kcore::settings::{AUTOMATIC, Scale};

use super::Setting;
use crate::Value;

/// What the size of the screen is called inside the branch `system`.
macro_rules! screen_size_in_branch {
    () => {
        "display/screen size"
    };
}

/// The size of the screen that a start gives it: `1920x1080`, or `automatic`. Another value alone does
/// not change the size of the screen as it is.
pub const SCREEN_SIZE: &str = concat!("system/", screen_size_in_branch!());
/// The same key as the file of the branch has it, from below the branch
/// on. The kernel looks for it there at boot, while only the firmware can
/// read files and the registry is not there yet.
pub const SCREEN_SIZE_IN_FILE: &str = screen_size_in_branch!();
/// How large everything is to be drawn, in percent: `150`, or `automatic`.
pub const SCALE: &str = "system/display/scale";

pub(super) const SETTINGS: &[Setting] = &[
    Setting {
        key: SCREEN_SIZE,
        wanted: "a size of the screen",
        take: |value, settings| {
            let text = value.as_text()?;
            settings.screen = if text.eq_ignore_ascii_case(AUTOMATIC) {
                None
            } else {
                Some(Size::parse(text)?)
            };
            Some(())
        },
        give: |settings| match settings.screen {
            Some(size) => Value::Text(format!("{size}")),
            None => Value::from(AUTOMATIC),
        },
    },
    Setting {
        key: SCALE,
        wanted: "100, 125, 150, 200 or automatic",
        take: |value, settings| {
            settings.scale = match value {
                Value::Number(percent) => Some(Scale::from_percent(*percent)?),
                Value::Text(text) if text.eq_ignore_ascii_case(AUTOMATIC) => None,
                // The Registry Editor keeps what was a text a text.
                Value::Text(text) => Some(Scale::from_percent(text.parse().ok()?)?),
                _ => return None,
            };
            Some(())
        },
        give: |settings| match settings.scale {
            Some(scale) => Value::Number(scale.percent().into()),
            None => Value::from(AUTOMATIC),
        },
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
                    key: "system/display/screen size",
                    value: "1920x1080",
                    does: |settings| settings.screen = Some(Size::new(1920, 1080)),
                    wrong: "large",
                    told: "system/display/screen size = large is not a size of the screen",
                },
                Example {
                    key: "system/display/scale",
                    value: "150",
                    does: |settings| settings.scale = Scale::from_percent(150),
                    wrong: "175",
                    told: "system/display/scale = 175 is not 100, 125, 150, 200 or automatic",
                },
            ],
        );
    }

    #[test]
    fn the_key_in_the_file_is_the_key_without_its_branch() {
        assert_eq!(SCREEN_SIZE, format!("system/{SCREEN_SIZE_IN_FILE}"));
    }

    #[test]
    fn automatic_leaves_the_size_to_the_system() {
        for text in ["automatic", "Automatic"] {
            let (settings, unusable) = crate::system::read(|key| (key == SCREEN_SIZE).then(|| Value::from(text)));
            assert_eq!(settings.screen, None);
            assert!(unusable.is_empty());
        }
    }

    #[test]
    fn a_scale_is_a_number_or_the_same_in_letters() {
        let read = |value: Value| crate::system::read(|key| (key == SCALE).then(|| value.clone()));
        let large = Scale::from_percent(200);
        for (value, scale) in [
            (Value::Number(200), large),
            (Value::from("200"), large),
            (Value::from("automatic"), None),
            (Value::from("Automatic"), None),
        ] {
            let (settings, unusable) = read(value);
            assert_eq!(settings.scale, scale);
            assert!(unusable.is_empty());
        }
        for value in [Value::Number(-150), Value::from("large"), Value::from("150 %"), Value::YesNo(true)] {
            let (settings, unusable) = read(value);
            assert_eq!(settings.scale, None);
            assert_eq!(unusable.len(), 1);
        }
    }
}
