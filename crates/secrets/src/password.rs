//! Passwords: what is kept of one, and the key that is made of one.
//!
//! What is kept is a hash made by Argon2id (RFC 9106), in the text form that
//! other programs use as well:
//!
//! ```text
//! $argon2id$v=19$m=19456,t=2,p=1$<salt>$<hash>
//! ```
//!
//! It takes memory and time to make on purpose: whoever gets hold of the text
//! has to spend them for every password that is tried. How much of both stands
//! in the text itself, so that a later version of the system can ask for more
//! and the passwords from before go on being right.

use alloc::format;
use alloc::string::String;
use core::fmt;

use argon2::{Algorithm, Argon2, Params, Version};
use base64ct::{Base64Unpadded, Encoding};
use subtle::ConstantTimeEq;
use zeroize::Zeroize;

use crate::secret::{Secret, leaving_nothing};

/// A piece of the memory a password is worked through: 1 KiB, and valid
/// whatever its bytes are.
pub use argon2::Block;

/// The most memory a text may ask for: 256 MiB. One that asks for more is
/// damaged, and would otherwise take what the computer has.
const MAX_MEMORY_KIB: u32 = 256 * 1024;
/// The most rounds a text may ask for, so that a damaged one does not keep the
/// computer busy for hours.
const MAX_ROUNDS: u32 = 64;
/// The lanes Argon2 can work on at the same time. One after the other they
/// would bring nothing but a password that is easier to try elsewhere.
pub(crate) const LANES: u32 = 1;

const SALT_BYTES: usize = 16;
const HASH_BYTES: usize = 32;
/// Everything in the text up to the numbers: the kind, and version 1.3.
const HEAD: &str = "$argon2id$v=19$";

/// Why there is no answer about a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordError {
    /// The text is not one that is kept of a password: damaged, or of a kind
    /// that is not used here.
    Unreadable,
    /// More memory or more rounds than are ever used here, or too little of
    /// them for Argon2.
    Strength,
    /// The memory that was handed over is smaller than the password needs.
    TooLittleMemory,
}

impl fmt::Display for PasswordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PasswordError::Unreadable => "what was kept of the password cannot be read",
            PasswordError::Strength => "the password asks for an amount of memory or time that is not used",
            PasswordError::TooLittleMemory => "too little memory to check a password",
        })
    }
}

/// How much work a password makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Strength {
    pub memory_kib: u32,
    pub rounds: u32,
}

/// What a password can cost when it is set. Each step is as hard to try out as
/// the others (OWASP, Password Storage Cheat Sheet): less memory, more rounds.
pub const STEPS: [Strength; 4] = [
    Strength { memory_kib: 19 * 1024, rounds: 2 },
    Strength { memory_kib: 12 * 1024, rounds: 3 },
    Strength { memory_kib: 9 * 1024, rounds: 4 },
    Strength { memory_kib: 7 * 1024, rounds: 5 },
];

/// The step for a computer with this much memory: the first that takes no more
/// than an eighth of it.
pub fn strength_for(ram_bytes: u64) -> Strength {
    let fits = |step: &&Strength| step.memory_bytes() as u64 <= ram_bytes / 8;
    *STEPS.iter().find(fits).unwrap_or(&STEPS[STEPS.len() - 1])
}

/// What the password of a disk costs on a computer that has so much memory, in
/// MiB, the largest first. Whoever has the disk tries passwords on computers of
/// his own, and nobody makes him wait there; and the one whose disk it is waits
/// once for each start. So it is more than for signing in, where that is
/// possible: of the larger one RFC 9106 says that it is for where memory is
/// short, and the smaller one is half as much. On a computer with less it is
/// [`strength_for`].
pub const DISK_STEPS: [(u64, Strength); 2] = [
    (2048, Strength { memory_kib: 64 * 1024, rounds: 3 }),
    (1024, Strength { memory_kib: 32 * 1024, rounds: 3 }),
];

/// The step for the password of a disk that is made on a computer with this
/// much memory. The disk can be opened on another one that has the memory for
/// the step free, and needs as much of it for that.
///
/// The firmware and the graphics keep something for themselves, so of 2 GiB the
/// system sees less: an eighth may be missing.
pub fn strength_for_disk(ram_bytes: u64) -> Strength {
    let has = |mib: u64| ram_bytes >= mib * 7 / 8 * 1024 * 1024;
    let step = DISK_STEPS.iter().find(|(mib, _)| has(*mib));
    step.map_or_else(|| strength_for(ram_bytes), |(_, strength)| *strength)
}

impl Strength {
    /// How much work it makes, compared with others: how many KiB are filled.
    pub(crate) fn work(self) -> u64 {
        self.memory_kib as u64 * self.rounds as u64
    }

    /// The memory a password of this strength is worked through, in bytes.
    pub const fn memory_bytes(self) -> usize {
        self.memory_kib as usize * size_of::<Block>()
    }

    /// Whether this is something to be worked with, and not a sign of damage.
    pub(crate) fn check(self) -> Result<Self, PasswordError> {
        let memory = Params::MIN_M_COST..=MAX_MEMORY_KIB;
        let rounds = Params::MIN_T_COST..=MAX_ROUNDS;
        let good = memory.contains(&self.memory_kib) && rounds.contains(&self.rounds);
        if good { Ok(self) } else { Err(PasswordError::Strength) }
    }
}

/// Makes the text that is kept of a password. `salt` is 16 random bytes, new
/// ones each time; `memory` has [`Strength::memory_bytes`] at least.
pub fn make(
    password: &[u8],
    salt: [u8; SALT_BYTES],
    strength: Strength,
    memory: &mut [Block],
) -> Result<String, PasswordError> {
    let hash = work_through(password, &salt, strength, memory)?;
    let Strength { memory_kib, rounds } = strength;
    let mut text = format!("{HEAD}m={memory_kib},t={rounds},p={LANES}");
    for bytes in [&salt[..], &hash[..]] {
        // The hash is the longer of the two, with 43 signs.
        let mut signs = [0; 43];
        text.push('$');
        text.push_str(Base64Unpadded::encode(bytes, &mut signs).map_err(|_| PasswordError::Unreadable)?);
    }
    Ok(text)
}

/// How much memory [`check`] needs for this text, in bytes.
pub fn memory_needed(stored: &str) -> Result<usize, PasswordError> {
    Ok(Stored::read(stored)?.strength.memory_bytes())
}

/// Whether `password` is the one that `stored` was made from. `memory` has
/// [`memory_needed`] at least.
pub fn check(password: &[u8], stored: &str, memory: &mut [Block]) -> Result<bool, PasswordError> {
    let stored = Stored::read(stored)?;
    let hash = work_through(password, &stored.salt, stored.strength, memory)?;
    Ok(hash[..].ct_eq(&stored.hash).into())
}

/// Makes a key of a password, for something that is encrypted with it. It is
/// not the hash that is kept in the text of the same password: the salt is
/// another one, and has another length.
pub fn derive(
    password: &[u8],
    salt: &[u8; 32],
    strength: Strength,
    memory: &mut [Block],
) -> Result<Secret<HASH_BYTES>, PasswordError> {
    work_through(password, salt, strength, memory)
}

/// What the text says.
struct Stored {
    strength: Strength,
    salt: [u8; SALT_BYTES],
    hash: [u8; HASH_BYTES],
}

impl Stored {
    fn read(text: &str) -> Result<Self, PasswordError> {
        let stored = Self::parse(text).ok_or(PasswordError::Unreadable)?;
        stored.strength.check()?;
        Ok(stored)
    }

    /// Takes the text apart. It is read as strictly as it is written: there is
    /// one text for a hash and no second spelling of it.
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.strip_prefix(HEAD)?.split('$');
        let (numbers, salt, hash) = (parts.next()?, parts.next()?, parts.next()?);
        let mut numbers = numbers.split(',');
        let mut number = |name: &str| decimal(numbers.next()?.strip_prefix(name)?);
        let strength = Strength {
            memory_kib: number("m=")?,
            rounds: number("t=")?,
        };
        if number("p=")? != LANES || numbers.next().is_some() || parts.next().is_some() {
            return None;
        }
        Some(Self {
            strength,
            salt: base64(salt)?,
            hash: base64(hash)?,
        })
    }
}

/// A number without a sign or a zero in front.
fn decimal(text: &str) -> Option<u32> {
    let digits = text.bytes().all(|byte| byte.is_ascii_digit()) && !text.starts_with('0');
    if digits { text.parse().ok() } else { None }
}

/// Bytes of exactly this length.
fn base64<const LENGTH: usize>(text: &str) -> Option<[u8; LENGTH]> {
    let mut bytes = [0; LENGTH];
    let length = Base64Unpadded::decode(text, &mut bytes).ok()?.len();
    (length == LENGTH).then_some(bytes)
}

/// Works a password through the memory, and wipes what that leaves behind.
fn work_through(
    password: &[u8],
    salt: &[u8],
    strength: Strength,
    memory: &mut [Block],
) -> Result<Secret<HASH_BYTES>, PasswordError> {
    let blocks = strength.check()?.memory_kib as usize;
    let memory = memory.get_mut(..blocks).ok_or(PasswordError::TooLittleMemory)?;
    let mut hash = Secret::empty();
    let worked = leaving_nothing(|| {
        let params = Params::new(strength.memory_kib, strength.rounds, LANES, Some(HASH_BYTES))?;
        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        argon2.hash_password_into_with_memory(password, salt, &mut hash[..], &mut *memory)
    });
    memory.iter_mut().zeroize();
    // Nothing is left that it could refuse: the numbers and the memory were
    // looked at above, and the salt has a length it takes.
    worked.map_err(|_| PasswordError::Strength)?;
    Ok(hash)
}
