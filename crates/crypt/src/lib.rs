//! The encrypted disk: a block device that lies on another one, encrypts what
//! is written to it and decrypts what is read.
//!
//! It stands between a partition and its file system, so everything of the
//! volume is encrypted: the files, their names, how large they are, the journal
//! ([`Encrypted`]). The cipher is AES-256 in the mode for disks, XTS ([`Xts`]).
//!
//! The key is handed in. Where it comes from, which passwords open it, and
//! which part of the partition holds the data is a matter of the key area
//! (`duffos_secrets::keyarea`).
//!
//! # What it does not do
//!
//! It hides and does not vouch. Whoever can write to the disk can put rubbish
//! or what was there before in the place of something, and nobody notices it
//! here: a disk has no room for a sum beside each sector, and a sum somewhere
//! else would need a second write that a power cut can separate from the first.
//! A file system with sums of its own finds rubbish out for what it has sums
//! of, and not what was there before: the sum of that fits.
//!
//! The same text at the same place is encrypted to the same bytes. So whoever
//! sees the disk twice knows where something was changed in between, and
//! nothing of what it was. And what was never written is not encrypted: on a
//! disk that was new it can be seen which places were ever used, and from that
//! about how many files there have been.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

mod device;
mod xts;

pub use device::{Encrypted, UNITS_AT_ONCE, UNITS_WITHOUT_HEAP};
pub use xts::Xts;

/// Bytes that are encrypted as one piece, a *unit*: every block of 16 bytes in
/// it depends on its place in the unit and on the number of the unit, so that
/// the same text looks different everywhere on the disk.
pub const UNIT: usize = 4096;

/// A cipher for units. The number of a unit is its place on the disk, counted
/// from the first one of the data.
///
/// It encrypts each 16 bytes of a unit by themselves. A part of a unit can be
/// encrypted and decrypted without knowing the rest, as long as it is where it
/// belongs in the unit.
pub trait Units {
    /// Encrypts units that follow one another, the first of them being number
    /// `first`.
    fn encrypt(&self, first: u64, units: &mut [[u8; UNIT]]);

    /// The way back.
    fn decrypt(&self, first: u64, units: &mut [[u8; UNIT]]);
}
