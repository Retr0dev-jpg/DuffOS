//! Who may do what on this computer.
//!
//! Everything DuffOS decides about users and programs is decided here, and
//! nothing is done: the kernel asks, and acts on the answer. So all of it can
//! be tried on the build machine, the wrong names and the damaged files
//! included.
//!
//! * [`view`]: `/Home` is the home folder of whoever is signed in,
//! * [`rules`]: which files a program may use, and what else,
//! * [`asks`]: the words a program asks for permissions with,
//! * [`grants`]: files the user has pointed at.
//!
//! There is no cryptography here: whether a password is the right one, the
//! crate `duffos-secrets` says.
//!
//! # What is never left open
//!
//! What nobody knows is a no. A path no rule names needs a permission; a volume
//! that does not answer when it is asked for a name makes the call fail.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod asks;
pub mod grants;
pub mod rules;
pub mod view;

#[cfg(test)]
mod testing;
