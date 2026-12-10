//! The settings of DuffOS, in the form the kernel acts on.
//!
//! Where the settings are kept and how they are written is the business of
//! the registry (`duffos-registry`): each of them is a value under the
//! branch `system`. This module is what the desktop, the taskbar and the
//! boot code work with once the values were read: one structure, and the
//! names of the colours.

use crate::display::Size;

/// The colours the desktop can have behind the windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backdrop {
    #[default]
    Mist,
    Sand,
    Sage,
    Lilac,
    Slate,
}

impl Backdrop {
    pub const ALL: [Backdrop; 5] = [Backdrop::Mist, Backdrop::Sand, Backdrop::Sage, Backdrop::Lilac, Backdrop::Slate];

    /// What the colour is called, in the registry and on the screen.
    pub const fn name(self) -> &'static str {
        match self {
            Backdrop::Mist => "Mist",
            Backdrop::Sand => "Sand",
            Backdrop::Sage => "Sage",
            Backdrop::Lilac => "Lilac",
            Backdrop::Slate => "Slate",
        }
    }

    /// The colour with this name, written with large or small letters.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|backdrop| backdrop.name().eq_ignore_ascii_case(text))
    }
}

/// Everything the user can set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The size of the screen to ask the firmware for at the next start;
    /// `None` leaves the choice to the system.
    pub screen: Option<Size>,
    /// One button on the taskbar for all windows of a program.
    pub group_windows: bool,
    /// The date beside the clock on the taskbar.
    pub show_date: bool,
    /// The icons on the desktop.
    pub desktop_icons: bool,
    /// The colour of the desktop.
    pub backdrop: Backdrop,
    /// The keys that do the same as an item of a menu, named beside it:
    /// "Ctrl+V" beside "Paste". For every menu of the system and of every
    /// program; a program that names such keys anywhere else follows it
    /// too.
    pub shortcut_hints: bool,
}

impl Settings {
    /// The settings of a system on which nothing was ever set.
    pub const DEFAULT: Settings = Settings {
        screen: None,
        group_windows: true,
        show_date: true,
        desktop_icons: true,
        backdrop: Backdrop::Mist,
        shortcut_hints: true,
    };
}

impl Default for Settings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// What the registry says where the system is to choose the size of the
/// screen.
pub const AUTOMATIC: &str = "automatic";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_set_gives_the_defaults() {
        let defaults = Settings::default();
        assert_eq!(defaults, Settings::DEFAULT);
        assert!(defaults.screen.is_none() && defaults.group_windows && defaults.desktop_icons && defaults.show_date);
        assert!(defaults.shortcut_hints);
        assert_eq!(defaults.backdrop, Backdrop::Mist);
        assert_eq!(Backdrop::default(), Backdrop::Mist);
    }

    #[test]
    fn a_colour_is_found_by_its_name() {
        for backdrop in Backdrop::ALL {
            assert_eq!(Backdrop::parse(backdrop.name()), Some(backdrop));
            assert_eq!(Backdrop::parse(&backdrop.name().to_ascii_uppercase()), Some(backdrop));
            assert_eq!(Backdrop::parse(&backdrop.name().to_ascii_lowercase()), Some(backdrop));
        }
        for nothing in ["", "black", "Mist ", " Sage", "Mist\n"] {
            assert_eq!(Backdrop::parse(nothing), None, "{nothing:?}");
        }
    }
}
