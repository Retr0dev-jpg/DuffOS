//! Block devices: storage addressed in 512-byte sectors.

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

/// Bytes per sector. DuffOS only supports disks with 512-byte logical sectors.
pub const SECTOR_SIZE: usize = 512;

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
}

impl fmt::Display for BlockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            BlockError::OutOfRange => "access outside of the device",
            BlockError::DeviceError => "device reported an error",
            BlockError::Timeout => "device did not respond",
            BlockError::Removed => "device is no longer connected",
        })
    }
}

/// A device that stores sectors.
pub trait BlockDevice {
    /// Number of sectors on the device.
    fn sector_count(&self) -> u64;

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
            writes: 0,
            fail_with: None,
        }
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

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        if let Some(error) = self.fail_with {
            return Err(error);
        }
        check_range(self.sector_count(), lba, buffer.len())?;
        let start = lba as usize * SECTOR_SIZE;
        buffer.copy_from_slice(&self.data[start..start + buffer.len()]);
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        if let Some(error) = self.fail_with {
            return Err(error);
        }
        check_range(self.sector_count(), lba, data.len())?;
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
}
