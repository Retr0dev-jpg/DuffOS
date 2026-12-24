//! The way to a server.

use core::fmt;

use duffos_lang::{Said, Say, Speaker, Word, say};

/// What the fetching needs of the machine. Whether the connection is
/// encrypted does not matter here.
pub trait Wire {
    /// Finds the server and connects to a port of it, encrypted if `secure`
    /// says so, within this many milliseconds. `host` is a name, an address,
    /// or one of IPv6 in square brackets. What was connected before is over.
    fn open(&mut self, secure: bool, host: &str, port: u16, ms: u64) -> Result<(), WireError>;

    /// Sends all of the bytes. A wire to a server that takes its time may answer
    /// [`WireError::Quiet`]: it keeps what was not taken yet, and that goes out in
    /// front of what is sent next. With no bytes at all it goes on with that.
    fn send(&mut self, bytes: &[u8]) -> Result<(), WireError>;

    /// Waits until the server has everything that was sent. When
    /// [`send`](Self::send) is over, some of it may still wait on this computer
    /// for room at the other end, and it is lost if there never is any. Whoever
    /// waits for an answer need not ask. [`WireError::Quiet`]: it does not have all
    /// of it within this many milliseconds; the connection stands.
    fn flush(&mut self, ms: u64) -> Result<(), WireError>;

    /// Receives bytes into `buffer` and says how many. Zero: the server has
    /// ended the connection in good order. One that breaks, or that is
    /// encrypted and ends without a word, is [`WireError::Failed`]; nothing
    /// within this many milliseconds is [`WireError::Quiet`].
    fn receive(&mut self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError>;

    /// Ends the connection, if there is one.
    fn close(&mut self);

    /// Ends it in the middle of something: what was being said is of no use any more. On a
    /// network that is the same. Over a cable, where one conversation comes after the other,
    /// the other side has to hear that the next thing it gets does not belong to the last.
    fn give_up(&mut self) {
        self.close();
    }

    /// Ends it although the answer is still to come: nobody waits for that any more, but nothing is
    /// wrong. On a network that is the same. Over a cable the answer may come late, and is not to be
    /// taken for that to the next question.
    fn leave(&mut self) {
        self.close();
    }

    /// Whether a connection ends with the answer to the request it was made for. If not,
    /// nobody asks the other side to hang up.
    fn ends(&self) -> bool {
        true
    }

    /// Milliseconds since some moment in the past.
    fn now_ms(&mut self) -> u64;
}

/// Why the way to a server does not work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireError {
    /// Nothing has come within the time that was given. The connection
    /// stands.
    Quiet,
    /// The user has asked to stop, or the program is being ended.
    Stopped,
    /// This wire cannot encrypt a connection.
    NoSecure,
    /// The computer itself is not on a network, and why.
    Offline(&'static str),
    /// The server cannot be reached, or the connection has broken. In words
    /// that stand behind the name of the server.
    Failed(Said),
}

/// The words stand behind the name of the server, except where the computer
/// itself is not on a network.
impl Say for WireError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            WireError::Quiet => say!(to, "the server does not answer"),
            WireError::Stopped => say!(to, "stopped"),
            WireError::NoSecure => say!(to, "the connection to this address would not be encrypted"),
            WireError::Offline(why) => Word(why).say(to),
            WireError::Failed(words) => words.say(to),
        }
    }
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}
