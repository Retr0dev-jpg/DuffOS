//! The file of a key that packages, updates and catalogues are signed with: the
//! secret half of it, for the computer of whoever makes them. DuffOS itself never
//! has such a file.
//!
//! ```text
//! DuffOS signing key 1
//! public = ed25519 <64 digits>
//! passphrase = argon2id m=65536 t=3 <the salt, 64 digits>
//! secret = xchacha20poly1305 <the nonce, 48 digits> <the key and its tag, 96 digits>
//! ```
//!
//! The secret half is wrapped with a key that Argon2id makes of a passphrase. The
//! tag also covers the lines before, so nobody can put another public half
//! beside it. That one is there in the clear: it is what others are to know, and
//! whoever has several files can see which is which.
//!
//! # A key that everybody may have
//!
//! Tests need a key that can be used by everybody who has the repository. Its file
//! has the secret half as it is, and says so in a line in front of the others:
//!
//! ```text
//! This key is public. It signs test packages only.
//! DuffOS signing key 1
//! public = ed25519 <64 digits>
//! secret = <64 digits>
//! ```
//!
//! Without that line a secret half that lies open is not read. So nobody makes such
//! a file of a real key and uses it for years.

use alloc::format;
use alloc::string::String;
use core::fmt;

use duffos_pack::sign::{Key, key_text, read_key};

use crate::password::{self, Block, PasswordError, Strength};
use crate::secret::Secret;
use crate::wrapping::{NONCE_BYTES, TAG_BYTES, unwrap, wrap};

/// The secret half of a key.
pub type SecretKey = Secret<KEY_BYTES>;

/// What a passphrase costs whoever tries one. The file is opened a few times a
/// month, on a computer with memory to spare.
pub const STRENGTH: Strength = Strength { memory_kib: 64 * 1024, rounds: 3 };
/// The random bytes that go into a new file: the salt and the nonce.
pub const RANDOM_BYTES: usize = SALT_BYTES + NONCE_BYTES;

const KEY_BYTES: usize = 32;
const SALT_BYTES: usize = 32;
const FIRST_LINE: &str = "DuffOS signing key 1";
const FOR_EVERYBODY: &str = "This key is public. It signs test packages only.";

/// Why a file gives no key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SigningError {
    /// It does not begin like one.
    NotAKey,
    /// One of its lines is not what it has to be.
    Damaged,
    /// The secret half lies open, and the file does not say that it may.
    NotEncrypted,
    /// This passphrase does not open it, or something in it was changed.
    WrongPassphrase,
    /// The passphrase could not be worked through.
    Password(PasswordError),
}

impl fmt::Display for SigningError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SigningError::NotAKey => "it is not the file of a signing key",
            SigningError::Damaged => "it is the file of a signing key, and it is damaged",
            SigningError::NotEncrypted => "the key in it is not encrypted, and it does not say that everybody may have it",
            SigningError::WrongPassphrase => "the passphrase is wrong, or the file was changed",
            SigningError::Password(error) => return error.fmt(f),
        })
    }
}

impl core::error::Error for SigningError {}

/// What the file of a key says.
pub struct SigningFile {
    public: Key,
    kept: Kept,
}

/// The secret half as the file has it.
enum Kept {
    Wrapped {
        strength: Strength,
        salt: [u8; SALT_BYTES],
        nonce: [u8; NONCE_BYTES],
        key: [u8; KEY_BYTES],
        tag: [u8; TAG_BYTES],
    },
    /// For everybody to read.
    Open([u8; KEY_BYTES]),
}

/// Makes the file of a new key. `random` are random bytes, new ones each time;
/// `memory` has [`Strength::memory_bytes`] at least.
pub fn make(
    secret: &SecretKey,
    public: &Key,
    passphrase: &[u8],
    random: &[u8; RANDOM_BYTES],
    strength: Strength,
    memory: &mut [Block],
) -> Result<String, SigningError> {
    let (mut salt, mut nonce) = ([0; SALT_BYTES], [0; NONCE_BYTES]);
    salt.copy_from_slice(&random[..SALT_BYTES]);
    nonce.copy_from_slice(&random[SALT_BYTES..]);
    let wrapping = password::derive(passphrase, &salt, strength, memory).map_err(SigningError::Password)?;
    let lines = lines_before(public, strength, &salt);
    let mut key = SecretKey::empty();
    key.copy_from_slice(&secret[..]);
    let tag = wrap(&wrapping, nonce, lines.as_bytes(), &mut key[..]).ok_or(SigningError::Damaged)?;
    Ok(format!("{lines}secret = xchacha20poly1305 {} {}{}\n", digits(&nonce), digits(&key[..]), digits(&tag)))
}

/// The lines before that of the secret half, which the tag of it covers.
fn lines_before(public: &Key, strength: Strength, salt: &[u8; SALT_BYTES]) -> String {
    let Strength { memory_kib, rounds } = strength;
    let public = key_text(public);
    format!("{FIRST_LINE}\npublic = {public}\npassphrase = argon2id m={memory_kib} t={rounds} {}\n", digits(salt))
}

impl SigningFile {
    /// Reads a file. It is taken as it is written and no other way.
    pub fn read(text: &str) -> Result<Self, SigningError> {
        let mut lines = text.lines().map(str::trim_end).peekable();
        let is_for_everybody = lines.next_if_eq(&FOR_EVERYBODY).is_some();
        if lines.next() != Some(FIRST_LINE) {
            return Err(SigningError::NotAKey);
        }
        let mut line = |name: &str| lines.next_if(|line| line.starts_with(name)).map(|line| &line[name.len()..]);
        let public = line("public = ").and_then(read_key).ok_or(SigningError::Damaged)?;
        let passphrase = line("passphrase = ");
        let secret = line("secret = ").ok_or(SigningError::Damaged)?;
        if lines.any(|line| !line.is_empty()) {
            return Err(SigningError::Damaged);
        }
        let kept = match passphrase {
            Some(passphrase) if !is_for_everybody => wrapped(passphrase, secret),
            None if is_for_everybody => bytes_of(secret).map(Kept::Open),
            None => return Err(SigningError::NotEncrypted),
            Some(_) => None,
        };
        Ok(Self { public, kept: kept.ok_or(SigningError::Damaged)? })
    }

    /// The public half.
    pub fn public(&self) -> &Key {
        &self.public
    }

    /// The memory that [`open`](Self::open) needs, in bytes; nothing if there is no
    /// passphrase, because the key is one that everybody may have.
    pub fn memory_needed(&self) -> Option<usize> {
        match &self.kept {
            Kept::Wrapped { strength, .. } => Some(strength.memory_bytes()),
            Kept::Open(_) => None,
        }
    }

    /// The secret half. `memory` has [`memory_needed`](Self::memory_needed) at
    /// least.
    pub fn open(&self, passphrase: &[u8], memory: &mut [Block]) -> Result<SecretKey, SigningError> {
        let mut secret = SecretKey::empty();
        match &self.kept {
            Kept::Open(key) => secret.copy_from_slice(key),
            Kept::Wrapped { strength, salt, nonce, key, tag } => {
                let wrapping = password::derive(passphrase, salt, *strength, memory).map_err(SigningError::Password)?;
                secret.copy_from_slice(key);
                let lines = lines_before(&self.public, *strength, salt);
                if !unwrap(&wrapping, *nonce, lines.as_bytes(), &mut secret[..], *tag) {
                    return Err(SigningError::WrongPassphrase);
                }
            }
        }
        Ok(secret)
    }
}

/// Reads the two lines of a secret half that is wrapped.
fn wrapped(passphrase: &str, secret: &str) -> Option<Kept> {
    let mut parts = passphrase.split(' ');
    let is_known = parts.next() == Some("argon2id");
    let mut number = |name: &str| {
        let digits = parts.next()?.strip_prefix(name)?;
        let is_plain = digits.bytes().all(|byte| byte.is_ascii_digit()) && !digits.starts_with('0');
        if is_plain { digits.parse().ok() } else { None }
    };
    let strength = Strength { memory_kib: number("m=")?, rounds: number("t=")? }.check().ok()?;
    let salt = bytes_of(parts.next()?)?;
    let (nonce, rest) = secret.strip_prefix("xchacha20poly1305 ")?.split_once(' ')?;
    let (key, tag) = rest.split_at_checked(2 * KEY_BYTES)?;
    (is_known && parts.next().is_none()).then_some(Kept::Wrapped {
        strength,
        salt,
        nonce: bytes_of(nonce)?,
        key: bytes_of(key)?,
        tag: bytes_of(tag)?,
    })
}

fn digits(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Bytes from their digits, if they are exactly so many.
fn bytes_of<const LENGTH: usize>(digits: &str) -> Option<[u8; LENGTH]> {
    let (pairs, rest) = digits.as_bytes().as_chunks::<2>();
    if pairs.len() != LENGTH || !rest.is_empty() {
        return None;
    }
    let value = |digit: u8| match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    };
    let mut bytes = [0; LENGTH];
    for (byte, [high, low]) in bytes.iter_mut().zip(pairs) {
        *byte = value(*high)? << 4 | value(*low)?;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests;
