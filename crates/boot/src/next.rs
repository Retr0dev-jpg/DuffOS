//! What the running system can ask of the next start, and only of that one.
//!
//! There are three who can do it, and which of them there are hangs on how the system was
//! started ([`Ways`]):
//!
//! * The boot manager, on a disk that DuffOS was installed on. The wish is the line `once`
//!   of the boot record ([`crate::record::Once`]), and it does all of them.
//! * The kernel, where the firmware starts it without a boot manager: from a stick or a
//!   disk that an image was written to. It does what one kernel can do. The wish is in a
//!   file beside it, `\DUFFOS\NEXT.TXT` (below).
//! * The firmware, for its own settings. The wish is a bit in one of its variables.
//!
//! # For one start
//!
//! Whoever does it takes the wish out *before* anything else is done. If the power goes
//! then, or the start ends in a panic, the start after that one is like any other. A wish
//! that comes back would keep somebody in safe mode for good, or in the version before, on
//! a computer where nothing is wrong. So neither the boot manager nor the kernel does what
//! it cannot take out: the next start would do it again, and each one after that. The
//! running system takes it out then, if it can.
//!
//! What was asked for goes before a new version that waits for its first start. That one
//! waits for the next start that is like any other.
//!
//! # The file
//!
//! ```text
//! DuffOS next start 1
//! once = safe                  or recovery, choices, check
//! check = 4F2A91C3             the CRC-32 of everything above; then blanks
//! ```
//!
//! It is one sector ([`crate::sector`]) that is written in place, by the kernel with its own
//! file system and by the firmware, and it is all blanks when there is no wish. The file
//! `OPTIONS.TXT` beside it belongs to whoever has written it, and counts at every start.

use core::fmt;

use duffos_abi::boot;
use duffos_lang::{Say, Speaker, say};

use crate::options::Wish;
use crate::record::Once;
use crate::sector::{self, SECTOR_BYTES, SectorError};
use crate::variables::OS_INDICATION_SETTINGS;

const FIRST_LINE: &str = "DuffOS next start ";
const KIND: u32 = 1;
const ONCE: &str = "once";

/// The file when nothing is asked for.
pub const NOTHING: [u8; SECTOR_BYTES] = [b' '; SECTOR_BYTES];

/// Something the next start can be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextStart {
    Safe,
    Recovery,
    /// The list of what can be started.
    Choices,
    /// The version before this one.
    Previous,
    /// The settings of the firmware.
    Firmware,
    /// Like any other, but the volume of the system is looked through for damage.
    Check,
}

impl NextStart {
    pub const ALL: [Self; 6] =
        [Self::Safe, Self::Recovery, Self::Choices, Self::Previous, Self::Firmware, Self::Check];

    /// The number programs ask for it by.
    pub fn number(self) -> u32 {
        match self {
            NextStart::Safe => boot::NEXT_SAFE,
            NextStart::Recovery => boot::NEXT_RECOVERY,
            NextStart::Choices => boot::NEXT_CHOICES,
            NextStart::Previous => boot::NEXT_PREVIOUS,
            NextStart::Firmware => boot::NEXT_FIRMWARE,
            NextStart::Check => boot::NEXT_CHECK,
        }
    }

    /// `None` for [`boot::NEXT_NOTHING`], and for a number that is none.
    pub fn from_number(number: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|next| next.number() == number)
    }

    /// What the boot record calls it. `None` for what is asked of the firmware.
    pub fn once(self) -> Option<Once> {
        match self {
            NextStart::Safe => Some(Once::Safe),
            NextStart::Recovery => Some(Once::Recovery),
            NextStart::Choices => Some(Once::Choices),
            NextStart::Previous => Some(Once::Previous),
            NextStart::Firmware => None,
            NextStart::Check => Some(Once::Check),
        }
    }

    pub fn from_once(once: Once) -> Self {
        match once {
            Once::Safe => NextStart::Safe,
            Once::Recovery => NextStart::Recovery,
            Once::Choices => NextStart::Choices,
            Once::Previous => NextStart::Previous,
            Once::Check => NextStart::Check,
        }
    }

    /// The word for it at the prompt, in every language.
    pub fn word(self) -> &'static str {
        self.once().map_or("firmware", Once::word)
    }

    /// Large and small letters are the same.
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|next| next.word().eq_ignore_ascii_case(word))
    }
}

/// For the log.
impl fmt::Display for NextStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NextStart::Safe => "safe mode",
            NextStart::Recovery => "recovery",
            NextStart::Choices => "the choices",
            NextStart::Previous => "the version before",
            NextStart::Firmware => "the settings of the computer",
            NextStart::Check => "a check of the volume",
        })
    }
}

/// Who there is to do what the next start is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ways {
    /// The boot manager has started this system, so it will be the next one that looks.
    pub manager: bool,
    /// The system was started from a live medium, and all of it is in memory.
    pub live: bool,
    /// The partition the system was started from is on a disk that has a driver.
    pub partition: bool,
    /// The firmware shows its settings if a system asks for them, and lets it ask.
    pub settings: bool,
}

/// Why nobody does it here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyNot {
    Live,
    NoPartition,
    NoManager,
    /// There is no version before this one, or none that can be started.
    NoVersion,
    NoSettings,
    /// The program for putting things right does not exist yet.
    NoRecovery,
    /// The kernel only looks for damage where the volume says that something was cut off.
    NoCheck,
}

impl Say for WhyNot {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            WhyNot::Live => say!(to, "a system that was started from a live medium keeps nothing for the next start"),
            WhyNot::NoPartition => say!(to, "the partition the system was started from is on none of the disks"),
            WhyNot::NoManager => {
                say!(to, "only the boot manager can start another version, and this system was started without it")
            }
            WhyNot::NoVersion => say!(to, "there is no version before this one that can be started"),
            WhyNot::NoSettings => say!(to, "the firmware of this computer cannot be asked to show its settings"),
            WhyNot::NoRecovery => say!(to, "the program for putting things right is not a part of DuffOS yet"),
            WhyNot::NoCheck => say!(to, "DuffOS does not check a volume yet that is in order by its own account"),
        }
    }
}

/// For the log.
impl fmt::Display for WhyNot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl Ways {
    /// Whether somebody would do it. The version before may be missing all the same: the
    /// boot record knows that.
    pub fn check(&self, next: NextStart) -> Result<(), WhyNot> {
        match next {
            NextStart::Firmware => return if self.settings { Ok(()) } else { Err(WhyNot::NoSettings) },
            // Every part of the way knows these two, up to what the kernel is told. What
            // it would do then is missing.
            NextStart::Recovery => return Err(WhyNot::NoRecovery),
            NextStart::Check => return Err(WhyNot::NoCheck),
            NextStart::Previous if !self.manager => return Err(WhyNot::NoManager),
            NextStart::Safe | NextStart::Choices | NextStart::Previous => {}
        }
        if self.live {
            Err(WhyNot::Live)
        } else if !self.partition {
            Err(WhyNot::NoPartition)
        } else {
            Ok(())
        }
    }

    /// What can be asked for, in the order of the numbers. `has_before`: whether there is
    /// a version before this one, as far as that is known.
    pub fn offers(self, has_before: bool) -> impl Iterator<Item = NextStart> {
        NextStart::ALL.into_iter().filter(move |&next| self.check(next).is_ok() && (next != NextStart::Previous || has_before))
    }
}

/// Reads the file, without a heap. `None` if nothing is asked for.
pub fn parse(bytes: &[u8]) -> Result<Option<Once>, SectorError> {
    if bytes == NOTHING {
        return Ok(None);
    }
    let mut once = None;
    for line in sector::lines(bytes, FIRST_LINE, KIND)? {
        if let (ONCE, word) = sector::split(line) {
            once = Once::from_word(word);
        }
    }
    Ok(once)
}

/// The bytes of the file.
pub fn bytes(once: Option<Once>) -> [u8; SECTOR_BYTES] {
    let Some(once) = once else {
        return NOTHING;
    };
    let mut text = alloc::format!("{FIRST_LINE}{KIND}\n");
    sector::add_line(&mut text, ONCE, once.word());
    sector::sealed(text)
}

/// What the kernel makes of a wish that it has found in the file. What only the boot
/// manager can do says nothing here, and a check goes with any start: it is
/// [`crate::options::Options::check`].
pub fn wish(once: Once) -> Wish {
    match once {
        Once::Safe => Wish { safe: true, ..Wish::default() },
        Once::Recovery => Wish { safe: true, recovery: true, ..Wish::default() },
        Once::Choices => Wish { choices: true, ..Wish::default() },
        Once::Previous | Once::Check => Wish::default(),
    }
}

/// The value of the variable `OsIndications` with the wish for the settings of the firmware,
/// or without it. `now` is what it says at the moment. Whatever else somebody has asked the
/// firmware for in there stays.
pub fn indications(now: Option<&[u8]>, settings: bool) -> [u8; 8] {
    let now = now.and_then(|bytes| bytes.try_into().ok()).map_or(0, u64::from_le_bytes);
    (if settings { now | OS_INDICATION_SETTINGS } else { now & !OS_INDICATION_SETTINGS }).to_le_bytes()
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec::Vec;

    use super::*;

    const INSTALLED: Ways = Ways { manager: true, live: false, partition: true, settings: true };
    const IMAGE: Ways = Ways { manager: false, ..INSTALLED };

    fn offers(ways: Ways, has_before: bool) -> Vec<&'static str> {
        ways.offers(has_before).map(NextStart::word).collect()
    }

    #[test]
    fn every_wish_has_a_number_and_a_word() {
        for (index, next) in NextStart::ALL.into_iter().enumerate() {
            assert_eq!(next.number() as usize, index + 1);
            assert_eq!(NextStart::from_number(next.number()), Some(next));
            assert_eq!(NextStart::from_word(&next.word().to_ascii_uppercase()), Some(next));
            assert_eq!(next.once().map(NextStart::from_once), Some(next).filter(|next| *next != NextStart::Firmware));
        }
        assert_eq!(NextStart::ALL.map(NextStart::word), ["safe", "recovery", "choices", "previous", "firmware", "check"]);
        for number in [boot::NEXT_NOTHING, 7, u32::MAX] {
            assert_eq!(NextStart::from_number(number), None);
        }
        for word in ["", "saf", "safe ", "normal", "nothing"] {
            assert_eq!(NextStart::from_word(word), None);
        }
    }

    #[test]
    fn what_there_is_hangs_on_who_would_do_it() {
        assert_eq!(offers(INSTALLED, true), ["safe", "choices", "previous", "firmware"]);
        assert_eq!(offers(INSTALLED, false), ["safe", "choices", "firmware"]);
        assert_eq!(offers(Ways { settings: false, ..INSTALLED }, true), ["safe", "choices", "previous"]);
        // One kernel has no other version, whoever says so.
        assert_eq!(offers(IMAGE, true), ["safe", "choices", "firmware"]);
        assert_eq!(offers(Ways { live: true, ..IMAGE }, false), ["firmware"]);
        assert_eq!(offers(Ways { partition: false, ..INSTALLED }, true), ["firmware"]);
        assert_eq!(offers(Ways { live: true, partition: false, settings: false, manager: false }, false), [""; 0]);
    }

    #[test]
    fn what_there_is_not_has_a_reason() {
        let live = Ways { live: true, partition: false, ..IMAGE };
        for (ways, next, why) in [
            (live, NextStart::Safe, "a system that was started from a live medium keeps nothing for the next start"),
            (
                live,
                NextStart::Previous,
                "only the boot manager can start another version, and this system was started without it",
            ),
            (
                Ways { partition: false, ..IMAGE },
                NextStart::Choices,
                "the partition the system was started from is on none of the disks",
            ),
            (
                Ways { settings: false, ..INSTALLED },
                NextStart::Firmware,
                "the firmware of this computer cannot be asked to show its settings",
            ),
            (INSTALLED, NextStart::Recovery, "the program for putting things right is not a part of DuffOS yet"),
            (INSTALLED, NextStart::Check, "DuffOS does not check a volume yet that is in order by its own account"),
        ] {
            assert_eq!(ways.check(next).unwrap_err().to_string(), why);
        }
        assert_eq!(INSTALLED.check(NextStart::Previous), Ok(()));
        assert_eq!(WhyNot::NoVersion.to_string(), "there is no version before this one that can be started");
    }

    #[test]
    fn the_file_is_text_and_blank_without_a_wish() {
        let safe = bytes(Some(Once::Safe));
        let text = str::from_utf8(&safe).unwrap();
        assert!(text.starts_with("DuffOS next start 1\nonce = safe\ncheck = "), "{text}");
        for once in NextStart::ALL.into_iter().map(NextStart::once) {
            assert_eq!(parse(&bytes(once)), Ok(once));
        }
        assert_eq!(bytes(None), NOTHING);
    }

    #[test]
    fn what_is_no_wish_asks_for_nothing() {
        let good = bytes(Some(Once::Safe));
        for length in 0..SECTOR_BYTES {
            assert_eq!(parse(&good[..length]), Err(SectorError::Length(length)));
            assert_eq!(parse(&NOTHING[..length]), Err(SectorError::Length(length)));
        }
        for bit in 0..SECTOR_BYTES * 8 {
            let mut bytes = good;
            bytes[bit / 8] ^= 1 << (bit % 8);
            assert!(parse(&bytes).map_or(true, |once| once == Some(Once::Safe)), "bit {bit}");
        }
        for byte in [0, 0xFF, b'\n'] {
            assert_eq!(parse(&[byte; SECTOR_BYTES]), Err(SectorError::Another));
        }
        // A word of a version to come, and no line at all.
        for lines in ["once = dance\n", "once =\n", "", "twice = safe\n"] {
            assert_eq!(parse(&sector::sealed(alloc::format!("{FIRST_LINE}{KIND}\n{lines}"))), Ok(None));
        }
        assert_eq!(parse(&sector::sealed(alloc::format!("{FIRST_LINE}2\nonce = safe\n"))), Err(SectorError::Kind(2)));
    }

    #[test]
    fn the_kernel_does_what_it_can_do_alone() {
        assert_eq!(wish(Once::Safe), Wish { safe: true, recovery: false, choices: false });
        // As everywhere, it is never without safe mode.
        assert_eq!(wish(Once::Recovery), Wish { safe: true, recovery: true, choices: false });
        assert_eq!(wish(Once::Choices), Wish { safe: false, recovery: false, choices: true });
        assert_eq!(wish(Once::Previous), Wish::default());
    }

    #[test]
    fn only_one_bit_of_the_variable_is_ours() {
        assert_eq!(indications(None, true), [1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(indications(None, false), [0; 8]);
        // A capsule that somebody wants to have looked at, and another wish.
        let others = [0x04, 0, 0, 0, 0, 0, 0, 0x80];
        assert_eq!(indications(Some(&others), true), [0x05, 0, 0, 0, 0, 0, 0, 0x80]);
        assert_eq!(indications(Some(&indications(Some(&others), true)), false), others);
        // What is no such value.
        assert_eq!(indications(Some(&[1, 2]), false), [0; 8]);
    }
}
