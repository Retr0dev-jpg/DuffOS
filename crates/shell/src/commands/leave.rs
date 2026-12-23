//! `exit`, `return`, `break` and `continue`: leave a shell, a function or a
//! loop.

use alloc::string::String;

use super::Command;
use crate::arith;
use crate::output::{Output, WRONG_CALL};
use crate::run::{Leave, Request};
use crate::{Outcome, Shell};

pub(super) const EXIT: Command = Command {
    name: "exit",
    arguments: "[number]",
    summary: "end the script, or close the prompt",
    run: exit,
};

pub(super) const RETURN: Command = Command {
    name: "return",
    arguments: "[number]",
    summary: "end the function",
    run: leave_function,
};

pub(super) const BREAK: Command = Command {
    name: "break",
    arguments: "[count]",
    summary: "end the loop, or so many loops",
    run: end_loop,
};

pub(super) const CONTINUE: Command = Command {
    name: "continue",
    arguments: "[count]",
    summary: "go on with the next turn of the loop",
    run: next_turn,
};

/// The number that these commands take, or nothing if there is none. The
/// error says that it is no number, or that there are more words.
fn number(arguments: &[String], output: &mut Output<'_>) -> Result<Option<i64>, ()> {
    match arguments {
        [] => Ok(None),
        [text] => match arith::number(text) {
            Some(number) => Ok(Some(number)),
            None => {
                output.usage_error(format_args!("\"{text}\" is no number"));
                Err(())
            }
        },
        [_, extra, ..] => {
            output.usage_error(format_args!("unexpected argument \"{extra}\""));
            Err(())
        }
    }
}

/// Ends something with the number that was given, or else with the one the
/// last command has ended with.
fn end_with(leave: Leave, shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    // A wrong number ends it all the same: what comes behind it was not
    // meant to run.
    let status = match number(arguments, output) {
        Ok(None) => shell.status,
        Ok(Some(number)) => number as i32,
        Err(()) => WRONG_CALL,
    };
    output.set_status(status);
    shell.request = Some(Request::Leave(leave));
    Outcome::Continue
}

fn exit(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    end_with(Leave::Exit, shell, arguments, output)
}

fn leave_function(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    end_with(Leave::Return, shell, arguments, output)
}

/// How many loops are meant: at least one, and at most as many as there are.
/// `None` if nothing is to be left, because there is no loop or the number
/// is wrong.
fn loops(arguments: &[String], output: &mut Output<'_>) -> Option<u32> {
    let wanted = number(arguments, output).ok()?.unwrap_or(1);
    if wanted < 1 {
        output.usage_error("the count begins at 1");
        return None;
    }
    let around = output.loops();
    (around > 0).then(|| u32::try_from(wanted).unwrap_or(around).min(around))
}

fn end_loop(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    shell.request = loops(arguments, output).map(|loops| Request::Leave(Leave::Break(loops)));
    Outcome::Continue
}

fn next_turn(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    shell.request = loops(arguments, output).map(|loops| Request::Leave(Leave::Continue(loops)));
    Outcome::Continue
}
