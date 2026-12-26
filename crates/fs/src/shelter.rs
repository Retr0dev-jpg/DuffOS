//! A disk that a volume can be opened on while nothing is written to it.
//!
//! Opening a volume can mean writing to it: what a power cut has left is put in order, and
//! whoever reads it afterwards relies on that. Where nothing can be written, or nothing may
//! be, all of that is done in memory instead ([`Untouched`]). The volume is then as it would be
//! on the disk, and the disk stays as it is.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};

/// How much [`Untouched`] keeps: 8 MiB. To put a volume in order takes less, or
/// there is so much wrong with the volume that nobody should write to it.
const MOST_SECTORS: usize = 8 * 1024 * 1024 / SECTOR_SIZE;

/// A disk that nothing is written to: what is written stays in memory, and is
/// read from there. So a volume can be checked, repairs included, to find out
/// how it is doing, while the disk stays as it is.
pub struct Untouched<D> {
    disk: D,
    /// Where in `kept` the sector with this number is.
    places: BTreeMap<u64, usize>,
    kept: Vec<[u8; SECTOR_SIZE]>,
}

impl<D: BlockDevice> Untouched<D> {
    pub fn new(disk: D) -> Self {
        Self { disk, places: BTreeMap::new(), kept: Vec::new() }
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
        for (&at, &place) in self.places.range(lba..lba + sectors) {
            buffer[(at - lba) as usize * SECTOR_SIZE..][..SECTOR_SIZE].copy_from_slice(&self.kept[place]);
        }
        Ok(())
    }

    /// Fails if that is more than there is to be kept, or than there is memory for.
    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, data.len())?;
        let sectors = data.as_chunks::<SECTOR_SIZE>().0;
        if self.kept.len() + sectors.len() > MOST_SECTORS || self.kept.try_reserve(sectors.len()).is_err() {
            return Err(BlockError::Unsupported);
        }
        for (at, sector) in (lba..).zip(sectors) {
            let place = *self.places.entry(at).or_insert(self.kept.len());
            match self.kept.get_mut(place) {
                Some(kept) => *kept = *sector,
                None => self.kept.push(*sector),
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        Ok(())
    }
}

/// A disk for a volume that is to be used: as it is, or, if its medium is write-protected,
/// [`Untouched`]. Whoever opens the volume sees to it that nobody else writes to it then, for
/// what is kept in memory is gone when the volume is closed.
pub enum Sheltered<D> {
    AsItIs(D),
    Untouched(Untouched<D>),
}

impl<D: BlockDevice> Sheltered<D> {
    pub fn new(disk: D, is_write_protected: bool) -> Self {
        if is_write_protected { Self::Untouched(Untouched::new(disk)) } else { Self::AsItIs(disk) }
    }
}

impl<D: BlockDevice> BlockDevice for Sheltered<D> {
    fn sector_count(&self) -> u64 {
        match self {
            Self::AsItIs(disk) => disk.sector_count(),
            Self::Untouched(disk) => disk.sector_count(),
        }
    }

    fn native_sector_bytes(&self) -> u32 {
        match self {
            Self::AsItIs(disk) => disk.native_sector_bytes(),
            Self::Untouched(disk) => disk.native_sector_bytes(),
        }
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        match self {
            Self::AsItIs(disk) => disk.read(lba, buffer),
            Self::Untouched(disk) => disk.read(lba, buffer),
        }
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        match self {
            Self::AsItIs(disk) => disk.write(lba, data),
            Self::Untouched(disk) => disk.write(lba, data),
        }
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        match self {
            Self::AsItIs(disk) => disk.flush(),
            Self::Untouched(disk) => disk.flush(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::MemoryDisk;
    use crate::duff::{self, Duff};
    use crate::fat32::{self, Fat32};
    use crate::{FileSystem, FsError, Timestamp, WriteMode};

    /// One whose switch is on.
    struct Locked(MemoryDisk);

    impl BlockDevice for Locked {
        fn sector_count(&self) -> u64 {
            self.0.sector_count()
        }

        fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
            self.0.read(lba, buffer)
        }

        fn write(&mut self, _lba: u64, _data: &[u8]) -> Result<(), BlockError> {
            Err(BlockError::WriteProtected)
        }

        fn flush(&mut self) -> Result<(), BlockError> {
            self.0.flush()
        }
    }

    #[test]
    fn what_is_written_is_read_again_and_not_on_the_disk() {
        let mut disk = MemoryDisk::new(64);
        disk.write(0, &[1; 64 * SECTOR_SIZE]).unwrap();
        let before = disk.as_slice().to_vec();
        let mut untouched = Untouched::new(&mut disk);
        untouched.write(10, &[2; 3 * SECTOR_SIZE]).unwrap();
        untouched.write(11, &[3; SECTOR_SIZE]).unwrap();
        untouched.flush().unwrap();
        let mut buffer = [0; 5 * SECTOR_SIZE];
        untouched.read(9, &mut buffer).unwrap();
        let first: Vec<u8> = buffer.iter().step_by(SECTOR_SIZE).copied().collect();
        assert_eq!(first, [1, 2, 3, 2, 1]);
        assert_eq!(untouched.kept.len(), 3, "a sector is kept once");
        assert_eq!(untouched.write(63, &[0; 2 * SECTOR_SIZE]), Err(BlockError::OutOfRange));
        assert!(disk.as_slice() == before);
    }

    #[test]
    fn there_is_an_end_to_what_is_kept() {
        let mut untouched = Untouched::new(MemoryDisk::new(2 * MOST_SECTORS as u64));
        let half = vec![1; MOST_SECTORS / 2 * SECTOR_SIZE];
        untouched.write(0, &half).unwrap();
        untouched.write(MOST_SECTORS as u64, &half).unwrap();
        assert_eq!(untouched.write(5000, &[1; SECTOR_SIZE]), Err(BlockError::Unsupported));
    }

    /// As a card is when it was pulled out in the middle and its switch is on since then.
    #[test]
    fn a_volume_that_was_not_closed_can_be_read_from_a_disk_that_takes_nothing() {
        let clock = || Timestamp::EPOCH;
        let fill = |volume: &mut dyn FileSystem| {
            volume.create_dir("/Letters").unwrap();
            volume.write("/Letters/anna.txt", &[7; 5000], WriteMode::Replace).unwrap();
            volume.sync().unwrap();
        };
        let look = |volume: &mut dyn FileSystem| {
            assert_eq!(volume.metadata("/Letters/anna.txt").unwrap().size, 5000);
            volume.unmount().unwrap();
        };
        let mut disk = MemoryDisk::new(40 * 2048);
        let format =
            fat32::Format { label: "CARD", serial: 1, hidden_sectors: 0, cluster_bytes: Some(512), made: Timestamp::EPOCH };
        fat32::format(&mut disk, &format, &mut |_, _| {}).unwrap();
        let mut volume = Fat32::mount(disk, clock).unwrap();
        fill(&mut volume);
        let mut disk = Locked(volume.into_device());
        let (mut volume, _) = Fat32::open(Sheltered::new(&mut disk, true), clock).unwrap();
        assert!(volume.was_dirty());
        assert_eq!(volume.check().unwrap().damage, None);
        look(&mut volume);
        // Without that it stays as it is.
        let (mut volume, _) = Fat32::open(Sheltered::new(&mut disk, false), clock).unwrap();
        assert!(volume.was_dirty());
        volume.check().unwrap();
        assert_eq!(volume.unmount(), Err(FsError::Disk(BlockError::WriteProtected)));

        let mut disk = MemoryDisk::new(8 * 2048);
        let format = duff::Format { label: "Card", id: [7; 16], made: Timestamp::EPOCH, owner: 0 };
        duff::format(&mut disk, &format, &mut |_, _| {}).unwrap();
        let mut volume = Duff::mount(disk, clock).unwrap();
        fill(&mut volume);
        let mut disk = Locked(volume.into_device());
        // What is still in its journal is put in its place, in memory.
        let mut volume = Duff::mount(Sheltered::new(&mut disk, true), clock).unwrap();
        assert!(volume.replayed() > 0);
        look(&mut volume);
    }
}
