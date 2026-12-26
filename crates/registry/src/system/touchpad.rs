//! The touchpad.

use duffos_kcore::mouse::Speed;

use super::Setting;
use crate::Value;

/// How far the pointer goes when a finger moves on the pad: 1, slow, to 9, fast.
pub const TOUCHPAD_SPEED: &str = "system/touchpad/speed";
/// Touching the pad for a moment is a click: yes or no.
pub const TAP_TO_CLICK: &str = "system/touchpad/tap to click";
/// What is in a window goes the way two fingers go: yes or no. If not, the view
/// does.
pub const NATURAL_SCROLLING: &str = "system/touchpad/natural scrolling";
/// The pad does nothing while somebody types: yes or no.
pub const IGNORE_WHILE_TYPING: &str = "system/touchpad/ignore while typing";

pub(super) const SETTINGS: &[Setting] = &[
    Setting {
        key: TOUCHPAD_SPEED,
        wanted: "a number from 1 to 9",
        take: |value, settings| {
            settings.touchpad.speed = match value {
                Value::Number(number) => Speed::new(*number)?,
                // The Registry Editor keeps what was a text a text.
                Value::Text(text) => Speed::new(text.parse().ok()?)?,
                _ => return None,
            };
            Some(())
        },
        give: |settings| Value::Number(settings.touchpad.speed.number().into()),
    },
    Setting {
        key: TAP_TO_CLICK,
        wanted: "yes or no",
        take: |value, settings| {
            settings.touchpad.tap = value.as_yes_no()?;
            Some(())
        },
        give: |settings| Value::YesNo(settings.touchpad.tap),
    },
    Setting {
        key: NATURAL_SCROLLING,
        wanted: "yes or no",
        take: |value, settings| {
            settings.touchpad.natural = value.as_yes_no()?;
            Some(())
        },
        give: |settings| Value::YesNo(settings.touchpad.natural),
    },
    Setting {
        key: IGNORE_WHILE_TYPING,
        wanted: "yes or no",
        take: |value, settings| {
            settings.touchpad.ignore_while_typing = value.as_yes_no()?;
            Some(())
        },
        give: |settings| Value::YesNo(settings.touchpad.ignore_while_typing),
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
                    key: "system/touchpad/speed",
                    value: "2",
                    does: |settings| settings.touchpad.speed = Speed::new(2).unwrap(),
                    wrong: "0",
                    told: "system/touchpad/speed = 0 is not a number from 1 to 9",
                },
                Example {
                    key: "system/touchpad/tap to click",
                    value: "no",
                    does: |settings| settings.touchpad.tap = false,
                    wrong: "twice",
                    told: "system/touchpad/tap to click = twice is not yes or no",
                },
                Example {
                    key: "system/touchpad/natural scrolling",
                    value: "no",
                    does: |settings| settings.touchpad.natural = false,
                    wrong: "down",
                    told: "system/touchpad/natural scrolling = down is not yes or no",
                },
                Example {
                    key: "system/touchpad/ignore while typing",
                    value: "no",
                    does: |settings| settings.touchpad.ignore_while_typing = false,
                    wrong: "400",
                    told: "system/touchpad/ignore while typing = 400 is not yes or no",
                },
            ],
        );
    }

    #[test]
    fn the_speed_is_another_one_than_that_of_the_mouse() {
        let read = |value: Value| crate::system::read(|key| (key == TOUCHPAD_SPEED).then(|| value.clone())).0;
        for value in [Value::Number(9), Value::from("9")] {
            let settings = read(value);
            assert_eq!((settings.touchpad.speed, settings.mouse_speed), (Speed::FASTEST, Speed::AS_IT_COMES));
        }
    }
}
