//! Waiting for several things at a time: whichever happens first ends the wait.
//!
//! ```ignore
//! let mut things = [Wait::to_read(&window), Wait::to_read(&child), Wait::to_read(&reader)];
//! poll::wait(&mut things, FOREVER)?;
//! let [has_event, has_output, has_input] = things.map(|thing| thing.can_read());
//! ```
//!
//! What is so already ends the wait at once: that something can be read is true until somebody has read
//! it. Nobody has to look every now and then, and nothing takes time of the processor meanwhile.

use alloc::vec::Vec;
use core::fmt;

use duffos_abi::poll::{self, ENDED, FAILED};
pub use duffos_abi::FOREVER;
use duffos_abi::{Error, PollRecord, call};

use crate::sys;

/// Something that can be waited for.
pub trait Awaited {
    /// What it is, as one of [`duffos_abi::poll`], and its number.
    fn place(&self) -> (u32, u32);

    /// Whether the program has something of it that nobody has asked for yet, such as the line behind
    /// the one that was read. The system knows nothing of that.
    fn is_ahead(&self) -> bool {
        false
    }
}

/// Everything with a handle can be waited for.
impl<T: crate::stream::Stream> Awaited for T {
    fn place(&self) -> (u32, u32) {
        (poll::HANDLE, self.handle())
    }

    fn is_ahead(&self) -> bool {
        crate::stream::Stream::is_ahead(self)
    }
}

/// All windows of the program together, for one that has several. Events that were put back do not
/// count.
#[derive(Clone, Copy, Debug)]
pub struct Windows;

impl Awaited for Windows {
    fn place(&self) -> (u32, u32) {
        (poll::WINDOW, poll::ANY_WINDOW)
    }
}

/// One thing that is waited for, and what of it. It is there for as long as this is.
#[derive(Clone, Copy)]
pub struct Wait<'a> {
    thing: &'a dyn Awaited,
    wanted: u32,
    happened: u32,
}

impl fmt::Debug for Wait<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.record(), f)
    }
}

impl<'a> Wait<'a> {
    fn new(thing: &'a impl Awaited, wanted: u32) -> Self {
        Self { thing, wanted, happened: 0 }
    }

    fn record(&self) -> PollRecord {
        let (kind, number) = self.thing.place();
        PollRecord { kind, number, wanted: self.wanted, happened: self.happened }
    }

    /// What of it the program could read without asking the system.
    fn is_ahead(&self) -> u32 {
        if self.wanted & poll::READ != 0 && self.thing.is_ahead() { poll::READ } else { 0 }
    }

    /// Until something can be read: a piece of a stream, an event of a window, a connection of a
    /// socket that listens, what a program writes that is captured. The end counts as well.
    pub fn to_read(thing: &'a impl Awaited) -> Self {
        Self::new(thing, poll::READ)
    }

    /// Until something can be written without waiting for room.
    pub fn to_write(thing: &'a impl Awaited) -> Self {
        Self::new(thing, poll::WRITE)
    }

    /// Until one of the two can be done.
    pub fn to_read_or_write(thing: &'a impl Awaited) -> Self {
        Self::new(thing, poll::READ | poll::WRITE)
    }

    /// Until it is over: a program has ended, nobody has the other end of a pipe any more, or a connection
    /// is broken. All the other waits end with that too. That the other side of a connection has said all it
    /// had to say is for [`Self::to_read`].
    pub fn for_the_end(thing: &'a impl Awaited) -> Self {
        Self::new(thing, 0)
    }

    /// Until somebody wants to read at the other end of this pipe, and finds nothing. Only the end that is
    /// written to can be asked: anything else has failed.
    pub fn to_be_asked(writer: &'a impl Awaited) -> Self {
        Self::new(writer, poll::ASKED)
    }

    fn has(&self, what: u32) -> bool {
        self.happened & what != 0
    }

    /// Whether reading would not wait.
    pub fn can_read(&self) -> bool {
        self.has(poll::READ)
    }

    /// Whether writing would not wait.
    pub fn can_write(&self) -> bool {
        self.has(poll::WRITE)
    }

    /// Whether somebody wants to read what nobody has written yet.
    pub fn is_asked(&self) -> bool {
        self.has(poll::ASKED)
    }

    /// Whether anything of it has happened.
    pub fn has_happened(&self) -> bool {
        self.happened != 0
    }

    /// Whether it is over. There can still be something to read.
    pub fn has_ended(&self) -> bool {
        self.has(ENDED)
    }

    /// Whether something is wrong with it. Whoever tries what he has waited for finds out what.
    pub fn has_failed(&self) -> bool {
        self.has(FAILED)
    }
}

/// Waits until one of these things has happened, for so many milliseconds at most
/// ([`FOREVER`](duffos_abi::FOREVER): without a limit), and marks all that have. Returns how many
/// that are, zero if the time is over. Not more than [`duffos_abi::poll::MOST`] at a time.
///
/// [`Error::Interrupted`] if the user wants the program to stop what it is doing, and its window is not
/// among the things: then that is where the program finds what he wants.
pub fn wait(things: &mut [Wait<'_>], timeout_ms: u64) -> Result<usize, Error> {
    let mut records: Vec<PollRecord> = things.iter().map(Wait::record).collect();
    let is_ahead = things.iter().any(|thing| thing.is_ahead() != 0);
    let (address, count) = (records.as_mut_ptr() as u64, records.len() as u64);
    // SAFETY: the kernel writes to so many records at the address, which are this function's.
    unsafe { sys::ask(call::POLL, [address, count, if is_ahead { 0 } else { timeout_ms }, 0, 0, 0]) }?;
    for (thing, record) in things.iter_mut().zip(records) {
        thing.happened = record.happened | thing.is_ahead();
    }
    Ok(things.iter().filter(|thing| thing.has_happened()).count())
}
