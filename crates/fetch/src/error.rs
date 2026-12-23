//! Why something was not fetched, in words with the name of the server in
//! them.

use alloc::format;
use alloc::string::{String, ToString};
use core::fmt;

use duffos_lang::{Plain, Said, Say, Speaker, Word, say};
use duffos_net::http::{HttpError, UrlError};
use duffos_net::{State, words};

/// Why something was not fetched, or not to its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The address is none that can be fetched.
    Address { address: String, error: UrlError },
    /// The address wants an encrypted connection, and this wire has none. Only
    /// the Command Prompt has such a wire, where the program `curl.app` is
    /// missing.
    NoSecure { address: String },
    /// The computer is not on a network.
    Offline(State),
    /// The one who asked for it wants no more of it.
    Stopped,
    /// The one who takes the bytes cannot go on, and why: a disk that is
    /// full.
    Taker(Said),
    /// The server, with its port unless it is the usual one, and what is
    /// wrong with it.
    Server { server: String, trouble: Trouble },
}

/// What is wrong with a server, or with the way to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// It cannot be reached, or the connection broke.
    Wire(Said),
    /// The head of its answer was not there within this many milliseconds.
    NoAnswer(u64),
    /// Nothing more came for this many milliseconds.
    Silent(u64),
    /// What it sent cannot be read.
    Http(HttpError),
    /// It answered with this number and these words, and not with the thing.
    Status { status: u16, words: String },
    /// It sent on to another address more often than this.
    Around(u8),
    /// It sent on to an address that cannot be fetched.
    Elsewhere { address: String, error: UrlError },
    /// It sent on from an encrypted address to this one, which is not.
    Unsafe { address: String },
    /// Only an encrypted connection was allowed, and the address has none.
    NotSecure,
    /// It sent another part of the thing than the one that was asked for.
    OtherPart,
    /// The thing is longer than this many bytes, which are allowed.
    TooLong(u64),
}

/// The longest text of a server that is repeated to people.
const SHOWN: usize = 200;

/// A text as people are shown it: cut where it is so long that nobody would
/// read it.
pub(crate) fn short(text: &str) -> String {
    match text.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_string(),
    }
}

/// This many milliseconds in words.
fn span(ms: u64) -> Plain<String> {
    Plain(words::span(u32::try_from(ms.div_ceil(1000)).unwrap_or(u32::MAX)))
}

impl Say for Trouble {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Trouble::Wire(words) => words.say(to),
            Trouble::NoAnswer(ms) => say!(to, "the server has not answered within {time}", time = span(*ms)),
            Trouble::Silent(ms) => say!(to, "the server sent nothing for {time}", time = span(*ms)),
            Trouble::Http(error) => error.say(to),
            Trouble::Status { words, .. } => say!(to, "the server answered {status}", status = Plain(words)),
            Trouble::Around(count) => {
                say!(to, "the server sends on from one address to the next, more than {count} times", count = Plain(count))
            }
            Trouble::Elsewhere { address, error } => {
                say!(to, "the server sends on to {address}: {error}", address = Plain(address), error = error)
            }
            Trouble::Unsafe { address } => {
                say!(to, "the server sends on to {address}, which is not encrypted as this address is", address = Plain(address))
            }
            Trouble::NotSecure => say!(to, "the connection to this address would not be encrypted"),
            Trouble::OtherPart => say!(to, "the server sent another part than the one it was asked for"),
            Trouble::TooLong(limit) => {
                say!(to, "it is longer than the {limit} that are allowed", limit = Plain(words::amount(*limit)))
            }
        }
    }
}

impl Say for FetchError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            FetchError::Address { address, error } => {
                say!(to, "{address}: {error}", address = Plain(address), error = error)
            }
            FetchError::NoSecure { address } => say!(
                to,
                "{address}: an encrypted connection needs the program curl.app, which is not in /System/Apps",
                address = Plain(address)
            ),
            FetchError::Offline(state) => Word(state.sentence()).say(to),
            FetchError::Taker(words) => words.say(to),
            FetchError::Stopped => say!(to, "stopped"),
            FetchError::Server { server, trouble } => {
                say!(to, "{server}: {trouble}", server = Plain(server), trouble = trouble)
            }
        }
    }
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}
