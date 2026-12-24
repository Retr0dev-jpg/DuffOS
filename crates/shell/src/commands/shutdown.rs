//! `reboot` and `shutdown`: the caller of the shell does it.

use alloc::string::String;

use duffos_lang::t;

use super::{Command, no_arguments};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const REBOOT: Command = Command {
    name: "reboot",
    arguments: "",
    summary: t!("restart the computer"),
    more: &[],
    run: reboot,
};

pub(super) const SHUTDOWN: Command = Command {
    name: "shutdown",
    arguments: "",
    summary: t!("turn the computer off"),
    more: &[],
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
