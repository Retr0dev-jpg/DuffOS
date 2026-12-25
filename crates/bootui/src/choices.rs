//! What there is to choose at a start.

use duffos_lang::t;

use crate::menu::Entry;
use crate::words::Words;

/// What only the boot manager can do: start another version, which stands beside these
/// words, or another system.
pub const BEFORE: &str = t!("Start the version before");
pub const VERSION: &str = t!("Start another version");
pub const OTHERS: &str = t!("Another system");
/// Back to the first list, from the one of the other systems.
pub const BACK: &str = t!("Back");

/// Something that can be chosen instead of a start like any other, wherever the choices
/// are shown.
///
/// Whoever shows them has a list of those that make sense there: on a live medium there is
/// nothing to put right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Start like any other.
    Start,
    Safe,
    /// Safe mode with the program that puts things right in place of the desktop.
    Recovery,
    /// The computer starts again and goes into the settings of its firmware.
    Firmware,
    TurnOff,
}

impl Choice {
    /// What it is called, in English. The log says it so.
    pub const fn name(self) -> &'static str {
        match self {
            Choice::Start => t!("Start DuffOS"),
            Choice::Safe => t!("Safe mode"),
            Choice::Recovery => t!("Recovery"),
            Choice::Firmware => t!("Settings of the computer"),
            Choice::TurnOff => t!("Turn off"),
        }
    }

    /// What it does, where the name does not say so. Empty where it does.
    const fn about(self) -> &'static str {
        match self {
            Choice::Safe => t!("no network, a basic screen, only the programs of the system"),
            Choice::Recovery => t!("go back to the version before, check the disk, put the settings back"),
            Choice::Firmware => t!("the setup of the firmware"),
            Choice::Start | Choice::TurnOff => "",
        }
    }

    /// The line of the list.
    pub fn entry(self, words: Words) -> Entry<'static> {
        Entry {
            name: words.say(self.name()),
            about: words.say(self.about()),
        }
    }
}
