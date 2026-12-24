//! The few settings that a start has to know before it can read the volume of the system.
//!
//! The size of the screen can only be asked for while the firmware runs, the other
//! processors are started long before there is a disk, and the choices of a start are
//! shown in the language of the user by a program that has no driver at all. All of that
//! stands in the registry, on a volume that the firmware cannot read unless it is FAT32.
//! So there is a copy on the partition the computer starts from, which every firmware
//! reads, `\DUFFOS\SETTINGS.TXT`. It is one sector of text ([`crate::sector`]):
//!
//! ```text
//! DuffOS settings for the start 1
//! screen size = 1920x1080      or automatic
//! processors = 0               how many are used; 0 for all there are
//! language = it
//! keyboard layout = it
//! check = 4F2A91C3             the CRC-32 of everything above; then blanks
//! ```
//!
//! **The registry has the word.** The system writes the copy when one of these settings
//! is changed, and at every start it holds the copy against the registry and puts it
//! right. So a copy that is damaged, that another version has written or that somebody
//! has removed costs one start with the usual values, and nothing can come of it that
//! lasts. For the same reason a line this version does not know is not kept.

use alloc::format;
use core::fmt;

use duffos_kcore::display::Size;
use duffos_kcore::keyboard::layout::{self, Layout};
use duffos_kcore::settings::{AUTOMATIC, Language, Settings};

use crate::sector::{self, SECTOR_BYTES, SectorError};

const FIRST_LINE: &str = "DuffOS settings for the start ";
/// Only changes when an older version would take something in the file for what it is
/// not. A line more is no reason.
const KIND: u32 = 1;

const SCREEN_SIZE: &str = "screen size";
const PROCESSORS: &str = "processors";
const LANGUAGE: &str = "language";
const LAYOUT: &str = "keyboard layout";

/// What a start has to know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartSettings {
    /// `None` leaves the size of the screen to the system.
    pub screen: Option<Size>,
    /// How many processors are used; 0 for all there are.
    pub processors: u32,
    pub language: Language,
    pub layout: &'static Layout,
}

impl StartSettings {
    /// Those among the settings of the registry.
    pub fn of(settings: &Settings) -> Self {
        Self {
            screen: settings.screen,
            processors: settings.processors,
            language: settings.language,
            layout: settings.keyboard.layout,
        }
    }

    /// Reads the bytes of the file, without a heap. A value that makes no sense counts as
    /// if nothing had been chosen, and takes nothing else with it.
    pub fn parse(bytes: &[u8]) -> Result<Self, SectorError> {
        let mut settings = Self::default();
        for line in sector::lines(bytes, FIRST_LINE, KIND)? {
            settings.take(line);
        }
        Ok(settings)
    }

    /// Takes what one line says: `language = it`.
    pub fn take(&mut self, line: &str) {
        let (key, value) = sector::split(line);
        match key {
            SCREEN_SIZE => self.screen = Size::parse(value),
            PROCESSORS => self.processors = value.parse().unwrap_or(0),
            LANGUAGE => self.language = Language::parse(value).unwrap_or_default(),
            LAYOUT => self.layout = layout::by_id(value).unwrap_or(self.layout),
            _ => {}
        }
    }

    /// The bytes of the file.
    pub fn bytes(&self) -> [u8; SECTOR_BYTES] {
        let mut text = format!("{FIRST_LINE}{KIND}\n");
        let screen = self.screen.map_or_else(|| AUTOMATIC.into(), |size| format!("{size}"));
        for (key, value) in [
            (SCREEN_SIZE, screen.as_str()),
            (PROCESSORS, &format!("{}", self.processors)),
            (LANGUAGE, self.language.tag()),
            (LAYOUT, self.layout.id),
        ] {
            sector::add_line(&mut text, key, value);
        }
        // It is far shorter than a sector however long the values are.
        sector::sealed(text)
    }
}

/// What holds as long as nothing was chosen.
impl Default for StartSettings {
    fn default() -> Self {
        Self::of(&Settings::DEFAULT)
    }
}

/// For the log.
impl fmt::Display for StartSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.screen {
            Some(size) => write!(f, "screen {size}, ")?,
            None => write!(f, "screen {AUTOMATIC}, ")?,
        }
        match self.processors {
            0 => f.write_str("all processors, ")?,
            1 => f.write_str("1 processor, ")?,
            processors => write!(f, "{processors} processors, ")?,
        }
        write!(f, "language {}, keyboard {}", self.language.tag(), self.layout.id)
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::{String, ToString};

    use duffos_kcore::keyboard::layout::{ALL, Choice};

    use super::*;

    fn chosen() -> StartSettings {
        StartSettings {
            screen: Some(Size::new(1920, 1080)),
            processors: 2,
            language: Language::parse("it").unwrap(),
            layout: layout::by_id("it").unwrap(),
        }
    }

    /// A file with these lines and the right checksum.
    fn with_lines(lines: &str) -> [u8; SECTOR_BYTES] {
        sector::sealed(format!("{FIRST_LINE}{KIND}\n{lines}"))
    }

    #[test]
    fn the_file_is_text_and_says_what_was_chosen() {
        let bytes = chosen().bytes();
        let text = str::from_utf8(&bytes).unwrap();
        let (lines, sum) = text.split_once("check = ").unwrap();
        assert_eq!(
            lines,
            "DuffOS settings for the start 1\nscreen size = 1920x1080\nprocessors = 2\nlanguage = it\nkeyboard layout = it\n"
        );
        assert_eq!(sum.trim_end_matches(' ').len(), 9);
        assert_eq!(StartSettings::parse(&bytes), Ok(chosen()));
        assert_eq!(chosen().to_string(), "screen 1920x1080, 2 processors, language it, keyboard it");
    }

    #[test]
    fn nothing_chosen_is_what_the_registry_gives_without_a_value() {
        let nothing = StartSettings::default();
        assert_eq!(nothing, StartSettings::of(&Settings::DEFAULT));
        assert_eq!(StartSettings::parse(&nothing.bytes()), Ok(nothing));
        assert_eq!(nothing.to_string(), "screen automatic, all processors, language en, keyboard us");
        let one = StartSettings { processors: 1, ..nothing };
        assert_eq!(one.to_string(), "screen automatic, 1 processor, language en, keyboard us");
    }

    #[test]
    fn they_are_taken_from_all_settings() {
        let settings = Settings {
            screen: chosen().screen,
            processors: 2,
            language: chosen().language,
            keyboard: Choice::of(ALL.iter().filter(|layout| layout.id == "it")).unwrap(),
            ..Settings::DEFAULT
        };
        assert_eq!(StartSettings::of(&settings), chosen());
    }

    #[test]
    fn all_values_are_read_back() {
        for layout in &ALL {
            for (screen, processors, language) in [
                (None, 0, "en"),
                (Some(Size::new(640, 480)), 1, "pt-br"),
                // The longest there can be.
                (Some(Size::new(u32::MAX, u32::MAX)), u32::MAX, "abcdefgh-ijklmn"),
            ] {
                let settings = StartSettings { screen, processors, language: Language::parse(language).unwrap(), layout };
                assert_eq!(StartSettings::parse(&settings.bytes()), Ok(settings));
            }
        }
    }

    #[test]
    fn a_value_without_sense_takes_nothing_else_with_it() {
        for (lines, wanted) in [
            ("", StartSettings::default()),
            ("screen size = large\nlanguage = it\n", StartSettings { language: chosen().language, ..Default::default() }),
            ("processors = -3\nscreen size = 1920x1080\n", StartSettings { screen: chosen().screen, ..Default::default() }),
            ("language = ../x\nprocessors = 2\n", StartSettings { processors: 2, ..Default::default() }),
            ("keyboard layout = klingon\n", StartSettings::default()),
            // A line of a version to come, and one that is none.
            ("scale = 150\nit\nkeyboard layout = it\n", StartSettings { layout: chosen().layout, ..Default::default() }),
        ] {
            assert_eq!(StartSettings::parse(&with_lines(lines)), Ok(wanted), "{lines:?}");
        }
    }

    #[test]
    fn what_is_damaged_or_of_another_version_is_not_used() {
        let good = chosen().bytes();
        for bit in 0..SECTOR_BYTES * 8 {
            let mut bytes = good;
            bytes[bit / 8] ^= 1 << (bit % 8);
            // Small letters in the checksum and other blanks say the same.
            assert!(StartSettings::parse(&bytes).map_or(true, |settings| settings == chosen()), "bit {bit}");
        }
        for length in 0..SECTOR_BYTES {
            assert_eq!(StartSettings::parse(&good[..length]), Err(SectorError::Length(length)));
        }
        let longer = [&good[..], b" "].concat();
        assert_eq!(StartSettings::parse(&longer), Err(SectorError::Length(513)));
        for byte in [0, 0xFF, b' '] {
            assert_eq!(StartSettings::parse(&[byte; SECTOR_BYTES]), Err(SectorError::Another));
        }
        let of_kind = |kind: &str| StartSettings::parse(&sector::sealed(String::from(FIRST_LINE) + kind + "\n"));
        assert_eq!(of_kind("2"), Err(SectorError::Kind(2)));
        assert_eq!(of_kind("x"), Err(SectorError::Another));
        assert_eq!(StartSettings::parse(&crate::record::Record::lost().bytes()), Err(SectorError::Another));

        for (error, text) in [
            (SectorError::Length(3), "it has 3 bytes and not 512"),
            (SectorError::Another, "it is something else"),
            (SectorError::Kind(2), "another version of DuffOS has written it (kind 2)"),
            (SectorError::Checksum, "its checksum is wrong"),
        ] {
            assert_eq!(error.to_string(), text);
        }
    }
}
