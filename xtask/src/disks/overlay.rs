//! A disk that keeps to itself what is written to it, so that somebody who has to
//! write can look at something that nothing may be written to: a volume whose journal
//! is not empty is completed before it is read.

use std::collections::BTreeMap;

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};

type Sector = [u8; SECTOR_SIZE];

/// The disk `under`, and what was written since.
pub struct Overlay<D> {
    under: D,
    written: BTreeMap<u64, Box<Sector>>,
}

impl<D: BlockDevice> Overlay<D> {
    pub fn new(under: D) -> Self {
        Self { under, written: BTreeMap::new() }
    }
}

impl<D: BlockDevice> BlockDevice for Overlay<D> {
    fn sector_count(&self) -> u64 {
        self.under.sector_count()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.under.native_sector_bytes()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.under.read(lba, buffer)?;
        let end = lba + (buffer.len() / SECTOR_SIZE) as u64;
        for (place, sector) in self.written.range(lba..end) {
            buffer[(place - lba) as usize * SECTOR_SIZE..][..SECTOR_SIZE].copy_from_slice(&sector[..]);
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, data.len())?;
        for (place, sector) in (lba..).zip(data.as_chunks::<SECTOR_SIZE>().0) {
            self.written.insert(place, Box::new(*sector));
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use duffos_fs::block::MemoryDisk;

    #[test]
    fn what_is_written_is_there_and_the_disk_below_stays_as_it_was() {
        let below: Vec<u8> = (0..8 * SECTOR_SIZE).map(|at| (at / SECTOR_SIZE) as u8).collect();
        let mut disk = MemoryDisk::from_vec(below.clone());
        let mut over = Overlay::new(&mut disk);
        over.write(2, &[0xAA; 2 * SECTOR_SIZE]).unwrap();
        over.write(3, &[0xBB; SECTOR_SIZE]).unwrap();
        over.flush().unwrap();
        assert_eq!(over.write(7, &[0; 2 * SECTOR_SIZE]), Err(BlockError::OutOfRange));
        let mut seen = vec![0; 5 * SECTOR_SIZE];
        over.read(1, &mut seen).unwrap();
        let first: Vec<u8> = seen.chunks(SECTOR_SIZE).map(|sector| sector[0]).collect();
        assert_eq!(first, [1, 0xAA, 0xBB, 4, 5]);
        assert!(disk.into_vec() == below);
    }
}
