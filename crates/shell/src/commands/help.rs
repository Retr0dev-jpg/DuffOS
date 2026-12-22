//! `help`: the list of the commands, made from their table.

use alloc::format;
use alloc::string::String;

use super::{COMMANDS, Command, no_arguments};
use crate::output::Output;
use crate::{Outcome, Shell};

/// The width of the column of `help` that shows how a command is called.
const HELP_COLUMN: usize = 20;

pub(super) const HELP: Command = Command {
    name: "help",
    arguments: "",
    summary: "list the commands",
    run: help,
};

fn help(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if !no_arguments(arguments, output) {
        return Outcome::Continue;
    }
    output.text("Commands:\n");
    for command in COMMANDS {
        let call = match command.arguments {
            "" => String::from(command.name),
            arguments => format!("{} {arguments}", command.name),
        };
        if call.len() > HELP_COLUMN {
            // A call that is too long for its column gets a line of its own.
            output.text(&format!("  {call}\n  {:<HELP_COLUMN$} {}\n", "", command.summary));
        } else {
            output.text(&format!("  {call:<HELP_COLUMN$} {}\n", command.summary));
        }
    }
    Outcome::Continue
}
