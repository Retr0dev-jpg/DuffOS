//! `curl`: fetches what an address names, to the screen or into a file.
//!
//! The work is that of a program, which this starts with the same words: what
//! an encrypted connection takes is a large part of a program, and would be in
//! the Command Prompt, and in the copy of it that the kernel has, for this one
//! command.

use alloc::string::String;

use duffos_lang::t;

use super::{Command, ended, start_program};
use crate::Shell;
use crate::options::Told;
use crate::output::Output;

pub(super) const CURL: Command = Command {
    name: "curl",
    // The program has the same text for whoever calls it the wrong way.
    arguments: t!("[-I] [-C] [-o <file>] <address>"),
    summary: t!("fetch what an address on the web names (-o: into a file)"),
    more: &[],
    run: |shell, arguments, output| ended(curl(shell, arguments, output)),
};

/// Where the program is.
const PROGRAM: &str = "/System/Apps/curl.app";

fn curl(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    start_program(shell, CURL.name, PROGRAM, arguments.iter().map(String::as_str), output)
}
