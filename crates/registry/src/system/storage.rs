//! The disks other than the one the system runs from.

use super::Setting;
use crate::Value;

/// Whether the volumes on a disk that is plugged in are opened at once: yes or no.
pub const OPEN_REMOVABLE_DISKS: &str = "system/storage/open removable disks";

pub(super) const SETTINGS: &[Setting] = &[Setting {
    key: OPEN_REMOVABLE_DISKS,
    wanted: "yes or no",
    take: |value, settings| {
        settings.open_removable_disks = value.as_yes_no()?;
        Some(())
    },
    give: |settings| Value::YesNo(settings.open_removable_disks),
}];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::tests::{Example, check};

    #[test]
    fn the_names_and_what_they_do() {
        check(
            SETTINGS,
            &[Example {
                key: "system/storage/open removable disks",
                value: "no",
                does: |settings| settings.open_removable_disks = false,
                wrong: "ask",
                told: "system/storage/open removable disks = ask is not yes or no",
            }],
        );
    }
}
