//! The taskbar.

use super::Setting;
use crate::Value;

/// One button on the taskbar for all windows of a program: yes or no.
pub const GROUP_WINDOWS: &str = "system/taskbar/group windows";
/// The date beside the clock on the taskbar: yes or no.
pub const SHOW_DATE: &str = "system/taskbar/date";

pub(super) const SETTINGS: &[Setting] = &[
    Setting {
        key: GROUP_WINDOWS,
        wanted: "yes or no",
        take: |value, settings| {
            settings.group_windows = value.as_yes_no()?;
            Some(())
        },
        give: |settings| Value::YesNo(settings.group_windows),
    },
    Setting {
        key: SHOW_DATE,
        wanted: "yes or no",
        take: |value, settings| {
            settings.show_date = value.as_yes_no()?;
            Some(())
        },
        give: |settings| Value::YesNo(settings.show_date),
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
                    key: "system/taskbar/group windows",
                    value: "no",
                    does: |settings| settings.group_windows = false,
                    wrong: "maybe",
                    told: "system/taskbar/group windows = maybe is not yes or no",
                },
                Example {
                    key: "system/taskbar/date",
                    value: "no",
                    does: |settings| settings.show_date = false,
                    wrong: "1",
                    told: "system/taskbar/date = 1 is not yes or no",
                },
            ],
        );
    }
}
