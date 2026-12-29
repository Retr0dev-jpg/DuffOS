//! The device that encrypts.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec;
use core::ops::{Deref, DerefMut, Range};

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
/// All memory it needs is taken when it is opened. There is a second form that
/// takes none, for the report of a panic ([`Encrypted::without_heap`]).
pub struct Encrypted<D, C = Arc<Xts>, B = Zeroizing<Box<[[u8; UNIT]]>>> {
    inner: D,
    cipher: C,
    /// Where the data begin on the other device, in sectors.
    first: u64,
    sectors: u64,
    /// What is to be written is encrypted here, and the ends of what was read
    /// are decrypted.
    buffer: B,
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
        if data.is_empty() || !whole(data.start) || !whole(data.end) {
            return Err(BlockError::OutOfRange);
        }
        // The standard allows no key whose halves are the same. No key of
        // random bytes is like that, but one that nobody has filled in.
        if key[..32] == key[32..] {
            return Err(BlockError::Unsupported);
        }
        let cipher = cipher_for(key);
        zeroize_stack::<STACK_BYTES>();
        let sector = |at: u64| at / SECTOR_SIZE as u64;
        Self::with_cipher(inner, cipher, (sector(data.start), sector(data.end - data.start)))
    }

    /// Opens a disk once more that was open before, with what [`Encrypted::cipher`] and
    /// [`Encrypted::place`] have said of it then.
    pub fn with_cipher(inner: D, cipher: Arc<Xts>, (first, sectors): (u64, u64)) -> Result<Self, BlockError> {
        match first.checked_add(sectors) {
            Some(end) if end <= inner.sector_count() => {}
            _ => return Err(BlockError::OutOfRange),
        }
        let buffer = Zeroizing::new(vec![[0; UNIT]; UNITS_AT_ONCE].into_boxed_slice());
        Ok(Self { inner, cipher, first, sectors, buffer })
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
fn cipher_for(key: &[u8; 64]) -> Arc<Xts> {
    Arc::new(Xts::new(key))
}

impl<D> Encrypted<D> {
    /// The cipher, for [`Encrypted::without_heap`]. The key is wiped when nobody
    /// has it any more.
    pub fn cipher(&self) -> Arc<Xts> {
        self.cipher.clone()
    }

    /// The other device.
    pub fn into_inner(self) -> D {
        self.inner
    }

    /// Where the data begin on the other device, and how many they are, in
    /// sectors.
    pub fn place(&self) -> (u64, u64) {
        (self.first, self.sectors)
    }
}

/// So many units a request of one unit can touch, if it does not begin with one.
pub const UNITS_WITHOUT_HEAP: usize = 2;

impl<'a, D: BlockDevice> Encrypted<D, &'a Xts, &'a mut [[u8; UNIT]; UNITS_WITHOUT_HEAP]> {
    /// The disk whose data are `sectors` sectors of `inner` from `first` on, for
    /// the report of a panic: it is written past the file system to a place that
    /// was found before, by somebody who can take no memory and wait for nobody.
    pub fn without_heap(
        inner: D,
        cipher: &'a Xts,
        (first, sectors): (u64, u64),
        buffer: &'a mut [[u8; UNIT]; UNITS_WITHOUT_HEAP],
    ) -> Result<Self, BlockError> {
        match first.checked_add(sectors) {
            Some(end) if end <= inner.sector_count() => Ok(Self { inner, cipher, first, sectors, buffer }),
            _ => Err(BlockError::OutOfRange),
        }
    }
}

impl<D, C: Deref<Target = Xts>, B: DerefMut> Encrypted<D, C, B>
where
    B::Target: AsMut<[[u8; UNIT]]>,
{
    fn buffer(&mut self) -> (&Xts, &mut [[u8; UNIT]]) {
        (&self.cipher, (*self.buffer).as_mut())
    }

    /// Decrypts a part of a unit that begins `within` bytes after the start of
    /// it. What is beside it in the buffer comes out as something else, and
    /// nobody looks at it.
    fn decrypt_part(&mut self, unit: u64, within: usize, part: &mut [u8]) {
        let place = within..within + part.len();
        let (cipher, buffer) = self.buffer();
        buffer[0][place.clone()].copy_from_slice(part);
        cipher.decrypt(unit, &mut buffer[..1]);
        part.copy_from_slice(&buffer[0][place]);
    }
}

/// The unit a sector is in, and how many bytes after its start.
fn place_of(lba: u64) -> (u64, usize) {
    (lba / UNIT_SECTORS, (lba % UNIT_SECTORS) as usize * SECTOR_SIZE)
}

impl<D: BlockDevice, C: Deref<Target = Xts>, B: DerefMut> BlockDevice for Encrypted<D, C, B>
where
    B::Target: AsMut<[[u8; UNIT]]>,
{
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
            let at = self.first + lba;
            let units: &mut [[u8; UNIT]] = (*self.buffer).as_mut();
            let (part, rest) = data.split_at(data.len().min(units.len() * UNIT - within));
            let place = within..within + part.len();
            let units = &mut units[..place.end.div_ceil(UNIT)];
            units.as_flattened_mut()[place.clone()].copy_from_slice(part);
            self.cipher.encrypt(unit, units);
            self.inner.write(at, &units.as_flattened()[place])?;
            lba += (part.len() / SECTOR_SIZE) as u64;
            data = rest;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.inner.flush()
    }
}
