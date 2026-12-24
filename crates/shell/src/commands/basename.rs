//! `basename` and `dirname`: the last part of a path, and what is in front of
//! it. Only the text counts: nobody looks whether there is such a file.

use alloc::format;
use alloc::string::String;

use duffos_lang::{Word, t};

use super::{Command, More, ended};
use crate::options::{Options, Told, unexpected, wrong};
use crate::output::Output;

pub(super) const BASENAME: Command = Command {
    name: "basename",
    arguments: t!("<path> [ending]"),
    summary: t!("print the last part of a path, without an ending"),
    more: &[
        More::Option(t!("-s <ending>"), t!("take this ending away; every word is a path then")),
        More::Option("-a", t!("every word is a path, and none is an ending")),
    ],
    run: |_, arguments, output| ended(basename(arguments, output)),
};

pub(super) const DIRNAME: Command = Command {
    name: "dirname",
    arguments: t!("<path>..."),
    summary: t!("print what stands in front of the last part of a path"),
    more: &[],
    run: |_, arguments, output| ended(dirname(arguments, output)),
};

/// Takes the path apart: what is in front of its last part, and that part.
/// Separators at the end do not count.
fn apart(path: &str) -> (&str, &str) {
    let path = match path.trim_end_matches('/') {
        // Nothing but separators is the root.
        "" if path.starts_with('/') => return ("/", "/"),
        path => path,
    };
    match path.rfind('/') {
        None => (".", path),
        Some(at) => match path[..at].trim_end_matches('/') {
            "" => ("/", &path[at + 1..]),
            front => (front, &path[at + 1..]),
        },
    }
}

fn basename(arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "s:a");
    let mut ending = None;
    let mut all = false;
    while let Some((letter, value)) = options.next(output)? {
        all = true;
        if letter == 's' {
            ending = Some(value);
        }
    }
    let paths = match options.words[..] {
        [] => return Err(wrong(output, &Word(t!("missing path")))),
        [path, last] if !all => {
            ending = Some(last);
            alloc::vec![path]
        }
        [_, _, extra, ..] if !all => return Err(unexpected(output, extra)),
        _ => options.words,
    };
    for path in paths {
        let (_, name) = apart(path);
        let cut = ending.and_then(|ending| name.strip_suffix(ending)).filter(|cut| !cut.is_empty());
        output.text(&format!("{}\n", cut.unwrap_or(name)));
    }
    Ok(())
}

fn dirname(arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "");
    while options.next(output)?.is_some() {}
    if options.words.is_empty() {
        return Err(wrong(output, &Word(t!("missing path"))));
    }
    for path in options.words {
        output.text(&format!("{}\n", apart(path).0));
    }
    Ok(())
}
