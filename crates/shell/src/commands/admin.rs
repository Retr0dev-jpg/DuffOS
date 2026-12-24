//! `admin`: has an administrator asked whether the commands of this prompt may change what is not
//! the user's alone.

use alloc::string::String;

use duffos_lang::{Plain, t};

use super::{Command, no_arguments};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const ADMIN: Command = Command {
    name: "admin",
    arguments: "",
    summary: t!("ask an administrator for the right to change the system"),
    more: &[],
    run: admin,
};

fn admin(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if no_arguments(arguments, output)
        && let Err(reason) = output.env().as_administrator()
    {
        output.failure(&Plain(reason));
    }
    Outcome::Continue
}
