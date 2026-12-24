//! `tee`: writes what it is given to files, and hands it on.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_lang::{Word, t};

use super::{Command, More, ended};
use crate::Shell;
use crate::input::PIECE_BYTES;
use crate::io::open_output;
use crate::options::{Options, Told, wrong};
use crate::output::Output;

pub(super) const TEE: Command = Command {
    name: "tee",
    arguments: t!("[-a] [file]..."),
    summary: t!("write what comes out of a \"|\" to files, and hand it on"),
    more: &[
        More::Option("-a", t!("add it to the end of the files")),
    ],
    run: |shell, arguments, output| ended(tee(shell, arguments, output)),
};

fn tee(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "a");
    let mut append = false;
    while options.next(output)?.is_some() {
        append = true;
    }
    if !output.has_input() {
        return Err(wrong(output, &Word(t!("nothing is given to it"))));
    }
    let mut files = Vec::new();
    for name in options.words {
        match open_output(shell, name, append, output.env()) {
            Ok(file) => files.push(file),
            // The others are written all the same.
            Err(error) => output.error(name, &error),
        }
    }
    let mut buffer = alloc::vec![0; PIECE_BYTES];
    while !output.stopped() {
        let read = output.read(&mut buffer);
        if read == 0 {
            break;
        }
        output.bytes(&buffer[..read]);
        for file in &files {
            output.write_to(file, &buffer[..read]);
        }
    }
    for file in &files {
        output.write_to(file, &[]);
    }
    Ok(())
}
