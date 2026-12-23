//! The windows: what the desktop does with them.

use super::Setting;
use crate::Value;

/// A window dragged to an edge of the screen takes that half of it: yes or
/// no.
pub const SNAP_WINDOWS: &str = "system/windows/snap";

pub(super) const SETTINGS: &[Setting] = &[Setting {
    key: SNAP_WINDOWS,
    wanted: "yes or no",
    take: |value, settings| {
        settings.snap_windows = value.as_yes_no()?;
        Some(())
    },
    give: |settings| Value::YesNo(settings.snap_windows),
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
                    key: "system/windows/snap",
                    value: "no",
                    does: |settings| settings.snap_windows = false,
                    wrong: "left",
                    told: "system/windows/snap = left is not yes or no",
                },
            ],
        );
    }
}
