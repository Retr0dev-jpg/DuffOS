//! `eval` and `.`, which is also called `source`: run commands from a text or
//! from a file in this very shell, so that the variables, the functions and
//! the folder they set stay.

use alloc::string::String;

use super::Command;
use crate::output::Output;
use crate::run::Request;
use crate::{Outcome, Shell};

pub(super) const EVAL: Command = Command {
    name: "eval",
    arguments: "[word]...",
    summary: "run the words as commands",
    run: eval,
};

pub(super) const DOT: Command = Command {
    name: ".",
    arguments: "<file>",
    summary: "run the commands in a file in this shell",
    run: source,
};

pub(super) const SOURCE: Command = Command {
    name: "source",
    arguments: "<file>",
    summary: "the same as \".\"",
    run: source,
};

fn eval(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    // The commands can ask how the one before them has ended.
    output.set_status(shell.status);
    shell.request = Some(Request::Commands(arguments.join(" ")));
    Outcome::Continue
}

fn source(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    match arguments {
        [] => output.usage_error("missing file name"),
        [file] => match shell.resolve(file) {
            Ok(path) => {
                output.set_status(shell.status);
                shell.request = Some(Request::File {
                    path,
                    shown: file.clone(),
                });
            }
            Err(error) => output.error(file, error),
        },
        [_, extra, ..] => output.usage_error(format_args!("unexpected argument \"{extra}\"")),
    }
    Outcome::Continue
}
