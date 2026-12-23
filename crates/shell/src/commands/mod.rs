//! The built-in commands, each in a file of its own (or with the one or
//! two it belongs to).
//!
//! A new command is a new file and one line in the table below, from which
//! `help` is made. The file has the command as a [`Command`]: its name, the
//! two things `help` says about it, and the function that runs it, which
//! looks the same for all of them ([`Run`]). The commands for the network
//! share what is in [`crate::net`].

use alloc::string::String;

use duffos_fs::{FsError, path};

use crate::output::Output;
use crate::{Env, Outcome, Shell};

/// What runs a command. It gets the shell, whose current folder it may
/// change; what was typed behind its name; and where its output goes, which
/// is also its way to what it is given to read ([`Output::read`]), to how it
/// ends ([`Output::set_status`]; an error message sets it by itself) and to
/// the rest of the system ([`Output::env`]). What only the shell can do for
/// it, such as leaving a loop, it leaves in `Shell::request`.
pub(crate) type Run = fn(&mut Shell, &[String], &mut Output<'_>) -> Outcome;

/// One entry of the command table.
pub(crate) struct Command {
    pub name: &'static str,
    /// The arguments, the way `help` and usage messages show them.
    pub arguments: &'static str,
    /// One line for `help`.
    pub summary: &'static str,
    pub run: Run,
}

/// Takes the files of the commands into the crate and makes tables of them,
/// so that a command stands in one place and not in two. `help` lists them
/// in the order they have here.
macro_rules! commands {
    ($($(#[$about:meta])* $table:ident { $($file:ident: $($command:ident),+;)* })*) => {
        $($(mod $file;)*)*
        $(
            $(#[$about])*
            pub(crate) const $table: &[Command] = &[$($($file::$command,)+)*];
        )*
    };
}

commands! {
/// The commands that do something by themselves.
COMMANDS {
    help: HELP;
    ls: LS;
    cd: CD, PWD;
    cat: CAT;
    mkdir: MKDIR;
    rm: RM;
    sync: SYNC;
    echo: ECHO;
    notepad: NOTEPAD;
    clear: CLEAR;
    dmesg: DMESG;
    reg: REG;
    ipconfig: IPCONFIG;
    ping: PING;
    nslookup: NSLOOKUP;
    arp: ARP;
    netstat: NETSTAT;
    curl: CURL;
    shutdown: REBOOT, SHUTDOWN;
}
/// The commands that belong to the language: they are for scripts, and for
/// lines with more than one command.
LANGUAGE {
    test: TEST, BRACKET;
    truth: TRUE, FALSE, COLON;
    read: READ;
    set: SET, SHIFT;
    export: EXPORT, UNSET;
    leave: BREAK, CONTINUE, RETURN, EXIT;
    eval: DOT, SOURCE, EVAL;
    trap: TRAP;
}
}

/// All commands.
fn all() -> impl Iterator<Item = &'static Command> {
    COMMANDS.iter().chain(LANGUAGE)
}

/// Looks a command up by its name. Like file names, command names are
/// matched without regard to case.
pub(crate) fn find(name: &str) -> Option<&'static Command> {
    all().find(|command| command.name.eq_ignore_ascii_case(name))
}

/// Long listings look for Ctrl+C every this many lines.
const LINES_PER_CHECK: usize = 32;

/// For commands that take no arguments: complains if there are any.
fn no_arguments(arguments: &[String], output: &mut Output<'_>) -> bool {
    match arguments.first() {
        Some(argument) => {
            output.usage_error(format_args!("unexpected argument \"{argument}\""));
            false
        }
        None => true,
    }
}

/// Spells a normalized absolute path the way its names are stored on the
/// volume (names are matched without regard to case, so `/DOCS` may really
/// be `/docs`), and tells whether it is a folder.
pub(crate) fn stored_path(env: &mut dyn Env, path: &str) -> Result<(String, bool), FsError> {
    let mut stored = String::from(path::ROOT);
    let mut is_dir = true;
    for component in path::components(path) {
        if !is_dir {
            return Err(FsError::NotAFolder);
        }
        let entry = env.metadata(&path::join(&stored, component))?;
        stored = path::join(&stored, &entry.name);
        is_dir = entry.is_dir;
    }
    Ok((stored, is_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_found_by_its_name_and_by_no_other() {
        for command in all() {
            // The first of two commands with one name would hide the other.
            let namesakes = all().filter(|other| other.name.eq_ignore_ascii_case(command.name));
            assert_eq!(namesakes.count(), 1, "{}", command.name);
            let found = find(&command.name.to_ascii_uppercase());
            assert_eq!(found.map(|found| found.name), Some(command.name));
        }
        assert!(find("").is_none() && find("hel").is_none() && find("help ").is_none());
    }
}
