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
/// What a test build is told with a number behind it: see [`free_memory_in_file`].
pub const FREE_MEMORY: &str = "free-memory=";
/// More bytes than any word has that means something. The longest one is `root=`
/// with a GUID.
const WORD_BYTES: usize = 48;

/// What a person can want of a start. The kernel has to know it while the firmware
/// still runs, which is before it has a heap: reading it takes none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Wish {
    /// Safe mode: only what is needed to put something right.
    pub safe: bool,
    /// The program for putting things right is opened. That is always in safe
    /// mode: [`Self::safe`] is set as well.
    pub recovery: bool,
    /// The kernel is to show the choices of a start itself. The boot manager
    /// never says so, because it has shown them.
    pub choices: bool,
}

impl Wish {
    /// What load options say about it. `None` if they are not for DuffOS.
    pub fn from_load_options(bytes: &[u8]) -> Option<Self> {
        let mut wish = Self::default();
        let is_ours = words_for_duffos(path::chars(bytes), |word| {
            wish.take(word);
        });
        is_ours.then_some(wish)
    }

    /// What the file says about it that a person has written.
    pub fn from_file(bytes: &[u8]) -> Self {
        let mut wish = Self::default();
        words_of_file(bytes, |word| {
            wish.take(word);
        });
        wish
    }

    /// Takes a word. `false` if it is none of these.
    fn take(&mut self, word: &str) -> bool {
        match word {
            "safe" => self.safe = true,
            "recovery" => {
                self.safe = true;
                self.recovery = true;
            }
            "choices" => self.choices = true,
            _ => return false,
        }
        true
    }
}

/// Hands `take` the version that the computer goes back to if this start fails, where
/// it is the first one of a new version: see [`Options::trial`]. Like [`Wish`] for a
/// kernel without a heap, which can fail as well.
pub fn trial_in_load_options(bytes: &[u8], mut take: impl FnMut(&str)) {
    words_for_duffos(path::chars(bytes), |word| {
        if let Some(version) = word.strip_prefix("trial=").filter(|version| is_version(version)) {
            take(version);
        }
    });
}

/// How many KiB of the free memory a start is to take, if the file says so that a person has
/// written: [`FREE_MEMORY`] and the number. It is for a test build, which is to show what happens
/// where there is no more; no other kernel asks for it. Like [`Wish`] for a kernel without a heap,
/// which is started after this is known.
pub fn free_memory_in_file(bytes: &[u8]) -> Option<u64> {
    let mut kib = None;
    words_of_file(bytes, |word| {
        if let Some(number) = word.strip_prefix(FREE_MEMORY) {
            kib = number.parse().ok();
        }
    });
    kib
}

/// What the kernel is told.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    /// The boot manager has started the kernel, so there is a boot record.
    pub manager: bool,
    /// The version of that boot manager. A newer one that is put in its place is
    /// known to work once it has started a system.
    pub by: Option<String>,
    /// See [`Wish::safe`].
    pub safe: bool,
    /// See [`Wish::recovery`].
    pub recovery: bool,
    /// See [`Wish::choices`].
    pub choices: bool,
    /// The volume is checked even if it says that nothing is wrong with it.
    pub check: bool,
    /// The programs in the ACPI tables of the firmware are not run (`acpi=off`), for
    /// a computer that does not get through the start with them.
    pub acpi_off: bool,
    /// This is the first start of a new version. If it does not get to the
    /// desktop, the computer goes back to the version that is named here.
    pub trial: Option<String>,
    /// The partition with the system.
    pub root: Option<Guid>,
    /// A new version whose first start did not get to the desktop, which is
    /// why this one runs.
    pub refused: Option<String>,
}

/// Hands each word of a text to `take`. Of one that is longer than any that means
/// something only the beginning.
fn words(text: impl Iterator<Item = char>, mut take: impl FnMut(&str)) {
    let mut word = [0; WORD_BYTES];
    let mut length = 0;
    for ch in text.chain([' ']) {
        if !ch.is_whitespace() {
            // A letter that does not fit fills the word, so that none comes after it.
            length = match word.get_mut(length..length + ch.len_utf8()) {
                Some(room) => length + ch.encode_utf8(room).len(),
                None => WORD_BYTES,
            };
        } else if length > 0 {
            // It is made of whole letters, and of zeros where one did not fit.
            take(str::from_utf8(&word[..length]).unwrap_or_default());
            (word, length) = ([0; WORD_BYTES], 0);
        }
    }
}

/// Hands the words of load options to `take`, all but the first. `false`, and
/// nothing handed over, if that one does not say that they are for DuffOS.
fn words_for_duffos(text: impl Iterator<Item = char>, mut take: impl FnMut(&str)) -> bool {
    let mut is_ours = None;
    words(text, |word| match is_ours {
        None => is_ours = Some(word == FIRST_WORD),
        Some(true) => take(word),
        Some(false) => {}
    });
    is_ours == Some(true)
}

/// Hands the words of the file a person has written to `take`, in small letters:
/// those of its first line that has any. The marks some programs put in front of a
/// text do not matter.
fn words_of_file(bytes: &[u8], take: impl FnMut(&str)) {
    fn first_line(text: impl Iterator<Item = char>) -> impl Iterator<Item = char> {
        let line = text.skip_while(|ch| ch.is_whitespace()).take_while(|&ch| ch != '\n');
        line.map(|ch| ch.to_ascii_lowercase())
    }
    match bytes {
        [0xFF, 0xFE, units @ ..] => words(first_line(path::chars(units)), take),
        [0xEF, 0xBB, 0xBF, text @ ..] | text => {
            // What is no text stands between words that are.
            let chars = text.utf8_chunks().flat_map(|chunk| {
                let wrong = (!chunk.invalid().is_empty()).then_some(char::REPLACEMENT_CHARACTER);
                chunk.valid().chars().chain(wrong)
            });
            words(first_line(chars), take);
        }
    }
}

impl Options {
    /// Reads load options. `None` if they are not for DuffOS: the firmware
    /// hands over whatever is in the entry it has started, which can be
    /// anything.
    pub fn from_load_options(bytes: &[u8]) -> Option<Self> {
        Self::read(path::chars(bytes))
    }

    /// Reads the text of load options. `None` if they are not for DuffOS.
    pub fn parse(text: &str) -> Option<Self> {
        Self::read(text.chars())
    }

    fn read(text: impl Iterator<Item = char>) -> Option<Self> {
        let mut options = Self::default();
        let is_ours = words_for_duffos(text, |word| {
            if options.take_for_anybody(word) {
                return;
            }
            match word.split_once('=') {
                None if word == "manager" => options.manager = true,
                Some(("by", version)) => options.by = version_of(version),
                Some(("trial", version)) => options.trial = version_of(version),
                Some(("refused", version)) => options.refused = version_of(version),
                _ => {}
            }
        });
        is_ours.then_some(options)
    }

    /// Reads the file a person has written: one line with one or more of the
    /// words `safe`, `recovery`, `choices`, `check`, `acpi=off` and `root=...`.
    /// Large and small letters are the same here. What only the boot manager can know is
    /// not taken from a file.
    pub fn from_file(bytes: &[u8]) -> Self {
        let mut options = Self::default();
        words_of_file(bytes, |word| {
            options.take_for_anybody(word);
        });
        options
    }

    /// The same options with another wish: a person was asked meanwhile.
    pub fn with(self, Wish { safe, recovery, choices }: Wish) -> Self {
        Self { safe, recovery, choices, ..self }
    }

    /// Takes a word that anybody may say. `false` if it is not one.
    fn take_for_anybody(&mut self, word: &str) -> bool {
        let mut wish = Wish { safe: self.safe, recovery: self.recovery, choices: self.choices };
        if wish.take(word) {
            Wish { safe: self.safe, recovery: self.recovery, choices: self.choices } = wish;
        } else if word == "check" {
            self.check = true;
        } else if word == "acpi=off" {
            self.acpi_off = true;
        } else if let Some(guid) = word.strip_prefix("root=") {
            self.root = guid.parse().ok();
        } else {
            return false;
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
            (self.acpi_off, "acpi=off"),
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
        if let Some(version) = &self.by {
            text.push_str(&format!(" by={version}"));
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
            by: Some("0.7.0-rc.1".into()),
            safe: true,
            recovery: true,
            choices: true,
            check: true,
            acpi_off: true,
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
            "duffos manager safe recovery choices check acpi=off trial=0.7.0 root=A3A2A1A0-A5A4-A7A6-A8A9-AAABACADAEAF refused=0.8.0-beta \
             by=0.7.0-rc.1"
        );
        for options in [
            Options::default(),
            Options { manager: true, ..Options::default() },
            Options { safe: true, ..full.clone() },
            full,
        ] {
            assert_eq!(Options::parse(&options.text()).as_ref(), Some(&options));
            let bytes = bytes_of(&options.load_options());
            let mut trial = None;
            trial_in_load_options(&bytes, |version| trial = Some(String::from(version)));
            assert_eq!(trial, options.trial);
            assert_eq!(Options::from_load_options(&bytes), Some(options));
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
            "duffos trial trial= trial=../.. refused refused=1/2 by by=x_y refused=a_b refused=1234567890123456789012345",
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
            // What is read without a heap is the same.
            let wish = |options: &Options| Wish { safe: options.safe, recovery: options.recovery, choices: options.choices };
            assert_eq!(Wish::from_load_options(&bytes), Options::from_load_options(&bytes).as_ref().map(wish));
            assert_eq!(Wish::from_file(&bytes), wish(&Options::from_file(&bytes)));
        }
    }

    #[test]
    fn a_word_that_is_too_long_is_none() {
        let found = |text: &str| {
            let mut found = Vec::new();
            words(text.chars(), |word| found.push(String::from(word)));
            found
        };
        assert_eq!(found(" a  bc\td\n"), ["a", "bc", "d"]);
        assert_eq!(found(""), [""; 0]);
        assert_eq!(found(&format!("{0} {0}b c", "a".repeat(WORD_BYTES))), ["a".repeat(WORD_BYTES), "a".repeat(WORD_BYTES), "c".into()]);
        // One that ends in the middle of a letter, and what comes after that.
        assert_eq!(found(&format!("{}\u{20AC}safe", "a".repeat(WORD_BYTES - 1))).len(), 1);
        // It is a word all the same: what comes behind it is not the first.
        let long = "x".repeat(200);
        assert_eq!(Options::parse(&format!("{long} duffos safe")), None);
        assert_eq!(Options::parse(&format!("duffos {long} safe")).unwrap().text(), "duffos safe");
        let root = "root=A3A2A1A0-A5A4-A7A6-A8A9-AAABACADAEAF";
        assert!(root.len() < WORD_BYTES && Options::parse(&format!("duffos {root}")).unwrap().root.is_some());
        assert_eq!(Options::parse(&format!("duffos {root}{long}")).unwrap().root, None);
    }

    #[test]
    fn what_a_person_has_chosen_takes_the_place_of_what_was_asked_for() {
        let root = Some(Guid::BASIC_DATA);
        let asked = Options { choices: true, safe: true, root, ..Options::default() };
        assert_eq!(asked.clone().with(Wish::default()), Options { root, ..Options::default() });
        assert_eq!(asked.with(Wish { safe: true, ..Wish::default() }), Options { safe: true, root, ..Options::default() });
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
        assert_eq!(Options::from_file(b"ACPI=Off acpi acpi=on").text(), "duffos acpi=off");
        assert_eq!(Options::from_file(b"Recovery").text(), "duffos safe recovery");
        let root = Options::from_file(b"root=ebd0a0a2-b9e5-4433-87c0-68b6b72699c7").root;
        assert_eq!(root, Some(Guid::BASIC_DATA));
        // There is no boot manager because a file says so, and nothing to go
        // back to.
        assert_eq!(Options::from_file(b"manager by=0.7.0 trial=0.7.0 refused=0.8.0").text(), "duffos");
    }

    #[test]
    fn a_test_build_learns_how_much_memory_it_has() {
        assert_eq!(free_memory_in_file(b"free-memory=4096\r\n"), Some(4096));
        assert_eq!(free_memory_in_file(b"safe Free-Memory=12 check"), Some(12));
        for nothing in ["", "safe", "free-memory", "free-memory=", "free-memory=4M", "free-memory=-4", "memory=4", "safe\nfree-memory=4"] {
            assert_eq!(free_memory_in_file(nothing.as_bytes()), None, "{nothing:?}");
        }
        // For everybody else it is a word like any that is not known.
        assert_eq!(Options::from_file(b"free-memory=4096 safe").text(), "duffos safe");
    }
}
