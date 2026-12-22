//! The desktop: what is on it. The colour behind that is in the group of
//! what things look like.

use super::Setting;
use crate::Value;

/// The icons on the desktop: yes or no.
pub const DESKTOP_ICONS: &str = "system/desktop/icons";

pub(super) const SETTINGS: &[Setting] = &[
    Setting {
        key: DESKTOP_ICONS,
        wanted: "yes or no",
        take: |value, settings| {
            settings.desktop_icons = value.as_yes_no()?;
            Some(())
        },
        give: |settings| Value::YesNo(settings.desktop_icons),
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
                    key: "system/desktop/icons",
                    value: "no",
                    does: |settings| settings.desktop_icons = false,
                    wrong: "1",
                    told: "system/desktop/icons = 1 is not yes or no",
                },
            ],
        );
    }
}
