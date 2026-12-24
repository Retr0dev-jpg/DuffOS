//! Signatures: who made a package, an update of the system or a catalogue of
//! programs, for all three in the same block of bytes.
//!
//! ```text
//! bytes  what
//! 8      "DUFFSIGN"
//! 4      the number of signatures, 1 to 4
//! ...    for each: the key that made it (32 bytes), the signature (64 bytes)
//! ```
//!
//! A signature is one of Ed25519 (RFC 8032). What is signed is not the thing
//! itself but a short text: what kind of thing it is ([`Kind`]), a zero byte,
//! and a SHA-256 sum. So a signature that was made for a package never counts
//! for an update of the system. For a package and for an update the sum is the
//! one behind the head, which names the sum of every file; for a catalogue it is
//! that of `catalogue.txt`, and the block is a file of its own.
//!
//! The block lies behind the sum and not under it, so that a second maker can add
//! a signature without touching the first. It follows that anybody can add one:
//! a signature says that the holder of its key has signed, and nothing about the
//! others. Whoever goes by a signature goes by its key (see `keys`), and a block
//! with one wrong signature in it counts as wrong, whatever the others say.
//!
//! Reading a block needs no cryptography, and the kernel, which only undoes
//! installations, has none for it: checking (`check`) is behind the feature
//! `signatures`, and making a signature (`make`), which is for the build machine,
//! behind the feature `sign`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, say, t};

use crate::{PackError, Sha256};

#[cfg(any(test, feature = "signatures"))]
mod check;
#[cfg(any(test, feature = "sign"))]
mod make;

#[cfg(any(test, feature = "signatures"))]
pub use check::{is_key, verify};
#[cfg(any(test, feature = "sign"))]
pub use make::{public_key, sign, sign_package, sign_update};

/// What a block of signatures starts with.
pub const BLOCK_START: &[u8; 8] = b"DUFFSIGN";
/// The most signatures of a block.
pub const MAX_SIGNATURES: usize = 4;
/// The bytes of a block in front of its signatures.
pub(crate) const BLOCK_HEAD_BYTES: usize = BLOCK_START.len() + 4;
/// The bytes of a key.
pub const KEY_BYTES: usize = 32;
/// The bytes of one signature in a block, with its key.
pub(crate) const ENTRY_BYTES: usize = KEY_BYTES + 64;
/// The bytes of the longest block.
pub const MAX_BLOCK_BYTES: usize = BLOCK_HEAD_BYTES + MAX_SIGNATURES * ENTRY_BYTES;

/// The public half of a key: what a signature is checked with.
pub type Key = [u8; KEY_BYTES];

/// What a signature is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The package of a program.
    Package,
    /// An update of the system.
    System,
    /// The list of the programs that can be had.
    Catalogue,
}

/// A signature as it was read. Whether it is a right one is another question
/// ([`verify`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Signature {
    pub key: Key,
    pub bytes: [u8; 64],
}

/// The number of signatures that a block says it has, from the bytes it begins
/// with.
pub(crate) fn count_in(start: &[u8; BLOCK_HEAD_BYTES]) -> Result<usize, &'static str> {
    if !start.starts_with(BLOCK_START) {
        return Err(t!("they do not begin as signatures do"));
    }
    let count = u32::from_le_bytes([start[8], start[9], start[10], start[11]]);
    match usize::try_from(count) {
        Ok(count @ 1..=MAX_SIGNATURES) => Ok(count),
        _ => Err(t!("there are none, or more than there may be")),
    }
}

/// The signatures of a block, from the bytes behind its start. Two of the same
/// key would say the same thing twice, and one of them could be wrong.
pub(crate) fn entries(bytes: &[u8]) -> Result<Vec<Signature>, &'static str> {
    let (entries, _) = bytes.as_chunks::<ENTRY_BYTES>();
    let mut signatures: Vec<Signature> = Vec::with_capacity(entries.len());
    for entry in entries {
        let mut signature = Signature { key: [0; KEY_BYTES], bytes: [0; 64] };
        signature.key.copy_from_slice(&entry[..KEY_BYTES]);
        signature.bytes.copy_from_slice(&entry[KEY_BYTES..]);
        if signatures.iter().any(|other| other.key == signature.key) {
            return Err(t!("the same key has signed twice"));
        }
        signatures.push(signature);
    }
    Ok(signatures)
}

/// Reads a block that is a file of its own, such as `catalogue.sig`: it ends
/// with its last signature.
pub fn read_block(bytes: &[u8]) -> Result<Vec<Signature>, PackError> {
    let (start, rest) = bytes.split_first_chunk().ok_or(PackError::Signatures(t!("they do not begin as signatures do")))?;
    let count = count_in(start).map_err(PackError::Signatures)?;
    if rest.len() != count * ENTRY_BYTES {
        return Err(PackError::Length { said: (BLOCK_HEAD_BYTES + count * ENTRY_BYTES) as u64, is: bytes.len() as u64 });
    }
    entries(rest).map_err(PackError::Signatures)
}

/// The block with these signatures. It writes what it is given and checks
/// nothing, as [`crate::head`] does.
pub fn block(signatures: &[Signature]) -> Vec<u8> {
    let mut block = BLOCK_START.to_vec();
    block.extend_from_slice(&(signatures.len() as u32).to_le_bytes());
    for signature in signatures {
        block.extend_from_slice(&signature.key);
        block.extend_from_slice(&signature.bytes);
    }
    block
}

// --- Keys as people read them ------------------------------------------------------

/// What stands in front of the digits of a key in a text: the kind of
/// signature, should there ever be another one.
const KEY_KIND: &str = "ed25519 ";

/// A key as the registry and the files of keys have it: `ed25519` and its 64
/// digits.
pub fn key_text(key: &Key) -> String {
    let mut text = String::from(KEY_KIND);
    for byte in key {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

/// Reads such a text. There is one way to write a key and no other.
pub fn read_key(text: &str) -> Option<Key> {
    let digits = text.strip_prefix(KEY_KIND)?.as_bytes();
    let (pairs, rest) = digits.as_chunks::<2>();
    if pairs.len() != KEY_BYTES || !rest.is_empty() {
        return None;
    }
    let digit = |sign: u8| match sign {
        b'0'..=b'9' => Some(sign - b'0'),
        b'a'..=b'f' => Some(sign - b'a' + 10),
        _ => None,
    };
    let mut key = [0; KEY_BYTES];
    for (byte, pair) in key.iter_mut().zip(pairs) {
        *byte = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(key)
}

/// A key in short, for people to compare: the first 8 bytes of its SHA-256
/// sum, as in "7f3a 91c2 04de 55b0". Whether two keys are the same is never
/// decided by it: it names a key, and does not stand for it.
pub fn fingerprint(key: &Key) -> String {
    let sum = Sha256::of(key);
    let groups: Vec<String> = sum[..8].chunks(2).map(|pair| format!("{:02x}{:02x}", pair[0], pair[1])).collect();
    groups.join(" ")
}

// --- Who it was -------------------------------------------------------------------

/// Who made something, as far as this computer can tell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Maker {
    /// It is not signed: nothing says who made it.
    Nobody,
    /// The holder of a key this computer has a name for. `added` if a user
    /// gave it that name, and the system did not come with it.
    Known { name: String, key: Key, added: bool },
    /// The holder of a key this computer knows nothing of.
    Unknown { key: Key },
}

impl Maker {
    /// The key that says so.
    pub fn key(&self) -> Option<&Key> {
        match self {
            Maker::Nobody => None,
            Maker::Known { key, .. } | Maker::Unknown { key } => Some(key),
        }
    }
}

/// Reads on after "signed by". A name that a user has given stands with the
/// fingerprint of the key, so that it cannot pass for that of somebody else.
impl Say for Maker {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Maker::Nobody => say!(to, "nobody"),
            Maker::Known { name, added: false, .. } => Plain(name).say(to),
            Maker::Known { name, key, added: true } => Plain(format!("{name} ({})", fingerprint(key))).say(to),
            Maker::Unknown { key } => say!(to, "somebody unknown ({fingerprint})", fingerprint = Plain(fingerprint(key))),
        }
    }
}

impl fmt::Display for Maker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

#[cfg(test)]
mod tests;
