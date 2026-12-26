//! Pipes: what is written through one handle is read through another one, in the same program or
//! in the next. What a pipe holds and what its ends find is in [`duffos_kcore::pipe`]; here is who
//! waits for it, whose memory it is, and when an end is closed.
//!
//! An end is there as long as anybody has it: any program with a handle for it, or a call that is
//! using it. When it goes, whoever waits at the other one is told. So the end of a program is
//! nothing special for its pipes, and one that nobody has any end of is gone.
//!
//! The pipe counts as memory of the program that has made it, until it is gone. That program can
//! have ended by then: the others keep what they were given.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};

use duffos_abi::handle::{PIPE_BYTES, PIPE_TOGETHER};
use duffos_abi::{Error, poll as abi};
use duffos_kcore::pipe::{self, Room, There};

use super::Process;
use super::access::{check, copy_in, copy_out};
use super::poll::{Until, wait};
use crate::mm::memmap::PAGE_SIZE;
use crate::sync::{SpinLock, WaitList};
use crate::room;

/// What a pipe counts for, for the program that has made it.
const PIPE_PAGES: usize = PIPE_BYTES.div_ceil(PAGE_SIZE as usize);
/// What is copied at once between a pipe and the memory of a program. It is on the heap meanwhile.
const PIECE_BYTES: usize = 8 * PIPE_TOGETHER;

/// How many pipes there are, and how many there have been since the start.
static OPEN: AtomicUsize = AtomicUsize::new(0);
static MADE: AtomicUsize = AtomicUsize::new(0);

struct Pipe {
    state: SpinLock<pipe::Pipe<Vec<u8>>>,
    /// Those who wait for something to read.
    readers: WaitList,
    /// Those who wait at the other end: for room, or for somebody to ask for something.
    writers: WaitList,
    /// The pages of the pipes of whoever has made it, this one among them.
    pages: Arc<AtomicUsize>,
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.pages.fetch_sub(PIPE_PAGES, Ordering::Relaxed);
        OPEN.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The end that is read from.
pub(super) struct ReadEnd(Arc<Pipe>);

/// The end that is written to.
pub(super) struct WriteEnd(Arc<Pipe>);

/// Makes a pipe for a program.
pub(super) fn make(process: &Process, is_terminal: bool) -> Result<(ReadEnd, WriteEnd), Error> {
    let bytes = room::zeros(PIPE_BYTES).map_err(|_| Error::NoMemory)?;
    let pages = process.with_memory(|memory| memory.count_pipe(PIPE_PAGES))?;
    OPEN.fetch_add(1, Ordering::Relaxed);
    MADE.fetch_add(1, Ordering::Relaxed);
    let pipe = Arc::new(Pipe {
        state: SpinLock::new("pipe", pipe::Pipe::new(bytes, is_terminal)),
        readers: WaitList::new(),
        writers: WaitList::new(),
        pages,
    });
    Ok((ReadEnd(pipe.clone()), WriteEnd(pipe)))
}

/// How many pipes there are, and how many there have been since the start.
pub fn counts() -> (usize, usize) {
    (OPEN.load(Ordering::Relaxed), MADE.load(Ordering::Relaxed))
}

impl Pipe {
    /// Whether it behaves like a terminal, and how many bytes wait in it.
    fn state(&self) -> (bool, usize) {
        let state = self.state.lock();
        (state.is_by_lines(), state.length())
    }
}

impl ReadEnd {
    pub(super) fn state(&self) -> (bool, usize) {
        self.0.state()
    }

    /// Those who are woken when there may be something to read.
    pub(super) fn waiting(&self) -> &WaitList {
        &self.0.readers
    }

    /// Looks for whoever wants to read. If there is nothing yet, the other end can tell that he does.
    fn look(&self) -> There {
        let found = self.0.state.lock().look();
        if found == (There::Nothing { is_new: true }) {
            self.0.writers.wake_all_soon();
        }
        found
    }

    /// What of [`abi`] is so. That somebody `wants_to_read` the other end can tell.
    pub(super) fn found(&self, wants_to_read: bool) -> u32 {
        let (_, has_writer) = self.0.state.lock().ends();
        let ended = if has_writer { 0 } else { abi::ENDED };
        match wants_to_read.then(|| self.look()) {
            Some(There::Bytes(_) | There::End) => abi::READ | ended,
            Some(There::Nothing { .. }) | None => ended,
        }
    }

    /// Reads into the memory of a program: what is there, or what comes first. Zero is the end.
    pub(super) fn read(&self, process: &Process, address: u64, wanted: usize, timeout_ms: u64) -> Result<u64, Error> {
        check(process, address, wanted, true)?;
        if wanted == 0 {
            return Ok(0);
        }
        let until = Until::after(timeout_ms);
        loop {
            let there = wait(process, until, self.waiting(), || match self.look() {
                There::Bytes(count) => Some(count),
                There::End => Some(0),
                There::Nothing { .. } => None,
            })?;
            if there == 0 {
                return Ok(0);
            }
            let mut piece = room::zeros(there.min(wanted).min(PIECE_BYTES)).map_err(|_| Error::NoMemory)?;
            let taken = self.take(&mut piece);
            // Another thread, or another program, can have been faster.
            if taken != 0 {
                copy_out(process, address, &piece[..taken])?;
                return Ok(taken as u64);
            }
        }
    }

    /// Takes what goes into `buffer`, a little at a time: nobody else gets at the pipe meanwhile, and
    /// no interrupt comes through.
    fn take(&self, buffer: &mut [u8]) -> usize {
        let (mut done, mut has_room) = (0, false);
        for piece in buffer.chunks_mut(PIPE_TOGETHER) {
            let (count, is_awaited, is_by_lines) = {
                let mut state = self.0.state.lock();
                let (count, is_awaited) = state.take(piece);
                (count, is_awaited, state.is_by_lines())
            };
            done += count;
            has_room |= is_awaited;
            if count < piece.len() || is_by_lines && piece.ends_with(b"\n") {
                break;
            }
        }
        if has_room {
            self.0.writers.wake_all_soon();
        }
        done
    }
}

impl Drop for ReadEnd {
    fn drop(&mut self) {
        self.0.state.lock().close_reader();
        self.0.writers.wake_all_soon();
    }
}

impl WriteEnd {
    pub(super) fn state(&self) -> (bool, usize) {
        self.0.state()
    }

    /// Those who are woken when there may be room, or when somebody asks for something.
    pub(super) fn waiting(&self) -> &WaitList {
        &self.0.writers
    }

    /// What of [`abi`] is so. There is room if whoever `wants_to_write` does not wait with as much as
    /// stays together.
    pub(super) fn found(&self, wants_to_write: bool) -> u32 {
        let mut state = self.0.state.lock();
        let asked = if state.is_asked() { abi::ASKED } else { 0 };
        let (has_reader, _) = state.ends();
        let ended = if has_reader { 0 } else { abi::ENDED };
        match wants_to_write.then(|| state.look_for_room(PIPE_TOGETHER)) {
            Some(Room::Enough | Room::Broken) => abi::WRITE | asked | ended,
            Some(Room::TooLittle) | None => asked | ended,
        }
    }

    /// Writes what lies in the memory of a program, and waits for room for it. Returns how much was
    /// written when the time was over, or something came in between.
    pub(super) fn write(&self, process: &Process, address: u64, bytes: usize, timeout_ms: u64) -> Result<u64, Error> {
        check(process, address, bytes, false)?;
        let until = Until::after(timeout_ms);
        let mut piece = room::zeros(bytes.min(PIECE_BYTES)).map_err(|_| Error::NoMemory)?;
        let mut done = 0;
        let mut go_on = || {
            while done < bytes {
                let length = (bytes - done).min(piece.len());
                copy_in(process, address + done as u64, &mut piece[..length])?;
                let written = piece[..length].chunks(PIPE_TOGETHER).try_for_each(|together| {
                    self.put(process, together, until)?;
                    done += together.len();
                    Ok(())
                });
                self.0.readers.wake_all_soon();
                written?;
            }
            Ok(())
        };
        match go_on() {
            Err(error) if done == 0 && error != Error::TimedOut => Err(error),
            _ => Ok(done as u64),
        }
    }

    /// Writes what stays together, as soon as there is room for all of it.
    fn put(&self, process: &Process, together: &[u8], until: Until) -> Result<(), Error> {
        wait(process, until, self.waiting(), || {
            let room = self.0.state.lock().put(together);
            match room {
                Room::Enough => Some(Ok(())),
                Room::Broken => Some(Err(Error::BrokenPipe)),
                Room::TooLittle => {
                    // Whoever makes room has to know what there is to read.
                    self.0.readers.wake_all_soon();
                    None
                }
            }
        })?
    }
}

impl Drop for WriteEnd {
    fn drop(&mut self) {
        self.0.state.lock().close_writer();
        self.0.readers.wake_all_soon();
    }
}
