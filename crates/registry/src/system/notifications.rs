//! The notices: what the desktop does with what the system and the programs
//! tell the user.

use super::Setting;
use crate::Value;

/// Notices come on the screen: yes or no. If not, the user finds them in the
/// list above the clock.
pub const SHOW_NOTICES: &str = "system/notifications/show";

pub(super) const SETTINGS: &[Setting] = &[Setting {
    key: SHOW_NOTICES,
    wanted: "yes or no",
    take: |value, settings| {
        settings.show_notices = value.as_yes_no()?;
        Some(())
    },
    give: |settings| Value::YesNo(settings.show_notices),
}];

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
                    key: "system/notifications/show",
                    value: "no",
                    does: |settings| settings.show_notices = false,
                    wrong: "never",
                    told: "system/notifications/show = never is not yes or no",
                },
            ],
        );
    }
}
