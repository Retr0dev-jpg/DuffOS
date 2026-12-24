//! `eval` and `.`, which is also called `source`: run commands from a text or
//! from a file in this very shell, so that the variables, the functions and
//! the folder they set stay.

use alloc::string::String;

use duffos_lang::{Word, t};

use super::Command;
use crate::output::Output;
use crate::run::Request;
use crate::{Outcome, Shell};

pub(super) const EVAL: Command = Command {
    name: "eval",
    arguments: t!("[word]..."),
    summary: t!("run the words as commands"),
    more: &[],
    run: eval,
};

pub(super) const DOT: Command = Command {
    name: ".",
    arguments: t!("<file>"),
    summary: t!("run the commands in a file in this shell"),
    more: &[],
    run: source,
};

pub(super) const SOURCE: Command = Command {
    name: "source",
    arguments: t!("<file>"),
    summary: t!("the same as \".\""),
    more: &[],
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
        [] => output.usage_error(&Word(t!("missing file name"))),
        [file] => match shell.resolve(file) {
            Ok(path) => {
                output.set_status(shell.status);
                shell.request = Some(Request::File {
                    path,
                    shown: file.clone(),
                });
            }
            Err(error) => output.error(file, &error),
        },
        [_, extra, ..] => output.unexpected(extra),
    }
    Outcome::Continue
}
