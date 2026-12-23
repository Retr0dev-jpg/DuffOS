//! `true`, `false` and `:`: commands that only end, well or not.

use alloc::string::String;

use super::Command;
use crate::output::{FAILED, Output};
use crate::{Outcome, Shell};

pub(super) const TRUE: Command = Command {
    name: "true",
    arguments: "",
    summary: "do nothing, and end well",
    run: end_well,
};

pub(super) const FALSE: Command = Command {
    name: "false",
    arguments: "",
    summary: "do nothing, and do not end well",
    run: end_badly,
};

pub(super) const COLON: Command = Command {
    name: ":",
    arguments: "[word]...",
    summary: "do nothing; the words are still worked out",
    run: end_well,
};

fn end_well(_: &mut Shell, _: &[String], _: &mut Output<'_>) -> Outcome {
    Outcome::Continue
}

fn end_badly(_: &mut Shell, _: &[String], output: &mut Output<'_>) -> Outcome {
    output.set_status(FAILED);
    Outcome::Continue
}
