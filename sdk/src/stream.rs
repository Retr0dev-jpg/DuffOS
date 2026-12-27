//! Pipes: what is written at one end is read at the other, by another thread or by another
//! program.
//!
//! ```ignore
//! let (reader, writer) = stream::pipe()?;
//! let sort = Command::new("/Home/sort.app").stdin(&reader).capture().start()?;
//! drop(reader);
//! writer.write_all(b"Eve\nAnna\nBruno\n")?;
//! // From here on nobody writes any more, and the other program comes to the end.
//! drop(writer);
//! ```
//!
//! An end is closed when everybody has let go of it who had it: this program, and those that it
//! has started with it. Whoever keeps the end that is written to, and reads at the other, waits for
//! himself. A pipe holds 64 KiB; whoever writes more waits until somebody has read.

use duffos_abi::handle::{self, CURRENT, LIKE_A_TERMINAL};
use duffos_abi::{Error, FOREVER, HandleState, call};

use crate::fs::File;
use crate::sys;

/// Something with a handle, which can be given to a program that is started
/// ([`Command`](crate::process::Command)).
pub trait Stream {
    /// The number that the system knows it by.
    fn handle(&self) -> u32;

    /// Whether more of it was read than anybody has asked for ([`crate::poll::Awaited::is_ahead`]).
    fn is_ahead(&self) -> bool {
        false
    }
}

impl Stream for File {
    fn handle(&self) -> u32 {
        File::handle(self)
    }
}

/// Reads from a handle into `buffer`.
pub(crate) fn read(handle: u32, at: u64, buffer: &mut [u8], timeout_ms: u64) -> Result<usize, Error> {
    let (buffer_at, buffer_len) = sys::span_mut(buffer);
    // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer, which the caller
    // lent for it.
    let read = unsafe { sys::ask(call::HANDLE_READ, [handle.into(), buffer_at, buffer_len, at, timeout_ms, 0]) }?;
    Ok(read as usize)
}

/// Writes to a handle. Returns how many of the bytes were taken.
pub(crate) fn write(handle: u32, at: u64, data: &[u8], timeout_ms: u64) -> Result<usize, Error> {
    let (data_at, data_len) = sys::span(data);
    // SAFETY: the kernel only reads the data.
    let written = unsafe { sys::ask(call::HANDLE_WRITE, [handle.into(), data_at, data_len, at, timeout_ms, 0]) }?;
    Ok(written as usize)
}

/// Writes all of `data` where the handle is.
pub(crate) fn write_all(handle: u32, data: &[u8]) -> Result<(), Error> {
    let mut done = 0;
    while done < data.len() {
        done += write(handle, CURRENT, &data[done..], FOREVER)?;
    }
    Ok(())
}

/// What stands behind a handle.
pub(crate) fn state(handle: u32) -> Result<HandleState, Error> {
    let mut state = HandleState::default();
    let (state_at, state_len) = ((&raw mut state) as u64, size_of::<HandleState>() as u64);
    // SAFETY: the kernel writes at most one `HandleState` to the address, which is that of
    // one of this function's.
    unsafe { sys::ask(call::HANDLE_STATE, [handle.into(), state_at, state_len, 0, 0, 0]) }?;
    Ok(state)
}

/// Lets go of a handle that is open, so there is nothing that could go wrong.
pub(crate) fn close(handle: u32) {
    let _ = sys::ask_plain(call::HANDLE_CLOSE, [handle.into(), 0, 0, 0, 0, 0]);
}

/// Makes a pipe. [`Error::TooManyOpen`] if the program has as many handles as it can have.
pub fn pipe() -> Result<(Reader, Writer), Error> {
    pipe_with(0)
}

/// Makes a pipe that behaves like a terminal: whoever reads gets one line at a time, and can
/// tell ([`Reader::is_terminal`]). For a program at whose input somebody sits.
pub fn terminal() -> Result<(Reader, Writer), Error> {
    pipe_with(LIKE_A_TERMINAL)
}

fn pipe_with(flags: u64) -> Result<(Reader, Writer), Error> {
    let mut ends = [0u32; 2];
    // SAFETY: the kernel writes two numbers to the address, which is that of two of this
    // function's.
    unsafe { sys::ask(call::PIPE, [(&raw mut ends) as u64, flags, 0, 0, 0, 0]) }?;
    Ok((Reader { handle: ends[0] }, Writer { handle: ends[1] }))
}

/// The end of a pipe that is read from. All threads of a program can use it at once: each gets a
/// piece of its own.
#[derive(Debug, PartialEq, Eq)]
pub struct Reader {
    handle: u32,
}

impl Reader {
    /// Reads what is there, or a part of it, and waits only as long as that is nothing. Zero is the
    /// end: nobody has the other end any more, and everything was read.
    pub fn read(&self, buffer: &mut [u8]) -> Result<usize, Error> {
        read(self.handle, CURRENT, buffer, FOREVER)
    }

    /// The same, but [`Error::TimedOut`] if nothing came in so many milliseconds.
    pub fn read_timeout(&self, buffer: &mut [u8], timeout_ms: u64) -> Result<usize, Error> {
        read(self.handle, CURRENT, buffer, timeout_ms)
    }

    /// How many bytes there are to be read.
    pub fn waiting(&self) -> Result<usize, Error> {
        state(self.handle).map(|state| state.size as usize)
    }

    /// Whether the pipe behaves like a terminal.
    pub fn is_terminal(&self) -> bool {
        is_terminal(self.handle)
    }
}

pub(crate) fn is_terminal(handle: u32) -> bool {
    state(handle).is_ok_and(|state| state.kind == handle::TERMINAL)
}

impl Stream for Reader {
    fn handle(&self) -> u32 {
        self.handle
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        close(self.handle);
    }
}

/// The end of a pipe that is written to.
#[derive(Debug, PartialEq, Eq)]
pub struct Writer {
    handle: u32,
}

impl Writer {
    /// Writes, and waits for room. Returns how many of the bytes were taken: fewer if something went
    /// wrong on the way, which the next call says. [`Error::BrokenPipe`] if nobody has the other
    /// end any more.
    pub fn write(&self, data: &[u8]) -> Result<usize, Error> {
        write(self.handle, CURRENT, data, FOREVER)
    }

    /// The same, but takes only what there was room for in so many milliseconds. That can be nothing.
    pub fn write_timeout(&self, data: &[u8], timeout_ms: u64) -> Result<usize, Error> {
        write(self.handle, CURRENT, data, timeout_ms)
    }

    /// Writes all of this.
    pub fn write_all(&self, data: &[u8]) -> Result<(), Error> {
        write_all(self.handle, data)
    }

    /// How many bytes nobody has read yet.
    pub fn waiting(&self) -> Result<usize, Error> {
        state(self.handle).map(|state| state.size as usize)
    }
}

impl Stream for Writer {
    fn handle(&self) -> u32 {
        self.handle
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        close(self.handle);
    }
}
