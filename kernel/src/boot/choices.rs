//! The choices of a start, where the kernel is started without the boot manager: from a
//! stick, a CD, or a disk the image was written to.
//!
//! They are shown to somebody who holds F8 down, who has asked for them before the restart
//! ([`duffos_boot::next`]), or who has written `choices` into the file with the options.
//! Nobody waits for a key any longer than it takes to know whether one is held down, which
//! is an eighth of a second ([`console::is_asked_for`]).
//!
//! What was pressed long before is not there any more: EDK II, which most firmware is made
//! from, throws it away before it begins to read the kernel. So F8 has to be held down, or
//! pressed again and again, and that is what people are to be told.
//!
//! The list itself is in [`duffos_bootui`].

use duffos_boot::options::Wish;
use duffos_boot::variables::OS_INDICATION_SETTINGS;
use duffos_bootui::choices::Choice;
use duffos_bootui::console::{self, FirmwareConsole};
use duffos_bootui::menu::{self, Answer, Frame, PATIENCE_SECONDS};
use duffos_bootui::notices;
use duffos_bootui::words::Words;
use duffos_kcore::settings::Language;
use uefi::runtime::{self, ResetType, VariableAttributes, VariableVendor};
use uefi::{CStr16, Status, cstr16};

use super::origin::{Answers, SaidBy};
use crate::VERSION;
use crate::klog::{log_info, log_warn};
use crate::util::FixedString;

/// What the firmware can be asked to do at its next start, and what it was asked.
const OFFERED: &CStr16 = cstr16!("OsIndicationsSupported");
const ASKED: &CStr16 = cstr16!("OsIndications");

/// Shows the choices if somebody has asked for them, and puts what was chosen in the
/// place of what the kernel was told. Does not come back if that was to turn the computer
/// off, or to go into its settings.
///
/// The boot manager has shown them already, with more to choose from.
pub fn ask(said: &mut Answers, language: Language) {
    let is_pressed = said.said_by != SaidBy::Starter && console::is_asked_for();
    if !is_pressed && !said.wish.choices {
        return;
    }
    let Some(mut console) = FirmwareConsole::open() else {
        log_warn!("Choices of this start — the firmware has no console to show them on");
        return;
    };
    let reason = if is_pressed { "F8 was pressed" } else { "the kernel was told to" };
    log_info!("Showing the choices of this start ({reason})");

    // The settings of the computer are left out where there is no way to them, and recovery
    // on a live medium: nothing of what it puts right is kept there.
    let choices: &[Choice] = match (super::is_live(), said.has_settings) {
        (false, true) => &[Choice::Start, Choice::Safe, Choice::Recovery, Choice::Firmware, Choice::TurnOff],
        (false, false) => &[Choice::Start, Choice::Safe, Choice::Recovery, Choice::TurnOff],
        (true, true) => &[Choice::Start, Choice::Safe, Choice::Firmware, Choice::TurnOff],
        (true, false) => &[Choice::Start, Choice::Safe, Choice::TurnOff],
    };
    let words = Words::of(language.tag());
    let mut entries = [Choice::Start.entry(words); 5];
    for (entry, choice) in entries.iter_mut().zip(choices) {
        *entry = choice.entry(words);
    }
    let mut title = FixedString::<48>::from("DuffOS ");
    title.push_str(VERSION);
    let mut frame = Frame {
        title: title.as_str(),
        notice: "",
        marked: 0,
        seconds: Some(PATIENCE_SECONDS),
        words,
    };
    loop {
        let Answer::Chosen(index) = menu::choose(&mut console, frame, &entries[..choices.len()]) else {
            log_info!("Nobody has pressed a key for {PATIENCE_SECONDS} seconds; DuffOS starts");
            said.wish.choices = false;
            return;
        };
        log_info!("Chosen: {}", choices[index].name());
        said.wish = match choices[index] {
            Choice::Start => Wish::default(),
            Choice::Safe => Wish { safe: true, ..Wish::default() },
            Choice::Recovery => Wish { safe: true, recovery: true, ..Wish::default() },
            Choice::Firmware => {
                let status = open_settings();
                log_warn!("Settings of the computer — the firmware does not take the wish to show them ({status:?})");
                frame.notice = words.say(notices::NO_SETTINGS);
                continue;
            }
            Choice::TurnOff => runtime::reset(ResetType::SHUTDOWN, Status::SUCCESS, None),
        };
        said.said_by = SaidBy::Choice;
        return;
    }
}

/// Reads a variable of the firmware that is a row of wishes, one for each bit.
fn wishes(name: &CStr16) -> Option<u64> {
    let mut bytes = [0; 8];
    let (read, _) = runtime::get_variable(name, &VariableVendor::GLOBAL_VARIABLE, &mut bytes).ok()?;
    (read.len() == 8).then_some(u64::from_le_bytes(bytes))
}

/// Whether the firmware shows its settings if it is asked to.
pub(super) fn can_open_settings() -> bool {
    wishes(OFFERED).is_some_and(|offered| offered & OS_INDICATION_SETTINGS != 0)
}

/// Starts the computer again and has the firmware show its settings. Only comes back if
/// the firmware does not take the wish, and says why.
fn open_settings() -> Status {
    let wish = wishes(ASKED).unwrap_or(0) | OS_INDICATION_SETTINGS;
    let kept = VariableAttributes::NON_VOLATILE | VariableAttributes::BOOTSERVICE_ACCESS | VariableAttributes::RUNTIME_ACCESS;
    match runtime::set_variable(ASKED, &VariableVendor::GLOBAL_VARIABLE, kept, &wish.to_le_bytes()) {
        Ok(()) => runtime::reset(ResetType::COLD, Status::SUCCESS, None),
        Err(error) => error.status(),
    }
}
