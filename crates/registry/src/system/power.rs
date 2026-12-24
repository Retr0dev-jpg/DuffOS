//! The power: what the computer does when its button is pressed or its lid is closed.

use super::{PowerAction, Setting};
use crate::Value;

/// What the power button does: `shut down`, or `nothing`.
pub const POWER_BUTTON: &str = "system/power/power button";
/// What closing the lid does: `shut down`, or `nothing`.
pub const LID: &str = "system/power/lid";

/// What a value says is to be done.
fn action(value: &Value) -> Option<PowerAction> {
    PowerAction::parse(value.as_text()?)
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
            ],
        );
    }
}
