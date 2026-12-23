//! The output of a program: what it writes goes to whoever started it. At
//! the command prompt that is the window, or the file named after `>`.

use core::fmt;

use duffos_abi::{Error, call};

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
