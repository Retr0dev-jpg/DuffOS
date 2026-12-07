//! The settings of DuffOS and the text file they are kept in.
//!
//! The file holds one setting per line, as `name = value`. It is read twice
//! at every start: once before the firmware is left behind, for the size of
//! the screen, and once when the file system is mounted, for everything.
//! Neither the reading nor the writing needs memory of its own.

use core::fmt;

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

    /// What the colour is called, in the file and on the screen.
    pub const fn name(self) -> &'static str {
        match self {
            Backdrop::Mist => "Mist",
            Backdrop::Sand => "Sand",
            Backdrop::Sage => "Sage",
            Backdrop::Lilac => "Lilac",
            Backdrop::Slate => "Slate",
        }
    }

    fn parse(text: &str) -> Option<Self> {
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
}

impl Settings {
    /// The settings of a system on which nothing was ever set.
    pub const DEFAULT: Settings = Settings {
        screen: None,
        group_windows: true,
        show_date: true,
        desktop_icons: true,
        backdrop: Backdrop::Mist,
    };
}

impl Default for Settings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

const SCREEN: &str = "screen size";
const GROUP_WINDOWS: &str = "group windows";
const SHOW_DATE: &str = "date on taskbar";
const DESKTOP_ICONS: &str = "desktop icons";
const BACKDROP: &str = "desktop colour";
/// What the file says where the system is to choose the size of the screen.
pub const AUTOMATIC: &str = "automatic";

/// What reading a settings text gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parsed {
    pub settings: Settings,
    /// Lines that set something.
    pub understood: usize,
    /// Lines that are neither empty, nor a remark, nor understood.
    pub ignored: usize,
}

fn yes_or_no(text: &str) -> Option<bool> {
    if text.eq_ignore_ascii_case("yes") {
        Some(true)
    } else if text.eq_ignore_ascii_case("no") {
        Some(false)
    } else {
        None
    }
}

/// Reads a settings text. What it does not say stays as it is by default;
/// lines that make no sense are counted and otherwise passed over. Lines
/// that begin with `#` are remarks.
pub fn parse(text: &str) -> Parsed {
    let mut parsed = Parsed {
        settings: Settings::default(),
        understood: 0,
        ignored: 0,
    };
    let settings = &mut parsed.settings;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let understood = line.split_once('=').is_some_and(|(name, value)| {
            let (name, value) = (name.trim(), value.trim());
            let is = |known: &str| name.eq_ignore_ascii_case(known);
            let set_flag = |flag: &mut bool| yes_or_no(value).map(|value| *flag = value).is_some();
            if is(SCREEN) {
                if value.eq_ignore_ascii_case(AUTOMATIC) {
                    settings.screen = None;
                    true
                } else {
                    Size::parse(value).map(|size| settings.screen = Some(size)).is_some()
                }
            } else if is(GROUP_WINDOWS) {
                set_flag(&mut settings.group_windows)
            } else if is(SHOW_DATE) {
                set_flag(&mut settings.show_date)
            } else if is(DESKTOP_ICONS) {
                set_flag(&mut settings.desktop_icons)
            } else if is(BACKDROP) {
                Backdrop::parse(value).map(|backdrop| settings.backdrop = backdrop).is_some()
            } else {
                false
            }
        });
        if understood {
            parsed.understood += 1;
        } else {
            parsed.ignored += 1;
        }
    }
    parsed
}

impl Settings {
    /// Writes the settings as the text of the file.
    pub fn write(&self, out: &mut impl fmt::Write) -> fmt::Result {
        let yes_no = |flag: bool| if flag { "yes" } else { "no" };
        writeln!(out, "# The settings of DuffOS. The Settings program writes this file;")?;
        writeln!(out, "# what it does not know is gone the next time it does.")?;
        match self.screen {
            Some(size) => writeln!(out, "{SCREEN} = {size}")?,
            None => writeln!(out, "{SCREEN} = {AUTOMATIC}")?,
        }
        writeln!(out, "{GROUP_WINDOWS} = {}", yes_no(self.group_windows))?;
        writeln!(out, "{SHOW_DATE} = {}", yes_no(self.show_date))?;
        writeln!(out, "{DESKTOP_ICONS} = {}", yes_no(self.desktop_icons))?;
        writeln!(out, "{BACKDROP} = {}", self.backdrop.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(settings: &Settings) -> String {
        let mut text = String::new();
        settings.write(&mut text).unwrap();
        text
    }

    #[test]
    fn nothing_gives_the_defaults() {
        let parsed = parse("");
        assert_eq!(parsed.settings, Settings::default());
        assert_eq!((parsed.understood, parsed.ignored), (0, 0));
        let defaults = Settings::default();
        assert!(defaults.screen.is_none() && defaults.group_windows && defaults.desktop_icons && defaults.show_date);
        assert_eq!(defaults.backdrop, Backdrop::Mist);
    }

    #[test]
    fn what_is_written_is_read_back() {
        let all = [
            Settings::default(),
            Settings {
                screen: Some(Size::new(1920, 1080)),
                group_windows: false,
                show_date: false,
                desktop_icons: false,
                backdrop: Backdrop::Lilac,
            },
            Settings {
                screen: Some(Size::new(640, 480)),
                backdrop: Backdrop::Slate,
                ..Settings::default()
            },
        ];
        for settings in all {
            let text = text_of(&settings);
            let parsed = parse(&text);
            assert_eq!(parsed.settings, settings, "{text}");
            assert_eq!((parsed.understood, parsed.ignored), (5, 0), "{text}");
        }
    }

    #[test]
    fn the_file_is_plain_to_read() {
        let text = text_of(&Settings::default());
        assert!(text.contains("screen size = automatic\n"));
        assert!(text.contains("group windows = yes\n"));
        assert!(text.contains("desktop colour = Mist\n"));
        assert!(text.starts_with("# "));
    }

    #[test]
    fn spaces_capitals_and_line_ends_do_not_matter() {
        let parsed = parse("  Screen Size=1024X768  \r\nGROUP WINDOWS =  No\r\n\r\ndesktop colour = sage\r\n");
        assert_eq!(parsed.settings.screen, Some(Size::new(1024, 768)));
        assert!(!parsed.settings.group_windows);
        assert_eq!(parsed.settings.backdrop, Backdrop::Sage);
        assert_eq!((parsed.understood, parsed.ignored), (3, 0));
    }

    #[test]
    fn nonsense_is_counted_and_passed_over() {
        let parsed = parse(
            "# a remark\nscreen size = huge\ngroup windows = maybe\nwallpaper = cats\nno equals sign\ndesktop icons = no\ndesktop colour = black\n",
        );
        assert_eq!((parsed.understood, parsed.ignored), (1, 5));
        assert!(!parsed.settings.desktop_icons);
        assert_eq!(
            parsed.settings,
            Settings {
                desktop_icons: false,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn the_last_line_about_something_counts() {
        let parsed = parse("screen size = 800x600\nscreen size = automatic\ndate on taskbar = no\ndate on taskbar = yes\n");
        assert_eq!(parsed.settings, Settings::default());
        assert_eq!(parsed.understood, 4);
    }
}
