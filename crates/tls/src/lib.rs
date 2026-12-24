//! Encrypted connections: TLS 1.3 and 1.2, as a client.
//!
//! * [`SecureWire`] is the way to a server that `duffos-fetch` wants, for
//!   addresses that begin with `https://` as well as for the others;
//! * [`Session`] is one encrypted connection;
//! * [`Trust`] is who is believed about the name of a server;
//! * [`Library`] is the code behind the last two.
//!
//! That code is most of a megabyte, so the programs do not each have it in themselves: it is the library `tls` of
//! the system, which they share, and what they call in it is described by
//! [`duffos_abi::TlsTable`]. With the feature `engine` this crate is what the library is made of
//! ([`table()`]); without it, what a program needs to use the library. The tests go the same way over
//! that border as the programs do.
//!
//! Nothing that has to stay secret is thought up here. The protocol is that of
//! `rustls`, the certificates are looked at by its `rustls-webpki`, and the
//! ciphers, the curves and the signatures are those of the project
//! RustCrypto. They are right in their tests and in ours. **Nobody has been
//! paid to look for mistakes in this cryptography**, as has been done for the
//! library that `rustls` usually works with; that one is C and assembly, and
//! cannot be built for DuffOS.
//!
//! A server has to show who it is, and there is no way around that: no option,
//! no feature, no second function. A certificate is refused if
//!
//! * nobody who is known has signed it, or those in between may not;
//! * it is for another name, or not for a server;
//! * it has run out, or is not good yet;
//! * its key, or one on the way to somebody who is known, is an RSA key of
//!   less than 2048 bits, or the signature is made with SHA-1 or MD5.
//!
//! What is wrong is said in words for whoever has typed the address
//! ([`TlsError`]). It is not looked up whether a certificate was taken back
//! before its time. There are no certificates of clients and nothing is kept
//! from one connection to the next.
//!
//! What is not safe about calling functions by their addresses is in `library.rs`, for whoever calls, and in
//! `table.rs`, for whoever is called.

#![cfg_attr(not(test), no_std)]
#![deny(unsafe_op_in_unsafe_fn)]

extern crate alloc;

#[cfg(feature = "engine")]
mod engine;
mod error;
mod library;
#[cfg(feature = "engine")]
mod provider;
mod session;
#[cfg(feature = "engine")]
mod table;
#[cfg(feature = "engine")]
mod trust;
mod wire;

#[cfg(feature = "engine")]
use once_cell::race::OnceBox as Once;

pub use error::{CertificateError, Seconds, TlsError};
pub use library::{Library, Trust};
#[cfg(feature = "engine")]
pub use provider::{NoRandom, Random};
pub use session::Session;
#[cfg(feature = "engine")]
pub use table::{INTERFACE, table};
#[cfg(feature = "engine")]
pub use trust::LIST_MADE;
pub use wire::{Computer, SecureWire};
