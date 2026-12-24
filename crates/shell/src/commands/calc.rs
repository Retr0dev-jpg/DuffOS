//! `calc`: works out a term as people type it.
//!
//! The numbers are those of the program Calculator (`duffos-calc`). They are
//! printed in one way in every language, with a point, because a script may
//! go on with them.

use alloc::string::String;

use duffos_calc::{Angle, State, eval};
use duffos_lang::{Plain, Word, said, t};

use super::{Command, More, ended};
use crate::options::{Told, unknown, wrong};
use crate::output::Output;
use crate::stack::TOO_DEEP;

pub(super) const CALC: Command = Command {
    name: "calc",
    arguments: t!("[-d] <term>"),
    summary: t!("work out a term: calc '2 * (3 + 4)'"),
    more: &[
        More::Option("-d", t!("angles are degrees, and not radians: calc -d 'sin(30)'")),
        More::Text(t!(
            "+ - * / ^ mod, brackets and 10%; pi and e; sqrt, cbrt, root, exp, ln, log, sin, cos, tan, \
             asin, acos, atan. A term with brackets, blanks or a * belongs in quotes."
        )),
    ],
    run: |_, arguments, output| ended(calc(arguments, output)),
};

/// So much of the term is shown of the place where it is wrong.
const SHOWN: usize = 20;
/// What a term with as many brackets as there can be takes of the stack: more
/// than is left for the other commands, where a script goes deep.
const STACK_BYTES: usize = 96 * 1024;

fn calc(arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    // A term can begin with a "-", so only these two words are options.
    let (angle, words) = match arguments {
        [option, ..] if option == "--help" => {
            output.help();
            return Ok(());
        }
        [option, words @ ..] if option == "-d" => (Angle::Degrees, words),
        words => (Angle::Radians, words),
    };
    if let Some(option) = words.first().filter(|word| word.starts_with("--")) {
        return Err(unknown(output, option));
    }
    if words.is_empty() {
        return Err(wrong(output, &Word(t!("missing term"))));
    }
    if !output.has_room_for(STACK_BYTES) {
        output.failure(&TOO_DEEP);
        return Err(Told);
    }
    let term = words.join(" ");
    let state = State {
        angle,
        ..State::default()
    };
    match eval(&term, &state) {
        Ok(number) => {
            output.line(&alloc::format!("{number}"));
            Ok(())
        }
        Err(error) => {
            let what = Word(error.what.text());
            let place: String = term[error.at..].chars().take(SHOWN).collect();
            if place.is_empty() {
                output.failure(&what);
            } else {
                output.failure(&said!("{problem}: \"{place}\"", problem = what, place = Plain(place)));
            }
            Err(Told)
        }
    }
}
