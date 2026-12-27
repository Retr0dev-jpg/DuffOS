//! Waiting for several things at a time.

use crate::Plain;

/// One of the things that [`crate::call::POLL`] waits for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct PollRecord {
    /// What it is: [`poll::HANDLE`] and those behind it.
    pub kind: u32,
    /// The number by which the program knows it.
    pub number: u32,
    /// What is waited for: [`poll::READ`], [`poll::WRITE`] and [`poll::ASKED`].
    pub wanted: u32,
    /// What of that is so, and, whether anybody wanted to know or not, [`poll::ENDED`] and
    /// [`poll::FAILED`]. The kernel writes it; what was there before does not count.
    pub happened: u32,
}

// SAFETY: integers, one behind the other; the test `plain_structures_have_no_gaps` adds them
// up.
unsafe impl Plain for PollRecord {}

/// Numbers that go with [`PollRecord`].
pub mod poll {
    // What it can be.
    /// Something that is open ([`crate::handle`]). A file never keeps anybody waiting.
    pub const HANDLE: u32 = 1;
    /// A socket. One that listens is read from as soon as a machine has connected.
    pub const SOCKET: u32 = 2;
    /// A program that this one has started and not let go of. To read from it is to read what
    /// it writes ([`crate::call::OUTPUT_READ`]).
    pub const PROGRAM: u32 = 3;
    /// A window, which is read from by asking for its events. The main window has the number 0
    /// as well, and [`ANY_WINDOW`] is all of them together.
    pub const WINDOW: u32 = 4;
    /// A stream of sound. It is written to when there is room for a good part of its queue.
    pub const SOUND: u32 = 5;

    /// The number that stands for every window of the program
    /// ([`crate::call::WINDOW_EVENT_ANY`]).
    pub const ANY_WINDOW: u32 = u32::MAX;

    /// To read would not wait: something is there, or it is known that nothing comes any more.
    pub const READ: u32 = 1;
    /// To write would not wait: there is room, or it is known that nobody reads any more. For a
    /// datagram that is room for the longest one.
    pub const WRITE: u32 = 2;
    /// It is over: the program has ended, nobody has the other end of the pipe any more, or the
    /// connection is broken. What was written before can still be there to be read. That the
    /// other side of a connection has nothing more to say is not that, but an end for whoever wants
    /// to [`READ`]: it may still wait for an answer.
    pub const ENDED: u32 = 4;
    /// There is nothing with this number, or it went wrong: whoever uses it finds out why.
    pub const FAILED: u32 = 8;
    /// Of the end of a pipe that is written to: somebody waits at the other end, and nothing is
    /// there for him.
    pub const ASKED: u32 = 16;

    /// How many things can be waited for at a time.
    pub const MOST: usize = 256;
}
