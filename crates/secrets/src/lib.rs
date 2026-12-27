//! What is done with secrets: passwords, the key of an encrypted disk, and the
//! recovery key that opens the disk when the password is forgotten.
//!
//! * [`password`]: the text that is kept of a password, whether a password is
//!   the one it was made from, and the key that is made of a password.
//! * [`keyarea`]: the first part of an encrypted partition. It holds the key
//!   of the disk, wrapped once for each password.
//! * [`recovery`]: the recovery key as a person writes it down and types it.
//! * [`signing`]: the file that the secret half of a key for signing packages is
//!   kept in, on the computer where they are made.
//!
//! The cryptography is that of published crates. Here is only what goes into
//! it and what becomes of the result, so that this can be read, and tested
//! against the examples of the standards, in one place.
//!
//! # Rules
//!
//! * **No random number is made here.** A salt, a nonce and a key are handed
//!   in. The kernel has one source of them (the crate `duffos-random`), which
//!   knows whether it is ready.
//! * **What was secret is wiped** once it has done its work: the memory a
//!   password was worked through, the stack below, and every key. What the
//!   caller has, such as the password that was typed, is wiped by the caller.
//! * **Nothing that was read is trusted.** A damaged text or a damaged key area
//!   gives an error, and cannot ask for more memory or time than
//!   [`password`] allows.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod keyarea;
pub mod password;
pub mod recovery;
mod secret;
pub mod signing;
mod wrapping;

pub use secret::Secret;
pub use zeroize::Zeroizing;

#[cfg(test)]
mod tests;
