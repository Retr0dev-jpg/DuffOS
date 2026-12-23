//! What the network of DuffOS is made of that needs no machine.
//!
//! The kernel talks to the adapter and runs the stack; the Command Prompt,
//! Settings and the Task Manager show what it says. This crate is what
//! they have in common and what can be tested on the machine it is built
//! on:
//!
//! * [`addr`]: addresses, masks and the address of an adapter, as numbers
//!   and as text, and whether an address set by hand makes sense,
//! * [`status`]: the state of the network as a program sees it,
//! * [`peers`]: an answer to an echo request, a neighbour, a socket,
//! * [`time`]: dates and seconds, and the zone that the clock of the
//!   computer stands for,
//! * [`places`]: the zones there are to choose from, with places people know,
//! * [`sntp`]: asking a server for the time, and answering as one,
//! * [`http`]: an address taken apart, a request written, an answer read,
//! * [`words`]: amounts and spans of time in words.
//!
//! Nothing here sends or receives anything.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod addr;
pub mod http;
pub mod peers;
pub mod places;
pub mod sntp;
pub mod status;
pub mod time;
pub mod words;

pub use addr::{Ipv4, Mac};
pub use peers::PING_BYTES;
pub use status::{Counters, Link, Source, State, Status};
