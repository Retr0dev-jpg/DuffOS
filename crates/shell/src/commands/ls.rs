//! `ls`: what is in a folder.

use alloc::format;
use alloc::string::String;
use alloc::vec;

use duffos_lang::{Word, t};

use super::{Command, LINES_PER_CHECK};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const LS: Command = Command {
    name: "ls",
    arguments: t!("[path]"),
    summary: t!("list a folder"),
    more: &[],
    run: ls,
};

fn ls(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let target = match arguments {
        [] => ".",
        [path] => path.as_str(),
        _ => {
            output.usage_error(&Word(t!("too many arguments")));
            return Outcome::Continue;
        }
    };
    let listing = shell.resolve(target).and_then(|path| {
        match output.env().metadata(&path)? {
            // A file is listed by itself.
            entry if !entry.is_dir => Ok(vec![entry]),
            _ => output.env().list(&path),
        }
    });
    let mut entries = match listing {
        Ok(entries) => entries,
        Err(error) => {
            output.error(target, &error);
            return Outcome::Continue;
        }
    };
    duffos_fs::sort_entries(&mut entries);
    for (index, entry) in entries.iter().enumerate() {
        if index % LINES_PER_CHECK == 0 && output.stopped() {
            break;
        }
        let line = if entry.is_dir {
            format!("{:>10}  {}\n", "<DIR>", entry.name)
        } else {
            format!("{:>10}  {}\n", entry.size, entry.name)
        };
        output.text(&line);
    }
    Outcome::Continue
}
