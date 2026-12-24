//! `cat`: the contents of files, or of what it is given to read.

use alloc::string::String;
use alloc::vec;

use duffos_fs::FsError;
use duffos_lang::{Word, t};

use super::Command;
use crate::output::Output;
use crate::{Outcome, Shell};

/// Files are read in pieces of this size.
const READ_BYTES: usize = 4096;

pub(super) const CAT: Command = Command {
    name: "cat",
    arguments: t!("<file>..."),
    summary: t!("print the contents of files"),
    more: &[],
    run: cat,
};

fn cat(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let mut buffer = vec![0u8; READ_BYTES];
    if arguments.is_empty() {
        if !output.has_input() {
            output.usage_error(&Word(t!("missing file name")));
            return Outcome::Continue;
        }
        while !output.stopped() {
            match output.read(&mut buffer) {
                0 => break,
                count => output.bytes(&buffer[..count]),
            }
        }
        output.end_of_bytes();
        return Outcome::Continue;
    }
    for argument in arguments {
        let path = match shell.resolve(argument) {
            Ok(path) => path,
            Err(error) => {
                output.error(argument, &error);
                continue;
            }
        };
        // Only what the file holds right now is printed. That keeps
        // "cat file >> file" from chasing the end of a file that grows as
        // fast as it is read.
        let size = match output.env().metadata(&path) {
            Ok(entry) if entry.is_dir => {
                output.error(argument, &FsError::IsAFolder);
                continue;
            }
            Ok(entry) => entry.size,
            Err(error) => {
                output.error(argument, &error);
                continue;
            }
        };
        let mut offset = 0;
        while offset < size {
            if output.stopped() {
                return Outcome::Continue;
            }
            let wanted = (size - offset).min(READ_BYTES as u64) as usize;
            match output.env().read_at(&path, offset, &mut buffer[..wanted]) {
                Ok(0) => break,
                Ok(count) => {
                    output.bytes(&buffer[..count]);
                    offset += count as u64;
                }
                Err(error) => {
                    output.error(argument, &error);
                    break;
                }
            }
        }
        output.end_of_bytes();
    }
    Outcome::Continue
}
