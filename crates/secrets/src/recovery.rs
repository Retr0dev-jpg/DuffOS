//! The recovery key: what opens an encrypted disk when nobody knows the
//! password any more.
//!
//! It is made of 24 random bytes. A person writes it down and types it one
//! day, perhaps in a hurry, so it is written in letters and digits that are
//! hard to mistake for each other (the alphabet of Douglas Crockford, without
//! I, L, O and U), in groups of five:
//!
//! ```text
//! 7H2KQ-0D4XN-...        40 signs in 8 groups
//! ```
//!
//! The last sign and a half are a sum of the others. With it a typing error is
//! told from a key that belongs to another disk at once, without trying the
//! disk.

use alloc::string::String;
use core::fmt;

use zeroize::Zeroizing;

use crate::secret::Secret;

/// The random bytes of a recovery key.
pub const KEY_BYTES: usize = 24;

/// Signs of the text, without the hyphens between the groups.
const SIGNS: usize = 40;
const GROUP: usize = 5;
/// What the text holds: the key and its sum, five bits in each sign.
const BYTES: usize = KEY_BYTES + 1;
/// The sign for each value.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Why a text is not a recovery key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadKey {
    /// A letter or sign that is in no recovery key.
    Sign(char),
    /// Not 40 letters and digits, but this many.
    Length(usize),
    /// The letters and digits do not go together: at least one is wrong.
    Mistyped,
}

impl fmt::Display for BadKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadKey::Sign(sign) => write!(f, "a recovery key has no \"{}\" in it", sign.escape_debug()),
            BadKey::Length(signs) => write!(f, "a recovery key has {SIGNS} letters and digits, not {signs}"),
            BadKey::Mistyped => f.write_str("the recovery key has a typing error in it"),
        }
    }
}

/// CRC-8 (polynomial 0x07, as in SMBus). It notices every single wrong sign and
/// every two neighbours that have changed places.
fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, byte| {
        (0..8).fold(sum ^ byte, |sum: u8, _| if sum & 0x80 != 0 { sum << 1 ^ 0x07 } else { sum << 1 })
    })
}

/// The recovery key as it is written down.
pub fn to_text(key: &[u8; KEY_BYTES]) -> Zeroizing<String> {
    let mut bytes = Secret::<BYTES>::empty();
    bytes[..KEY_BYTES].copy_from_slice(key);
    bytes[KEY_BYTES] = sum(key);
    // Room for all of it from the start: a text that grows leaves copies.
    let mut text = Zeroizing::new(String::with_capacity(SIGNS + SIGNS / GROUP - 1));
    for sign in 0..SIGNS {
        if sign > 0 && sign % GROUP == 0 {
            text.push('-');
        }
        let value = (0..5).fold(0, |value, bit| value << 1 | bit_at(&bytes[..], sign * 5 + bit));
        text.push(ALPHABET[value as usize] as char);
    }
    text
}

/// A bit of these bytes, counted from the first bit of the first one.
fn bit_at(bytes: &[u8], bit: usize) -> u8 {
    bytes[bit / 8] >> (7 - bit % 8) & 1
}

/// Reads a recovery key as a person types it: small letters are as good as
/// capital ones, O and 0 are the same, so are I, L and 1, and blanks and hyphens
/// may be anywhere or missing.
pub fn from_text(text: &str) -> Result<Secret<KEY_BYTES>, BadKey> {
    let mut bytes = Secret::<BYTES>::empty();
    let mut signs = 0;
    for sign in text.chars().filter(|sign| !sign.is_whitespace() && *sign != '-') {
        let plain = match sign.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            other => other,
        };
        let value = ALPHABET.iter().position(|letter| *letter as char == plain).ok_or(BadKey::Sign(sign))?;
        // What is too much is counted and not kept.
        if signs < SIGNS {
            for bit in 0..5 {
                let place = signs * 5 + bit;
                bytes[place / 8] |= (value as u8 >> (4 - bit) & 1) << (7 - place % 8);
            }
        }
        signs += 1;
    }
    if signs != SIGNS {
        return Err(BadKey::Length(signs));
    }
    let mut key = Secret::empty();
    key.copy_from_slice(&bytes[..KEY_BYTES]);
    if sum(&key[..]) != bytes[KEY_BYTES] {
        return Err(BadKey::Mistyped);
    }
    Ok(key)
}
