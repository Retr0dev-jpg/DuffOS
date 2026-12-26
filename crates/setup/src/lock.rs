//! The volume of the system, encrypted.
//!
//! In front of it lies the key area ([`duffos_secrets::keyarea`]), and at the end of the
//! partition a second copy of that. Between them is the volume, encrypted from its first byte to
//! its last ([`duffos_crypt`]). All of it is made from a [`Lock`], which comes from whoever has
//! asked for the password: no password is known here, and no key is made here either.
//!
//! Everything else of an installation is as without it. The files of the EFI partition can be
//! read by everybody, for the firmware has to; among them is what the start has to know before
//! the volume is open ([`duffos_boot::settings`]).

use alloc::boxed::Box;
use core::ops::Range;

use duffos_crypt::Encrypted;
use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE};
use duffos_secrets::keyarea::{AREA_BYTES, COPIES, DATA_START, KeyArea, KeyAreaError, VolumeKey};

use crate::device::MIB;

/// Room in front of the encrypted volume, in sectors: a whole mebibyte, like everything else.
pub(crate) const FRONT: u64 = MIB;
const _: () = assert!(FRONT * SECTOR_SIZE as u64 == DATA_START);
/// What the second copy takes at the end, in bytes.
pub(crate) const END_BYTES: u64 = AREA_BYTES as u64;

/// What a new volume is encrypted with. The key is wiped when this goes.
pub struct Lock {
    key: VolumeKey,
    area: Box<[u8]>,
    /// Where the copies of that go in the partition, in bytes.
    places: [u64; COPIES],
    /// Where the volume is in it, in bytes.
    data: Range<u64>,
}

impl Lock {
    /// `area` is one copy of the key area, which has to be whole, and made for a partition of
    /// `partition` bytes.
    pub fn new(key: VolumeKey, partition: u64, area: &[u8]) -> Result<Self, KeyAreaError> {
        let read = KeyArea::read(partition, area, area)?;
        Ok(Self { key, area: area.into(), places: read.places(), data: read.data() })
    }

    /// Writes the key area, in both places.
    pub(crate) fn write(&self, partition: &mut dyn BlockDevice) -> Result<(), BlockError> {
        self.places.into_iter().try_for_each(|at| partition.write(at / SECTOR_SIZE as u64, &self.area))
    }

    /// The volume in the partition, as a device of its own.
    pub(crate) fn over<D: BlockDevice>(&self, partition: D) -> Result<Encrypted<D>, BlockError> {
        Encrypted::open(partition, &self.key, self.data.clone())
    }
}
