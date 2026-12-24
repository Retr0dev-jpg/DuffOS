//! `tail`: the end of files.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::head::{LINES, Titles, Unit, start_of_last, start_of_last_lines};
use super::{Command, ended};
use crate::Shell;
use crate::input::{self, Input, PIECE_BYTES};
use crate::memory::NO_MEMORY;
use crate::options::{COUNT, Numbers, Options, Told, count_of, failed};
use crate::output::Output;

pub(super) const TAIL: Command = Command {
    name: "tail",
    arguments: "[-f] [-n <count>] [file]...",
    summary: "print the last ten lines of files
  -n <count>  so many lines instead of ten; \"-5\" is the same as \"-n 5\"
  -n +<count> everything from this line on
  -c <count>  bytes instead of lines; 4k is 4 KiB, 2M is 2 MiB
  -f          go on when something is added to the file, until Ctrl+C
  -q, -v      never print the names of the files, or always",
    run: |shell, arguments, output| ended(tail(shell, arguments, output)),
};

/// How often `-f` looks whether the file has grown, in milliseconds.
const LOOK_MS: u64 = 250;

struct Wanted {
    unit: Unit,
    count: u64,
    /// The count is from the beginning, and the first one is 1.
    from_the_beginning: bool,
}

fn tail(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::with_numbers(arguments, "n:c:fqv", Numbers::Count);
    let mut wanted = Wanted {
        unit: Unit::Lines,
        count: LINES,
        from_the_beginning: false,
    };
    let mut follow = false;
    let mut titles = Titles::IfSeveral;
    while let Some((letter, value)) = options.next(output)? {
        match letter {
            'f' => follow = true,
            'q' => titles = Titles::Never,
            'v' => titles = Titles::Always,
            letter => {
                wanted.unit = if letter == 'c' { Unit::Bytes } else { Unit::Lines };
                wanted.from_the_beginning = letter != COUNT && value.starts_with('+');
                let digits = value.strip_prefix(if wanted.from_the_beginning { '+' } else { '-' }).unwrap_or(value);
                wanted.count = count_of(letter, digits, output)?;
            }
        }
    }
    let names = input::names(&options.words, output)?;
    let mut last = None;
    let mut is_first = true;
    for name in &names {
        let Some(mut input) = Input::open_or_tell(shell, name, output) else {
            continue;
        };
        titles.print(name, names.len(), &mut is_first, output);
        if wanted.from_the_beginning {
            print_from(&wanted, &mut input, output);
        } else if let Some(file) = &input.file {
            let start = match wanted.unit {
                Unit::Bytes => Some(file.size.saturating_sub(wanted.count)),
                Unit::Lines => start_of_last_lines(file, wanted.count, output),
            };
            if let Some(start) = start {
                input::copy(&mut Input::part(shell, file, start..file.size), output);
            }
        } else {
            print_last(shell, &wanted, &mut input, output)?;
        }
        output.end_of_bytes();
        if output.stopped() {
            return Ok(());
        }
        last = input.file;
    }
    match last {
        Some(file) if follow => print_what_comes(shell, file, output),
        _ => Ok(()),
    }
}

/// Everything from a certain line or byte on.
fn print_from(wanted: &Wanted, input: &mut Input, output: &mut Output<'_>) {
    let mut left = wanted.count.saturating_sub(1);
    match wanted.unit {
        Unit::Lines => {
            while left > 0 && let Some(piece) = input.piece_of_a_line(PIECE_BYTES, output) {
                left -= u64::from(piece.last() == Some(&b'\n'));
            }
        }
        Unit::Bytes => {
            let mut buffer = alloc::vec![0; PIECE_BYTES];
            while left > 0 {
                let most = PIECE_BYTES.min(usize::try_from(left).unwrap_or(PIECE_BYTES));
                match input.read(&mut buffer[..most], output) {
                    0 => return,
                    read => left -= read as u64,
                }
            }
        }
    }
    input::copy(input, output);
}

/// The end of something that can only be read once: what may be the end is
/// kept until more has come.
fn print_last(shell: &Shell, wanted: &Wanted, input: &mut Input, output: &mut Output<'_>) -> Result<(), Told> {
    let mut room = shell.memory.hold(0);
    let mut kept: Vec<u8> = Vec::new();
    let mut buffer = alloc::vec![0; PIECE_BYTES];
    // What is no longer needed is looked for whenever twice as much is there
    // as was needed last time, so that every byte is only looked at a few
    // times.
    let mut enough = PIECE_BYTES;
    loop {
        let read = input.read(&mut buffer, output);
        if read == 0 {
            break;
        }
        if kept.len() + read > enough {
            kept.drain(..start_of_last(wanted.unit, wanted.count.saturating_add(1), &kept));
            enough = PIECE_BYTES.max(2 * kept.len());
            room = shell.memory.hold(kept.len());
        }
        if !room.take(read) {
            return Err(failed(output, input::GIVEN, NO_MEMORY));
        }
        kept.extend_from_slice(&buffer[..read]);
    }
    output.bytes(&kept[start_of_last(wanted.unit, wanted.count, &kept)..]);
    Ok(())
}

/// Prints what is added to a file from now on.
fn print_what_comes(shell: &Shell, mut file: input::File, output: &mut Output<'_>) -> Result<(), Told> {
    let mut printed = file.size;
    loop {
        output.flush();
        if output.stopped() {
            return Ok(());
        }
        output.env().wait_ms(LOOK_MS);
        file.size = match output.env().metadata(&file.path) {
            Ok(entry) => entry.size,
            Err(error) => return Err(failed(output, &file.shown, error)),
        };
        if file.size < printed {
            output.remark(&format!("tail: {}: it was written anew\n", file.shown));
            printed = 0;
        }
        if file.size > printed {
            input::copy(&mut Input::part(shell, &file, printed..file.size), output);
            printed = file.size;
        }
    }
}
