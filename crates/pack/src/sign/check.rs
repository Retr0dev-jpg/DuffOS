//! Whether a signature is one.

use alloc::vec::Vec;

use ed25519_dalek::{Signature as Ed25519, VerifyingKey};

use super::{Key, Kind, Signature};
use crate::Sum;

/// What is signed: words that say what it is, and the sum. No two kinds begin
/// the same up to the zero byte, so none can be read as another.
pub(super) fn message(kind: Kind, sum: &Sum) -> Vec<u8> {
    let words: &[u8] = match kind {
        Kind::Package => b"DuffOS package\0",
        Kind::System => b"DuffOS system update\0",
        Kind::Catalogue => b"DuffOS catalogue\0",
    };
    [words, sum].concat()
}

/// Whether the holder of the signature's key has signed something of this kind
/// with this sum.
///
/// It is the strict form of the check. A key of small order is refused, for with
/// such a one there are signatures that are right for nearly everything.
pub fn verify(kind: Kind, sum: &Sum, signature: &Signature) -> bool {
    VerifyingKey::from_bytes(&signature.key)
        .is_ok_and(|key| key.verify_strict(&message(kind, sum), &Ed25519::from_bytes(&signature.bytes)).is_ok())
}

/// Whether anything can be signed with a key at all: it is one, and not one that
/// [`verify`] refuses whatever it signs.
pub fn is_key(key: &Key) -> bool {
    VerifyingKey::from_bytes(key).is_ok_and(|key| !key.is_weak())
}
