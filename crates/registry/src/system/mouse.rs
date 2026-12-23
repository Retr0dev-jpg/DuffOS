//! The mouse.

use duffos_kcore::mouse::Speed;

use super::Setting;
use crate::Value;

/// How far the pointer goes when the mouse is moved: 1, slow, to 9, fast. With 5
/// it goes as far as the mouse says.
pub const MOUSE_SPEED: &str = "system/mouse/speed";
/// The mouse lies in the left hand, and its two buttons change places: yes or
/// no.
pub const LEFT_HANDED: &str = "system/mouse/left-handed";

pub(super) const SETTINGS: &[Setting] = &[
    Setting {
        key: MOUSE_SPEED,
        wanted: "a number from 1 to 9",
        take: |value, settings| {
            settings.mouse_speed = match value {
                Value::Number(number) => Speed::new(*number)?,
                // The Registry Editor keeps what was a text a text.
                Value::Text(text) => Speed::new(text.parse().ok()?)?,
                _ => return None,
            };
            Some(())
        },
        give: |settings| Value::Number(settings.mouse_speed.number().into()),
    },
    Setting {
        key: LEFT_HANDED,
        wanted: "yes or no",
        take: |value, settings| {
            settings.left_handed = value.as_yes_no()?;
            Some(())
        },
        give: |settings| Value::YesNo(settings.left_handed),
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
                    key: "system/mouse/speed",
                    value: "7",
                    does: |settings| settings.mouse_speed = Speed::new(7).unwrap(),
                    wrong: "10",
                    told: "system/mouse/speed = 10 is not a number from 1 to 9",
                },
                Example {
                    key: "system/mouse/left-handed",
                    value: "yes",
                    does: |settings| settings.left_handed = true,
                    wrong: "left",
                    told: "system/mouse/left-handed = left is not yes or no",
                },
            ],
        );
    }

    #[test]
    fn a_speed_is_a_number_or_the_same_in_letters() {
        let read = |value: Value| crate::system::read(|key| (key == MOUSE_SPEED).then(|| value.clone()));
        for value in [Value::Number(9), Value::from("9")] {
            let (settings, unusable) = read(value);
            assert_eq!(settings.mouse_speed, Speed::FASTEST);
            assert!(unusable.is_empty());
        }
        for value in [Value::Number(0), Value::Number(-5), Value::from("fast"), Value::YesNo(true)] {
            let (settings, unusable) = read(value);
            assert_eq!(settings.mouse_speed, Speed::AS_IT_COMES);
            assert_eq!(unusable.len(), 1);
        }
    }
}
