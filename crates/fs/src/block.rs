//! Block devices: storage addressed in units of 512 bytes.
//!
//! Disks have sectors of their own size: 512 bytes, or 4096 on many of
//! today's. Nothing above the drivers has to know: every address and every
//! length is counted in units of 512 bytes, and [`Whole`] stands between
//! that and a disk whose sectors are larger.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_lang::{Say, Speaker, say};

/// Bytes in a unit of every address and length: a "sector" wherever nothing
/// else is said, whatever the sectors of the disk itself are.
pub const SECTOR_SIZE: usize = 512;
/// The largest sector of a disk that can be used.
pub const LARGEST_SECTOR: u32 = 4096;

/// Whether a disk, a partition table or a volume can have sectors of this
/// many bytes: 512, 1024, 2048 or 4096.
pub const fn is_sector_size(bytes: u32) -> bool {
    bytes.is_power_of_two() && bytes >= SECTOR_SIZE as u32 && bytes <= LARGEST_SECTOR
}

/// How many units of 512 bytes a sector of `bytes` bytes has.
pub(crate) const fn units_in(bytes: u32) -> u64 {
    bytes as u64 / SECTOR_SIZE as u64
}

/// The sectors a disk really has, for its driver: the requests that come to it
/// count in units of 512 bytes, and its commands have to name whole sectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sectors {
    pub count: u64,
    /// Bytes in each of them.
    pub bytes: u32,
}

impl Sectors {
    /// How many units of 512 bytes the disk has, which is what its
    /// [`BlockDevice::sector_count`] has to say.
    pub fn units(self) -> u64 {
        self.count.saturating_mul(units_in(self.bytes))
    }

    /// The number of the sector that a request for `bytes` bytes from the unit
    /// `lba` on begins with. It has to begin and to end with a sector of the disk,
    /// which [`Whole`] sees to, and may not reach beyond the last one.
    pub fn first_of(self, lba: u64, bytes: usize) -> Result<u64, BlockError> {
        let units = units_in(self.bytes);
        if !is_sector_size(self.bytes) || !lba.is_multiple_of(units) || !bytes.is_multiple_of(self.bytes as usize) {
            return Err(BlockError::OutOfRange);
        }
        let (first, count) = (lba / units, (bytes / self.bytes as usize) as u64);
        match first.checked_add(count) {
            Some(end) if end <= self.count => Ok(first),
            _ => Err(BlockError::OutOfRange),
        }
    }
}

/// Errors of a block device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockError {
    /// The request reaches beyond the end of the device, or the buffer is not
    /// a whole number of sectors.
    OutOfRange,
    /// The device reported that the command failed.
    DeviceError,
    /// The device did not answer in time.
    Timeout,
    /// The device was taken away while the system ran.
    Removed,
    /// Neither the device nor its driver can do this, now or later.
    Unsupported,
    /// Its medium is write-protected: it can be read, and nothing can be written to it.
    WriteProtected,
    /// It is one in memory, and there is none to spare for what is written.
    NoMemory,
}

impl Say for BlockError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            BlockError::OutOfRange => say!(to, "access outside of the device"),
            BlockError::DeviceError => say!(to, "device reported an error"),
            BlockError::Timeout => say!(to, "device did not respond"),
            BlockError::Removed => say!(to, "device is no longer connected"),
            BlockError::Unsupported => say!(to, "device cannot do this"),
            BlockError::WriteProtected => say!(to, "device is write-protected"),
            BlockError::NoMemory => say!(to, "not enough memory"),
        }
    }
}

impl fmt::Display for BlockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// A device that stores sectors. All numbers are in units of 512 bytes.
pub trait BlockDevice {
    /// Number of sectors on the device.
    fn sector_count(&self) -> u64;

    /// The size of the sectors the disk really has, the smallest piece it can
    /// write: 512, 1024, 2048 or 4096 bytes (see [`is_sector_size`]; a disk
    /// with others is not used). A request that begins and ends with such a
    /// piece costs the disk one access; for one that does not, [`Whole`]
    /// reads and writes the pieces at its ends.
    fn native_sector_bytes(&self) -> u32 {
        SECTOR_SIZE as u32
    }

    /// Reads `buffer.len() / 512` sectors starting at `lba`.
    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError>;

    /// Writes `data.len() / 512` sectors starting at `lba`.
    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError>;

    /// Makes the device commit its write cache to stable storage.
    fn flush(&mut self) -> Result<(), BlockError>;
}

/// Validates a request against the size of a device.
pub fn check_range(sector_count: u64, lba: u64, bytes: usize) -> Result<(), BlockError> {
    if !bytes.is_multiple_of(SECTOR_SIZE) {
        return Err(BlockError::OutOfRange);
    }
    let sectors = (bytes / SECTOR_SIZE) as u64;
    match lba.checked_add(sectors) {
        Some(end) if end <= sector_count => Ok(()),
        _ => Err(BlockError::OutOfRange),
    }
}

impl<T: BlockDevice + ?Sized> BlockDevice for &mut T {
    fn sector_count(&self) -> u64 {
        (**self).sector_count()
    }

    fn native_sector_bytes(&self) -> u32 {
        (**self).native_sector_bytes()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        (**self).read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        (**self).write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        (**self).flush()
    }
}

/// So that a volume can be on whatever holds it: a partition, a device that
/// decrypts, a disk in memory.
impl<T: BlockDevice + ?Sized> BlockDevice for Box<T> {
    fn sector_count(&self) -> u64 {
        (**self).sector_count()
    }

    fn native_sector_bytes(&self) -> u32 {
        (**self).native_sector_bytes()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        (**self).read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        (**self).write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        (**self).flush()
    }
}

/// Lets a disk that only takes whole sectors of its own size be used in
/// units of 512 bytes.
///
/// A write that begins or ends inside a sector of the disk reads that sector,
/// changes it and writes it back at once. Nothing is held back, so the disk
/// gets the writes in the order the file system made them; and since a disk
/// writes a sector of its own as a whole or not at all, a power cut leaves
/// what was beside the change as it was.
///
/// The memory for one sector is taken when the disk is wrapped, and none
/// after that.
pub struct Whole<D> {
    inner: D,
    /// One sector of the disk, for the ends of requests.
    piece: Vec<u8>,
}

impl<D: BlockDevice> Whole<D> {
    /// Wraps a disk. `None` if its sectors are of a size no disk that can be
    /// used has.
    pub fn new(inner: D) -> Option<Self> {
        let bytes = inner.native_sector_bytes();
        is_sector_size(bytes).then(|| Self {
            piece: vec![0; bytes as usize],
            inner,
        })
    }

    /// Gives the disk back.
    pub fn into_inner(self) -> D {
        self.inner
    }

    /// The disk itself, for what is asked of it besides reading and writing.
    pub(crate) fn inner(&self) -> &D {
        &self.inner
    }

    /// The same, to have it do something.
    pub(crate) fn inner_mut(&mut self) -> &mut D {
        &mut self.inner
    }

    /// The next part of a request that has `left` bytes to go from `lba` on:
    /// where it begins inside a sector of the disk, and how many bytes it
    /// has. Either it is a number of whole sectors of the disk, or it lies
    /// inside a single one.
    fn next_part(&self, lba: u64, left: usize) -> (usize, usize) {
        let piece = self.piece.len();
        let within = (lba % (piece / SECTOR_SIZE) as u64) as usize * SECTOR_SIZE;
        match within {
            0 if left >= piece => (0, left / piece * piece),
            _ => (within, left.min(piece - within)),
        }
    }
}

impl<D: BlockDevice> BlockDevice for Whole<D> {
    fn sector_count(&self) -> u64 {
        let units = (self.piece.len() / SECTOR_SIZE) as u64;
        self.inner.sector_count() / units * units
    }

    fn native_sector_bytes(&self) -> u32 {
        self.inner.native_sector_bytes()
    }

    fn read(&mut self, mut lba: u64, mut buffer: &mut [u8]) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, buffer.len())?;
        while !buffer.is_empty() {
            let (within, length) = self.next_part(lba, buffer.len());
            let (part, rest) = buffer.split_at_mut(length);
            if length.is_multiple_of(self.piece.len()) {
                self.inner.read(lba, part)?;
            } else {
                self.inner.read(lba - (within / SECTOR_SIZE) as u64, &mut self.piece)?;
                part.copy_from_slice(&self.piece[within..within + length]);
            }
            lba += (length / SECTOR_SIZE) as u64;
            buffer = rest;
        }
        Ok(())
    }

    fn write(&mut self, mut lba: u64, mut data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, data.len())?;
        while !data.is_empty() {
            let (within, length) = self.next_part(lba, data.len());
            let (part, rest) = data.split_at(length);
            if length.is_multiple_of(self.piece.len()) {
                self.inner.write(lba, part)?;
            } else {
                let sector = lba - (within / SECTOR_SIZE) as u64;
                self.inner.read(sector, &mut self.piece)?;
                self.piece[within..within + length].copy_from_slice(part);
                self.inner.write(sector, &self.piece)?;
            }
            lba += (length / SECTOR_SIZE) as u64;
            data = rest;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.inner.flush()
    }
}

/// A contiguous range of sectors of another device, e.g. one partition.
pub struct Partition<D> {
    device: D,
    start: u64,
    sectors: u64,
}

impl<D: BlockDevice> Partition<D> {
    /// Creates a view of `sectors` sectors starting at `start`.
    pub fn new(device: D, start: u64, sectors: u64) -> Result<Self, BlockError> {
        match start.checked_add(sectors) {
            Some(end) if end <= device.sector_count() => Ok(Self {
                device,
                start,
                sectors,
            }),
            _ => Err(BlockError::OutOfRange),
        }
    }

    /// Gives the underlying device back.
    pub fn into_inner(self) -> D {
        self.device
    }
}

impl<D: BlockDevice> BlockDevice for Partition<D> {
    fn sector_count(&self) -> u64 {
        self.sectors
    }

    fn native_sector_bytes(&self) -> u32 {
        self.device.native_sector_bytes()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, buffer.len())?;
        self.device.read(self.start + lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, data.len())?;
        self.device.write(self.start + lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.device.flush()
    }
}

/// A block device held in memory. Used by tests and by host tools.
#[derive(Clone)]
pub struct MemoryDisk {
    data: Vec<u8>,
    /// Bytes in a sector of the disk.
    native: u32,
    /// Number of read requests served so far.
    pub reads: u64,
    /// Number of write requests served so far.
    pub writes: u64,
    /// When set, every request fails with this error.
    pub fail_with: Option<BlockError>,
}

impl MemoryDisk {
    /// Creates a zero-filled disk of `sectors` sectors.
    pub fn new(sectors: u64) -> Self {
        Self::from_vec(vec![0; sectors as usize * SECTOR_SIZE])
    }

    /// Wraps an existing image. A partial trailing sector is ignored.
    pub fn from_vec(data: Vec<u8>) -> Self {
        Self {
            data,
            native: SECTOR_SIZE as u32,
            reads: 0,
            writes: 0,
            fail_with: None,
        }
    }

    /// Gives the disk sectors of `bytes` bytes. From then on it refuses, as
    /// a real one does, whatever does not begin and end with one.
    pub fn with_sectors_of(self, bytes: u32) -> Self {
        Self { native: bytes, ..self }
    }

    fn check(&self, lba: u64, bytes: usize) -> Result<(), BlockError> {
        if let Some(error) = self.fail_with {
            return Err(error);
        }
        let count = self.sector_count() / units_in(self.native).max(1);
        Sectors { count, bytes: self.native }.first_of(lba, bytes).map(drop)
    }

    /// Returns the image.
    pub fn into_vec(self) -> Vec<u8> {
        self.data
    }

    /// The raw contents.
    pub fn as_slice(&self) -> &[u8] {
        &self.data
    }

    /// The raw contents, for tests that damage the image on purpose.
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.data
    }
}

impl BlockDevice for MemoryDisk {
    fn sector_count(&self) -> u64 {
        (self.data.len() / SECTOR_SIZE) as u64
    }

    fn native_sector_bytes(&self) -> u32 {
        self.native
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.check(lba, buffer.len())?;
        let start = lba as usize * SECTOR_SIZE;
        buffer.copy_from_slice(&self.data[start..start + buffer.len()]);
        self.reads += 1;
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.check(lba, data.len())?;
        let start = lba as usize * SECTOR_SIZE;
        self.data[start..start + data.len()].copy_from_slice(data);
        self.writes += 1;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        match self.fail_with {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_checks() {
        assert_eq!(check_range(10, 0, 512), Ok(()));
        assert_eq!(check_range(10, 9, 512), Ok(()));
        assert_eq!(check_range(10, 10, 0), Ok(()));
        assert_eq!(check_range(10, 10, 512), Err(BlockError::OutOfRange));
        assert_eq!(check_range(10, 0, 100), Err(BlockError::OutOfRange));
        assert_eq!(check_range(10, u64::MAX, 512), Err(BlockError::OutOfRange));
    }

    #[test]
    fn memory_disk_round_trip() {
        let mut disk = MemoryDisk::new(4);
        assert_eq!(disk.sector_count(), 4);
        let pattern: Vec<u8> = (0..1024u32).map(|i| i as u8).collect();
        disk.write(2, &pattern).unwrap();
        let mut back = vec![0u8; 1024];
        disk.read(2, &mut back).unwrap();
        assert_eq!(back, pattern);
        assert_eq!(disk.write(3, &pattern), Err(BlockError::OutOfRange));
        assert_eq!(disk.writes, 1);
    }

    #[test]
    fn partition_translates_and_bounds() {
        let mut disk = MemoryDisk::new(16);
        {
            let mut part = Partition::new(&mut disk, 4, 8).unwrap();
            assert_eq!(part.sector_count(), 8);
            part.write(0, &[0xAB; 512]).unwrap();
            part.write(7, &[0xCD; 512]).unwrap();
            assert_eq!(part.write(8, &[0; 512]), Err(BlockError::OutOfRange));
            let mut sector = [0u8; 512];
            assert_eq!(part.read(8, &mut sector), Err(BlockError::OutOfRange));
        }
        assert_eq!(disk.as_slice()[4 * 512], 0xAB);
        assert_eq!(disk.as_slice()[11 * 512], 0xCD);
        assert!(Partition::new(&mut disk, 10, 7).is_err());
        assert!(Partition::new(&mut disk, u64::MAX, 2).is_err());
    }

    #[test]
    fn sizes_a_sector_can_have() {
        for bytes in [512, 1024, 2048, 4096] {
            assert!(is_sector_size(bytes), "{bytes}");
        }
        for bytes in [0, 1, 256, 520, 528, 4224, 8192, 1 << 31, u32::MAX] {
            assert!(!is_sector_size(bytes), "{bytes}");
            assert!(Whole::new(MemoryDisk::new(64).with_sectors_of(bytes)).is_none(), "{bytes}");
        }
    }

    #[test]
    fn a_driver_is_told_where_a_request_begins_in_the_sectors_of_the_disk() {
        let large = Sectors { count: 5, bytes: 4096 };
        assert_eq!(large.units(), 40);
        assert_eq!(large.first_of(0, 4096), Ok(0));
        assert_eq!(large.first_of(8, 4 * 4096), Ok(1));
        assert_eq!(large.first_of(40, 0), Ok(5));
        // What begins or ends inside a sector, and what is not on the disk.
        for (lba, bytes) in [(1, 4096), (8, 512), (8, 4096 + 512), (32, 2 * 4096), (48, 0), (u64::MAX - 7, 4096)] {
            assert_eq!(large.first_of(lba, bytes), Err(BlockError::OutOfRange), "{bytes} bytes from {lba}");
        }
        let small = Sectors { count: 5, bytes: 512 };
        assert_eq!((small.units(), small.first_of(3, 1024)), (5, Ok(3)));
        assert_eq!(small.first_of(4, 1024), Err(BlockError::OutOfRange));
        // A disk that says something else about its sectors is not used, and
        // nothing goes wrong before that is known.
        for bytes in [0, 100, 520, 8192, u32::MAX] {
            let odd = Sectors { count: u64::MAX, bytes };
            let _ = odd.units();
            assert_eq!(odd.first_of(0, 0), Err(BlockError::OutOfRange), "{bytes}");
        }
    }

    #[test]
    fn a_disk_with_large_sectors_takes_requests_of_every_length() {
        const SECTORS: usize = 40;
        let old: Vec<u8> = (0..SECTORS * SECTOR_SIZE).map(|i| (i / SECTOR_SIZE) as u8).collect();
        for native in [512, 1024, 2048, 4096] {
            let units = units_in(native) as usize;
            for first in 0..=SECTORS {
                for count in 0..=SECTORS - first {
                    // The disk itself refuses what is not whole sectors of
                    // its own, so what gets through was asked for rightly.
                    let disk = MemoryDisk::from_vec(old.clone()).with_sectors_of(native);
                    let mut whole = Whole::new(disk).unwrap();
                    assert_eq!((whole.sector_count(), whole.native_sector_bytes()), (SECTORS as u64, native));
                    let range = first * SECTOR_SIZE..(first + count) * SECTOR_SIZE;

                    let mut buffer = vec![0xEE; range.len()];
                    whole.read(first as u64, &mut buffer).unwrap();
                    assert_eq!(buffer, old[range.clone()], "{native}: {count} from {first}");

                    let new = vec![0x99; range.len()];
                    whole.write(first as u64, &new).unwrap();
                    let mut expected = old.clone();
                    expected[range].copy_from_slice(&new);
                    let disk = whole.into_inner();
                    assert!(disk.as_slice() == expected, "{native}: {count} at {first} changed more than it should");
                    // The sectors in the middle go in one request; only the
                    // two ends need one of their own.
                    let ends = usize::from(first % units != 0) + usize::from((first + count) % units != 0);
                    assert!(disk.writes <= 1 + ends as u64, "{native}: {count} at {first} took {} writes", disk.writes);
                }
            }
        }
    }

    #[test]
    fn large_sectors_bound_the_disk_and_pass_errors_on() {
        // The last sector is there in part only, so it does not count.
        let mut whole = Whole::new(MemoryDisk::new(21).with_sectors_of(4096)).unwrap();
        assert_eq!(whole.sector_count(), 16);
        assert_eq!(whole.write(16, &[0; 512]), Err(BlockError::OutOfRange));
        assert_eq!(whole.read(0, &mut [0; 100]), Err(BlockError::OutOfRange));
        assert_eq!(whole.flush(), Ok(()));
        whole.inner.fail_with = Some(BlockError::Timeout);
        assert_eq!(whole.read(1, &mut [0; 512]), Err(BlockError::Timeout));
        assert_eq!(whole.write(1, &[0; 512]), Err(BlockError::Timeout));
        assert_eq!(whole.flush(), Err(BlockError::Timeout));
    }

    #[test]
    fn a_boxed_device_and_a_partition_know_the_sectors_of_the_disk() {
        let disk = MemoryDisk::new(32).with_sectors_of(4096);
        let whole: Box<dyn BlockDevice> = Box::new(Whole::new(disk).unwrap());
        // A partition may begin anywhere: what it is on sorts it out.
        let mut partition = Partition::new(whole, 3, 20).unwrap();
        assert_eq!(partition.native_sector_bytes(), 4096);
        partition.write(1, &[7; 512]).unwrap();
        let mut back = [0; 1536];
        partition.read(0, &mut back).unwrap();
        assert!(back[..512].iter().all(|&byte| byte == 0));
        assert!(back[512..1024].iter().all(|&byte| byte == 7));
        assert!(back[1024..].iter().all(|&byte| byte == 0));
        assert_eq!(partition.flush(), Ok(()));
        let native_of = |device: &mut dyn BlockDevice| device.native_sector_bytes();
        assert_eq!(native_of(&mut &mut partition), 4096);
    }
}
