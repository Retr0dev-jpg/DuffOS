//! How the user wants things to look: how large, light or dark, with which
//! accent, and in which language the system speaks.
//!
//! The system keeps that for all programs together, and a program with a
//! window has nothing to do for it: its `Window` asks when it is opened and
//! each time something was changed, and then has the program draw everything
//! again, as if the window had another size. Whoever keeps something that was
//! made with the old look compares [`changes`]. A program without a window is
//! told nothing: it has asked once when it started, and asks again when it
//! wants to know ([`refresh`]).
//!
//! The colours of `gui::theme` follow the theme and the accent, and the texts
//! of [`crate::lang`] the language: what is drawn after [`refresh`] has the new
//! ones.

use core::fmt;
use core::sync::atomic::{AtomicU32, Ordering};

use duffos_abi::{Appearance, call};
pub use duffos_kcore::settings::{Accent, Language, Scale, Theme};

use crate::{lang, sys};

/// How things are to look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub theme: Theme,
    /// The colour that stands out.
    pub accent: Accent,
    /// How large everything is to be drawn.
    pub scale: Scale,
    pub language: Language,
}

impl Look {
    /// Reads what the system wrote. What a later system has that is not
    /// known here (a new accent) becomes what holds when nothing is chosen.
    pub(crate) fn of(record: &Appearance) -> Self {
        Self {
            theme: if record.dark == 0 { Theme::Light } else { Theme::Dark },
            accent: Accent::at(record.accent).unwrap_or_default(),
            scale: Scale::from_quarters(record.scale).unwrap_or_default(),
            language: Language::from_bytes(&record.language).unwrap_or_default(),
        }
    }
}

/// `dark, Teal, 150 %, it`
impl fmt::Display for Look {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, {}, {} %, {}", self.theme.name(), self.accent.name(), self.scale.percent(), self.language.tag())
    }
}

const WORDS: usize = size_of::<Appearance>() / 4;

/// What the system last answered. All zeros, as it is before the program has
/// asked, stands for the look of a system on which nothing was chosen.
static ANSWER: [AtomicU32; WORDS] = [const { AtomicU32::new(0) }; WORDS];

fn answer() -> Appearance {
    let words = ANSWER.each_ref().map(|word| word.load(Ordering::Acquire));
    let mut bytes = [0; size_of::<Appearance>()];
    for (place, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *place = word.to_ne_bytes();
    }
    duffos_abi::from_bytes(&bytes).unwrap_or_default()
}

/// Asks the system how things are to look now. A window does this by itself.
pub fn refresh() {
    let mut record = Appearance::default();
    // SAFETY: the kernel writes at most as many bytes as it is told there is
    // room for, to a record of this function.
    let asked = unsafe {
        sys::ask(call::APPEARANCE, [(&raw mut record) as u64, size_of::<Appearance>() as u64, 0, 0, 0, 0])
    };
    // A system that does not know the call has the one look there was then.
    if asked.is_err() {
        return;
    }
    let before = look();
    for (word, bytes) in ANSWER.iter().zip(duffos_abi::bytes_of(&record).as_chunks::<4>().0) {
        word.store(u32::from_ne_bytes(*bytes), Ordering::Release);
    }
    let look = look();
    #[cfg(feature = "gui")]
    duffos_gfx::theme::use_palette(look.theme, look.accent);
    // Its files are read once, not whenever a colour changes.
    if look.language != before.language {
        lang::follow(look.language);
    }
}

/// How things are to look, as the system said when it was last asked.
pub fn look() -> Look {
    Look::of(&answer())
}

/// Another number whenever [`look`] has another answer: for whoever keeps
/// something that was made with the colours, the size or the language, and
/// has to make it again.
pub fn changes() -> u32 {
    answer().changes
}
