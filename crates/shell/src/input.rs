//! What a command reads: a file that somebody has named, or what the command
//! was given with a `|` or a `<`.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::ops::Range;

use duffos_fs::FsError;
use duffos_lang::{Word, t};

use crate::Shell;
use crate::commands::LINES_PER_CHECK;
use crate::io::{MAX_KEPT, NOWHERE, Source, open_input};
use crate::memory::{Memory, NO_MEMORY};
use crate::options::{Told, wrong};
use crate::output::Output;

/// The name of what the command was given, among the names of files.
pub(crate) const GIVEN: &str = "-";
/// Pieces of this size are good for what is not read line by line.
pub(crate) const PIECE_BYTES: usize = 32 * 1024;

/// The names of what a command is to read: the files that were named, or
/// what it was given if there are none.
pub(crate) fn names<'a>(words: &[&'a str], output: &mut Output<'_>) -> Result<Vec<&'a str>, Told> {
    let names = if words.is_empty() { alloc::vec![GIVEN] } else { words.to_vec() };
    if !names.contains(&GIVEN) || output.has_input() {
        return Ok(names);
    }
    let problem = if words.is_empty() {
        t!("missing file name")
    } else {
        t!("\"-\" is what a \"|\" or a \"<\" hands over, and nothing does")
    };
    Err(wrong(output, &Word(problem)))
}

/// A file that can be read from any place.
pub(crate) struct File {
    /// Normalized absolute path.
    pub path: String,
    /// The path as it was typed.
    pub shown: String,
    pub size: u64,
}

pub(crate) struct Input {
    source: Rc<RefCell<Source>>,
    /// The file, if one was named. What was given can be one as well, but
    /// others may have read a part of it, and go on where this ends.
    pub file: Option<File>,
    memory: Memory,
    lines: usize,
}

impl Input {
    /// Opens what a command was called with by this name.
    pub fn open(shell: &Shell, name: &str, output: &mut Output<'_>) -> Result<Self, FsError> {
        let given = if name == GIVEN { output.input() } else { None };
        let (source, file) = match given {
            Some(source) => (source, None),
            None => {
                let source = open_input(shell, name, output.env())?;
                let file = match source.left_in_the_file() {
                    Some(size) if name != NOWHERE => Some(File {
                        path: shell.resolve(name)?,
                        shown: name.into(),
                        size,
                    }),
                    _ => None,
                };
                (Rc::new(RefCell::new(source)), file)
            }
        };
        Ok(Self {
            source,
            file,
            memory: shell.memory.clone(),
            lines: 0,
        })
    }

    /// The same, and an error is told. `None` then.
    pub fn open_or_tell(shell: &Shell, name: &str, output: &mut Output<'_>) -> Option<Self> {
        Self::open(shell, name, output).map_err(|error| output.error(name, &error)).ok()
    }

    /// A part of a file that was named.
    pub fn part(shell: &Shell, file: &File, bytes: Range<u64>) -> Self {
        let source = Source::part_of_a_file(file.path.clone(), file.shown.clone(), bytes);
        Self {
            source: Rc::new(RefCell::new(source)),
            file: None,
            memory: shell.memory.clone(),
            lines: 0,
        }
    }

    /// How much there is to be read, if it is a file.
    pub fn size(&self) -> Option<u64> {
        self.source.borrow().left_in_the_file()
    }

    /// Leaves out what is still to come: whoever reads behind this command
    /// is to find nothing.
    pub fn skip(&mut self) {
        self.source.borrow_mut().skip();
    }

    /// Reads the next piece. Zero says that there is no more, that the rest
    /// could not be read, which was told then, or that the command is to stop.
    pub fn read(&mut self, buffer: &mut [u8], output: &mut Output<'_>) -> usize {
        if output.stopped() { 0 } else { output.read_from(&self.source, buffer) }
    }

    /// Reads the next line with its end, which the last one may not have.
    /// Nothing, for the same reasons.
    pub fn line(&mut self, output: &mut Output<'_>) -> Option<Vec<u8>> {
        // A line can be as long as the file.
        let most = self.memory.left().clamp(1, MAX_KEPT);
        let line = self.piece_of_a_line(most, output)?;
        if line.len() == most && line.last() != Some(&b'\n') {
            output.failure(&NO_MEMORY);
            return None;
        }
        Some(line)
    }

    /// The same with only the first `most` bytes of the line. The next piece
    /// goes on behind them.
    pub fn piece_of_a_line(&mut self, most: usize, output: &mut Output<'_>) -> Option<Vec<u8>> {
        if self.lines.is_multiple_of(LINES_PER_CHECK) && output.stopped() {
            return None;
        }
        self.lines += 1;
        let line = output.read_line_from(&self.source, most);
        (!line.is_empty()).then_some(line)
    }
}

/// A line without the sign at its end.
pub(crate) fn without_end(line: &[u8]) -> &[u8] {
    line.strip_suffix(b"\n").unwrap_or(line)
}

/// Hands out a line that has an end, also if it had none.
pub(crate) fn write_line(line: &[u8], output: &mut Output<'_>) {
    output.bytes(line);
    if line.last() != Some(&b'\n') {
        output.bytes(b"\n");
    }
}

/// Hands on all that is left of an input.
pub(crate) fn copy(input: &mut Input, output: &mut Output<'_>) {
    let mut buffer = alloc::vec![0; PIECE_BYTES];
    loop {
        match input.read(&mut buffer, output) {
            0 => break,
            count => output.bytes(&buffer[..count]),
        }
    }
}
