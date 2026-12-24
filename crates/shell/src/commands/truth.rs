//! `true`, `false` and `:`: commands that only end, well or not.

use alloc::string::String;

use duffos_lang::t;

use super::Command;
use crate::output::{FAILED, Output};
use crate::{Outcome, Shell};

pub(super) const TRUE: Command = Command {
    name: "true",
    arguments: "",
    summary: t!("do nothing, and end well"),
    more: &[],
    run: end_well,
};

pub(super) const FALSE: Command = Command {
    name: "false",
    arguments: "",
    summary: t!("do nothing, and do not end well"),
    more: &[],
    run: end_badly,
};

pub(super) const COLON: Command = Command {
    name: ":",
    arguments: t!("[word]..."),
    summary: t!("do nothing; the words are still worked out"),
    more: &[],
    run: end_well,
};

fn end_well(_: &mut Shell, _: &[String], _: &mut Output<'_>) -> Outcome {
    Outcome::Continue
}

fn end_badly(_: &mut Shell, _: &[String], output: &mut Output<'_>) -> Outcome {
    output.set_status(FAILED);
    Outcome::Continue
}
