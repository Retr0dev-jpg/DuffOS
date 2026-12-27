//! Bluetooth of the classic kind, as far as keyboards and mice need it.
//!
//! [`Host`] is the end of the computer. It has no hardware, no clock and no
//! thread of its own: whoever drives an adapter hands in what the adapter says and
//! what time it is ([`Host::event`], [`Host::data`], [`Host::tick`]), and takes out
//! what the adapter is to be told ([`Host::next_out`]) and what there is to report
//! ([`Host::next_news`]). What the user wants is an [`Order`].
//!
//! From the bottom to the top:
//!
//! * `hci` has the words an adapter is spoken to with, and `acl` the packets with
//!   data for devices, which are pieces of frames.
//! * `l2cap` has the channels that share one connection.
//! * `sdp` asks a device on one of them what it is, and `hidp` speaks to it on two
//!   others. The reports that come there are those that come over USB, and
//!   `duffos-hid` reads them.
//! * `host` decides: when an adapter is started, whom it looks for and calls, who
//!   is paired and who is let in.
//!
//! A device is used only after it has been paired by the user, has shown on this
//! very connection that it has the key, and the connection is encrypted. There is
//! no mode without that, not even for a mouse.
//!
//! Everything that comes from the air was sent by somebody, and a stick on USB
//! that calls itself an adapter was made by somebody. Lengths are looked at before
//! anything is read, what nobody asked for is passed over, every wait has an end,
//! and nothing that is kept grows without a limit.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

mod acl;
mod address;
mod bond;
mod bytes;
mod class;
mod hci;
mod hidp;
mod host;
mod l2cap;
mod name;
mod pieces;
#[cfg(any(test, feature = "played"))]
pub mod played;
mod sdp;
#[cfg(test)]
mod tests;

pub use address::Address;
pub use bond::{Bond, KeyKind, LinkKey};
pub use class::{Class, Kind};
pub use hci::{Status, Version, maker_name};
pub use hidp::Protocol;
pub use host::{Adapter, Host, MAX_KNOWN, MAX_NEIGHBOURS, Neighbour, News, Order, Out, Trouble, Why};
pub use sdp::Record;
