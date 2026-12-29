//! `env`: starts something with other variables than those that everything
//! gets that is started here.
//!
//! Elsewhere it is a program, for which a command is a file like any other.
//! Here it is for the commands of the shell, too.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::{Command, More, ended};
use super::export::NO_NAME;
use crate::Shell;
use crate::lex::is_name;
use crate::options::{Options, Told, failed};
use crate::output::Output;
use crate::run::Request;
use crate::vars::Variables;

use duffos_lang::t;

pub(super) const ENV: Command = Command {
    name: "env",
    arguments: t!("[-i] [-u <name>] [name=value]... [command]"),
    summary: t!("run something with other variables, or list them"),
    more: &[
        More::Option("-i", t!("only with those that are named here")),
        More::Option(t!("-u <name>"), t!("without this one")),
        More::Text(t!("Without a command it lists the variables that a program started here gets.")),
    ],
    run: |shell, arguments, output| ended(env(shell, arguments, output)),
};

fn env(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::in_front(arguments, "iu:");
    let mut without = Vec::new();
    let mut is_empty = false;
    while let Some((letter, name)) = options.next(output)? {
        match letter {
            'i' => is_empty = true,
            _ => without.push(name),
        }
    }
    let mut variables = if is_empty { Variables::new(&shell.memory) } else { shell.variables.exported() };
    for name in without {
        variables.remove(name);
    }
    let mut words = options.words.into_iter().peekable();
    while let Some((name, value)) = words.peek().and_then(|word| word.split_once('=')) {
        if !is_name(name) {
            return Err(failed(output, name, &NO_NAME));
        }
        let stored = variables.set(name, value.into()).and_then(|()| variables.export(name));
        stored.map_err(|error| failed(output, name, &error))?;
        words.next();
    }
    if words.peek().is_none() {
        for (name, value, _) in variables.iter() {
            output.text(&format!("{name}={value}\n"));
        }
        return Ok(());
    }
    let words: Vec<String> = words.map(String::from).collect();
    shell.request = Some(Request::With {
        variables,
        _room: shell.memory.hold_words(&words),
        words,
    });
    Ok(())
}
