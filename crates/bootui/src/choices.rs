//! What there is to choose at a start.

use duffos_lang::t;

use crate::menu::Entry;
use crate::words::Words;

/// What is said above the keys after the settings of the computer were chosen and the
/// firmware did not take the wish.
pub const NOT_TAKEN: &str = t!("The firmware does not take the wish to show its settings.");

/// Something that can be chosen instead of a start like any other.
///
/// Whoever shows them has a list of those that make sense there: the kernel cannot
/// start the version before, and without the program for putting things right there
/// is no use in offering it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Start like any other.
    Start,
    Safe,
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
            Choice::Firmware => t!("Settings of the computer"),
            Choice::TurnOff => t!("Turn off"),
        }
    }

    /// What it does, where the name does not say so. Empty where it does.
    const fn about(self) -> &'static str {
        match self {
            Choice::Safe => t!("no network, a basic screen, only the programs of the system"),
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
