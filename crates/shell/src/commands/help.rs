//! `help`: the list of the commands, made from their table, and what there
//! is to know about each.

use alloc::format;
use alloc::string::String;

use super::{COMMANDS, Command, LANGUAGE, TOOLS, by_name};
use crate::output::Output;
use crate::{Outcome, Shell};

/// The width of the column of `help` that shows how a command is called.
const HELP_COLUMN: usize = 20;

pub(super) const HELP: Command = Command {
    name: "help",
    arguments: "[command]",
    summary: "list the commands, or say more about one",
    run: help,
};

fn help(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    match arguments {
        [] => {
            // The whole is longer than the window, which shows the end of it:
            // what most people look for comes last.
            output.text("For scripts, and for lines with more than one command (see /docs/shell.txt):\n");
            list(LANGUAGE, output);
            output.text("For files and text (\"help sort\" says more about \"sort\"):\n");
            list(TOOLS, output);
            output.text("Commands:\n");
            list(COMMANDS, output);
        }
        [name] => match by_name(name) {
            Some(command) => output.text(&command.help()),
            None => output.error(name, "there is no such command"),
        },
        [_, extra, ..] => output.usage_error(format_args!("unexpected argument \"{extra}\"")),
    }
    Outcome::Continue
}

fn list(commands: &[Command], output: &mut Output<'_>) {
    for command in commands {
        let call = command.call();
        let summary = command.summary.lines().next().unwrap_or_default();
        if call.len() > HELP_COLUMN {
            // A call that is too long for its column gets a line of its own.
            output.text(&format!("  {call}\n  {:<HELP_COLUMN$} {summary}\n", ""));
        } else {
            output.text(&format!("  {call:<HELP_COLUMN$} {summary}\n"));
        }
    }
}
