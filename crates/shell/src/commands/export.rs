//! `export` and `unset`: hand variables on to scripts, and take them away.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;

use duffos_lang::{Word, t};

use super::Command;
use crate::lex::is_name;
use crate::output::Output;
use crate::vars::{FOLDER, in_quotes};
use crate::{Outcome, Shell};

pub(super) const EXPORT: Command = Command {
    name: "export",
    arguments: t!("[name=value]"),
    summary: t!("hand variables on to scripts and programs"),
    more: &[],
    run: export,
};

pub(super) const UNSET: Command = Command {
    name: "unset",
    arguments: t!("[-f] <name>..."),
    summary: t!("take variables away (-f: functions)"),
    more: &[],
    run: unset,
};

/// What is wrong with a word that is no name.
pub(super) const NO_NAME: Word = Word(t!("this cannot be the name of a variable"));

fn export(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if arguments.is_empty() {
        for (name, value, _) in shell.variables.iter().filter(|(_, _, exported)| *exported) {
            output.text(&format!("export {name}={}\n", in_quotes(value)));
        }
        return Outcome::Continue;
    }
    for argument in arguments {
        let (name, value) = match argument.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (argument.as_str(), None),
        };
        if !is_name(name) {
            output.error(name, &NO_NAME);
            continue;
        }
        // Every script knows the folder it is in. A value that is stored for
        // that would stay the same in the next folder.
        if argument == FOLDER && shell.variables.get(FOLDER).is_none() {
            continue;
        }
        let variables = Rc::make_mut(&mut shell.variables);
        let stored = match value {
            Some(value) => variables.set(name, value.into()),
            None => Ok(()),
        };
        if let Err(error) = stored.and_then(|()| variables.export(name)) {
            output.error(name, &error);
        }
    }
    Outcome::Continue
}

fn unset(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let (functions, names) = match arguments {
        [option, names @ ..] if option == "-f" => (true, names),
        [option, names @ ..] if option == "-v" => (false, names),
        names => (false, names),
    };
    if names.is_empty() {
        output.usage_error(&Word(t!("missing name")));
    }
    for name in names {
        if !is_name(name) {
            output.error(name, &NO_NAME);
        } else if functions {
            Rc::make_mut(&mut shell.functions).remove(name);
        } else {
            Rc::make_mut(&mut shell.variables).remove(name);
        }
    }
    Outcome::Continue
}
