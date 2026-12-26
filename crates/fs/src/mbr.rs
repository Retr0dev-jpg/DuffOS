//! The partition table of older computers (MBR), as most USB sticks have it.
//!
//! It is in the first sector: four entries, nothing that says how large its
//! sectors are, and no checksum. It counts in sectors of the disk; what
//! leaves this module is in units of 512 bytes. Partitions inside an
//! extended partition are not looked for.
//!
//! The first sector of a volume that takes a whole disk ends with the same
//! two bytes. Whoever wants to know what a disk is asks
//! [`probe::look`](crate::probe::look) first, and this module if there is no
//! volume.

use alloc::vec::Vec;
use core::fmt;

use crate::block::{BlockDevice, BlockError, SECTOR_SIZE, units_in};
use crate::bytes::u32_at;

/// Where the four entries begin, and how long each is.
const ENTRIES: usize = 446;
const ENTRY_SIZE: usize = 16;

/// What an entry says is in its partition. It is a hint and no more: what is
/// really there is for [`probe::look`](crate::probe::look) to find out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartitionKind(pub u8);

impl PartitionKind {
    /// The one partition of a disk that has a GUID partition table. It is
    /// there so that programs which know the older table alone do not take
    /// the disk for an empty one.
    pub const PROTECTIVE: Self = Self(0xEE);
    /// What the computer is started from.
    pub const EFI_SYSTEM: Self = Self(0xEF);

    /// A short description of the partition type.
    pub fn name(self) -> &'static str {
        match self.0 {
            0x01 | 0x04 | 0x06 | 0x0E => "FAT partition",
            0x05 | 0x0F | 0x85 => "extended partition",
            0x07 => "NTFS or exFAT partition",
            0x0B | 0x0C => "FAT32 partition",
            0x82 => "Linux swap partition",
            0x83 => "Linux partition",
            0xEE => "protective partition",
            0xEF => "EFI system partition",
            _ => "partition of another type",
        }
    }
}

/// One used entry of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MbrPartition {
    /// Position in the table, counted from 1.
    pub number: u32,
    pub kind: PartitionKind,
    /// First sector of the partition, in units of 512 bytes.
    pub first_lba: u64,
    /// Size of the partition in sectors of 512 bytes.
    pub sectors: u64,
}

/// Why no partition table could be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MbrError {
    /// The disk reported an error.
    Disk(BlockError),
    /// The first sector holds no such table.
    NoTable,
    /// The table describes something that cannot be on this disk.
    Corrupt(&'static str),
}

impl fmt::Display for MbrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MbrError::Disk(error) => write!(f, "disk error ({error})"),
            MbrError::NoTable => f.write_str("no partition table found"),
            MbrError::Corrupt(what) => write!(f, "partition table is damaged ({what})"),
        }
    }
}

impl From<BlockError> for MbrError {
    fn from(error: BlockError) -> Self {
        MbrError::Disk(error)
    }
}

/// Reads the four entries of the table of a disk. Unused ones are left out.
pub fn read<D: BlockDevice>(device: &mut D) -> Result<Vec<MbrPartition>, MbrError> {
    let mut sector = [0u8; SECTOR_SIZE];
    device.read(0, &mut sector)?;
    if sector[510..] != [0x55, 0xAA] {
        return Err(MbrError::NoTable);
    }
    let units = units_in(device.native_sector_bytes());
    let mut partitions = Vec::new();
    for (index, entry) in sector[ENTRIES..510].as_chunks::<ENTRY_SIZE>().0.iter().enumerate() {
        // Whether the computer starts from the partition: yes or no. What
        // says neither is the program of some other boot sector.
        if !matches!(entry[0], 0x00 | 0x80) {
            return Err(MbrError::NoTable);
        }
        let (first, sectors) = (u32_at(entry, 8) as u64 * units, u32_at(entry, 12) as u64 * units);
        if entry[4] == 0 || sectors == 0 {
            continue;
        }
        let kind = PartitionKind(entry[4]);
        // The protective partition may say that it is as large as a table
        // can say, on a disk of any size.
        let fits = first + sectors <= device.sector_count() || kind == PartitionKind::PROTECTIVE;
        if first == 0 || !fits {
            return Err(MbrError::Corrupt("partition outside of the disk"));
        }
        partitions.push(MbrPartition {
            number: index as u32 + 1,
            kind,
            first_lba: first,
            sectors,
        });
    }
    Ok(partitions)
}

/// Whether the first sector of a disk stands in the way of a newer table behind it, one of
/// GUIDs, although that is in order. A disk with such a table has an entry here that protects
/// it from those who only know the older one. Where the sector is one for starting a computer
/// or a volume and has none, somebody has divided the disk anew since, and the newer table is
/// what he has left. Other systems see it the same way. A sector that cannot be read says
/// nothing.
pub fn contradicts_a_newer_one<D: BlockDevice>(device: &mut D) -> Result<bool, BlockError> {
    let mut sector = [0u8; SECTOR_SIZE];
    match device.read(0, &mut sector) {
        Err(error @ (BlockError::Timeout | BlockError::Removed)) => return Err(error),
        Err(_) => return Ok(false),
        Ok(()) => {}
    }
    let protects = |entry: &[u8; ENTRY_SIZE]| entry[4] == PartitionKind::PROTECTIVE.0;
    Ok(sector[510..] == [0x55, 0xAA] && !sector[ENTRIES..510].as_chunks().0.iter().any(protects))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::{MemoryDisk, Whole};

    const DISK_SECTORS: u64 = 8192;

    /// The first sector of a disk with these entries: active or not, type,
    /// first sector, sectors.
    fn table(entries: &[(usize, u8, u8, u32, u32)]) -> [u8; SECTOR_SIZE] {
        let mut sector = [0u8; SECTOR_SIZE];
        for &(index, active, kind, first, sectors) in entries {
            let entry = &mut sector[ENTRIES + index * ENTRY_SIZE..][..ENTRY_SIZE];
            entry[0] = active;
            entry[4] = kind;
            entry[8..12].copy_from_slice(&first.to_le_bytes());
            entry[12..16].copy_from_slice(&sectors.to_le_bytes());
        }
        sector[510..].copy_from_slice(&[0x55, 0xAA]);
        sector
    }

    fn read_from(sector: &[u8; SECTOR_SIZE]) -> Result<Vec<MbrPartition>, MbrError> {
        let mut disk = MemoryDisk::new(DISK_SECTORS);
        disk.write(0, sector).unwrap();
        read(&mut disk)
    }

    #[test]
    fn reads_the_entries_that_are_used() {
        // The second entry is unused, the third has no sectors.
        let sector = table(&[(0, 0x80, 0x0C, 2048, 4096), (2, 0, 0x83, 7000, 0), (3, 0, 0x07, 6144, 2048)]);
        let partitions = read_from(&sector).unwrap();
        assert_eq!(
            partitions,
            [
                MbrPartition { number: 1, kind: PartitionKind(0x0C), first_lba: 2048, sectors: 4096 },
                MbrPartition { number: 4, kind: PartitionKind(0x07), first_lba: 6144, sectors: 2048 },
            ]
        );
        assert_eq!(partitions[0].kind.name(), "FAT32 partition");
        assert_eq!(partitions[1].kind.name(), "NTFS or exFAT partition");
        assert_eq!(read_from(&table(&[])), Ok(Vec::new()));
    }

    #[test]
    fn counts_in_sectors_of_the_disk() {
        let mut disk = Whole::new(MemoryDisk::new(DISK_SECTORS).with_sectors_of(4096)).unwrap();
        disk.write(0, &table(&[(0, 0, 0x0C, 256, 768)])).unwrap();
        let partitions = read(&mut disk).unwrap();
        assert_eq!((partitions[0].first_lba, partitions[0].sectors), (2048, 6144));
        // With this many more it would not fit.
        disk.write(0, &table(&[(0, 0, 0x0C, 256, 769)])).unwrap();
        assert_eq!(read(&mut disk), Err(MbrError::Corrupt("partition outside of the disk")));
    }

    #[test]
    fn tells_a_table_from_other_things() {
        assert_eq!(read_from(&[0; SECTOR_SIZE]), Err(MbrError::NoTable));
        // A boot sector whose program reaches to where the entries would be.
        let mut sector = table(&[(0, 0, 0x0C, 2048, 4096)]);
        sector[ENTRIES + 2 * ENTRY_SIZE] = 0xCD;
        assert_eq!(read_from(&sector), Err(MbrError::NoTable));

        let outside = Err(MbrError::Corrupt("partition outside of the disk"));
        assert_eq!(read_from(&table(&[(0, 0, 0x0C, 2048, DISK_SECTORS as u32)])), outside);
        assert_eq!(read_from(&table(&[(0, 0, 0x0C, u32::MAX, u32::MAX)])), outside);
        assert_eq!(read_from(&table(&[(0, 0, 0x0C, 0, 100)])), outside);

        // A disk with a GUID partition table, whose one entry may say more
        // than the disk has.
        let partitions = read_from(&table(&[(0, 0, 0xEE, 1, u32::MAX)])).unwrap();
        assert_eq!(partitions[0].kind, PartitionKind::PROTECTIVE);
    }

    #[test]
    fn a_newer_table_is_protected_or_was_left_behind() {
        let contradicts = |sector: &[u8; SECTOR_SIZE]| {
            let mut disk = MemoryDisk::new(DISK_SECTORS);
            disk.write(0, sector).unwrap();
            contradicts_a_newer_one(&mut disk).unwrap()
        };
        assert!(!contradicts(&table(&[(0, 0, 0xEE, 1, u32::MAX)])));
        // Some disks have partitions of theirs in both, for a computer that only knows this one.
        assert!(!contradicts(&table(&[(0, 0x80, 0x0C, 2048, 4096), (3, 0, 0xEE, 1, 2047)])));
        assert!(contradicts(&table(&[(0, 0, 0x0C, 2048, 4096)])));
        assert!(contradicts(&table(&[])), "nothing is on the disk any more");
        // Nobody has written there since, but for the damage.
        assert!(!contradicts(&[0; SECTOR_SIZE]));
        assert!(!contradicts(&[0xFF; SECTOR_SIZE]));
    }

    #[test]
    fn disk_errors_are_passed_on() {
        let mut disk = MemoryDisk::new(DISK_SECTORS);
        disk.fail_with = Some(BlockError::Removed);
        assert_eq!(read(&mut disk), Err(MbrError::Disk(BlockError::Removed)));
        assert_eq!(contradicts_a_newer_one(&mut disk), Err(BlockError::Removed));
        disk.fail_with = Some(BlockError::DeviceError);
        assert_eq!(contradicts_a_newer_one(&mut disk), Ok(false));
    }
}
