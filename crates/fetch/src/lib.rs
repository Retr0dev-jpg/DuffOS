//! Fetching what an address on the web names.
//!
//! * [`fetch`] asks a server for a thing, follows where it is sent, and hands
//!   the bytes on as they come;
//! * [`to_file`] puts them into a file, which has its name only once it is
//!   whole, and goes on with what an earlier attempt has left;
//! * [`curl`] is the command of that name: its words, and what it says.
//!
//! How an address is taken apart and an answer is read is in
//! [`duffos_net::http`]. Here is what is made of it. Neither knows a system
//! call: a [`Wire`] is the way to a server, a [`Store`] the files, and the
//! tests of this crate have their own. [`PlainWire`] is the wire that does not
//! encrypt, for whoever has a [`Network`].
//!
//! What a server sends may be a mistake or a trap, and the way to it may be
//! somebody else's. So:
//!
//! * the head of an answer has to be there within a time and has a longest
//!   length, a server that falls silent is given up, and a thing is no longer
//!   than its reader allows;
//! * a server can send on to another address only so often (five times, if
//!   nobody says otherwise), only to one that is fetched over HTTP, and never
//!   from an encrypted one to one that is not;
//! * a body that is shorter than was said, or longer than the part that was
//!   asked for, is an error, and not a file;
//! * the second part of a file is only put behind the first one if the server
//!   says that the thing is still the same.
//!
//! There are no proxies and no cookies, and nothing is packed on the way:
//! files do without.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod curl;
mod error;
mod fetch;
mod file;
mod patient;
mod plain;
mod wire;

pub use error::{FetchError, Trouble};
pub use fetch::{About, Done, Sink, Stop, Wanted, fetch};
pub use file::{Begun, Store, begun, to_file};
pub use patient::PatientWire;
pub use plain::{Network, PlainWire};
pub use wire::{Wire, WireError};
