//! `which` and `type`: what a name would start.

use alloc::format;
use alloc::string::String;

use duffos_fs::FsError;

use super::{Command, by_name, ended, stored_path};
use crate::options::{Options, Told, wrong};
use crate::output::Output;
use crate::script::is_script;
use crate::syntax::is_reserved;
use crate::{Shell, names_a_program};

pub(super) const WHICH: Command = Command {
    name: "which",
    arguments: "<name>...",
    summary: "print the path of the file that a name would start",
    run: |shell, arguments, output| ended(which(shell, arguments, output)),
};

pub(super) const TYPE: Command = Command {
    name: "type",
    arguments: "<name>...",
    summary: "say what a name would start",
    run: |shell, arguments, output| ended(type_of(shell, arguments, output)),
};

/// What a name would start.
enum Meaning {
    Reserved,
    Function,
    Command(&'static str),
    Script(String),
    Program(String),
}

/// Looks at a name the way the shell does when it is the first word of a
/// command.
fn meaning(shell: &Shell, name: &str, output: &mut Output<'_>) -> Result<Meaning, Told> {
    if is_reserved(name) {
        return Ok(Meaning::Reserved);
    }
    if shell.functions.contains_key(name) {
        return Ok(Meaning::Function);
    }
    if let Some(command) = by_name(name) {
        return Ok(Meaning::Command(command.name));
    }
    let found = if names_a_program(name) {
        shell.resolve(name).and_then(|path| stored_path(output.env(), &path))
    } else {
        Err(FsError::NotFound)
    };
    match found {
        Ok((path, false)) if is_script(&path) => Ok(Meaning::Script(path)),
        Ok((path, false)) => Ok(Meaning::Program(path)),
        Ok((_, true)) => Err(FsError::IsAFolder),
        Err(error) => Err(error),
    }
    .map_err(|error| {
        match error {
            FsError::NotFound => output.error(name, "nothing is started by this name"),
            error => output.error(name, error),
        }
        Told
    })
}

fn names<'a>(arguments: &'a [String], output: &mut Output<'_>) -> Result<alloc::vec::Vec<&'a str>, Told> {
    let mut options = Options::new(arguments, "");
    while options.next(output)?.is_some() {}
    if options.words.is_empty() { Err(wrong(output, "missing name")) } else { Ok(options.words) }
}

fn which(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    for name in names(arguments, output)? {
        let Ok(meaning) = meaning(shell, name, output) else {
            continue;
        };
        match meaning {
            Meaning::Script(path) | Meaning::Program(path) => output.text(&format!("{path}\n")),
            // There is no file, and nothing is wrong either.
            _ => output.text(&format!("{name}: belongs to the shell\n")),
        }
    }
    Ok(())
}

fn type_of(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    for name in names(arguments, output)? {
        let words = match meaning(shell, name, output) {
            Err(Told) => continue,
            Ok(Meaning::Reserved) => format!("{name} is a word of the language\n"),
            Ok(Meaning::Function) => format!("{name} is a function\n"),
            Ok(Meaning::Command(command)) => format!("{command} is a command of the shell\n"),
            Ok(Meaning::Script(path)) => format!("{name} is the script {path}\n"),
            Ok(Meaning::Program(path)) => format!("{name} is the program {path}\n"),
        };
        output.text(&words);
    }
    Ok(())
}
