//! `notepad`: opens Notepad in a window of its own.

use alloc::string::String;

use duffos_fs::{FsError, path};
use duffos_lang::{Plain, t, tr_name};

use super::{Command, stored_path};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const NOTEPAD: Command = Command {
    name: "notepad",
    arguments: t!("[file]"),
    summary: t!("open Notepad, with a file if one is named"),
    more: &[],
    run: notepad,
};

fn notepad(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let path = match arguments {
        [] => None,
        [file] => {
            let resolved = shell.resolve(file).and_then(|path| match stored_path(output.env(), &path) {
                Ok((_, true)) => Err(FsError::IsAFolder),
                Ok((stored, false)) => Ok(stored),
                // A file that is not there yet: Notepad starts it, in a
                // folder that has to be there.
                Err(FsError::NotFound) => match stored_path(output.env(), path::parent(&path)) {
                    Ok((folder, true)) => Ok(path::join(&folder, path::file_name(&path).unwrap_or_default())),
                    Ok((_, false)) => Err(FsError::NotAFolder),
                    Err(error) => Err(error),
                },
                Err(error) => Err(error),
            });
            match resolved {
                Ok(path) => Some(path),
                Err(error) => {
                    output.error(file, &error);
                    return Outcome::Continue;
                }
            }
        }
        [_, extra, ..] => {
            output.unexpected(extra);
            return Outcome::Continue;
        }
    };
    if let Err(reason) = output.env().open_notepad(path.as_deref()) {
        output.error(tr_name("Notepad"), &Plain(reason));
    }
    Outcome::Continue
}
