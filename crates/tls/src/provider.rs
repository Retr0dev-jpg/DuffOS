//! The cryptography that `rustls` works with: which ciphers, sums, curves and
//! signatures there are, and how it gets at them.
//!
//! `rustls` knows the protocol and nothing of cryptography; the crates of the
//! project RustCrypto know cryptography and nothing of the protocol. Here is
//! only what lies between the two. It is written here, although there is a
//! crate that does the same (`rustls-rustcrypto`), because that one is a
//! server as well, says of itself that it is not finished, and lets things
//! through that must not get through; the tests of this folder show each:
//!
//! * a record that is too short to hold anything ends the program ([`ciphers`]);
//! * a server may choose its half of the key so that everybody knows the
//!   whole of it ([`groups`]);
//! * a key of 1024 bits is good enough under a certificate ([`signatures`]).

mod ciphers;
mod groups;
mod hashes;
mod signatures;
#[cfg(test)]
mod tests;

use core::fmt;
use core::marker::PhantomData;

use rsa::rand_core::{TryCryptoRng, TryRng};
use rustls::Error;
use rustls::crypto::{CryptoProvider, GetRandomFailed, KeyProvider, SecureRandom};
use rustls::pki_types::PrivateKeyDer;
use rustls::sign::SigningKey;

use alloc::sync::Arc;

pub(crate) use signatures::{LEAST_RSA_BITS, rsa_bits};

/// Where random numbers come from that nobody can guess.
pub trait Random: Send + Sync + 'static {
    /// Fills all of the bytes, or none that counts.
    fn fill(bytes: &mut [u8]) -> Result<(), NoRandom>;
}

/// There are no random numbers to be had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoRandom;

impl fmt::Display for NoRandom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("no random numbers")
    }
}

impl core::error::Error for NoRandom {}

/// What a connection can choose from, the first of each kind being the one it
/// likes best.
///
/// ChaCha20 stands in front of AES: a processor has instructions for AES, but
/// they work on registers that an ordinary program of DuffOS does not have,
/// and without them AES is several times slower.
pub(crate) fn provider<R: Random>() -> CryptoProvider {
    CryptoProvider {
        cipher_suites: ciphers::SUITES.to_vec(),
        kx_groups: groups::all::<R>().to_vec(),
        signature_verification_algorithms: signatures::ALGORITHMS,
        secure_random: &Numbers::<R>(PhantomData),
        key_provider: &NoKeys,
    }
}

/// The random numbers of `R` in the two forms that are asked for.
struct Numbers<R>(PhantomData<R>);

impl<R> fmt::Debug for Numbers<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Numbers")
    }
}

impl<R: Random> SecureRandom for Numbers<R> {
    fn fill(&self, bytes: &mut [u8]) -> Result<(), GetRandomFailed> {
        R::fill(bytes).map_err(|NoRandom| GetRandomFailed)
    }
}

impl<R: Random> TryRng for Numbers<R> {
    type Error = NoRandom;

    fn try_next_u32(&mut self) -> Result<u32, NoRandom> {
        let mut bytes = [0; 4];
        R::fill(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, NoRandom> {
        let mut bytes = [0; 8];
        R::fill(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), NoRandom> {
        R::fill(bytes)
    }
}

impl<R: Random> TryCryptoRng for Numbers<R> {}

/// A program is asked who it is by nobody: it has no certificate of its own,
/// and so no key to read.
#[derive(Debug)]
struct NoKeys;

impl KeyProvider for NoKeys {
    fn load_private_key(&self, _: PrivateKeyDer<'static>) -> Result<Arc<dyn SigningKey>, Error> {
        Err(Error::General("there are no keys here".into()))
    }
}
