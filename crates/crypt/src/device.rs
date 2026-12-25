//! The device that encrypts.

use alloc::boxed::Box;
use alloc::vec;
use core::ops::Range;

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};
use zeroize::{Zeroizing, zeroize_stack};

use crate::{UNIT, Units, Xts};

/// Sectors in a unit.
const UNIT_SECTORS: u64 = (UNIT / SECTOR_SIZE) as u64;
/// Units that are written in one request, 64 KiB. The drivers of the disks
/// take no more at once either.
pub const UNITS_AT_ONCE: usize = 16;
/// How much of the stack is wiped once the keys for the rounds of AES are made
/// of the key. That takes less than 2 KiB of it, in an optimised build as well
/// as in one for tests.
const STACK_BYTES: usize = 4 * 1024;

/// A disk that lies encrypted on another one, or on a part of it.
///
/// Each request becomes the same request on the other device: only the sectors
/// that were asked for are read and written, in the order in which it is told
/// to, and nothing is held back. So a power cut leaves of an encrypted volume
/// what it would have left of a plain one. (A long write is told to the other
/// device in pieces of 64 KiB, one after the other.)
///
/// All memory it needs is taken when it is opened.
pub struct Encrypted<D> {
    inner: D,
    cipher: Box<dyn Units + Send>,
    /// Where the data begin on the other device, in sectors.
    first: u64,
    sectors: u64,
    /// What is to be written is encrypted here, and the ends of what was read
    /// are decrypted.
    buffer: Zeroizing<Box<[[u8; UNIT]]>>,
}

impl<D: BlockDevice> Encrypted<D> {
    /// Opens the encrypted disk that is on the bytes `data` of `inner`, and
    /// touches nothing beside them. They have to begin and to end with a whole
    /// unit.
    ///
    /// Nothing is read, and nobody can tell here whether the key is the right
    /// one: with a wrong one the disk is full of rubbish.
    pub fn open(inner: D, key: &[u8; 64], data: Range<u64>) -> Result<Self, BlockError> {
        let whole = |at: u64| at.is_multiple_of(UNIT as u64);
        let there = data.end / SECTOR_SIZE as u64 <= inner.sector_count();
        if data.is_empty() || !whole(data.start) || !whole(data.end) || !there {
            return Err(BlockError::OutOfRange);
        }
        // The standard allows no key whose halves are the same. No key of
        // random bytes is like that, but one that nobody has filled in.
        if key[..32] == key[32..] {
            return Err(BlockError::Unsupported);
        }
        let cipher = cipher_for(key);
        zeroize_stack::<STACK_BYTES>();
        Ok(Self {
            inner,
            cipher,
            first: data.start / SECTOR_SIZE as u64,
            sectors: (data.end - data.start) / SECTOR_SIZE as u64,
            buffer: Zeroizing::new(vec![[0; UNIT]; UNITS_AT_ONCE].into_boxed_slice()),
        })
    }
}

/// For whoever has each unit in another place, as the memory of programs is: they are put together
/// where they are encrypted, and not copied once more on the way.
impl<D: BlockDevice> Encrypted<D> {
    /// Writes `count` units from number `first` on in one request, [`UNITS_AT_ONCE`] at the most. `put`
    /// puts each of them into the memory it is given.
    pub fn write_units(
        &mut self,
        first: u64,
        count: usize,
        mut put: impl FnMut(usize, &mut [u8; UNIT]),
    ) -> Result<(), BlockError> {
        let lba = self.check_units(first, count)?;
        let units = &mut self.buffer[..count];
        units.iter_mut().enumerate().for_each(|(index, unit)| put(index, unit));
        self.cipher.encrypt(first, units);
        self.inner.write(lba, units.as_flattened())
    }

    /// Reads as many in the same way. `take` is given each of them once all are there.
    pub fn read_units(
        &mut self,
        first: u64,
        count: usize,
        mut take: impl FnMut(usize, &[u8; UNIT]),
    ) -> Result<(), BlockError> {
        let lba = self.check_units(first, count)?;
        let units = &mut self.buffer[..count];
        self.inner.read(lba, units.as_flattened_mut())?;
        self.cipher.decrypt(first, units);
        units.iter().enumerate().for_each(|(index, unit)| take(index, unit));
        Ok(())
    }

    /// Where the units begin on the other device, if there are that many and they can be asked for
    /// at once.
    fn check_units(&self, first: u64, count: usize) -> Result<u64, BlockError> {
        let lba = first.checked_mul(UNIT_SECTORS).filter(|_| count <= UNITS_AT_ONCE).ok_or(BlockError::OutOfRange)?;
        check_range(self.sectors, lba, count * UNIT)?;
        Ok(self.first + lba)
    }
}

/// A function of its own that stays one: what it leaves on the stack is wiped
/// after it.
#[inline(never)]
fn cipher_for(key: &[u8; 64]) -> Box<dyn Units + Send> {
    Box::new(Xts::new(key))
}

impl<D> Encrypted<D> {
    /// The cipher, for the report of a panic: it writes past this device to a
    /// place that was found before, and has to encrypt what it writes itself.
    /// The cipher takes no memory and waits for nothing.
    pub fn units(&self) -> &dyn Units {
        &*self.cipher
    }

    /// Decrypts a part of a unit that begins `within` bytes after the start of
    /// it. What is beside it in the buffer comes out as something else, and
    /// nobody looks at it.
    fn decrypt_part(&mut self, unit: u64, within: usize, part: &mut [u8]) {
        let place = within..within + part.len();
        self.buffer[0][place.clone()].copy_from_slice(part);
        self.cipher.decrypt(unit, &mut self.buffer[..1]);
        part.copy_from_slice(&self.buffer[0][place]);
    }
}

/// The unit a sector is in, and how many bytes after its start.
fn place_of(lba: u64) -> (u64, usize) {
    (lba / UNIT_SECTORS, (lba % UNIT_SECTORS) as usize * SECTOR_SIZE)
}

impl<D: BlockDevice> BlockDevice for Encrypted<D> {
    fn sector_count(&self) -> u64 {
        self.sectors
    }

    fn native_sector_bytes(&self) -> u32 {
        self.inner.native_sector_bytes()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, buffer.len())?;
        self.inner.read(self.first + lba, buffer)?;
        let (mut unit, within) = place_of(lba);
        // The end of a unit, whole units, and the beginning of one. Each of
        // them can be missing.
        let end = if within == 0 { 0 } else { buffer.len().min(UNIT - within) };
        let (end, rest) = buffer.split_at_mut(end);
        if !end.is_empty() {
            self.decrypt_part(unit, within, end);
            unit += 1;
        }
        let (whole, beginning) = rest.as_chunks_mut::<UNIT>();
        self.cipher.decrypt(unit, whole);
        if !beginning.is_empty() {
            self.decrypt_part(unit + whole.len() as u64, 0, beginning);
        }
        Ok(())
    }

    fn write(&mut self, mut lba: u64, mut data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, data.len())?;
        while !data.is_empty() {
            let (unit, within) = place_of(lba);
            let (part, rest) = data.split_at(data.len().min(UNITS_AT_ONCE * UNIT - within));
            let place = within..within + part.len();
            let units = &mut self.buffer[..place.end.div_ceil(UNIT)];
            units.as_flattened_mut()[place.clone()].copy_from_slice(part);
            self.cipher.encrypt(unit, units);
            self.inner.write(self.first + lba, &units.as_flattened()[place])?;
            lba += (part.len() / SECTOR_SIZE) as u64;
            data = rest;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.inner.flush()
    }
}
