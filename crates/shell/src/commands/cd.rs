//! `cd` and `pwd`: the current folder.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;

use duffos_fs::{FsError, path};
use duffos_lang::{Word, t};

use super::{Command, no_arguments, stored_path};
use crate::output::Output;
use crate::vars::FOLDER;
use crate::{Outcome, Shell};

pub(super) const CD: Command = Command {
    name: "cd",
    arguments: t!("[path]"),
    summary: t!("change the current folder (\"cd\" alone goes to \"/\")"),
    more: &[],
    run: cd,
};

pub(super) const PWD: Command = Command {
    name: "pwd",
    arguments: "",
    summary: t!("print the current folder"),
    more: &[],
    run: pwd,
};

fn cd(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let target = match arguments {
        [] => path::ROOT,
        [path] => path.as_str(),
        _ => {
            output.usage_error(&Word(t!("too many arguments")));
            return Outcome::Continue;
        }
    };
    let mut found = shell.resolve(target).and_then(|path| stored_path(output.env(), &path));
    if let Ok((stored, true)) = &found {
        // Nobody stands in a folder that is closed to him.
        if let Err(error) = output.env().list_readable(stored) {
            found = Err(error);
        }
    }
    match found {
        Ok((stored, true)) => {
            shell.cwd = stored;
            // `$PWD` is this folder again, whatever was stored in it.
            if shell.variables.get(FOLDER).is_some() {
                Rc::make_mut(&mut shell.variables).remove(FOLDER);
            }
        }
        Ok((_, false)) => output.error(target, &FsError::NotAFolder),
        Err(error) => output.error(target, &error),
    }
    Outcome::Continue
}

fn pwd(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if no_arguments(arguments, output) {
        output.text(&format!("{}\n", shell.cwd));
    }
    Outcome::Continue
}
