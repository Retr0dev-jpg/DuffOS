//! `shutdown`: the caller of the shell does it.

use alloc::string::String;

use duffos_lang::t;

use super::{Command, no_arguments};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const SHUTDOWN: Command = Command {
    name: "shutdown",
    arguments: "",
    summary: t!("turn the computer off"),
    more: &[],
    run: shutdown,
};

fn shutdown(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if no_arguments(arguments, output) {
        Outcome::Shutdown
    } else {
        Outcome::Continue
    }
}
