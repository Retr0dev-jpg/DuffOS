//! `reboot`: the caller of the shell does it. What the start after it is to do is asked for
//! before that.

use alloc::string::String;

use duffos_boot::next::NextStart;
use duffos_lang::{Plain, t};

use super::{Command, More};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const REBOOT: Command = Command {
    name: "reboot",
    arguments: t!("[safe|recovery|check|choices|previous|firmware]"),
    summary: t!("restart the computer"),
    more: &[
        More::Option("safe", t!("start in safe mode, with only what is needed to put something right")),
        More::Option("recovery", t!("start Recovery, which puts right what keeps DuffOS from starting")),
        More::Option("check", t!("check the disk of the system, and say what was found")),
        More::Option("choices", t!("show the choices of the start")),
        More::Option("previous", t!("start the version of DuffOS before this one")),
        More::Option("firmware", t!("go to the settings of the computer")),
        More::Text(t!("It is for one start; the one after it is like any other.")),
    ],
    run: reboot,
};

fn reboot(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let word = match arguments {
        [] => return Outcome::Reboot,
        [word] => word,
        [_, more, ..] => {
            output.unexpected(more);
            return Outcome::Continue;
        }
    };
    let Some(next) = NextStart::from_word(word) else {
        output.unexpected(word);
        return Outcome::Continue;
    };
    match output.env().ask_next_start(next) {
        Ok(()) => Outcome::Reboot,
        // A restart that does something else than what was asked for is of no use.
        Err(reason) => {
            output.failure(&Plain(reason));
            Outcome::Continue
        }
    }
}
