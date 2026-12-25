//! The memory of the computer.

use super::Setting;
use crate::Value;

/// Whether memory that programs do not use for a while is moved to the disk, where the installation has made a
/// partition for it. From the next start on.
pub const SWAP: &str = "system/memory/swap";

pub(super) const SETTINGS: &[Setting] = &[Setting {
    key: SWAP,
    wanted: "yes or no",
    take: |value, settings| {
        settings.swap = value.as_yes_no()?;
        Some(())
    },
    give: |settings| Value::YesNo(settings.swap),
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
                key: "system/memory/swap",
                value: "no",
                does: |settings| settings.swap = false,
                wrong: "sometimes",
                told: "system/memory/swap = sometimes is not yes or no",
            }],
        );
    }
}
