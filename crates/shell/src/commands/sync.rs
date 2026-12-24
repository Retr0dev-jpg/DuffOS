//! `sync`: waits until every change is on the disk.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::path;
use duffos_lang::t;

use super::{Command, ended};
use crate::Shell;
use crate::options::{Options, Told, failed, unexpected};
use crate::output::Output;

pub(super) const SYNC: Command = Command {
    name: "sync",
    arguments: t!("[path]"),
    summary: t!("wait until all changes are safe on the disk"),
    more: &[],
    run: |shell, arguments, output| ended(sync(shell, arguments, output)),
};

/// With a path only the volume that it is on, without one all that are open.
fn sync(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "");
    while options.next(output)?.is_some() {}
    match options.words[..] {
        [] => {}
        [shown] => {
            let path = shell.resolve(shown).map_err(|error| failed(output, shown, &error))?;
            // The system takes any path. But whoever has mistyped one, or takes the word for
            // something else, is not to believe that it was about what they had in mind.
            let done = output.env().metadata(&path).and_then(|_| output.env().sync(&path));
            return done.map_err(|error| failed(output, shown, &error));
        }
        [_, second, ..] => return Err(unexpected(output, second)),
    }
    if let Err(error) = output.env().sync(path::ROOT) {
        output.failure(&error);
    }
    // The folder is there if other volumes are open. To ask which volumes there are would have
    // the system look at every disk.
    let folder = path::join(path::ROOT, path::VOLUMES);
    let others: Vec<String> = match output.env().list(&folder) {
        Ok(entries) => entries.iter().map(|entry| path::join(&folder, &entry.name)).collect(),
        Err(_) => return Ok(()),
    };
    for path in others {
        if let Err(error) = output.env().sync(&path) {
            output.error(&path, &error);
        }
    }
    Ok(())
}
