//! `clear`: empties the window.

use alloc::string::String;

use duffos_lang::t;

use super::{Command, no_arguments};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const CLEAR: Command = Command {
    name: "clear",
    arguments: "",
    summary: t!("clear the window"),
    more: &[],
    run: clear,
};

fn clear(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if no_arguments(arguments, output) {
        output.clear_screen();
    }
    Outcome::Continue
}
