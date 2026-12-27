//! What the screen of the start shows while the volume of the system is checked or repaired.
//! That can take many minutes on a large disk, and whoever sees nothing but a black screen
//! meanwhile switches the computer off, in the middle of the repair.
//!
//! It stands below the lines of the log, which has the screen before there is a desktop, and
//! again after the question for the password of an encrypted disk. The language is that of
//! the settings on the EFI partition, and the words are those the kernel carries: the volume
//! with all the others is just what is not there yet ([`lang::before_the_volume`]).

use alloc::format;

use duffos_kcore::settings::Language;
use duffos_lang::{t, tr};

use crate::gui::console;
use crate::klog::test_line;
use crate::{lang, time};

/// What is over sooner than that nobody hears of.
const SHORT_MS: u64 = 700;

/// How far a check or a repair is, for whoever sits in front of the computer.
pub struct Waiting {
    /// What is being done, in English.
    what: &'static str,
    language: Language,
    begun_ms: u64,
    /// What the screen says.
    percent: Option<u32>,
}

impl Waiting {
    pub fn for_a_check(language: Language) -> Self {
        Self::new(t!("The disk is being checked. This can take some minutes."), language)
    }

    pub fn for_a_repair(language: Language) -> Self {
        Self::new(t!("The disk is damaged and is being repaired. This can take some minutes."), language)
    }

    fn new(what: &'static str, language: Language) -> Self {
        Self { what, language, begun_ms: time::uptime_ms(), percent: None }
    }

    /// Shows how far it is, in thousandths. This is called much more often than there is
    /// something new to say.
    pub fn is_at(&mut self, thousandths: u32) {
        let percent = Some(thousandths / 10);
        if self.percent == percent || self.percent.is_none() && time::uptime_ms() - self.begun_ms < SHORT_MS {
            return;
        }
        let is_first = self.percent.is_none();
        self.percent = percent;
        if is_first {
            lang::before_the_volume(self.language);
            for text in [tr(self.what), tr("Do not turn the computer off.")] {
                console::say(text, false);
                test_line!("start", "{text}");
            }
        }
        let text = format!("{} %", thousandths / 10);
        console::say(&text, !is_first);
        test_line!("start", "{text}");
    }
}
