//! The key area: the first part of an encrypted partition, which holds the key
//! of the disk, wrapped once for each password that opens it.
//!
//! The disk is encrypted with a *volume key* of 64 random bytes. It is made
//! once, never changes, and is never written as it is. Each *slot* of the area
//! holds it wrapped with a key that Argon2id makes of a password or of the
//! recovery key. So another password is another slot, and nothing of the disk
//! has to be encrypted anew.
//!
//! # The format, version 1
//!
//! There are two copies of the area, at the beginning of the partition and
//! 512 KiB further on ([`COPIES`]); the data of the disk begin at 1 MiB
//! ([`DATA_START`]) at the earliest. All numbers are little-endian.
//!
//! ```text
//!    0    8  "DUFFLOCK"
//!    8    4  version: 1
//!   12    4  generation: the copy with the higher one is the newer one
//!   16   16  id of the volume, random
//!   32    4  cipher: 1 is AES-256-XTS
//!   36    4  bytes that are encrypted as one piece: 4096
//!   40    8  where the data begin, in bytes from the start of the partition
//!   48    8  length of the data in bytes
//!   56    2  keyboard layout for typing the password
//!   58    2  language of the panel that asks for it
//!   60    4  zero
//!   64   64  label of the disk, UTF-8, filled up with zeros
//!  128 8*256  slots
//! 2176   32  SHA-256 of everything before it
//! 2208       zeros up to 4096
//! ```
//!
//! and in each slot
//!
//! ```text
//!    0    1  kind: 0 empty, 1 password, 2 recovery key, 3 kept for a TPM
//!    1    1  number of the user whose password it is, or 0
//!    2    2  zero
//!    4    4  memory for Argon2id in KiB
//!    8    4  rounds
//!   12    4  lanes: 1
//!   16   32  salt
//!   48   24  nonce
//!   72   64  the volume key, wrapped by XChaCha20-Poly1305
//!  136   16  its tag
//!  152   64  name shown for the slot, UTF-8, filled up with zeros
//!  216   40  zero
//! ```
//!
//! Kind 3 is for a chip in the computer that knows the key. This version makes
//! and opens no such slot, and leaves one that is there as it is.
//!
//! The tag also covers the id of the volume, the number of the slot (one byte)
//! and the first 16 bytes of the slot. So a slot opens only where it was made,
//! and nobody can make it say that it belongs to another user.
//!
//! The sum finds damage. It protects nothing: whoever can write to the disk can
//! make a new one. What protects the key is the wrapping.
//!
//! # Changing it
//!
//! A change goes to one copy, then the disk is flushed, then it goes to the
//! other. The second copy comes first, unless it is the only good one or the
//! newer one: then the first does. So at every moment one of the two is whole,
//! with the passwords from before the change or with those after it, also when
//! the power goes again while the area is put in order. [`KeyArea::write`] sees
//! to it, because with neither of them the whole disk is lost.
//!
//! If the power goes in between, the two differ, and a password that was taken
//! away still stands in one of them: [`KeyArea::has_to_be_written`] says so.
//!
//! The volume key stays the same all the time. Whoever has a copy of the area
//! from before and knows a password from then can go on opening the disk with
//! them; against that only a new disk helps.

use core::fmt;
use core::ops::Range;

use chacha20poly1305::{AeadInOut, KeyInit, Tag, XChaCha20Poly1305, XNonce};
use duffos_pack::Sha256;

use crate::password::{self, Block, LANES, PasswordError, Strength};
use crate::secret::{Secret, leaving_nothing};

/// Bytes of one copy.
pub const AREA_BYTES: usize = 4096;
/// Where the two copies are, in bytes from the start of the partition.
pub const COPIES: [u64; 2] = [0, 512 * 1024];
/// Where the data of the disk begin at the earliest.
pub const DATA_START: u64 = 1024 * 1024;
/// How many slots there are.
pub const SLOTS: usize = 8;
/// The random bytes that go into a new slot: its salt and its nonce.
pub const SLOT_RANDOM: usize = 32 + 24;
/// The bytes that are encrypted as one piece. The data begin and end with a
/// whole one.
pub const UNIT_BYTES: u32 = 4096;

const MARK: &[u8; 8] = b"DUFFLOCK";
const VERSION: u32 = 1;
const AES_256_XTS: u32 = 1;

// Where things are in the area.
const VERSION_AT: usize = 8;
const GENERATION: usize = 12;
const VOLUME: Range<usize> = 16..32;
const CIPHER: usize = 32;
const UNIT: usize = 36;
const DATA_BEGIN: usize = 40;
const DATA_LENGTH: usize = 48;
const LAYOUT: usize = 56;
const LANGUAGE: usize = 58;
const LABEL: Range<usize> = 64..128;
const FIRST_SLOT: usize = 128;
const SLOT_BYTES: usize = 256;
const SUM: usize = FIRST_SLOT + SLOTS * SLOT_BYTES;
const END: usize = SUM + 32;

// Where things are in a slot.
const KIND: usize = 0;
const USER: usize = 1;
const MEMORY: usize = 4;
const ROUNDS: usize = 8;
const LANES_AT: usize = 12;
/// What the tag covers of the slot, besides the wrapped key.
const COVERED: Range<usize> = 0..16;
const SALT: Range<usize> = 16..48;
const NONCE: Range<usize> = 48..72;
const WRAPPED: Range<usize> = 72..136;
const TAG: Range<usize> = 136..152;
const NAME: Range<usize> = 152..216;

/// The key everything on the disk is encrypted with: 64 random bytes.
pub type VolumeKey = Secret<64>;

/// What opens a slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Password = 1,
    RecoveryKey = 2,
}

impl Kind {
    const ALL: [Self; 2] = [Kind::Password, Kind::RecoveryKey];
}

/// What a slot says about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot<'a> {
    pub kind: Kind,
    /// The number of the user whose password it is, who is signed in with it;
    /// 0 for a slot of nobody.
    pub user: u8,
    /// The name that is shown for it. Of a longer one only the first 64 bytes
    /// are kept.
    pub name: &'a str,
}

/// Why a key area cannot be read, changed or opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAreaError {
    /// Neither of the copies is a key area.
    NoKeyArea,
    /// Both copies are damaged.
    Damaged,
    /// It was made by another version of DuffOS, in a way this one does not know.
    Unknown,
    /// The data would begin inside the key area, or not with a whole piece, or
    /// they end so.
    Range,
    /// All slots are taken.
    Full,
    /// There is nothing in this slot.
    NoSuchSlot,
    /// The slot is the last one that opens the disk.
    LastSlot,
    /// This opens none of the slots of its kind.
    WrongSecret,
    /// The password could not be worked through: its strength, or the memory.
    Password(PasswordError),
}

impl fmt::Display for KeyAreaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            KeyAreaError::NoKeyArea => "no key area",
            KeyAreaError::Damaged => "both copies of the key area are damaged",
            KeyAreaError::Unknown => "the key area was made by another version of DuffOS",
            KeyAreaError::Range => "the data of the disk cannot be there",
            KeyAreaError::Full => "no more passwords can be added",
            KeyAreaError::NoSuchSlot => "there is no such password",
            KeyAreaError::LastSlot => "nothing else opens the disk",
            KeyAreaError::WrongSecret => "wrong password or recovery key",
            KeyAreaError::Password(error) => return error.fmt(f),
        })
    }
}

impl From<PasswordError> for KeyAreaError {
    fn from(error: PasswordError) -> Self {
        KeyAreaError::Password(error)
    }
}

/// The key area of a disk.
#[derive(Debug, Clone)]
pub struct KeyArea {
    /// Everything up to the sum, as it is on the disk. What this version does
    /// not know in it stays as it was.
    bytes: [u8; SUM],
    /// The two copies on the disk are not both good and the same.
    differs: bool,
    /// The copy that is not to be written over before the other one is good:
    /// the one this was read from. A number in [`COPIES`].
    good: usize,
}

impl KeyArea {
    /// The key area of a new disk, without a slot. `volume` is random; `data`
    /// is where the disk begins and ends, in bytes from the start of the
    /// partition.
    ///
    /// Until a slot is added, whoever writes it writes a disk that nobody can
    /// open.
    pub fn new(volume: [u8; 16], data: Range<u64>) -> Result<Self, KeyAreaError> {
        if !is_place_for_data(&data) {
            return Err(KeyAreaError::Range);
        }
        let mut area = Self {
            bytes: [0; SUM],
            differs: true,
            good: 0,
        };
        area.put(0, MARK);
        area.put(VERSION_AT, &VERSION.to_le_bytes());
        area.put(VOLUME.start, &volume);
        area.put(CIPHER, &AES_256_XTS.to_le_bytes());
        area.put(UNIT, &UNIT_BYTES.to_le_bytes());
        area.put(DATA_BEGIN, &data.start.to_le_bytes());
        area.put(DATA_LENGTH, &(data.end - data.start).to_le_bytes());
        Ok(area)
    }

    /// Reads the key area from what is in both of its places
    /// ([`AREA_BYTES`] at each of [`COPIES`]). The newer one counts if both are
    /// good.
    pub fn read(copy_1: &[u8], copy_2: &[u8]) -> Result<Self, KeyAreaError> {
        match (Self::parse(copy_1), Self::parse(copy_2)) {
            (Ok(first), Ok(second)) => {
                let differs = first.bytes != second.bytes;
                // The generation begins anew at zero after its largest value,
                // so what counts is which of the two is a little ahead.
                let ahead = second.number(GENERATION).wrapping_sub(first.number(GENERATION));
                let second_is_newer = (1..=u32::MAX / 2).contains(&ahead);
                let (newer, good) = if second_is_newer { (second, 1) } else { (first, 0) };
                Ok(Self { differs, good, ..newer })
            }
            (Ok(first), Err(_)) => Ok(Self { differs: true, good: 0, ..first }),
            (Err(_), Ok(second)) => Ok(Self { differs: true, good: 1, ..second }),
            // The one that says more about what is wrong.
            (Err(first), Err(second)) => Err(match (first, second) {
                (KeyAreaError::Unknown, _) | (_, KeyAreaError::Unknown) => KeyAreaError::Unknown,
                (KeyAreaError::Damaged, _) | (_, KeyAreaError::Damaged) => KeyAreaError::Damaged,
                _ => KeyAreaError::NoKeyArea,
            }),
        }
    }

    /// Reads one copy.
    fn parse(copy: &[u8]) -> Result<Self, KeyAreaError> {
        if !copy.starts_with(MARK) {
            return Err(KeyAreaError::NoKeyArea);
        }
        let Some((bytes, rest)) = copy.split_first_chunk::<SUM>() else {
            return Err(KeyAreaError::Damaged);
        };
        if !rest.starts_with(&Sha256::of(bytes)) {
            return Err(KeyAreaError::Damaged);
        }
        let area = Self {
            bytes: *bytes,
            differs: false,
            good: 0,
        };
        // Whoever opens the disk uses this cipher on pieces of this size and
        // looks at neither again. If they were others, the disk would read as
        // rubbish, and the first write to it would make it that.
        let known = area.number(VERSION_AT) == VERSION
            && area.number(CIPHER) == AES_256_XTS
            && area.number(UNIT) == UNIT_BYTES;
        if !known {
            return Err(KeyAreaError::Unknown);
        }
        let (begin, length) = (area.long(DATA_BEGIN), area.long(DATA_LENGTH));
        match begin.checked_add(length) {
            Some(end) if is_place_for_data(&(begin..end)) => Ok(area),
            _ => Err(KeyAreaError::Damaged),
        }
    }

    /// Writes the area to the disk, after a change or because it
    /// [has to be written](Self::has_to_be_written).
    ///
    /// `put` is called for each copy with its place, in bytes from the start of
    /// the partition, and has to write it there *and flush the disk* before it
    /// answers. After an error nothing more is written: the other copy may be
    /// the only good one. It can be tried again then. Which of the changes made
    /// it to the disk, only reading the area again can tell.
    pub fn write<E>(&mut self, mut put: impl FnMut(u64, &[u8; AREA_BYTES]) -> Result<(), E>) -> Result<(), E> {
        let generation = self.number(GENERATION).wrapping_add(1);
        self.put(GENERATION, &generation.to_le_bytes());
        let mut copy = [0; AREA_BYTES];
        copy[..SUM].copy_from_slice(&self.bytes);
        copy[SUM..END].copy_from_slice(&Sha256::of(&self.bytes));

        self.differs = true;
        for number in [1 - self.good, self.good] {
            put(COPIES[number], &copy)?;
            self.good = number;
        }
        self.differs = false;
        Ok(())
    }

    /// Whether the copies on the disk are not both good and the same: one is
    /// damaged, or a change was cut short. Writing the area again puts both in
    /// order.
    pub fn has_to_be_written(&self) -> bool {
        self.differs
    }

    /// Where the data of the disk are, in bytes from the start of the
    /// partition.
    pub fn data(&self) -> Range<u64> {
        let begin = self.long(DATA_BEGIN);
        begin..begin + self.long(DATA_LENGTH)
    }

    /// The name of the disk, for the panel that asks for the password.
    pub fn label(&self) -> &str {
        text(&self.bytes[LABEL])
    }

    /// Names the disk. Of a longer name only the first 64 bytes are kept.
    pub fn set_label(&mut self, label: &str) {
        put_text(&mut self.bytes[LABEL], label);
    }

    /// The number of the keyboard layout the password is typed with. The
    /// settings are on the disk, so nobody can read them before it is open.
    pub fn layout(&self) -> u16 {
        u16::from_le_bytes(self.get(LAYOUT))
    }

    pub fn set_layout(&mut self, layout: u16) {
        self.put(LAYOUT, &layout.to_le_bytes());
    }

    /// The number of the language the password is asked for in.
    pub fn language(&self) -> u16 {
        u16::from_le_bytes(self.get(LANGUAGE))
    }

    pub fn set_language(&mut self, language: u16) {
        self.put(LANGUAGE, &language.to_le_bytes());
    }

    /// The slots that this version can open, with their numbers.
    pub fn slots(&self) -> impl Iterator<Item = (usize, Slot<'_>)> {
        (0..SLOTS).filter_map(|number| Some((number, self.about(number)?)))
    }

    /// The memory [`open`](Self::open) needs for a secret of this kind, in
    /// bytes: as much as the slot that asks for most.
    pub fn memory_needed(&self, kind: Kind) -> usize {
        let needs = self.of_kind(kind).filter_map(|number| self.strength(number)).map(Strength::memory_bytes);
        needs.max().unwrap_or(0)
    }

    /// Adds a slot: `secret`, a password or the bytes of a recovery key, opens
    /// the disk from now on. Answers with the number of the slot.
    ///
    /// `key` is what [`open`](Self::open) gave, or the new one of a new disk.
    /// `random` are random bytes, new ones each time; `memory` has
    /// [`Strength::memory_bytes`] at least.
    pub fn add(
        &mut self,
        slot: Slot<'_>,
        secret: &[u8],
        key: &VolumeKey,
        random: &[u8; SLOT_RANDOM],
        strength: Strength,
        memory: &mut [Block],
    ) -> Result<usize, KeyAreaError> {
        let number = (0..SLOTS).find(|number| self.slot(*number)[KIND] == 0).ok_or(KeyAreaError::Full)?;
        let (salt, nonce) = (bytes_at(random, 0), bytes_at(random, SALT.len()));
        let wrapping = password::derive(secret, &salt, strength, memory)?;

        let mut bytes = [0; SLOT_BYTES];
        bytes[KIND] = slot.kind as u8;
        bytes[USER] = slot.user;
        bytes[MEMORY..][..4].copy_from_slice(&strength.memory_kib.to_le_bytes());
        bytes[ROUNDS..][..4].copy_from_slice(&strength.rounds.to_le_bytes());
        bytes[LANES_AT..][..4].copy_from_slice(&LANES.to_le_bytes());
        bytes[SALT].copy_from_slice(&salt);
        bytes[NONCE].copy_from_slice(&nonce);
        put_text(&mut bytes[NAME], slot.name);

        let covered = self.covered(number, &bytes);
        let mut wrapped = VolumeKey::empty();
        wrapped.copy_from_slice(&key[..]);
        let tag = leaving_nothing(|| {
            let cipher = XChaCha20Poly1305::new((&*wrapping).into());
            cipher.encrypt_inout_detached(&XNonce::from(nonce), &covered, wrapped.as_mut_slice().into())
        });
        // It refuses nothing but a text of more than 256 GiB.
        let tag = tag.map_err(|_| KeyAreaError::Damaged)?;
        bytes[WRAPPED].copy_from_slice(&wrapped[..]);
        bytes[TAG].copy_from_slice(&tag);

        self.slot_mut(number).copy_from_slice(&bytes);
        Ok(number)
    }

    /// Looks for a slot of this kind that `secret` opens. Answers with its
    /// number and the key of the disk. `memory` has
    /// [`memory_needed`](Self::memory_needed) at least.
    pub fn open(&self, secret: &[u8], kind: Kind, memory: &mut [Block]) -> Result<(usize, VolumeKey), KeyAreaError> {
        for number in self.of_kind(kind) {
            // Nothing opens a slot that asks for what is not used here.
            let Some(strength) = self.strength(number) else {
                continue;
            };
            let slot = self.slot(number);
            let wrapping = password::derive(secret, &bytes_at(slot, SALT.start), strength, memory)?;
            let nonce = XNonce::from(bytes_at::<24>(slot, NONCE.start));
            let tag = Tag::from(bytes_at::<16>(slot, TAG.start));
            let covered = self.covered(number, slot);
            let mut key = VolumeKey::empty();
            key.copy_from_slice(&slot[WRAPPED]);
            let opened = leaving_nothing(|| {
                let cipher = XChaCha20Poly1305::new((&*wrapping).into());
                cipher.decrypt_inout_detached(&nonce, &covered, key.as_mut_slice().into(), &tag)
            });
            if opened.is_ok() {
                return Ok((number, key));
            }
        }
        Err(KeyAreaError::WrongSecret)
    }

    /// Empties a slot: what opened it opens the disk no longer, once the area
    /// is written. The last slot stays, for without it the disk would be lost.
    pub fn remove(&mut self, number: usize) -> Result<(), KeyAreaError> {
        if number >= SLOTS || self.slot(number)[KIND] == 0 {
            return Err(KeyAreaError::NoSuchSlot);
        }
        if self.slots().all(|(other, _)| other == number) {
            return Err(KeyAreaError::LastSlot);
        }
        self.slot_mut(number).fill(0);
        Ok(())
    }

    /// The numbers of the slots of one kind.
    fn of_kind(&self, kind: Kind) -> impl Iterator<Item = usize> {
        (0..SLOTS).filter(move |number| self.slot(*number)[KIND] == kind as u8)
    }

    /// What a slot says about itself; `None` if it is empty, or of a kind this
    /// version does not know.
    fn about(&self, number: usize) -> Option<Slot<'_>> {
        let slot = self.slot(number);
        Some(Slot {
            kind: Kind::ALL.into_iter().find(|kind| slot[KIND] == *kind as u8)?,
            user: slot[USER],
            name: text(&slot[NAME]),
        })
    }

    /// How much work the secret of a slot makes, if it is an amount that is
    /// used here.
    fn strength(&self, number: usize) -> Option<Strength> {
        let number_at = |at| u32::from_le_bytes(bytes_at(self.slot(number), at));
        let strength = Strength {
            memory_kib: number_at(MEMORY),
            rounds: number_at(ROUNDS),
        };
        if number_at(LANES_AT) == LANES { strength.check().ok() } else { None }
    }

    /// What the tag of a slot covers besides the key.
    fn covered(&self, number: usize, slot: &[u8; SLOT_BYTES]) -> [u8; 33] {
        let mut covered = [0; 33];
        covered[..16].copy_from_slice(&self.bytes[VOLUME]);
        covered[16] = number as u8;
        covered[17..].copy_from_slice(&slot[COVERED]);
        covered
    }

    fn slot(&self, number: usize) -> &[u8; SLOT_BYTES] {
        &self.bytes[FIRST_SLOT..].as_chunks().0[number]
    }

    fn slot_mut(&mut self, number: usize) -> &mut [u8; SLOT_BYTES] {
        &mut self.bytes[FIRST_SLOT..].as_chunks_mut().0[number]
    }

    fn get<const LENGTH: usize>(&self, at: usize) -> [u8; LENGTH] {
        bytes_at(&self.bytes, at)
    }

    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.bytes[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn number(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.get(at))
    }

    fn long(&self, at: usize) -> u64 {
        u64::from_le_bytes(self.get(at))
    }
}

/// Whether the data of a disk can be there: behind the key area, and with
/// nothing but whole pieces.
fn is_place_for_data(data: &Range<u64>) -> bool {
    let whole = |at: u64| at.is_multiple_of(UNIT_BYTES as u64);
    data.start >= DATA_START && data.start < data.end && whole(data.start) && whole(data.end)
}

/// The bytes at a fixed place.
fn bytes_at<const LENGTH: usize>(bytes: &[u8], at: usize) -> [u8; LENGTH] {
    let mut found = [0; LENGTH];
    found.copy_from_slice(&bytes[at..at + LENGTH]);
    found
}

/// The text in a field that is filled up with zeros, up to the first thing in
/// it that is none.
fn text(field: &[u8]) -> &str {
    let field = field.split(|byte| *byte == 0).next().unwrap_or_default();
    field.utf8_chunks().next().map_or("", |chunk| chunk.valid())
}

/// Puts a text into a field, as many whole letters of it as there is room for.
fn put_text(field: &mut [u8], text: &str) {
    let length = text.floor_char_boundary(field.len());
    field.fill(0);
    field[..length].copy_from_slice(&text.as_bytes()[..length]);
}
