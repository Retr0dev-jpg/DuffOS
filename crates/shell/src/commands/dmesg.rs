//! `dmesg`: the log of the kernel.

use alloc::string::String;

use duffos_lang::t;

use super::{Command, LINES_PER_CHECK, no_arguments};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const DMESG: Command = Command {
    name: "dmesg",
    arguments: "",
    summary: t!("print the kernel log"),
    more: &[],
    run: dmesg,
};

fn dmesg(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if !no_arguments(arguments, output) {
        return Outcome::Continue;
    }
    let log = output.env().kernel_log();
    for (index, line) in log.split_inclusive('\n').enumerate() {
        if index % LINES_PER_CHECK == 0 && output.stopped() {
            break;
        }
        output.text(line);
    }
    Outcome::Continue
}
