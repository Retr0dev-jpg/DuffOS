//! What the kernel is told when it is started, as text:
//! `duffos manager safe root=6F1C0A52-...`.
//!
//! The boot manager says it in the load options of the kernel, which is what
//! the firmware has for the purpose. A kernel that the firmware has started
//! by itself gets load options that are not for it, or none; then a person can
//! say something in a file on the EFI partition (`volume::OPTIONS`).
//!
//! Words that are not known are passed over: the boot manager may be older
//! or newer than the kernel it starts.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::gpt::Guid;
use duffos_pack::is_version;

use crate::path;

/// The word that load options begin with if they are for DuffOS.
const FIRST_WORD: &str = "duffos";

/// What the kernel is told.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    /// The boot manager has started the kernel, so there is a boot record.
    pub manager: bool,
    /// Safe mode: only what is needed to put something right.
    pub safe: bool,
    /// The program for putting things right is opened. That is always in safe
    /// mode: [`Self::safe`] is set as well.
    pub recovery: bool,
    /// The kernel is to show the choices of a start itself. The boot manager
    /// never says so, because it has shown them.
    pub choices: bool,
    /// The volume is checked even if it says that nothing is wrong with it.
    pub check: bool,
    /// This is the first start of a new version. If it does not get to the
    /// desktop, the computer goes back to the version that is named here.
    pub trial: Option<String>,
    /// The partition with the system.
    pub root: Option<Guid>,
    /// A new version whose first start did not get to the desktop, which is
    /// why this one runs.
    pub refused: Option<String>,
}

impl Options {
    /// Reads load options. `None` if they are not for DuffOS: the firmware
    /// hands over whatever is in the entry it has started, which can be
    /// anything.
    pub fn from_load_options(bytes: &[u8]) -> Option<Self> {
        Self::parse(&path::text(bytes))
    }

    /// Reads the text of load options. `None` if they are not for DuffOS.
    pub fn parse(text: &str) -> Option<Self> {
        let mut words = text.split_ascii_whitespace();
        if words.next() != Some(FIRST_WORD) {
            return None;
        }
        let mut options = Self::default();
        for word in words {
            if options.take_for_anybody(word) {
                continue;
            }
            match word.split_once('=') {
                None if word == "manager" => options.manager = true,
                Some(("trial", version)) => options.trial = version_of(version),
                Some(("refused", version)) => options.refused = version_of(version),
                _ => {}
            }
        }
        Some(options)
    }

    /// Reads the file a person has written: one line with one or more of the
    /// words `safe`, `recovery`, `choices`, `check` and `root=...`. Large and
    /// small letters are the same here, and the marks some programs put in
    /// front of a text do not matter. What only the boot manager can know is
    /// not taken from a file.
    pub fn from_file(bytes: &[u8]) -> Self {
        let text = match bytes {
            [0xFF, 0xFE, units @ ..] => path::text(units),
            [0xEF, 0xBB, 0xBF, text @ ..] | text => String::from_utf8_lossy(text).into_owned(),
        };
        let mut options = Self::default();
        let line = text.lines().find(|line| !line.trim().is_empty()).unwrap_or("");
        for word in line.split_whitespace() {
            options.take_for_anybody(&word.to_ascii_lowercase());
        }
        options
    }

    /// Takes a word that anybody may say. `false` if it is not one.
    fn take_for_anybody(&mut self, word: &str) -> bool {
        match word {
            "safe" => self.safe = true,
            "recovery" => {
                self.safe = true;
                self.recovery = true;
            }
            "choices" => self.choices = true,
            "check" => self.check = true,
            _ => match word.strip_prefix("root=") {
                Some(guid) => self.root = guid.parse().ok(),
                None => return false,
            },
        }
        true
    }

    /// The text that [`Self::parse`] reads.
    pub fn text(&self) -> String {
        let mut text = String::from(FIRST_WORD);
        for (is_set, word) in [
            (self.manager, "manager"),
            (self.safe, "safe"),
            (self.recovery, "recovery"),
            (self.choices, "choices"),
            (self.check, "check"),
        ] {
            if is_set {
                text.push(' ');
                text.push_str(word);
            }
        }
        if let Some(version) = &self.trial {
            text.push_str(&format!(" trial={version}"));
        }
        if let Some(root) = self.root {
            text.push_str(&format!(" root={root}"));
        }
        if let Some(version) = &self.refused {
            text.push_str(&format!(" refused={version}"));
        }
        text
    }

    /// The load options for the firmware, which wants units of two bytes and
    /// a zero at the end.
    pub fn load_options(&self) -> Vec<u16> {
        self.text().encode_utf16().chain([0]).collect()
    }
}

/// A version is shown to the user and becomes a part of the name of a file, so
/// it has to be one.
fn version_of(text: &str) -> Option<String> {
    is_version(text).then(|| String::from(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes_of(units: &[u16]) -> Vec<u8> {
        units.iter().flat_map(|unit| unit.to_le_bytes()).collect()
    }

    fn full() -> Options {
        Options {
            manager: true,
            safe: true,
            recovery: true,
            choices: true,
            check: true,
            trial: Some("0.7.0".into()),
            root: Some(Guid(core::array::from_fn(|index| index as u8 + 0xA0))),
            refused: Some("0.8.0-beta".into()),
        }
    }

    #[test]
    fn what_is_said_is_understood() {
        let full = full();
        assert_eq!(
            full.text(),
            "duffos manager safe recovery choices check trial=0.7.0 root=A3A2A1A0-A5A4-A7A6-A8A9-AAABACADAEAF refused=0.8.0-beta"
        );
        for options in [
            Options::default(),
            Options { manager: true, ..Options::default() },
            Options { safe: true, ..full.clone() },
            full,
        ] {
            assert_eq!(Options::parse(&options.text()).as_ref(), Some(&options));
            assert_eq!(Options::from_load_options(&bytes_of(&options.load_options())), Some(options));
        }
        assert_eq!(Options::default().text(), "duffos");
    }

    #[test]
    fn what_is_not_for_duffos_is_left_alone() {
        for text in ["", " ", "safe", "duffosx safe", "Duffos safe", "BOOTX64.EFI duffos safe", "root=/dev/sda1 quiet"] {
            assert_eq!(Options::parse(text), None, "{text:?}");
        }
        assert_eq!(Options::from_load_options(&[]), None);
        // OVMF marks the entries it makes itself with a GUID, some boards
        // with a few letters, and Windows has a structure of its own.
        for bytes in [&b"\x4e\xac\x08\x81\x11\x9f\x59\x4d\x85\x0e\xe2\x1a\x52\x2c\x59\xb2"[..], b"BO", b"RC", b"WINDOWS\0\x01\0\0\0", &[0xD8; 7]] {
            assert_eq!(Options::from_load_options(bytes), None, "{bytes:02x?}");
        }
    }

    #[test]
    fn nonsense_says_nothing() {
        for text in [
            "duffos",
            "duffos dance manage SAFE saferoom =safe manager=yes safe=1 =",
            "duffos root= root=6F1C root=/dev/sda1",
            "duffos trial trial= trial=../.. refused refused=1/2 refused=a_b refused=1234567890123456789012345",
        ] {
            assert_eq!(Options::parse(text), Some(Options::default()), "{text}");
        }
        // It does not spoil what is beside it.
        assert_eq!(Options::parse("duffos wakeup=7 safe root=x").unwrap().text(), "duffos safe");
        // Safe mode goes with recovery, whoever forgets to say it.
        let recovery = Options::parse("duffos recovery").unwrap();
        assert!(recovery.safe && recovery.recovery);
        // Bytes without a zero at the end, with one more, and with rubbish
        // behind the zero.
        let mut bytes = bytes_of(&Options::parse("duffos check").unwrap().load_options());
        for rest in [&b""[..], b"x", b"s\0a\0f\0e\0"] {
            bytes.extend_from_slice(rest);
            assert_eq!(Options::from_load_options(&bytes).unwrap().text(), "duffos check");
        }
        bytes.truncate("duffos check".len() * 2);
        assert_eq!(Options::from_load_options(&bytes).unwrap().text(), "duffos check");
    }

    #[test]
    fn any_bytes_are_read_without_a_panic() {
        let mut state = 0x1234_5678_9ABC_DEF1u64;
        let mut bytes = bytes_of(&full().load_options());
        for _ in 0..20_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let at = state as usize % bytes.len();
            bytes[at] ^= 1 << (state >> 40 & 7);
            if let Some(options) = Options::from_load_options(&bytes) {
                // Whatever was understood can be said again.
                assert_eq!(Options::parse(&options.text()), Some(options));
            }
            Options::from_file(&bytes);
        }
    }

    #[test]
    fn a_person_can_write_the_file() {
        let safe = Options { safe: true, ..Options::default() };
        for bytes in [
            &b"safe"[..],
            b"safe\n",
            b"  SAFE \r\n",
            b"\r\n\nSafe\r\nchoices\r\n",
            b"\xEF\xBB\xBFsafe",
            b"\xFF\xFEs\0a\0f\0e\0\r\0\n\0",
            b"duffos safe",
        ] {
            assert_eq!(Options::from_file(bytes), safe, "{bytes:02x?}");
        }
        assert_eq!(Options::from_file(b"").text(), "duffos");
        assert_eq!(Options::from_file(b"\xFF\xFE").text(), "duffos");
        assert_eq!(Options::from_file(&[0; 600]).text(), "duffos");
        assert_eq!(Options::from_file(b"choices check").text(), "duffos choices check");
        assert_eq!(Options::from_file(b"Recovery").text(), "duffos safe recovery");
        let root = Options::from_file(b"root=ebd0a0a2-b9e5-4433-87c0-68b6b72699c7").root;
        assert_eq!(root, Some(Guid::BASIC_DATA));
        // There is no boot manager because a file says so, and nothing to go
        // back to.
        assert_eq!(Options::from_file(b"manager trial=0.7.0 refused=0.8.0").text(), "duffos");
    }
}
