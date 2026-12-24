//! `echo`: prints what it is given.

use alloc::string::String;

use duffos_lang::t;

use super::Command;
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const ECHO: Command = Command {
    name: "echo",
    arguments: t!("[text]"),
    summary: t!("print text"),
    more: &[],
    run: echo,
};

fn echo(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let mut line = arguments.join(" ");
    line.push('\n');
    output.text(&line);
    Outcome::Continue
}
