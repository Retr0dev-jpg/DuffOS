//! Bluetooth of the classic kind, as far as a computer needs it to find
//! devices around it.
//!
//! [`Host`] is the end of the computer. It has no hardware, no clock and no
//! thread of its own: whoever drives an adapter hands in what the adapter says and
//! what time it is ([`Host::event`], [`Host::tick`]), and takes out what the
//! adapter is to be told ([`Host::next_out`]) and what there is to report
//! ([`Host::next_news`]). What the user wants is an [`Order`].
//!
//! Everything that comes from the air was sent by somebody, and so was what a
//! stick on USB says that calls itself an adapter. Lengths are looked at before
//! anything is read, what nobody asked for is passed over, every wait has an end,
//! and nothing that is kept grows without a limit.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

mod address;
mod bytes;
mod class;
mod hci;
mod host;
mod name;
mod pieces;
#[cfg(test)]
mod played;
#[cfg(test)]
mod tests;

pub use address::Address;
pub use class::{Class, Kind};
pub use hci::{Status, Version};
pub use host::{Adapter, Host, MAX_NEIGHBOURS, Neighbour, News, Order, Out, Trouble};
