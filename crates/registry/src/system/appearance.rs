//! What things look like: the colour of the desktop (its key is in the
//! folder `desktop`, where it has been from the first registry on), light or
//! dark, and the colour that stands out.

use duffos_kcore::settings::{Accent, Backdrop, Theme};

use super::Setting;
use crate::Value;

/// The colour of the desktop, by its name.
pub const BACKDROP: &str = "system/desktop/colour";
/// `light` or `dark`.
pub const THEME: &str = "system/appearance/theme";
/// The colour that stands out, by its name.
pub const ACCENT: &str = "system/appearance/accent";

pub(super) const SETTINGS: &[Setting] = &[
    Setting {
        key: BACKDROP,
        wanted: "a colour of the desktop",
        take: |value, settings| {
            settings.backdrop = value.as_text().and_then(Backdrop::parse)?;
            Some(())
        },
        give: |settings| Value::from(settings.backdrop.name()),
    },
    Setting {
        key: THEME,
        wanted: "light or dark",
        take: |value, settings| {
            settings.theme = value.as_text().and_then(Theme::parse)?;
            Some(())
        },
        give: |settings| Value::from(settings.theme.name()),
    },
    Setting {
        key: ACCENT,
        wanted: "an accent colour",
        take: |value, settings| {
            settings.accent = value.as_text().and_then(Accent::parse)?;
            Some(())
        },
        give: |settings| Value::from(settings.accent.name()),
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
                    key: "system/desktop/colour",
                    value: "Sage",
                    does: |settings| settings.backdrop = Backdrop::Sage,
                    wrong: "black",
                    told: "system/desktop/colour = black is not a colour of the desktop",
                },
                Example {
                    key: "system/appearance/theme",
                    value: "dark",
                    does: |settings| settings.theme = Theme::Dark,
                    wrong: "yes",
                    told: "system/appearance/theme = yes is not light or dark",
                },
                Example {
                    key: "system/appearance/accent",
                    value: "Teal",
                    does: |settings| settings.accent = Accent::Teal,
                    wrong: "Red",
                    told: "system/appearance/accent = Red is not an accent colour",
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
