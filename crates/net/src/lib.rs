//! What the network of DuffOS is made of that needs no machine.
//!
//! The kernel talks to the adapter and runs the stack; the Command Prompt,
//! Settings and the Task Manager show what it says. This crate is what
//! they have in common and what can be tested on the machine it is built
//! on:
//!
//! * [`addr`]: addresses, masks and the address of an adapter, as numbers
//!   and as text, and whether an address set by hand makes sense,
//! * [`addr6`]: addresses of sixteen bytes, and of either kind,
//! * [`ndisc`]: what neighbours and routers tell each other on a cable with IPv6,
//! * [`slaac`]: how the computer gets addresses of its own by that,
//! * [`scope`]: whether an address is in the own network or on the Internet,
//! * [`firewall`]: which frames of the cable get in and out,
//! * [`segments`]: how long those of a connection over IPv6 are,
//! * [`tries`]: how long each address of a name is waited for,
//! * [`heard`]: from whom a program has had datagrams,
//! * [`network`]: which network the computer is in, and whether that is one at home,
//! * [`status`]: the state of the network as a program sees it,
//! * [`peers`]: an answer to an echo request, a neighbour, a socket,
//! * [`traffic`]: who has gone where, and what the firewall has kept from it,
//! * [`clock`]: what the clock shows, by that of the computer or by the network,
//! * [`time`]: dates and seconds, and the zone that the clock of the
//!   computer stands for,
//! * [`places`]: the places there are to choose from, and what the clock shows there,
//! * [`summer`]: when the clocks are put forward for the summer, and back,
//! * [`sntp`]: asking a server for the time, and answering as one,
//! * [`http`]: an address taken apart, a request written, an answer read,
//! * [`words`]: amounts and spans of time in words.
//!
//! Nothing here sends or receives anything.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod addr;
pub mod addr6;
pub mod clock;
pub mod firewall;
pub mod heard;
pub mod http;
pub mod ndisc;
pub mod network;
pub mod peers;
pub mod places;
pub mod scope;
pub mod segments;
pub mod slaac;
pub mod sntp;
pub mod status;
pub mod summer;
pub mod time;
pub mod traffic;
pub mod tries;
pub mod words;

pub use addr::{Ipv4, Mac};
pub use addr6::{IpAddress, Ipv6};
pub use peers::PING_BYTES;
pub use status::{Counters, Link, Source, State, Status, Unused};
