//! `clear`: empties the window.

use alloc::string::String;

use super::{Command, no_arguments};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const CLEAR: Command = Command {
    name: "clear",
    arguments: "",
    summary: "clear the window",
    run: clear,
};

fn clear(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if no_arguments(arguments, output) {
        output.clear_screen();
    }
    Outcome::Continue
}
