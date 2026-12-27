//! Bluetooth.

use super::Setting;
use crate::Value;

/// Whether an adapter for Bluetooth is used: yes or no.
pub const BLUETOOTH_ON: &str = "system/bluetooth/on";

pub(super) const SETTINGS: &[Setting] = &[Setting {
    key: BLUETOOTH_ON,
    wanted: "yes or no",
    take: |value, settings| {
        settings.bluetooth = value.as_yes_no()?;
        Some(())
    },
    give: |settings| Value::YesNo(settings.bluetooth),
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
                key: "system/bluetooth/on",
                value: "no",
                does: |settings| settings.bluetooth = false,
                wrong: "5.3",
                told: "system/bluetooth/on = 5.3 is not yes or no",
            }],
        );
    }
}
