//! The way to a server.

use core::fmt;

use duffos_lang::{Said, Say, Speaker, Word, say};
use duffos_net::State;

/// What the fetching needs of the machine. Whether the connection is
/// encrypted does not matter here.
pub trait Wire {
    /// Finds the server and connects to a port of it, encrypted if `secure`
    /// says so, within this many milliseconds. `host` is a name, an address,
    /// or one of IPv6 in square brackets. What was connected before is over.
    fn open(&mut self, secure: bool, host: &str, port: u16, ms: u64) -> Result<(), WireError>;

    /// Sends all of the bytes.
    fn send(&mut self, bytes: &[u8]) -> Result<(), WireError>;

    /// Receives bytes into `buffer` and says how many. Zero: the server has
    /// ended the connection in good order. One that breaks, or that is
    /// encrypted and ends without a word, is [`WireError::Failed`]; nothing
    /// within this many milliseconds is [`WireError::Quiet`].
    fn receive(&mut self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError>;

    /// Ends the connection, if there is one.
    fn close(&mut self);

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
    /// The computer itself is not on a network.
    Offline(State),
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
            WireError::Offline(state) => Word(state.sentence()).say(to),
            WireError::Failed(words) => words.say(to),
        }
    }
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}
