//! The built-in commands, each in a file of its own (or with the one or
//! two it belongs to).
//!
//! A new command is a new file and one line in the table below, from which
//! `help` is made. The file has the command as a [`Command`]: its name, the
//! two things `help` says about it, and the function that runs it, which
//! looks the same for all of them ([`Run`]). The commands for the network
//! share what is in [`crate::net`]; those with options, and those that read
//! files or what comes out of a `|`, have [`crate::options`] and
//! [`crate::input`].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{FsError, path};
use duffos_lang::{Word, t, tr};

use crate::options::{Told, failed};
use crate::output::Output;
use crate::run::Request;
use crate::{Env, Outcome, Shell};

/// What runs a command. It gets the shell, whose current folder it may
/// change; what was typed behind its name; and where its output goes, which
/// is also its way to what it is given to read ([`Output::read`]), to how it
/// ends ([`Output::set_status`]; an error message sets it by itself) and to
/// the rest of the system ([`Output::env`]). What only the shell can do for
/// it, such as leaving a loop, it leaves in `Shell::request`.
pub(crate) type Run = fn(&mut Shell, &[String], &mut Output<'_>) -> Outcome;

/// One entry of the command table. What it says about the command is marked
/// for translation, but for the name and the letters of the options: these
/// are the same in every language.
pub(crate) struct Command {
    pub name: &'static str,
    /// The arguments, the way `help` and usage messages show them.
    pub arguments: &'static str,
    /// One line for `help`.
    pub summary: &'static str,
    /// What else there is to say to whoever asks about this very command.
    pub more: &'static [More],
    pub run: Run,
}

/// What `help <command>` says beyond the first line. How it is made into lines
/// is not for here, nor for the translations.
pub(crate) enum More {
    /// What can stand behind the name of the command, and what it does.
    Option(&'static str, &'static str),
    /// Something about the command as a whole.
    Text(&'static str),
}

impl Command {
    /// How the command is called.
    pub fn call(&self) -> String {
        let blank = if self.arguments.is_empty() { "" } else { " " };
        format!("{}{blank}{}", self.name, tr(self.arguments))
    }
}

/// The commands that only find out which program does the work, and with which
/// words ([`start_program`]) or variables ([`Request::With`]).
pub(crate) const PROGRAMS: [&str; 4] = ["curl", "env", "zip", "unzip"];

/// Has the program at `path` do the work of the command `name`, with these words, once the
/// command itself is over.
fn start_program<'a>(
    shell: &mut Shell,
    name: &'a str,
    path: &'static str,
    words: impl Iterator<Item = &'a str>,
    output: &mut Output<'_>,
) -> Result<(), Told> {
    match output.env().metadata(path) {
        Ok(_) => {}
        Err(FsError::NotFound) => {
            return Err(failed(output, path, &Word(t!("the program that does this is not on this computer"))));
        }
        // Nothing can be started then, and this says why.
        Err(error) => return Err(failed(output, path, &error)),
    }
    let words: Vec<String> = core::iter::once(name).chain(words).map(String::from).collect();
    shell.request = Some(Request::Program {
        path,
        _room: shell.memory.hold_words(&words),
        words,
    });
    Ok(())
}

pub(crate) use help::all_about;

/// The end of a command that leaves with [`Told`] when it goes no further.
fn ended(_: Result<(), Told>) -> Outcome {
    Outcome::Continue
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
    admin: ADMIN;
    ipconfig: IPCONFIG;
    ping: PING;
    nslookup: NSLOOKUP;
    arp: ARP;
    netstat: NETSTAT;
    firewall: FIREWALL;
    curl: CURL;
    power: POWER;
    uninstall: UNINSTALL;
    reboot: REBOOT;
    shutdown: SHUTDOWN;
}
/// The commands for files, for the text that is in them or comes out of other
/// commands, and for the volumes that files can be on. Most people come to know
/// them on other systems.
TOOLS {
    cp: CP;
    mv: MV;
    touch: TOUCH;
    rights: RIGHTS;
    find: FIND;
    grep: GREP;
    head: HEAD;
    tail: TAIL;
    sort: SORT;
    uniq: UNIQ;
    wc: WC;
    tee: TEE;
    basename: BASENAME, DIRNAME;
    printf: PRINTF;
    seq: SEQ;
    calc: CALC;
    date: DATE;
    sleep: SLEEP;
    which: WHICH, TYPE;
    zip: ZIP, UNZIP;
    disks: DISKS;
    eject: EJECT;
    check: CHECK;
}
/// The commands that belong to the language: they are for scripts, and for
/// lines with more than one command.
LANGUAGE {
    test: TEST, BRACKET;
    truth: TRUE, FALSE, COLON;
    read: READ;
    set: SET, SHIFT;
    export: EXPORT, UNSET;
    env: ENV;
    leave: BREAK, CONTINUE, RETURN, EXIT;
    eval: DOT, SOURCE, EVAL;
    trap: TRAP;
    jobs: JOBS, FG, WAIT, KILL;
}
}

/// All commands.
fn all() -> impl Iterator<Item = &'static Command> {
    COMMANDS.iter().chain(TOOLS).chain(LANGUAGE)
}

/// Looks a command up by its name. Like file names, command names are
/// matched without regard to case.
pub(crate) fn by_name(name: &str) -> Option<&'static Command> {
    all().find(|command| command.name.eq_ignore_ascii_case(name))
}

/// Long listings look for Ctrl+C every this many lines.
pub(crate) const LINES_PER_CHECK: usize = 32;

/// For commands that take no arguments: complains if there are any.
fn no_arguments(arguments: &[String], output: &mut Output<'_>) -> bool {
    match arguments.first() {
        Some(argument) => {
            output.unexpected(argument);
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
            let found = by_name(&command.name.to_ascii_uppercase());
            assert_eq!(found.map(|found| found.name), Some(command.name));
        }
        assert!(by_name("").is_none() && by_name("hel").is_none() && by_name("help ").is_none());
    }
}
