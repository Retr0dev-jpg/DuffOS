//! `reboot` and `shutdown`: the caller of the shell does it.

use alloc::string::String;

use super::{Command, no_arguments};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const REBOOT: Command = Command {
    name: "reboot",
    arguments: "",
    summary: "restart the computer",
    run: reboot,
};

pub(super) const SHUTDOWN: Command = Command {
    name: "shutdown",
    arguments: "",
    summary: "turn the computer off",
    run: shutdown,
};

fn reboot(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if no_arguments(arguments, output) {
        Outcome::Reboot
    } else {
        Outcome::Continue
    }
}

fn shutdown(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if no_arguments(arguments, output) {
        Outcome::Shutdown
    } else {
        Outcome::Continue
    }
}
