//! `touch`: makes files, or says that they were changed just now.

use alloc::string::String;

use duffos_fs::{FsError, WriteMode};
use duffos_lang::{Word, t};

use super::{Command, More, ended};
use crate::Shell;
use crate::options::{Options, Told, wrong};
use crate::output::Output;

pub(super) const TOUCH: Command = Command {
    name: "touch",
    arguments: t!("[-c] <file>..."),
    summary: t!("make empty files; one that is there gets the time of now"),
    more: &[
        More::Option("-c", t!("make no files")),
    ],
    run: |shell, arguments, output| ended(touch(shell, arguments, output)),
};

fn touch(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "c");
    let mut only_old = false;
    while options.next(output)?.is_some() {
        only_old = true;
    }
    if options.words.is_empty() {
        return Err(wrong(output, &Word(t!("missing file name"))));
    }
    for name in options.words {
        // Adding nothing to a file is a change all the same: the volume
        // writes down when it was.
        let touched = shell.resolve(name).and_then(|path| match output.env().metadata(&path) {
            Err(FsError::NotFound) if only_old => Ok(()),
            Ok(entry) if entry.is_dir => Err(FsError::IsAFolder),
            _ => output.env().write(&path, &[], WriteMode::Append),
        });
        if let Err(error) = touched {
            output.error(name, &error);
        }
    }
    Ok(())
}
