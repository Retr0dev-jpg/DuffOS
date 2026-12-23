//! Encrypted connections: TLS 1.3 and 1.2, as a client.
//!
//! * [`SecureWire`] is the way to a server that `duffos-fetch` wants, for
//!   addresses that begin with `https://` as well as for the others;
//! * [`Session`] is one encrypted connection;
//! * [`Trust`] is who is believed about the name of a server.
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

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

mod error;
mod provider;
mod session;
mod trust;
mod wire;

use once_cell::race::OnceBox as Once;

pub use error::{CertificateError, Seconds, TlsError};
pub use provider::{NoRandom, Random};
pub use session::Session;
pub use trust::{LIST_MADE, Trust};
pub use wire::{Computer, SecureWire};
