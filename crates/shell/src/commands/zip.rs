//! `zip` and `unzip`: put things into an archive, and take them out.
//!
//! The work is that of the program Archive, which these start with the words
//! it understands.

use alloc::string::String;

use duffos_lang::{Word, t};

use super::{Command, More, ended, start_program};
use crate::Shell;
use crate::options::{Options, Told, unexpected, wrong};
use crate::output::Output;

pub(super) const ZIP: Command = Command {
    name: "zip",
    arguments: t!("<archive> <path>..."),
    summary: t!("put files and folders into a ZIP archive"),
    more: &[
        More::Text(t!("Folders go into it with everything in them, with -r and without.")),
    ],
    run: |shell, arguments, output| ended(zip(shell, arguments, output)),
};

pub(super) const UNZIP: Command = Command {
    name: "unzip",
    arguments: t!("[-l] <archive> [-d <folder>]"),
    summary: t!("take everything out of a ZIP archive (-l: only list it)"),
    more: &[
        More::Option(t!("-d <folder>"), t!("put it into this folder, and not into the current one")),
    ],
    run: |shell, arguments, output| ended(unzip(shell, arguments, output)),
};

/// Where the program is.
const ARCHIVE: &str = "/System/Apps/archive.app";

fn zip(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "r");
    while options.next(output)?.is_some() {}
    match options.words[..] {
        [] => return Err(wrong(output, &Word(t!("missing archive")))),
        [_] => return Err(wrong(output, &Word(t!("missing path")))),
        _ => {}
    }
    let mut words = alloc::vec!["-c"];
    words.append(&mut options.words);
    start_program(shell, ZIP.name, ARCHIVE, words.into_iter(), output)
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
        [] => Err(wrong(output, &Word(t!("missing archive")))),
        [archive] if only_list => start_program(shell, UNZIP.name, ARCHIVE, ["-l", archive].into_iter(), output),
        [archive] => start_program(shell, UNZIP.name, ARCHIVE, ["-x", archive, folder].into_iter(), output),
        [_, extra, ..] => Err(unexpected(output, extra)),
    }
}
