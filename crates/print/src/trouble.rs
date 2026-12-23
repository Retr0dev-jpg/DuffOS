//! Why a printer has stopped, in words.

use duffos_lang::t;

/// What somebody has to do something about before the printer goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    NoPaper,
    PaperStuck,
    Open,
    NoInk,
    NoDrawer,
    OutputFull,
    Paused,
    /// Anything else.
    Other,
}

impl Trouble {
    /// What people read.
    pub fn words(self) -> &'static str {
        match self {
            Trouble::NoPaper => t!("The printer is out of paper. Put some in; printing goes on by itself."),
            Trouble::PaperStuck => t!("Paper is stuck in the printer. Take it out; printing goes on by itself."),
            Trouble::Open => t!("The printer is open. Close it; printing goes on by itself."),
            Trouble::NoInk => t!("The printer is out of ink or toner."),
            Trouble::NoDrawer => t!("A drawer for paper is missing from the printer. Put it in; printing goes on by itself."),
            Trouble::OutputFull => t!("There is no more room for printed pages. Take them out; printing goes on by itself."),
            Trouble::Paused => t!("The printer was told to pause. Printing goes on when it is told to go on."),
            Trouble::Other => t!("The printer has stopped. It should show itself what is wrong."),
        }
    }

    /// What a word means that IPP has for the state of a printer (RFC 8011, 5.4.12),
    /// without what it says about how bad it is. `None` for what does not stop one, and
    /// for what is not known.
    pub(crate) fn of(word: &str) -> Option<Self> {
        Some(match word {
            "media-empty" | "media-needed" => Trouble::NoPaper,
            "media-jam" => Trouble::PaperStuck,
            "cover-open" | "door-open" | "interlock-open" => Trouble::Open,
            "marker-supply-empty" | "toner-empty" | "developer-empty" => Trouble::NoInk,
            "input-tray-missing" => Trouble::NoDrawer,
            "output-area-full" => Trouble::OutputFull,
            "paused" | "moving-to-paused" => Trouble::Paused,
            _ => return None,
        })
    }
}
