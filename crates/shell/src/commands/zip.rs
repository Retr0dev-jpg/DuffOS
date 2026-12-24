//! `zip` and `unzip`: put things into an archive, and take them out.
//!
//! The work is that of the program Archive, which these start with the words
//! it understands.

use alloc::string::String;
use alloc::vec::Vec;

use super::{Command, ended};
use crate::Shell;
use crate::options::{Options, Told, failed, wrong};
use crate::output::Output;
use crate::run::Request;

pub(super) const ZIP: Command = Command {
    name: "zip",
    arguments: "<archive> <path>...",
    summary: "put files and folders into a ZIP archive
  Folders go into it with everything in them, with -r and without.",
    run: |shell, arguments, output| ended(zip(shell, arguments, output)),
};

pub(super) const UNZIP: Command = Command {
    name: "unzip",
    arguments: "[-l] <archive> [-d <folder>]",
    summary: "take everything out of a ZIP archive (-l: only list it)
  -d <folder>  put it into this folder, and not into the current one",
    run: |shell, arguments, output| ended(unzip(shell, arguments, output)),
};

/// Where the program is.
const ARCHIVE: &str = "/System/Apps/archive.app";

/// Starts the program with these words when the command is over.
fn start(shell: &mut Shell, words: &[&str], output: &mut Output<'_>) -> Result<(), Told> {
    if output.env().metadata(ARCHIVE).is_err() {
        return Err(failed(output, ARCHIVE, "the program that does this is not on this computer"));
    }
    let call: Vec<String> = core::iter::once(ARCHIVE).chain(words.iter().copied()).map(String::from).collect();
    shell.request = Some(Request::Calls {
        _room: shell.memory.hold_words(&call),
        calls: alloc::vec![call],
    });
    Ok(())
}

fn zip(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "r");
    while options.next(output)?.is_some() {}
    match options.words[..] {
        [] => return Err(wrong(output, "missing archive")),
        [_] => return Err(wrong(output, "missing path")),
        _ => {}
    }
    let mut words = alloc::vec!["-c"];
    words.append(&mut options.words);
    start(shell, &words, output)
}

fn unzip(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "ld:");
    let mut only_list = false;
    let mut folder = ".";
    while let Some((letter, value)) = options.next(output)? {
        match letter {
            'l' => only_list = true,
            _ => folder = value,
        }
    }
    match options.words[..] {
        [] => Err(wrong(output, "missing archive")),
        [archive] if only_list => start(shell, &["-l", archive], output),
        [archive] => start(shell, &["-x", archive, folder], output),
        [_, extra, ..] => Err(wrong(output, format_args!("unexpected argument \"{extra}\""))),
    }
}
