//! `set` and `shift`: the arguments of the shell, and what can be switched
//! on in it.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;

use duffos_lang::{Plain, Word, said, t};

use super::Command;
use crate::arith;
use crate::memory::{NO_MEMORY, size_of_words};
use crate::options::unknown;
use crate::output::Output;
use crate::vars::{Arguments, in_quotes};
use crate::{Outcome, Shell};

pub(super) const SET: Command = Command {
    name: "set",
    arguments: t!("[-efux] [word]"),
    summary: t!("list the variables, set $1..., or switch things on"),
    more: &[],
    run: set,
};

pub(super) const SHIFT: Command = Command {
    name: "shift",
    arguments: t!("[count]"),
    summary: t!("take $1 away: $2 becomes $1"),
    more: &[],
    run: shift,
};

fn set(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if arguments.is_empty() {
        for (name, value, _) in shell.variables.iter() {
            output.text(&format!("{name}={}\n", in_quotes(value)));
        }
        return Outcome::Continue;
    }
    if !shell.memory.can_keep(size_of_words(arguments)) {
        output.failure(&NO_MEMORY);
        return Outcome::Continue;
    }
    let mut switches = shell.switches;
    let mut rest = arguments;
    // `--` says that words follow, even if there are none.
    let mut words = false;
    while let [first, behind @ ..] = rest {
        let on = first.starts_with('-');
        if first.len() < 2 || !on && !first.starts_with('+') {
            break;
        }
        rest = behind;
        if first == "--" {
            words = true;
            break;
        }
        for letter in first[1..].chars() {
            match switches.by_letter(letter) {
                Some(switch) => *switch = on,
                None => {
                    unknown(output, &format!("{}{letter}", &first[..1]));
                    return Outcome::Continue;
                }
            }
        }
    }
    shell.switches = switches;
    if words || !rest.is_empty() {
        shell.arguments = Rc::new(Arguments::new(rest.to_vec(), &shell.memory));
    }
    Outcome::Continue
}

fn shift(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let count = match arguments {
        [] => Some(1),
        [text] => arith::number(text).and_then(|number| usize::try_from(number).ok()),
        [_, extra, ..] => {
            output.unexpected(extra);
            return Outcome::Continue;
        }
    };
    match count {
        Some(count) if count <= shell.arguments.words.len() => {
            Rc::make_mut(&mut shell.arguments).words.drain(..count);
        }
        Some(_) => output.failure(&Word(t!("there are not that many arguments"))),
        None => output.usage_error(&said!("\"{text}\" is no number", text = Plain(&arguments[0]))),
    }
    Outcome::Continue
}
