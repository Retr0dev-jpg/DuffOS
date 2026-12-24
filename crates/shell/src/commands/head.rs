//! `head`: the beginning of files.

use alloc::format;
use alloc::string::String;

use duffos_lang::t;

use super::{Command, More, ended};
use crate::Shell;
use crate::input::{self, Input, PIECE_BYTES};
use crate::memory::NO_MEMORY;
use crate::options::{COUNT, Numbers, Options, Told, count_of, failed};
use crate::output::Output;

pub(super) const HEAD: Command = Command {
    name: "head",
    arguments: t!("[-n <count>] [file]..."),
    summary: t!("print the first ten lines of files"),
    more: &[
        More::Option(t!("-n <count>"), t!("so many lines instead of ten; \"-5\" is the same as \"-n 5\"")),
        More::Option(t!("-n -<count>"), t!("all but the last so many")),
        More::Option(t!("-c <count>"), t!("bytes instead of lines; 4k is 4 KiB, 2M is 2 MiB")),
        More::Option("-q, -v", t!("never print the names of the files, or always")),
    ],
    run: |shell, arguments, output| ended(head(shell, arguments, output)),
};

/// How many lines are printed if nobody says.
pub(super) const LINES: u64 = 10;

/// What is counted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Unit {
    Lines,
    Bytes,
}

/// Which files get their name printed in front of them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Titles {
    /// All, if there are several.
    IfSeveral,
    Never,
    Always,
}

impl Titles {
    /// Prints the name of one out of `count` files. Between two of them there
    /// is an empty line, and so `is_first` is only true once.
    pub fn print(self, name: &str, count: usize, is_first: &mut bool, output: &mut Output<'_>) {
        if self == Titles::Never || self == Titles::IfSeveral && count < 2 {
            return;
        }
        let name = if name == input::GIVEN { "standard input" } else { name };
        output.text(&format!("{}==> {name} <==\n", if core::mem::take(is_first) { "" } else { "\n" }));
    }
}

/// Finds the place in a file where its last lines begin, looking from its
/// end. `None` if it cannot be read, which has been told then.
pub(super) fn start_of_last_lines(file: &input::File, count: u64, output: &mut Output<'_>) -> Option<u64> {
    let mut buffer = alloc::vec![0; PIECE_BYTES];
    let mut left = count;
    let mut end = file.size;
    while end > 0 && left > 0 {
        if output.stopped() {
            return None;
        }
        let start = end.saturating_sub(PIECE_BYTES as u64);
        let piece = &mut buffer[..(end - start) as usize];
        match output.env().read_at(&file.path, start, piece) {
            Ok(read) if read == piece.len() => {}
            // It has become shorter in the meantime: there is no end to go
            // back from any more.
            Ok(_) => return Some(start),
            Err(error) => {
                output.error(&file.shown, &error);
                return None;
            }
        }
        // The sign at the very end ends the last line, and begins none.
        let ends = piece.iter().enumerate().rev().filter(|&(at, &byte)| byte == b'\n' && start + at as u64 + 1 < file.size);
        for (at, _) in ends {
            left -= 1;
            if left == 0 {
                return Some(start + at as u64 + 1);
            }
        }
        end = start;
    }
    Some(end)
}

/// The same for what is in memory.
pub(super) fn start_of_last(unit: Unit, count: u64, bytes: &[u8]) -> usize {
    let Ok(count) = usize::try_from(count) else {
        return 0;
    };
    if count == 0 || unit == Unit::Bytes {
        return bytes.len().saturating_sub(count);
    }
    let ends = bytes[..bytes.len().saturating_sub(1)].iter().enumerate().rev().filter(|&(_, &byte)| byte == b'\n');
    ends.map(|(at, _)| at + 1).nth(count - 1).unwrap_or(0)
}

fn head(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::with_numbers(arguments, "n:c:qv", Numbers::Count);
    let mut unit = Unit::Lines;
    let mut count = LINES;
    let mut all_but = false;
    let mut titles = Titles::IfSeveral;
    while let Some((letter, value)) = options.next(output)? {
        match letter {
            'q' => titles = Titles::Never,
            'v' => titles = Titles::Always,
            letter => {
                unit = if letter == 'c' { Unit::Bytes } else { Unit::Lines };
                all_but = letter != COUNT && value.starts_with('-');
                let digits = value.strip_prefix(if all_but { '-' } else { '+' }).unwrap_or(value);
                count = count_of(letter, digits, output)?;
            }
        }
    }
    let names = input::names(&options.words, output)?;
    let mut is_first = true;
    for name in &names {
        let Some(mut input) = Input::open_or_tell(shell, name, output) else {
            continue;
        };
        titles.print(name, names.len(), &mut is_first, output);
        if all_but {
            print_all_but(shell, unit, count, &mut input, output)?;
        } else {
            print_first(unit, count, &mut input, output);
        }
        output.end_of_bytes();
        if output.stopped() {
            break;
        }
    }
    Ok(())
}

/// Whoever reads behind this command goes on right behind what it took.
fn print_first(unit: Unit, count: u64, input: &mut Input, output: &mut Output<'_>) {
    let mut left = count;
    match unit {
        Unit::Lines => {
            while left > 0 && let Some(piece) = input.piece_of_a_line(PIECE_BYTES, output) {
                output.bytes(&piece);
                left -= u64::from(piece.last() == Some(&b'\n'));
            }
        }
        Unit::Bytes => {
            let mut buffer = alloc::vec![0; PIECE_BYTES.min(usize::try_from(count).unwrap_or(PIECE_BYTES))];
            while left > 0 {
                let most = buffer.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                match input.read(&mut buffer[..most], output) {
                    0 => break,
                    read => {
                        output.bytes(&buffer[..read]);
                        left -= read as u64;
                    }
                }
            }
        }
    }
}

fn print_all_but(
    shell: &Shell,
    unit: Unit,
    count: u64,
    input: &mut Input,
    output: &mut Output<'_>,
) -> Result<(), Told> {
    if let Some(file) = &input.file {
        let end = match unit {
            Unit::Bytes => Some(file.size.saturating_sub(count)),
            Unit::Lines => start_of_last_lines(file, count, output),
        };
        if let Some(end) = end {
            input::copy(&mut Input::part(shell, file, 0..end), output);
        }
        return Ok(());
    }
    let bytes = all_of(shell, input, output)?;
    output.bytes(&bytes[..start_of_last(unit, count, &bytes)]);
    Ok(())
}

/// Reads what is left of an input into memory.
fn all_of(shell: &Shell, input: &mut Input, output: &mut Output<'_>) -> Result<alloc::vec::Vec<u8>, Told> {
    let mut room = shell.memory.hold(0);
    let mut bytes = alloc::vec::Vec::new();
    let mut buffer = alloc::vec![0; PIECE_BYTES];
    loop {
        let read = input.read(&mut buffer, output);
        if read == 0 {
            return Ok(bytes);
        }
        if !room.take(read) {
            return Err(failed(output, input::GIVEN, &NO_MEMORY));
        }
        bytes.extend_from_slice(&buffer[..read]);
    }
}
