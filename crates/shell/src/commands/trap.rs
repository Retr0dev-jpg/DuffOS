//! `trap`: commands that run when the script ends, however it ends.

use alloc::format;
use alloc::string::String;

use duffos_lang::{Word, t};

use super::Command;
use crate::memory::NO_MEMORY;
use crate::output::Output;
use crate::vars::in_quotes;
use crate::{Outcome, Shell};

pub(super) const TRAP: Command = Command {
    name: "trap",
    arguments: t!("<commands> EXIT"),
    summary: t!("run commands when the script ends (-: not any more)"),
    more: &[],
    run: trap,
};

fn trap(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let (commands, ends) = match arguments {
        [] => {
            if let Some((commands, _)) = &shell.at_end {
                output.text(&format!("trap -- {} EXIT\n", in_quotes(commands)));
            }
            return Outcome::Continue;
        }
        [first, commands, ends @ ..] if first == "--" => (commands, ends),
        [commands, ends @ ..] => (commands, ends),
    };
    if ends.is_empty() {
        output.usage_error(&Word(t!("missing EXIT")));
        return Outcome::Continue;
    }
    if !shell.memory.can_keep(commands.len()) {
        output.failure(&NO_MEMORY);
        return Outcome::Continue;
    }
    for end in ends {
        // In other shells the end has the number zero among the signals.
        if !end.eq_ignore_ascii_case("EXIT") && end != "0" {
            output.error(end, &Word(t!("only EXIT can be waited for")));
            continue;
        }
        shell.at_end = match commands.as_str() {
            "" | "-" => None,
            commands => Some((commands.into(), shell.memory.hold(commands.len()))),
        };
    }
    Outcome::Continue
}
