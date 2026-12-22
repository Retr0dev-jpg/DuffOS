//! What things look like: the colour of the desktop. (Its key is in the
//! folder `desktop`, where it has been from the first registry on.)

use duffos_kcore::settings::Backdrop;

use super::Setting;
use crate::Value;

/// The colour of the desktop, by its name.
pub const BACKDROP: &str = "system/desktop/colour";

pub(super) const SETTINGS: &[Setting] = &[Setting {
    key: BACKDROP,
    wanted: "a colour of the desktop",
    take: |value, settings| {
        settings.backdrop = value.as_text().and_then(Backdrop::parse)?;
        Some(())
    },
    give: |settings| Value::from(settings.backdrop.name()),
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
                    key: "system/desktop/colour",
                    value: "Sage",
                    does: |settings| settings.backdrop = Backdrop::Sage,
                    wrong: "black",
                    told: "system/desktop/colour = black is not a colour of the desktop",
                },
            ],
        );
    }

    #[test]
    fn a_colour_is_known_by_its_name_in_small_letters_too() {
        let (settings, unusable) = crate::system::read(|key| (key == BACKDROP).then(|| Value::from("sage")));
        assert_eq!(settings.backdrop, Backdrop::Sage);
        assert!(unusable.is_empty());
    }
}
