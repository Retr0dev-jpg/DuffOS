//! Who may do what on this computer.
//!
//! Everything DuffOS decides about users and programs is decided here, and
//! nothing is done: the kernel asks, and acts on the answer. So all of it can
//! be tried on the build machine, the wrong names and the damaged files
//! included.
//!
//! * [`view`]: `/Home` is the home folder of whoever is signed in,
//! * [`rules`]: which files a program may use, and what else,
//! * [`asks`], [`identity`] and [`records`]: the words a program asks for permissions with, who it is, and where the
//!   answer about it is kept; [`reach`] and [`firewall`]: which servers it may reach. All of it is from the crate
//!   `duffos-permits`, which the Installer and Settings are made of as well,
//! * [`grants`]: files the user has pointed at,
//! * [`users`]: who uses this computer, and the file that says so,
//! * [`homes`]: what happens on the disk when users come and go,
//! * [`delay`]: how long one waits after wrong passwords,
//! * [`panel`]: the panel of the system that asks for passwords and answers,
//! * [`waiting`]: what is to be asked, by whom, and in which order.
//!
//! There is no cryptography here: whether a password is the right one, the
//! crate `duffos-secrets` says.
//!
//! # What is never left open
//!
//! What nobody knows is a no. A path no rule names needs a permission; a volume
//! that does not answer when it is asked for a name makes the call fail; a list
//! of users that cannot be read does not mean that there are none.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod delay;
pub mod grants;
pub mod homes;
pub mod panel;
pub mod rules;
pub mod users;
pub mod view;
pub mod waiting;

pub use duffos_permits::{asks, firewall, identity, reach, records};

#[cfg(test)]
mod testing;
