//! `sync`: waits until every change is on the disk.

use alloc::string::String;

use duffos_lang::t;

use super::{Command, no_arguments};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const SYNC: Command = Command {
    name: "sync",
    arguments: "",
    summary: t!("wait until all changes are safe on the disk"),
    more: &[],
    run: sync,
};

fn sync(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if no_arguments(arguments, output)
        && let Err(error) = output.env().sync()
    {
        output.failure(&error);
    }
    Outcome::Continue
}
