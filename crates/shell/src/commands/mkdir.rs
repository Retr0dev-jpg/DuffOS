//! `mkdir`: makes folders.

use alloc::string::String;

use duffos_lang::{Word, t};

use super::Command;
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const MKDIR: Command = Command {
    name: "mkdir",
    arguments: t!("<folder>..."),
    summary: t!("create folders"),
    more: &[],
    run: mkdir,
};

fn mkdir(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if arguments.is_empty() {
        output.usage_error(&Word(t!("missing folder name")));
        return Outcome::Continue;
    }
    for argument in arguments {
        let created = shell.resolve(argument).and_then(|path| output.env().create_dir(&path));
        if let Err(error) = created {
            output.error(argument, &error);
        }
    }
    Outcome::Continue
}
