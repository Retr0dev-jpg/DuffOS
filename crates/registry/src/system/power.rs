//! The power: what the computer does when its button is pressed or its lid is closed, the
//! sign of the battery, how bright the screen is, and how fast the processors are to be.

use super::{AUTOMATIC, Pace, PowerAction, Setting};
use crate::Value;

/// What the power button does: `shut down`, or `nothing`.
pub const POWER_BUTTON: &str = "system/power/power button";
/// What closing the lid does: `shut down`, or `nothing`.
pub const LID: &str = "system/power/lid";
/// How full the battery is stands in per cent beside its sign: yes or no.
pub const BATTERY_PERCENTAGE: &str = "system/power/battery percentage";
/// How bright the screen is, in per cent of the brightest, as the user has chosen it;
/// `automatic` leaves it to the firmware.
pub const BRIGHTNESS: &str = "system/power/brightness";
/// What matters more in the processors, where that can be chosen: `saving`, `balanced`, or
/// `fast`.
pub const PROCESSOR: &str = "system/power/processor";

/// What a value says is to be done.
fn action(value: &Value) -> Option<PowerAction> {
    PowerAction::parse(value.as_text()?)
}

/// So many per cent.
fn percent(number: i64) -> Option<u8> {
    u8::try_from(number).ok().filter(|&percent| percent <= 100)
}

pub(super) const SETTINGS: &[Setting] = &[
    Setting {
        key: POWER_BUTTON,
        wanted: "something the power button can do (shut down, nothing)",
        take: |value, settings| {
            settings.power_button = action(value)?;
            Some(())
        },
        give: |settings| Value::from(settings.power_button.name()),
    },
    Setting {
        key: LID,
        wanted: "something the lid can do (shut down, nothing)",
        take: |value, settings| {
            settings.lid = action(value)?;
            Some(())
        },
        give: |settings| Value::from(settings.lid.name()),
    },
    Setting {
        key: BATTERY_PERCENTAGE,
        wanted: "yes or no",
        take: |value, settings| {
            settings.battery_percentage = value.as_yes_no()?;
            Some(())
        },
        give: |settings| Value::YesNo(settings.battery_percentage),
    },
    Setting {
        key: BRIGHTNESS,
        wanted: "a number from 0 to 100 or automatic",
        take: |value, settings| {
            settings.brightness = match value {
                Value::Number(number) => Some(percent(*number)?),
                Value::Text(text) if text.eq_ignore_ascii_case(AUTOMATIC) => None,
                // The Registry Editor keeps what was a text a text.
                Value::Text(text) => Some(percent(text.parse().ok()?)?),
                _ => return None,
            };
            Some(())
        },
        give: |settings| match settings.brightness {
            Some(percent) => Value::Number(percent.into()),
            None => Value::from(AUTOMATIC),
        },
    },
    Setting {
        key: PROCESSOR,
        wanted: "a way for the processors to work (saving, balanced, fast)",
        take: |value, settings| {
            settings.pace = Pace::parse(value.as_text()?)?;
            Some(())
        },
        give: |settings| Value::from(settings.pace.name()),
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
                    key: "system/power/power button",
                    value: "nothing",
                    does: |settings| settings.power_button = PowerAction::Nothing,
                    wrong: "restart",
                    told: "system/power/power button = restart is not something the power button can do (shut down, nothing)",
                },
                Example {
                    key: "system/power/lid",
                    value: "shut down",
                    does: |settings| settings.lid = PowerAction::ShutDown,
                    wrong: "yes",
                    told: "system/power/lid = yes is not something the lid can do (shut down, nothing)",
                },
                Example {
                    key: "system/power/battery percentage",
                    value: "yes",
                    does: |settings| settings.battery_percentage = true,
                    wrong: "87",
                    told: "system/power/battery percentage = 87 is not yes or no",
                },
                Example {
                    key: "system/power/brightness",
                    value: "60",
                    does: |settings| settings.brightness = Some(60),
                    wrong: "101",
                    told: "system/power/brightness = 101 is not a number from 0 to 100 or automatic",
                },
                Example {
                    key: "system/power/processor",
                    value: "fast",
                    does: |settings| settings.pace = Pace::Fast,
                    wrong: "slow",
                    told: "system/power/processor = slow is not a way for the processors to work (saving, balanced, fast)",
                },
            ],
        );
    }

    #[test]
    fn a_brightness_may_be_a_text_as_well() {
        let of = |value: Value| {
            let (settings, unusable) = crate::system::read(|key| (key == BRIGHTNESS).then(|| value.clone()));
            (settings.brightness, unusable.len())
        };
        assert_eq!(of(Value::from("40")), (Some(40), 0));
        assert_eq!(of(Value::from("0")), (Some(0), 0));
        assert_eq!(of(Value::from("Automatic")), (None, 0));
        for wrong in [Value::from("bright"), Value::from("400"), Value::Number(-1), Value::YesNo(true)] {
            assert_eq!(of(wrong), (None, 1));
        }
    }
}
