//! The output of a program, and its input. What it writes goes to whoever started it: at the
//! command prompt that is the window, or the file named after `>`. What it reads comes from
//! there as well: at the command prompt it is what somebody types. A program that was given no
//! input is at the end from the start.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_abi::handle::{self, CURRENT, ERRORS, INPUT, OUTPUT};
use duffos_abi::{Error, FOREVER, call};

use crate::stream::{self, Stream};
use crate::sync::Mutex;
use crate::sys;

/// Held while something is written, so that what two threads write does not
/// get mixed where the reader is slow and takes it in pieces.
static WRITING: Mutex<()> = Mutex::new(());

/// Writes bytes to the output. Returns how many were taken: all of them,
/// unless the program is being ended.
pub fn write(bytes: &[u8]) -> Result<usize, Error> {
    let _writing = WRITING.lock();
    let (address, length) = sys::span(bytes);
    // SAFETY: the kernel only reads the bytes.
    unsafe { sys::ask(call::WRITE, [address, length, 0, 0, 0, 0]) }.map(|taken| taken as usize)
}

/// What was read of the input and not asked for yet: what came behind the end of a line.
static BEHIND: Mutex<Vec<u8>> = Mutex::new(Vec::new());
/// How much of the input is read at a time to find the end of a line.
const PIECE_BYTES: usize = 4096;

/// The input of the program.
#[derive(Clone, Copy, Debug)]
pub struct Stdin;

/// The input of the program.
pub const fn stdin() -> Stdin {
    Stdin
}

impl Stdin {
    /// Reads what is there, and waits only as long as that is nothing. Zero is the end. If
    /// somebody types it, that is a line at a time.
    pub fn read(&self, buffer: &mut [u8]) -> Result<usize, Error> {
        self.read_timeout(buffer, FOREVER)
    }

    /// The same, but [`Error::TimedOut`] if nothing came in so many milliseconds.
    pub fn read_timeout(&self, buffer: &mut [u8], timeout_ms: u64) -> Result<usize, Error> {
        let mut behind = BEHIND.lock();
        if behind.is_empty() {
            drop(behind);
            return stream::read(INPUT, CURRENT, buffer, timeout_ms);
        }
        let count = behind.len().min(buffer.len());
        buffer[..count].copy_from_slice(&behind[..count]);
        behind.drain(..count);
        Ok(count)
    }

    /// Reads a line, and returns it without what ends it. `None` is the end. What is no text in it is
    /// replaced by a sign that stands for that.
    ///
    /// If the input comes out of a file or another program, more of it can be read at that, which the
    /// next call finds; a program that is started meanwhile with the same input does not.
    pub fn read_line(&self) -> Result<Option<String>, Error> {
        let mut line = BEHIND.lock();
        let mut looked_at = 0;
        loop {
            if let Some(end) = line[looked_at..].iter().position(|byte| *byte == b'\n') {
                let behind = line.split_off(looked_at + end + 1);
                let text = core::mem::replace(&mut *line, behind);
                return Ok(Some(text_of(&text)));
            }
            looked_at = line.len();
            line.resize(looked_at + PIECE_BYTES, 0);
            let read = stream::read(INPUT, CURRENT, &mut line[looked_at..], FOREVER);
            line.truncate(looked_at + read.unwrap_or(0));
            if read? == 0 {
                // The last line need not be ended.
                let text = core::mem::take(&mut *line);
                return Ok((!text.is_empty()).then(|| text_of(&text)));
            }
        }
    }

    /// Whether somebody may be sitting there who types.
    pub fn is_terminal(&self) -> bool {
        stream::is_terminal(INPUT)
    }
}

/// A line without its end.
fn text_of(line: &[u8]) -> String {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned()
}

impl Stream for Stdin {
    fn handle(&self) -> u32 {
        INPUT
    }

    fn is_ahead(&self) -> bool {
        // A thread that is reading a line has it, and is waiting for more itself.
        BEHIND.try_lock().is_some_and(|behind| !behind.is_empty())
    }
}

/// Where the program writes, or where it says what went wrong: to be given to another program, which
/// writes there as well then.
#[derive(Clone, Copy, Debug)]
pub struct Written {
    handle: u32,
}

/// The output of the program.
pub const fn stdout() -> Written {
    Written { handle: OUTPUT }
}

/// Where the program says what went wrong. Unless whoever started it wants to have the two apart,
/// that is where its output goes.
pub const fn stderr() -> Written {
    Written { handle: ERRORS }
}

impl Written {
    /// Writes all of this.
    pub fn write_all(&self, data: &[u8]) -> Result<(), Error> {
        let _writing = WRITING.lock();
        stream::write_all(self.handle, data)
    }

    /// Writes only what there is room for in so many milliseconds, and returns how much that was. It can
    /// be nothing. [`Error::BrokenPipe`] if nobody reads it any more.
    pub fn write_timeout(&self, data: &[u8], timeout_ms: u64) -> Result<usize, Error> {
        let _writing = WRITING.lock();
        stream::write(self.handle, CURRENT, data, timeout_ms)
    }

    /// Whether that is a pipe, which somebody else reads and can stop to read.
    pub fn is_a_pipe(&self) -> bool {
        stream::state(self.handle).is_ok_and(|state| matches!(state.kind, handle::PIPE | handle::TERMINAL))
    }
}

impl Stream for Written {
    fn handle(&self) -> u32 {
        self.handle
    }
}

/// Writes text to the output. That nobody takes it is no error a program
/// could do anything about, and is not told.
pub fn print(text: &str) {
    let _ = write(text.as_bytes());
}

/// Gathers formatted text and writes it in pieces as large as its buffer,
/// so that a line is one call and not one for each of its parts. A line that
/// fits stays whole when several threads write.
pub struct Output {
    buffer: [u8; Output::BYTES],
    used: usize,
}

impl Output {
    const BYTES: usize = 512;

    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Self {
            buffer: [0; Self::BYTES],
            used: 0,
        }
    }

    /// Writes what was gathered so far.
    pub fn flush(&mut self) {
        if self.used > 0 {
            let _ = write(&self.buffer[..self.used]);
            self.used = 0;
        }
    }
}

impl fmt::Write for Output {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let mut bytes = text.as_bytes();
        while !bytes.is_empty() {
            if self.used == Self::BYTES {
                self.flush();
            }
            let fits = bytes.len().min(Self::BYTES - self.used);
            self.buffer[self.used..self.used + fits].copy_from_slice(&bytes[..fits]);
            self.used += fits;
            bytes = &bytes[fits..];
        }
        Ok(())
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.flush();
    }
}

/// What [`crate::print`] and [`crate::println`] call.
#[doc(hidden)]
pub fn print_formatted(arguments: fmt::Arguments<'_>) {
    match arguments.as_str() {
        Some(text) => print(text),
        None => {
            let mut output = Output::new();
            let _ = fmt::Write::write_fmt(&mut output, arguments);
        }
    }
}

/// A line for the automated tests of the system, which read it on the
/// serial port. Only a test build of the system takes it
/// ([`crate::env::is_test`]); [`crate::test_line!`] is the way to say one.
pub fn test_line(line: &str) {
    let (address, length) = sys::span(line.as_bytes());
    // SAFETY: the kernel only reads the text.
    let _ = unsafe { sys::ask(call::TEST_LINE, [address, length, 0, 0, 0, 0]) };
}
