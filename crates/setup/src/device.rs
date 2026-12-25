//! What stands between the installation and a disk.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE};

/// Units of 512 bytes in a mebibyte. What DuffOS makes on a disk begins and
/// ends with one, which is a whole number of sectors on every disk.
pub const MIB: u64 = 1024 * 1024 / SECTOR_SIZE as u64;

/// A piece of a disk, in units of 512 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Run {
    pub first: u64,
    pub sectors: u64,
}

impl Run {
    /// The piece from `first` up to `end`, which does not belong to it.
    pub const fn between(first: u64, end: u64) -> Self {
        Self { first, sectors: end - first }
    }

    /// The first sector behind it.
    pub const fn end(&self) -> u64 {
        self.first + self.sectors
    }

    pub const fn bytes(&self) -> u64 {
        self.sectors * SECTOR_SIZE as u64
    }

    /// The part of it that begins and ends with a whole mebibyte, if there is one.
    pub fn whole_mebibytes(&self) -> Option<Self> {
        let (first, end) = (self.first.next_multiple_of(MIB), self.end() / MIB * MIB);
        (first < end).then(|| Self::between(first, end))
    }

    /// Whether some sectors belong to both.
    pub const fn overlaps(&self, other: &Self) -> bool {
        self.first < other.end() && other.first < self.end()
    }

    /// Whether a request for `bytes` bytes at `first` lies in it.
    fn holds(&self, first: u64, bytes: usize) -> bool {
        first >= self.first && first.saturating_add((bytes / SECTOR_SIZE) as u64) <= self.end()
    }
}

/// How much [`Untouched`] keeps: 8 MiB. The check of a volume writes less, or
/// there is so much wrong with the volume that nobody should write to it.
const MOST_SECTORS: usize = 8 * MIB as usize;

/// A disk that nothing is written to: what is written stays in memory, and is
/// read from there. So a volume can be checked, repairs included, to find out
/// how it is doing, while the disk stays as it is.
pub struct Untouched<D> {
    disk: D,
    written: BTreeMap<u64, [u8; SECTOR_SIZE]>,
}

impl<D: BlockDevice> Untouched<D> {
    pub fn new(disk: D) -> Self {
        Self { disk, written: BTreeMap::new() }
    }
}

impl<D: BlockDevice> BlockDevice for Untouched<D> {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.disk.native_sector_bytes()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.disk.read(lba, buffer)?;
        let sectors = (buffer.len() / SECTOR_SIZE) as u64;
        for (&at, sector) in self.written.range(lba..lba + sectors) {
            buffer[(at - lba) as usize * SECTOR_SIZE..][..SECTOR_SIZE].copy_from_slice(sector);
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        duffos_fs::block::check_range(self.sector_count(), lba, data.len())?;
        if self.written.len() + data.len() / SECTOR_SIZE > MOST_SECTORS {
            return Err(BlockError::Unsupported);
        }
        self.written.extend((lba..).zip(data.as_chunks().0.iter().copied()));
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        Ok(())
    }
}

/// A disk that is written to where the plan says so and nowhere else, whatever
/// mistake somebody above makes. It remembers whether anything was written, and
/// the first request that failed: a file system can go on after some of
/// those, an installation must not count on a disk that has them.
pub struct Guarded<D> {
    disk: D,
    allowed: Vec<Run>,
    pub written: bool,
    pub failed: Option<(u64, BlockError)>,
    /// Where the last write went. A flush that fails does not say which of the
    /// sectors before it did not get there.
    last: u64,
}

impl<D: BlockDevice> Guarded<D> {
    pub fn new(disk: D, allowed: Vec<Run>) -> Self {
        Self { disk, allowed, written: false, failed: None, last: 0 }
    }

    fn noted(&mut self, lba: u64, result: Result<(), BlockError>) -> Result<(), BlockError> {
        if let Err(error) = result {
            self.failed.get_or_insert((lba, error));
        }
        result
    }
}

impl<D: BlockDevice> BlockDevice for Guarded<D> {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.disk.native_sector_bytes()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        let result = self.disk.read(lba, buffer);
        self.noted(lba, result)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let result = if self.allowed.iter().any(|run| run.holds(lba, data.len())) {
            self.written = true;
            self.last = lba;
            self.disk.write(lba, data)
        } else {
            Err(BlockError::OutOfRange)
        };
        self.noted(lba, result)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        let result = self.disk.flush();
        self.noted(self.last, result)
    }
}

/// A disk on which every write is on the medium before the next one is begun.
///
/// A disk may carry out what it was told since the last flush in any order. For
/// a volume that is new this does not matter: until it is finished nobody knows
/// of it. The EFI partition of another system is in use, and FAT32 comes through
/// a power cut in order only if the writes keep theirs. There are some fifty of
/// them, so waiting for each costs less than a second.
pub struct InOrder<D>(pub D);

impl<D: BlockDevice> BlockDevice for InOrder<D> {
    fn sector_count(&self) -> u64 {
        self.0.sector_count()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.0.native_sector_bytes()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.0.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.0.write(lba, data)?;
        self.0.flush()
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.0.flush()
    }
}

/// Writes zeros.
pub fn zero(disk: &mut dyn BlockDevice, run: Run) -> Result<(), BlockError> {
    const PIECE: u64 = MIB / 8;
    let zeros = vec![0; Run { first: 0, sectors: PIECE }.bytes() as usize];
    for at in (run.first..run.end()).step_by(PIECE as usize) {
        let sectors = (run.end() - at).min(PIECE);
        disk.write(at, &zeros[..Run { first: at, sectors }.bytes() as usize])?;
    }
    Ok(())
}

/// Takes the marks of older file systems away, which are at the beginning and at
/// the end of a partition. What finds one there would take the new volume for
/// the old one.
pub fn clear_ends(disk: &mut dyn BlockDevice, run: Run) -> Result<(), BlockError> {
    let end = run.sectors.min(MIB);
    zero(disk, Run { first: run.first, sectors: end })?;
    zero(disk, Run::between(run.end() - end, run.end()))?;
    disk.flush()
}
