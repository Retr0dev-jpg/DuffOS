//! Making a partition table, and changing the one of a disk.
//!
//! A table that is there is kept byte for byte, except for the entries that
//! are added or taken away: what other systems have written into it, their
//! kinds of partitions and the marks they put on them, stays.
//!
//! The two copies are never written at the same time. Whichever moment the
//! power is cut at, one of them is in order, and every system uses that one.

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use super::{GptError, GptPartition, Guid, MIN_ENTRY_SIZE, MIN_HEADER_SIZE, TableCopy, field, header_checksum};
use crate::block::{BlockDevice, BlockError, SECTOR_SIZE, units_in};
use crate::bytes::{put_u32, put_u64, u32_at, u64_at};
use crate::crc::crc32;
use crate::mbr::{self, MbrError, PartitionKind};
use crate::probe::{self, Content};

/// Entries of a new table: as many as every other tool makes.
const NEW_ENTRIES: usize = 128;
/// The version of the specification a new table is made by, 1.0.
const REVISION: u32 = 0x0001_0000;
/// Where the primary copy has its header, and a new one its entries.
const PRIMARY_HEADER: u64 = 1;
const PRIMARY_ENTRIES: u64 = 2;

/// Why a partition could not be added or taken away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableError {
    /// The disk has no room for the two copies of a table and a partition.
    DiskTooSmall,
    /// The partition does not lie in the part of the disk that partitions
    /// may use.
    OutsideOfDisk,
    /// Another partition has some of the same sectors.
    Overlap,
    /// The partition does not begin and end with a sector of the disk.
    NotAligned,
    /// The entry would not say what it has to: it has no type, or a GUID that
    /// is none or belongs to another partition.
    BadGuid,
    /// The name has more than 36 characters.
    NameTooLong,
    /// All entries are used.
    Full,
    /// There is no partition with this number.
    NoSuchPartition,
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            TableError::DiskTooSmall => "the disk is too small for a partition table",
            TableError::OutsideOfDisk => "the partition does not lie on the disk",
            TableError::Overlap => "the partition overlaps another one",
            TableError::NotAligned => "the partition does not begin and end with a sector of the disk",
            TableError::BadGuid => "the partition has no identifier of its own",
            TableError::NameTooLong => "the name of the partition is too long",
            TableError::Full => "the partition table is full",
            TableError::NoSuchPartition => "no such partition",
        })
    }
}

/// Why the primary copy of a table was not put in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreError {
    /// The disk reported an error. If it was while the table was read, nothing
    /// was written.
    Disk(BlockError),
    /// The beginning of the disk says that there is something else on it: a
    /// partition table of the older kind, or a volume. The backup copy is what
    /// was there before then.
    SomethingElse,
    /// The backup copy cannot be used for this.
    Table(GptError),
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RestoreError::Disk(error) => write!(f, "disk error ({error})"),
            RestoreError::SomethingElse => f.write_str("the disk begins with something else"),
            RestoreError::Table(error) => write!(f, "{error}"),
        }
    }
}

impl From<BlockError> for RestoreError {
    fn from(error: BlockError) -> Self {
        RestoreError::Disk(error)
    }
}

/// Whether the backup copy of the table of a disk is only what was there before. Whoever
/// gives a disk another kind of table, or makes one volume of all of it, may leave that
/// copy where it is. The sectors of the primary one can belong to anything then, the
/// program that starts the computer too.
pub(super) fn begins_with_something_else<D: BlockDevice>(device: &mut D) -> Result<bool, BlockError> {
    let other_table = match mbr::read(device) {
        Ok(partitions) => {
            !partitions.is_empty() && partitions.iter().all(|partition| partition.kind != PartitionKind::PROTECTIVE)
        }
        Err(MbrError::NoTable) => false,
        Err(MbrError::Corrupt(_)) => true,
        Err(MbrError::Disk(error)) => return Err(error),
    };
    Ok(other_table || !matches!(probe::look(device)?, Content::Unknown | Content::Empty))
}

/// Puts the primary copy of the partition table of a disk in order, from the
/// backup copy. For a disk of which [`read`](super::read) says that it had to
/// use that one, and whose partitions have turned out to be what the table says
/// they are. Nothing is written if the primary copy is in order.
///
/// Whichever moment the power is cut at, the backup copy is in order, or the
/// primary one already is.
pub fn restore_primary<D: BlockDevice>(device: &mut D) -> Result<(), RestoreError> {
    if begins_with_something_else(device)? {
        return Err(RestoreError::SomethingElse);
    }
    let table = Table::read(device).map_err(|error| match error {
        GptError::Disk(error) => RestoreError::Disk(error),
        error => RestoreError::Table(error),
    })?;
    match TableCopy::read(device, table.copy.sector_bytes, PRIMARY_HEADER) {
        Ok(_) => Ok(()),
        // It is not damaged, or nobody knows: a disk that does not even give
        // it back needs to be copied, and not to be written to.
        Err(GptError::Disk(error)) => Err(error.into()),
        Err(_) => Ok(table.write(device)?),
    }
}

/// The partition table of a disk, in memory. Nothing reaches the disk before
/// [`Self::write`].
#[derive(Debug, Clone)]
pub struct Table {
    /// The header and the entries. The places and the checksums in the
    /// header are filled in when it is written.
    copy: TableCopy,
    /// Size of the disk in sectors of the table.
    disk_sectors: u64,
    /// First sector of the primary copy of the entries.
    primary_entries: u64,
    /// First and last sector that partitions may use.
    usable: (u64, u64),
    /// Which copy is written first: the backup, unless it is the only one
    /// that is in order.
    backup_first: bool,
    /// Whether the table is a new one, on a disk where nothing counts that
    /// was there before.
    new: bool,
}

impl Table {
    /// Makes an empty table for `device`. `disk` identifies the disk and has
    /// to be an identifier that nothing else has.
    pub fn new<D: BlockDevice>(device: &D, disk: Guid) -> Result<Self, TableError> {
        let sector_bytes = device.native_sector_bytes();
        let entries = vec![0u8; NEW_ENTRIES * MIN_ENTRY_SIZE];
        let mut header = vec![0u8; sector_bytes as usize];
        header[..8].copy_from_slice(field::SIGNATURE);
        put_u32(&mut header, 8, REVISION);
        put_u32(&mut header, field::HEADER_SIZE, MIN_HEADER_SIZE as u32);
        header[field::DISK_GUID..][..16].copy_from_slice(&disk.0);
        put_u32(&mut header, field::ENTRY_COUNT, NEW_ENTRIES as u32);
        put_u32(&mut header, field::ENTRY_SIZE, MIN_ENTRY_SIZE as u32);
        let copy = TableCopy {
            sector_bytes,
            header,
            entries,
            partitions: Vec::new(),
        };
        let disk_sectors = device.sector_count() / units_in(sector_bytes);
        let first = PRIMARY_ENTRIES + array_sectors(&copy);
        let last = last_usable(&copy, disk_sectors).filter(|&last| last >= first).ok_or(TableError::DiskTooSmall)?;
        Ok(Self {
            copy,
            disk_sectors,
            primary_entries: PRIMARY_ENTRIES,
            usable: (first, last),
            backup_first: true,
            new: true,
        })
    }

    /// Reads the table of a disk, in order to change it. If one of its copies
    /// is damaged, [`Self::write`] puts that in order as well.
    ///
    /// A disk that has become larger since the table was made (a disk image
    /// written to a larger disk, the disk of a virtual machine) can be used up
    /// to its end: the backup copy moves there when the table is written.
    pub fn read<D: BlockDevice>(device: &mut D) -> Result<Self, GptError> {
        let (copy, from_backup) = TableCopy::find_any(device)?;
        let disk_sectors = device.sector_count() / units_in(copy.sector_bytes);
        let no_room = GptError::Corrupt("no room for the two copies");
        let furthest = last_usable(&copy, disk_sectors).ok_or(no_room)?;

        let first = u64_at(&copy.header, field::FIRST_USABLE);
        let stated = u64_at(&copy.header, field::LAST_USABLE);
        let grown = !from_backup && u64_at(&copy.header, field::OTHER_HEADER) < disk_sectors - 1;
        let last = if grown { furthest } else { stated.min(furthest) };
        // Only the header of the primary copy says where its entries are. If
        // that is lost they go where they always are.
        let primary_entries = if from_backup { PRIMARY_ENTRIES } else { u64_at(&copy.header, field::ENTRIES) };

        // Nothing that is on the disk may lie where a copy is written to.
        let after_primary = primary_entries.checked_add(array_sectors(&copy)).ok_or(no_room)?;
        let units = units_in(copy.sector_bytes);
        let clear = copy.partitions.iter().all(|partition| {
            partition.first_lba >= after_primary * units && partition.last_lba < (furthest + 1) * units
        });
        if primary_entries < PRIMARY_ENTRIES || first < after_primary || first > last || !clear {
            return Err(no_room);
        }
        Ok(Self {
            copy,
            disk_sectors,
            primary_entries,
            usable: (first, last),
            backup_first: !from_backup,
            new: false,
        })
    }

    /// The partitions of the table, in the order of their numbers.
    pub fn partitions(&self) -> &[GptPartition] {
        &self.copy.partitions
    }

    /// Adds a partition and returns its number, which is the first one that
    /// is free. The number in `partition` does not matter.
    pub fn add(&mut self, partition: &GptPartition) -> Result<u32, TableError> {
        let units = units_in(self.copy.sector_bytes);
        let (first, end) = (partition.first_lba, partition.last_lba.checked_add(1).ok_or(TableError::OutsideOfDisk)?);
        if first >= end || first < self.usable.0 * units || end > (self.usable.1 + 1) * units {
            return Err(TableError::OutsideOfDisk);
        }
        if !first.is_multiple_of(units) || !end.is_multiple_of(units) {
            return Err(TableError::NotAligned);
        }
        let others = &self.copy.partitions;
        if others.iter().any(|other| first <= other.last_lba && other.first_lba < end) {
            return Err(TableError::Overlap);
        }
        // The numbers are in order, so the first one that is missing is the
        // first that is free.
        let index = (1..).zip(others).take_while(|&(number, other)| other.number == number).count();
        self.put(index, partition)?;
        let number = index as u32 + 1;
        self.copy.partitions.insert(index, GptPartition { number, ..partition.clone() });
        Ok(number)
    }

    /// Gives a partition another type, another identifier and another name: it has a new
    /// volume. Its number and its place stay, and what others have noted about it in its
    /// entry goes with the old volume.
    pub fn renew(&mut self, number: u32, type_guid: Guid, unique_guid: Guid, name: &str) -> Result<(), TableError> {
        let place = self.copy.partitions.iter().position(|partition| partition.number == number);
        let place = place.ok_or(TableError::NoSuchPartition)?;
        let renewed = GptPartition { type_guid, unique_guid, name: name.into(), ..self.copy.partitions[place].clone() };
        self.put(number as usize - 1, &renewed)?;
        self.copy.partitions[place] = renewed;
        Ok(())
    }

    /// Writes the entry with this place in the table, if what is in it can be there.
    fn put(&mut self, index: usize, partition: &GptPartition) -> Result<(), TableError> {
        let units = units_in(self.copy.sector_bytes);
        let mut others = self.copy.partitions.iter().filter(|other| other.number as usize != index + 1);
        let taken = others.any(|other| other.unique_guid == partition.unique_guid);
        if partition.type_guid == Guid::UNUSED || partition.unique_guid == Guid::UNUSED || taken {
            return Err(TableError::BadGuid);
        }
        let mut name = [0u8; field::NAME.end - field::NAME.start];
        for (index, unit) in partition.name.encode_utf16().enumerate() {
            let place = name.get_mut(index * 2..index * 2 + 2).ok_or(TableError::NameTooLong)?;
            place.copy_from_slice(&unit.to_le_bytes());
        }
        let entry_size = self.entry_size();
        let entry = self.copy.entries.chunks_exact_mut(entry_size).nth(index).ok_or(TableError::Full)?;
        entry.fill(0);
        entry[field::TYPE_GUID..][..16].copy_from_slice(&partition.type_guid.0);
        entry[field::UNIQUE_GUID..][..16].copy_from_slice(&partition.unique_guid.0);
        put_u64(entry, field::FIRST, partition.first_lba / units);
        put_u64(entry, field::LAST, (partition.last_lba + 1) / units - 1);
        entry[field::NAME].copy_from_slice(&name);
        Ok(())
    }

    /// Takes a partition out of the table. The others keep their numbers.
    pub fn remove(&mut self, number: u32) -> Result<(), TableError> {
        let partitions = &mut self.copy.partitions;
        let position = partitions.iter().position(|partition| partition.number == number);
        partitions.remove(position.ok_or(TableError::NoSuchPartition)?);
        let entry_size = self.entry_size();
        self.copy.entries[(number as usize - 1) * entry_size..][..entry_size].fill(0);
        Ok(())
    }

    /// The parts of the disk that belong to no partition: first sector and
    /// number of sectors of each, in units of 512 bytes and in the order they
    /// lie on the disk.
    pub fn free_runs(&self) -> Vec<(u64, u64)> {
        let units = units_in(self.copy.sector_bytes);
        let end = (self.usable.1 + 1) * units;
        let mut taken: Vec<(u64, u64)> =
            self.copy.partitions.iter().map(|partition| (partition.first_lba, partition.last_lba + 1)).collect();
        taken.push((end, end));
        taken.sort_unstable();
        let mut runs = Vec::new();
        let mut free_from = self.usable.0 * units;
        for (first, after) in taken {
            // A partition that others have made may lie behind the part that
            // the table says can be used.
            let first = first.min(end);
            if first > free_from {
                runs.push((free_from, first - free_from));
            }
            free_from = free_from.max(after);
        }
        runs
    }

    /// Writes the table to the disk, one copy after the other, and makes sure
    /// that each is on the medium before the next is begun.
    ///
    /// After a power cut the disk has the table it had before or this one.
    /// Only for a new table that takes the place of a damaged one, of which
    /// nothing but the backup copy was in order, this does not hold: then
    /// there may be none. A new table replaces whatever was in the first
    /// sector too; the first sector of a disk that has a table already is
    /// left alone.
    pub fn write<D: BlockDevice>(&self, device: &mut D) -> Result<(), BlockError> {
        let units = units_in(self.copy.sector_bytes);
        if device.sector_count() / units != self.disk_sectors {
            return Err(BlockError::OutOfRange);
        }
        let entries = self.whole_entries();
        for (entries_lba, this, other) in self.copies() {
            device.write(entries_lba * units, &entries)?;
            device.write(this * units, &self.header(entries_lba, this, other))?;
            device.flush()?;
        }
        if self.new {
            device.write(0, &self.protective_sector())?;
            device.flush()?;
        }
        Ok(())
    }

    /// Whether both copies are on the disk just as [`Self::write`] has written them. A disk
    /// that has less room than it says takes everything and gives back something else.
    pub fn is_on<D: BlockDevice>(&self, device: &mut D) -> Result<bool, BlockError> {
        let units = units_in(self.copy.sector_bytes);
        let mut has = |lba: u64, wanted: &[u8]| {
            let mut found = vec![0; wanted.len()];
            device.read(lba * units, &mut found).map(|()| found == wanted)
        };
        let entries = self.whole_entries();
        for (entries_lba, this, other) in self.copies() {
            if !has(entries_lba, &entries)? || !has(this, &self.header(entries_lba, this, other))? {
                return Ok(false);
            }
        }
        if self.new { has(0, &self.protective_sector()) } else { Ok(true) }
    }

    /// The entries as they are written: in whole sectors.
    fn whole_entries(&self) -> Vec<u8> {
        let mut entries = self.copy.entries.clone();
        entries.resize(entries.len().next_multiple_of(self.copy.header.len()), 0);
        entries
    }

    /// The two copies in the order they are written in: where the entries of each go, and
    /// where its header and the other one are.
    fn copies(&self) -> [(u64, u64, u64); 2] {
        let last = self.disk_sectors - 1;
        let primary = (self.primary_entries, PRIMARY_HEADER, last);
        let backup = (last - array_sectors(&self.copy), last, PRIMARY_HEADER);
        if self.backup_first { [backup, primary] } else { [primary, backup] }
    }

    fn entry_size(&self) -> usize {
        entry_size(&self.copy)
    }

    /// The header for one copy.
    fn header(&self, entries_lba: u64, this: u64, other: u64) -> Vec<u8> {
        let mut header = self.copy.header.clone();
        put_u64(&mut header, field::THIS_HEADER, this);
        put_u64(&mut header, field::OTHER_HEADER, other);
        put_u64(&mut header, field::FIRST_USABLE, self.usable.0);
        put_u64(&mut header, field::LAST_USABLE, self.usable.1);
        put_u64(&mut header, field::ENTRIES, entries_lba);
        put_u32(&mut header, field::ENTRIES_CHECKSUM, crc32(&self.copy.entries));
        let size = u32_at(&header, field::HEADER_SIZE) as usize;
        let checksum = header_checksum(&header[..size]);
        put_u32(&mut header, field::HEADER_CHECKSUM.start, checksum);
        header
    }

    /// The first sector of a disk with a new table. It says, in the way of
    /// older partition tables, that one partition has the whole disk, so that
    /// a program which knows only those does not take the disk for empty.
    fn protective_sector(&self) -> Vec<u8> {
        let mut sector = vec![0u8; self.copy.header.len()];
        let entry = &mut sector[446..462];
        // From the second sector of the first track to the end of what can be
        // said in cylinders, heads and sectors.
        entry[1..4].copy_from_slice(&[0x00, 0x02, 0x00]);
        entry[4] = PartitionKind::PROTECTIVE.0;
        entry[5..8].copy_from_slice(&[0xFF, 0xFF, 0xFF]);
        put_u32(entry, 8, PRIMARY_HEADER as u32);
        put_u32(entry, 12, u32::try_from(self.disk_sectors - 1).unwrap_or(u32::MAX));
        sector[SECTOR_SIZE - 2..SECTOR_SIZE].copy_from_slice(&[0x55, 0xAA]);
        sector
    }
}

fn entry_size(copy: &TableCopy) -> usize {
    u32_at(&copy.header, field::ENTRY_SIZE) as usize
}

/// Sectors that one copy of the entries takes.
fn array_sectors(copy: &TableCopy) -> u64 {
    copy.entries.len().div_ceil(copy.header.len()) as u64
}

/// The last sector in front of the backup copy, on a disk of `disk_sectors`
/// sectors; `None` if the disk has no room for one.
fn last_usable(copy: &TableCopy, disk_sectors: u64) -> Option<u64> {
    disk_sectors.checked_sub(array_sectors(copy) + 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::{MemoryDisk, Whole};
    use crate::gpt::{self, Gpt};

    const DISK: Guid = Guid::from_fields(0x11111111, 0x2222, 0x3333, [0x44, 0x44, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55]);

    /// A partition by its first sector and the one after its last, in units
    /// of 512 bytes.
    fn part(id: u8, first: u64, end: u64) -> GptPartition {
        GptPartition {
            number: 0,
            type_guid: Guid::BASIC_DATA,
            unique_guid: Guid([id; 16]),
            first_lba: first,
            last_lba: end - 1,
            name: format!("Partition {id}"),
        }
    }

    fn disk(mib: u64, sector_bytes: u32) -> MemoryDisk {
        MemoryDisk::new(mib * 2048).with_sectors_of(sector_bytes)
    }

    /// Reads a disk and returns the numbers and the names on it.
    fn names(gpt: &Gpt) -> Vec<(u32, &str)> {
        gpt.partitions.iter().map(|partition| (partition.number, partition.name.as_str())).collect()
    }

    /// The disk with one copy of the table made useless.
    fn without_copy(disk: &MemoryDisk, backup: bool) -> MemoryDisk {
        let mut disk = disk.clone();
        let sector_bytes = disk.native_sector_bytes() as usize;
        let place = if backup { disk.as_slice().len() - sector_bytes } else { sector_bytes };
        disk.as_mut_slice()[place..place + 8].fill(0);
        disk
    }

    #[test]
    fn a_new_table_has_the_bytes_that_sgdisk_writes() {
        // sgdisk 1.0.9 made the same table on disks of 64 MiB, the second one
        // a loop device with sectors of 4096 bytes:
        //
        //     sgdisk -a 1 -U 11111111-2222-3333-4444-555555555555
        //         -n 1:2048:67583   -t 1:C12A7328-F81F-11D2-BA4B-00A0C93EC93B
        //         -u 1:AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE -c "1:EFI System"
        //         -n 2:67584:131038 -t 2:EBD0A0A2-B9E5-4433-87C0-68B6B72699C7
        //         -u 2:01234567-89AB-CDEF-0123-456789ABCDEF -c "2:Dati è €"
        //
        // (the second with sectors 256 to 8447 and 8448 to 16378). These are
        // the sums of what stands from the second sector on to the end of the
        // entries, and of the backup copy with its header.
        for (sector_bytes, primary, backup) in [(512, 0xF6D2_01F8, 0xD1A7_7E30), (4096, 0xCAAD_BAD4, 0x0A77_B10D)] {
            let mut disk = disk(64, sector_bytes);
            let mut table = Table::new(&disk, DISK).unwrap();
            let (first, sectors) = table.free_runs()[0];
            let esp = GptPartition {
                number: 0,
                type_guid: Guid::EFI_SYSTEM,
                unique_guid: Guid::from_fields(0xAAAAAAAA, 0xBBBB, 0xCCCC, [0xDD, 0xDD, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE, 0xEE]),
                first_lba: 2048,
                last_lba: 67583,
                name: "EFI System".into(),
            };
            let data = GptPartition {
                number: 0,
                type_guid: Guid::BASIC_DATA,
                unique_guid: Guid::from_fields(0x01234567, 0x89AB, 0xCDEF, [0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF]),
                first_lba: 67584,
                last_lba: first + sectors - 1,
                name: "Dati \u{e8} \u{20ac}".into(),
            };
            assert_eq!(table.add(&esp), Ok(1));
            assert_eq!(table.add(&data), Ok(2));
            table.write(&mut disk).unwrap();
            let bytes = disk.as_slice();
            let sector = sector_bytes as usize;
            let array = 128 * 128;
            assert_eq!(crc32(&bytes[sector..2 * sector + array]), primary, "primary copy, {sector_bytes}");
            assert_eq!(crc32(&bytes[bytes.len() - sector - array..]), backup, "backup copy, {sector_bytes}");
            // The first sector, where sgdisk differs in how it gives the end
            // of the disk in cylinders, heads and sectors.
            let mut entry = [0u8; 16];
            entry.copy_from_slice(&bytes[446..462]);
            let count = (64 * 1024 * 1024 / sector_bytes - 1).to_le_bytes();
            assert_eq!(entry[..12], [0, 0, 2, 0, 0xEE, 0xFF, 0xFF, 0xFF, 1, 0, 0, 0]);
            assert_eq!(entry[12..], count);
            assert_eq!(bytes[510..512], [0x55, 0xAA]);
            assert!(bytes[..446].iter().chain(&bytes[462..510]).chain(&bytes[512..sector]).all(|&byte| byte == 0));

            let gpt = gpt::read(&mut disk).unwrap();
            assert_eq!((gpt.disk_guid, gpt.from_backup, gpt.sector_bytes), (DISK, false, sector_bytes));
            assert_eq!(gpt.partitions, [GptPartition { number: 1, ..esp }, GptPartition { number: 2, ..data }]);
            let backup = gpt::read(&mut without_copy(&disk, false)).unwrap();
            assert!(backup.from_backup);
            assert_eq!(backup.partitions, gpt.partitions);
            let older = crate::mbr::read(&mut Whole::new(disk).unwrap()).unwrap();
            assert_eq!(older[0].kind, PartitionKind::PROTECTIVE);
        }
    }

    #[test]
    fn a_table_that_is_not_on_the_disk_as_written_is_noticed() {
        let mut disk = disk(16, 512);
        let mut table = Table::new(&disk, DISK).unwrap();
        table.add(&part(1, 2048, 4096)).unwrap();
        assert_eq!(table.is_on(&mut disk), Ok(false));
        table.write(&mut disk).unwrap();
        assert_eq!(table.is_on(&mut disk), Ok(true));
        let last = disk.sector_count() - 1;
        // The first sector, the header and the entries of the first copy, those of the second.
        for sector in [0, 1, 2, last, last - 32] {
            let mut data = vec![0; 512];
            disk.read(sector, &mut data).unwrap();
            data[440] ^= 1;
            disk.write(sector, &data).unwrap();
            assert_eq!(table.is_on(&mut disk), Ok(false), "{sector}");
            data[440] ^= 1;
            disk.write(sector, &data).unwrap();
        }
        assert_eq!(table.is_on(&mut disk), Ok(true));
    }

    #[test]
    fn a_partition_is_renewed_where_it_is() {
        for sector_bytes in [512, 4096] {
            let mut disk = disk(16, sector_bytes);
            let mut table = Table::new(&disk, DISK).unwrap();
            for partition in [part(1, 2048, 4096), part(2, 4096, 6144), part(3, 8192, 10240)] {
                table.add(&partition).unwrap();
            }
            table.remove(1).unwrap();
            table.write(&mut disk).unwrap();
            // An attribute that somebody has set belongs to the volume that was there.
            let mut table = Table::read(&mut disk).unwrap();
            table.copy.entries[2 * MIN_ENTRY_SIZE + 48] = 4;
            table.renew(3, Guid::DUFFOS_DATA, Guid([9; 16]), "Photos \u{e8}").unwrap();
            table.write(&mut disk).unwrap();
            let gpt = gpt::read(&mut disk).unwrap();
            assert_eq!(names(&gpt), [(2, "Partition 2"), (3, "Photos \u{e8}")]);
            let renewed = &gpt.partitions[1];
            assert_eq!((renewed.first_lba, renewed.last_lba), (8192, 10239));
            assert_eq!((renewed.type_guid, renewed.unique_guid), (Guid::DUFFOS_DATA, Guid([9; 16])));
            assert_eq!(gpt.partitions, table.partitions());
            assert_eq!(Table::read(&mut disk).unwrap().copy.entries[2 * MIN_ENTRY_SIZE + 48], 0);

            // It can keep its own identifier, but not take that of another one.
            let mut table = Table::read(&mut disk).unwrap();
            let before = table.partitions().to_vec();
            assert_eq!(table.renew(3, Guid::BASIC_DATA, Guid([2; 16]), "x"), Err(TableError::BadGuid));
            assert_eq!(table.renew(3, Guid::BASIC_DATA, Guid::UNUSED, "x"), Err(TableError::BadGuid));
            assert_eq!(table.renew(3, Guid::BASIC_DATA, Guid([7; 16]), &"x".repeat(37)), Err(TableError::NameTooLong));
            assert_eq!(table.renew(1, Guid::BASIC_DATA, Guid([7; 16]), "x"), Err(TableError::NoSuchPartition));
            assert_eq!(table.partitions(), before);
            assert_eq!(table.renew(3, Guid::BASIC_DATA, Guid([9; 16]), &"x".repeat(36)), Ok(()));
        }
    }

    #[test]
    fn partitions_come_and_go() {
        for sector_bytes in [512, 4096] {
            let mut disk = disk(16, sector_bytes);
            // 16384 bytes of entries at each end, a header, and in front the
            // protective sector.
            let own = sector_bytes as u64 / 512;
            let (first, end) = (32 + 2 * own, 16 * 2048 - 32 - own);
            let mut table = Table::new(&disk, DISK).unwrap();
            assert_eq!(table.free_runs(), [(first, end - first)]);
            assert_eq!(table.add(&part(1, 2048, 4096)), Ok(1));
            assert_eq!(table.add(&part(2, 8192, 9216)), Ok(2));
            assert_eq!(table.add(&part(3, 4096, 6144)), Ok(3));
            assert_eq!(table.free_runs(), [(first, 2048 - first), (6144, 2048), (9216, end - 9216)]);
            table.write(&mut disk).unwrap();
            assert_eq!(names(&gpt::read(&mut disk).unwrap()), [(1, "Partition 1"), (2, "Partition 2"), (3, "Partition 3")]);

            let mut table = Table::read(&mut disk).unwrap();
            assert_eq!(table.partitions().len(), 3);
            assert_eq!(table.remove(2), Ok(()));
            assert_eq!(table.remove(2), Err(TableError::NoSuchPartition));
            assert_eq!(table.remove(0), Err(TableError::NoSuchPartition));
            assert_eq!(table.free_runs(), [(first, 2048 - first), (6144, end - 6144)]);
            // The number that has become free is given out again, and the
            // rest keep theirs. The partition fills the free part to its end.
            assert_eq!(table.add(&part(4, 6144, end)), Ok(2));
            assert_eq!(table.add(&part(5, first, 2048)), Ok(4));
            assert_eq!(table.free_runs(), []);
            table.write(&mut disk).unwrap();
            let gpt = gpt::read(&mut disk).unwrap();
            assert_eq!(
                names(&gpt),
                [(1, "Partition 1"), (2, "Partition 4"), (3, "Partition 3"), (4, "Partition 5")]
            );
            assert_eq!((gpt.partitions[1].first_lba, gpt.partitions[1].last_lba), (6144, end - 1));
            assert_eq!(gpt.partitions, table.partitions());
        }
    }

    #[test]
    fn what_cannot_be_added() {
        let disk = disk(16, 4096);
        let mut table = Table::new(&disk, DISK).unwrap();
        let end = 16 * 2048 - 40;
        table.add(&part(1, 2048, 4096)).unwrap();
        let mut refused = |partition: GptPartition| table.add(&partition).unwrap_err();
        // Where the two copies of the table are, and beyond the disk.
        assert_eq!(refused(part(2, 40, 1024)), TableError::OutsideOfDisk);
        assert_eq!(refused(part(2, 8192, end + 8)), TableError::OutsideOfDisk);
        assert_eq!(refused(part(2, u64::MAX - 8, u64::MAX)), TableError::OutsideOfDisk);
        assert_eq!(refused(GptPartition { last_lba: u64::MAX, ..part(2, 8192, 9000) }), TableError::OutsideOfDisk);
        assert_eq!(refused(GptPartition { last_lba: 8191, ..part(2, 8192, 9000) }), TableError::OutsideOfDisk);
        // Not on the sectors of 4096 bytes.
        assert_eq!(refused(part(2, 8193, 9216)), TableError::NotAligned);
        assert_eq!(refused(part(2, 8192, 9217)), TableError::NotAligned);
        for (first, last) in [(2048, 4096), (1024, 2056), (4088, 8192), (1024, 8192), (2056, 4088)] {
            assert_eq!(refused(part(2, first, last)), TableError::Overlap, "{first} to {last}");
        }
        assert_eq!(refused(part(1, 8192, 9216)), TableError::BadGuid, "the identifier is taken");
        assert_eq!(refused(part(0, 8192, 9216)), TableError::BadGuid, "that is no identifier");
        assert_eq!(refused(GptPartition { type_guid: Guid::UNUSED, ..part(2, 8192, 9216) }), TableError::BadGuid);
        assert_eq!(refused(GptPartition { name: "x".repeat(37), ..part(2, 8192, 9216) }), TableError::NameTooLong);
        // Nothing of all that is in the table, and there is room for more.
        assert_eq!(table.partitions().len(), 1);
        assert_eq!(table.add(&GptPartition { name: "x".repeat(36), ..part(2, 8192, 9216) }), Ok(2));
        for number in 3..=128u8 {
            let first = 9216 + number as u64 * 8;
            assert_eq!(table.add(&part(number, first, first + 8)), Ok(number as u32));
        }
        assert_eq!(table.add(&part(200, 16384, 16392)), Err(TableError::Full));
    }

    #[test]
    fn disks_too_small() {
        for (sector_bytes, smallest) in [(512, 68), (4096, 12)] {
            let units = sector_bytes as u64 / 512;
            for sectors in 0..smallest + 10 {
                let mut disk = MemoryDisk::new(sectors * units).with_sectors_of(sector_bytes);
                let table = Table::new(&disk, DISK);
                assert_eq!(table.is_ok(), sectors >= smallest, "{sectors} sectors of {sector_bytes}");
                let Ok(table) = table else {
                    assert_eq!(table.unwrap_err(), TableError::DiskTooSmall);
                    continue;
                };
                assert_eq!(table.free_runs().iter().map(|run| run.1).sum::<u64>(), (sectors - smallest + 1) * units);
                table.write(&mut disk).unwrap();
                assert!(gpt::read(&mut disk).is_ok());
            }
        }
        // A table goes back to the disk it was read from, not to another.
        let table = Table::new(&disk(16, 512), DISK).unwrap();
        assert_eq!(table.write(&mut disk(17, 512)), Err(BlockError::OutOfRange));
    }

    #[test]
    fn what_others_have_written_stays() {
        // A table of another make: longer entries with more in them than
        // this module knows, marks on a partition, a longer header, and
        // fewer sectors for use than there could be.
        let mut disk = disk(16, 512);
        let mut foreign = Table::new(&disk, DISK).unwrap();
        foreign.copy.entries = vec![0; 64 * 256];
        put_u32(&mut foreign.copy.header, field::ENTRY_COUNT, 64);
        put_u32(&mut foreign.copy.header, field::ENTRY_SIZE, 256);
        put_u32(&mut foreign.copy.header, field::HEADER_SIZE, 100);
        foreign.copy.header[92..100].copy_from_slice(b"theirown");
        foreign.usable = (2048, 30_000);
        foreign.add(&part(1, 2048, 4096)).unwrap();
        foreign.add(&part(2, 4096, 6144)).unwrap();
        for (place, byte) in foreign.copy.entries[256 + 128..512].iter_mut().zip(0u8..) {
            *place = byte;
        }
        // The marks, and a type that is known to nobody.
        foreign.copy.entries[256 + 48..256 + 56].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 0x80]);
        foreign.copy.entries[256..272].fill(0x77);
        foreign.write(&mut disk).unwrap();
        disk.write(0, &[0xB0; 512]).unwrap();

        let mut table = Table::read(&mut disk).unwrap();
        assert_eq!(table.partitions()[1].type_guid, Guid([0x77; 16]));
        assert_eq!(table.free_runs(), [(6144, 30_001 - 6144)]);
        table.remove(1).unwrap();
        assert_eq!(table.add(&part(3, 8192, 9000)), Ok(1));
        assert_eq!(table.add(&part(4, 9000, 9001)), Ok(3));
        table.write(&mut disk).unwrap();

        let table = Table::read(&mut disk).unwrap();
        assert_eq!(table.copy.entries[256..512], foreign.copy.entries[256..512]);
        assert_eq!(table.copy.header[92..100], *b"theirown");
        assert_eq!(table.usable, (2048, 30_000));
        assert_eq!(table.partitions().len(), 3);
        // The program in the first sector starts the other system.
        assert!(disk.as_slice()[..512].iter().all(|&byte| byte == 0xB0));
    }

    /// What was asked of a disk: writes, and flushes.
    struct Recorded {
        inner: MemoryDisk,
        /// The writes up to each flush.
        groups: Vec<Vec<(u64, Vec<u8>)>>,
    }

    impl BlockDevice for Recorded {
        fn sector_count(&self) -> u64 {
            self.inner.sector_count()
        }

        fn native_sector_bytes(&self) -> u32 {
            self.inner.native_sector_bytes()
        }

        fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
            self.inner.read(lba, buffer)
        }

        fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
            self.groups.last_mut().unwrap().push((lba, data.to_vec()));
            self.inner.write(lba, data)
        }

        fn flush(&mut self) -> Result<(), BlockError> {
            self.groups.push(Vec::new());
            Ok(())
        }
    }

    /// Every state the disk can be in after a power cut while `table` is
    /// written: of what came after the last flush each write may have been
    /// carried out, or not, or up to any of its sectors, in any order.
    fn states_after_a_cut(disk: &MemoryDisk, table: &Table) -> Vec<MemoryDisk> {
        let mut recorded = Recorded { inner: disk.clone(), groups: vec![Vec::new()] };
        table.write(&mut recorded).unwrap();
        assert_eq!(recorded.groups.pop(), Some(Vec::new()), "the last write is followed by a flush");
        let mut states = Vec::new();
        let mut before = disk.clone();
        for group in &recorded.groups {
            let native = disk.native_sector_bytes() as usize;
            let choices: usize = group.iter().map(|(_, data)| data.len() / native + 1).product();
            for mut choice in 0..choices {
                let mut state = before.clone();
                for (lba, data) in group {
                    let sectors = data.len() / native + 1;
                    state.write(*lba, &data[..choice % sectors * native]).unwrap();
                    choice /= sectors;
                }
                states.push(state);
            }
            for (lba, data) in group {
                before.write(*lba, data).unwrap();
            }
        }
        assert!(before.as_slice() == recorded.inner.as_slice());
        states
    }

    #[test]
    fn a_power_cut_leaves_the_old_table_or_the_new_one() {
        for sector_bytes in [512, 4096] {
            let mut disk = disk(4, sector_bytes);
            let mut old = Table::new(&disk, DISK).unwrap();
            old.add(&part(1, 2048, 4096)).unwrap();
            // An empty disk: there is no table, or there is this one.
            for state in states_after_a_cut(&disk, &old) {
                match gpt::read(&mut Whole::new(state).unwrap()) {
                    Ok(gpt) => assert_eq!(gpt.partitions, old.partitions()),
                    Err(error) => assert_eq!(error, GptError::NoTable),
                }
            }
            old.write(&mut disk).unwrap();

            // A change, on a disk with both copies, or with one of them. The
            // one that is in order is never written to first.
            for start in [disk.clone(), without_copy(&disk, false), without_copy(&disk, true)] {
                let mut new = Table::read(&mut start.clone()).unwrap();
                new.add(&part(2, 1024, 2048)).unwrap();
                let states = states_after_a_cut(&start, &new);
                // For each copy the sectors of the entries and the header.
                let array = 16384 / sector_bytes as usize;
                assert_eq!(states.len(), 2 * (array + 1) * 2);
                let mut seen = [0, 0];
                for mut state in states {
                    let gpt = gpt::read(&mut state).unwrap();
                    seen[gpt.partitions.len() - 1] += 1;
                    let expected = if gpt.partitions.len() == 1 { old.partitions() } else { new.partitions() };
                    assert_eq!(gpt.partitions, expected);
                }
                assert!(seen.iter().all(|&count| count > 0), "{seen:?}");
                // Written to the end, both copies are there.
                let mut done = start.clone();
                new.write(&mut done).unwrap();
                for backup in [false, true] {
                    assert_eq!(gpt::read(&mut without_copy(&done, backup)).unwrap().partitions, new.partitions());
                }
            }

            // A new table in place of the old one.
            let mut fresh = Table::new(&disk, Guid([9; 16])).unwrap();
            fresh.add(&part(7, 512, 5000)).unwrap();
            for mut state in states_after_a_cut(&disk, &fresh) {
                let gpt = gpt::read(&mut state).unwrap();
                let expected = if gpt.disk_guid == DISK { &old } else { &fresh };
                assert_eq!(gpt.partitions, expected.partitions());
            }
        }
    }

    #[test]
    fn a_new_table_leaves_nothing_of_one_for_other_sectors() {
        // The disk had a table that counted in sectors of another size, from
        // the time it was in another case, or an image that was copied to it.
        for (old_bytes, new_bytes) in [(512, 4096), (4096, 512)] {
            let mut disk = disk(4, old_bytes);
            let mut old = Table::new(&disk, DISK).unwrap();
            old.add(&part(1, 2048, 4096)).unwrap();
            old.write(&mut disk).unwrap();
            let mut disk = disk.with_sectors_of(new_bytes);
            let mut new = Table::new(&disk, Guid([9; 16])).unwrap();
            new.add(&part(2, 1024, 4096)).unwrap();
            for state in states_after_a_cut(&disk, &new) {
                let gpt = gpt::read(&mut Whole::new(state).unwrap()).unwrap();
                let expected = if gpt.sector_bytes == old_bytes { &old } else { &new };
                assert_eq!(gpt.partitions, expected.partitions());
            }
            new.write(&mut disk).unwrap();
            let bytes = disk.as_slice();
            let signs = bytes.windows(8).filter(|window| *window == field::SIGNATURE).count();
            assert_eq!(signs, 2);
        }
    }

    #[test]
    fn a_disk_that_has_grown_can_be_used_to_its_end() {
        for sector_bytes in [512, 4096] {
            let own = sector_bytes as u64 / 512;
            let mut small = disk(8, sector_bytes);
            let mut table = Table::new(&small, DISK).unwrap();
            table.add(&part(1, 2048, 4096)).unwrap();
            table.write(&mut small).unwrap();

            let mut bytes = small.clone().into_vec();
            bytes.resize(16 * 1024 * 1024, 0);
            let mut large = MemoryDisk::from_vec(bytes).with_sectors_of(sector_bytes);
            let mut table = Table::read(&mut large).unwrap();
            let end = 16 * 2048 - 32 - own;
            assert_eq!(table.free_runs().last(), Some(&(4096, end - 4096)));
            table.add(&part(2, 4096, end)).unwrap();
            for mut state in states_after_a_cut(&large, &table) {
                assert!(gpt::read(&mut state).is_ok());
            }
            table.write(&mut large).unwrap();
            assert_eq!(gpt::read(&mut without_copy(&large, false)).unwrap().partitions, table.partitions());
            // From now on it is a table like any other.
            assert_eq!(Table::read(&mut large).unwrap().usable.1, end / own - 1);

            // A disk that is smaller than the table says: the partition is
            // still on it, but the backup copy would lie on the partition.
            let cut = (4096 + 8) * 512;
            let mut shrunk = MemoryDisk::from_vec(small.clone().into_vec()[..cut].to_vec()).with_sectors_of(sector_bytes);
            assert_eq!(gpt::read(&mut shrunk).unwrap().partitions.len(), 1);
            assert!(matches!(Table::read(&mut shrunk), Err(GptError::Corrupt(_))));
        }
    }

    #[test]
    fn a_table_for_other_sectors_stays_one() {
        // Written for sectors of 512 bytes, changed on a disk with larger
        // ones: it goes on counting in 512.
        let mut disk = disk(4, 512);
        let mut table = Table::new(&disk, DISK).unwrap();
        table.add(&part(1, 2048, 4096)).unwrap();
        table.write(&mut disk).unwrap();
        let mut whole = Whole::new(disk.with_sectors_of(4096)).unwrap();
        let mut table = Table::read(&mut whole).unwrap();
        table.add(&part(2, 1027, 1031)).unwrap();
        table.write(&mut whole).unwrap();
        let gpt = gpt::read(&mut whole).unwrap();
        assert_eq!((gpt.sector_bytes, gpt.partitions.len()), (512, 2));
        assert_eq!(gpt.partitions[1].first_lba, 1027);
    }

    #[test]
    fn no_table_is_written_over_a_partition() {
        // Partitions that others have put where a copy of the table goes.
        for (first, last) in [(20, 40), (8192 - 40, 8192 - 30)] {
            let mut disk = disk(4, 512);
            let mut table = Table::new(&disk, DISK).unwrap();
            table.add(&part(1, 2048, 4096)).unwrap();
            put_u64(&mut table.copy.entries, field::FIRST, first);
            put_u64(&mut table.copy.entries, field::LAST, last);
            table.write(&mut disk).unwrap();
            assert_eq!(gpt::read(&mut disk).unwrap().partitions.len(), 1);
            assert!(matches!(Table::read(&mut disk), Err(GptError::Corrupt(_))), "{first} to {last}");
        }
        // The first sector for use lies among the entries.
        let mut disk = disk(4, 512);
        let mut table = Table::new(&disk, DISK).unwrap();
        table.usable.0 = 10;
        table.write(&mut disk).unwrap();
        assert!(matches!(Table::read(&mut disk), Err(GptError::Corrupt(_))));
    }

    #[test]
    fn a_table_with_any_numbers_does_no_harm() {
        // Tables whose checksums are right and whose numbers are not: the
        // places in the headers, the sizes, and where the partitions are.
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut random = |below: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 16) % below
        };
        let mut taken_as_they_are = 0;
        for round in 0..6000 {
            let sector_bytes = if round % 2 == 0 { 512 } else { 4096 };
            let units = units_in(sector_bytes);
            let mut disk = disk(1, sector_bytes);
            let sectors = disk.sector_count() / units;
            let number = |random: &mut dyn FnMut(u64) -> u64| match random(8) {
                0 => 0,
                1 => u64::MAX - random(3),
                2 => u64::MAX / units - random(2),
                3 => sectors - random(40).min(sectors),
                4 => random(40),
                _ => random(sectors),
            };
            let mut table = Table::new(&disk, DISK).unwrap();
            for id in 1..=random(4) as u8 {
                let first = 64 + id as u64 * 256;
                table.add(&part(id, first, first + 8 * (1 + random(30)))).unwrap();
            }
            for _ in 0..random(3) {
                let entry = random(5) as usize * 128;
                let field = if random(2) == 0 { field::FIRST } else { field::LAST };
                put_u64(&mut table.copy.entries, entry + field, number(&mut random));
            }
            table.write(&mut disk).unwrap();
            // The headers, each signed again.
            for place in [units, (sectors - 1) * units] {
                let mut header = vec![0; sector_bytes as usize];
                disk.read(place, &mut header).unwrap();
                for _ in 0..random(3) {
                    let field = [field::OTHER_HEADER, field::FIRST_USABLE, field::LAST_USABLE, field::ENTRIES];
                    put_u64(&mut header, field[random(4) as usize], number(&mut random));
                }
                if random(4) == 0 {
                    // Fewer entries than there were, none, or longer ones.
                    let (count, size) = [(1, 128), (0, 128), (64, 256), (4, 136)][random(4) as usize];
                    put_u32(&mut header, field::ENTRY_COUNT, count);
                    put_u32(&mut header, field::ENTRY_SIZE, size);
                    let start = u64_at(&header, field::ENTRIES).saturating_mul(sector_bytes as u64) as usize;
                    let array = disk.as_slice().get(start..).and_then(|rest| rest.get(..(count * size) as usize));
                    let sum = array.map_or(0, crc32);
                    put_u32(&mut header, field::ENTRIES_CHECKSUM, sum);
                }
                let checksum = header_checksum(&header[..MIN_HEADER_SIZE]);
                put_u32(&mut header, field::HEADER_CHECKSUM.start, checksum);
                disk.write(place, &header).unwrap();
            }

            let seen = gpt::read(&mut disk);
            let Ok(mut table) = Table::read(&mut disk) else {
                continue;
            };
            taken_as_they_are += 1;
            assert_eq!(table.partitions(), seen.unwrap().partitions);
            // Everything that is said to be free can be used, and what is
            // written then reads back without having touched a partition.
            let own: Vec<_> = table.partitions().iter().map(|partition| (partition.first_lba, partition.last_lba)).collect();
            for (index, &(first, last)) in own.iter().enumerate() {
                let length = ((last - first + 1) * 512) as usize;
                disk.as_mut_slice()[first as usize * 512..][..length].fill(0xA0 + index as u8);
            }
            for (id, (first, count)) in (100..).zip(table.free_runs()) {
                match table.add(&part(id, first, first + count)) {
                    Ok(_) => {}
                    Err(error) => assert_eq!(error, TableError::Full, "{first} and {count} sectors"),
                }
            }
            let expected = table.partitions().to_vec();
            let overlapping = own.iter().enumerate().any(|(index, a)| own[..index].iter().any(|b| a.0 <= b.1 && b.0 <= a.1));
            table.write(&mut disk).unwrap();
            for backup in [false, true] {
                assert_eq!(gpt::read(&mut without_copy(&disk, backup)).unwrap().partitions, expected);
            }
            for (index, &(first, last)) in own.iter().enumerate().filter(|_| !overlapping) {
                let bytes = &disk.as_slice()[first as usize * 512..(last as usize + 1) * 512];
                assert!(bytes.iter().all(|&byte| byte == 0xA0 + index as u8), "a partition was written over");
            }
        }
        assert!(taken_as_they_are > 500, "{taken_as_they_are}");
    }

    #[test]
    fn a_damaged_primary_copy_is_put_in_order() {
        for sector_bytes in [512, 4096] {
            let sector = sector_bytes as usize;
            let mut sound = disk(4, sector_bytes);
            let mut table = Table::new(&sound, DISK).unwrap();
            table.add(&part(1, 2048, 4096)).unwrap();
            table.write(&mut sound).unwrap();
            let damaged = |place: usize, length: usize| {
                let mut disk = sound.clone();
                disk.as_mut_slice()[place..place + length].fill(0xA5);
                disk
            };
            let restore = |disk: &mut MemoryDisk| restore_primary(&mut Whole::new(disk).unwrap());
            // The header, a byte of it, an entry, and all of the copy.
            for (place, length) in [(sector, sector), (sector + 60, 1), (2 * sector + 40, 4), (sector, sector + 16384)] {
                let mut disk = damaged(place, length);
                assert!(gpt::read(&mut disk).unwrap().from_backup);
                // At every moment there is the same table.
                for mut state in states_after_a_cut(&disk, &Table::read(&mut disk.clone()).unwrap()) {
                    assert_eq!(gpt::read(&mut state).unwrap().partitions, table.partitions());
                }
                assert_eq!(restore(&mut disk), Ok(()));
                assert!(disk.as_slice() == sound.as_slice());
                // The second time there is nothing to do.
                let writes = disk.writes;
                assert_eq!(restore(&mut disk), Ok(()));
                assert_eq!(disk.writes, writes);
            }
            // The first sector is nobody's business here, and a disk that has
            // lost it as well gets its table all the same.
            let mut disk = damaged(sector, sector);
            disk.as_mut_slice()[..sector].fill(0);
            assert_eq!(restore(&mut disk), Ok(()));
            assert!(disk.as_slice()[..sector].iter().all(|&byte| byte == 0));
            assert!(disk.as_slice()[sector..] == sound.as_slice()[sector..]);
        }
    }

    #[test]
    fn a_table_that_was_left_over_is_not_put_back() {
        let mut sound = disk(4, 512);
        let mut table = Table::new(&sound, DISK).unwrap();
        table.add(&part(1, 2048, 4096)).unwrap();
        table.write(&mut sound).unwrap();
        // One entry of an older table, of this kind.
        let with_entry = |number: usize, kind: u8, first: u32, sectors: u32| {
            let mut disk = without_copy(&sound, false);
            let entry = &mut disk.as_mut_slice()[446 + number * 16..][..16];
            entry[4] = kind;
            put_u32(entry, 8, first);
            put_u32(entry, 12, sectors);
            disk
        };
        let refused = |mut disk: MemoryDisk, expected: RestoreError| {
            let (before, writes) = (disk.as_slice().to_vec(), disk.writes);
            assert_eq!(restore_primary(&mut disk), Err(expected));
            assert_eq!(disk.writes, writes);
            assert!(disk.as_slice() == before);
        };
        // The disk was divided anew in the older way, or so that no part of it
        // makes sense here.
        refused(with_entry(0, 0x83, 63, 4000), RestoreError::SomethingElse);
        refused(with_entry(0, 0x83, 63, 40_000), RestoreError::SomethingElse);
        // Both tables at once, for a system that knows the older one alone.
        let mut both = with_entry(1, 0x0C, 2048, 2048);
        assert_eq!(restore_primary(&mut both), Ok(()));
        assert!(!gpt::read(&mut both).unwrap().from_backup);

        // The whole disk is one volume now.
        let mut volume = without_copy(&sound, false);
        volume.as_mut_slice()[..512].copy_from_slice(&crate::fat32::bpb::tests::boot_sector(8000, 1));
        refused(volume, RestoreError::SomethingElse);
        // The backup copy cannot be used either, or a partition is where the
        // primary one goes.
        refused(without_copy(&without_copy(&sound, false), true), RestoreError::Table(GptError::NoTable));
        let mut in_the_way = Table::read(&mut sound.clone()).unwrap();
        put_u64(&mut in_the_way.copy.entries, field::FIRST, 20);
        let mut disk = disk(4, 512);
        in_the_way.write(&mut disk).unwrap();
        refused(without_copy(&disk, false), RestoreError::Table(GptError::Corrupt("no room for the two copies")));
    }

    #[test]
    fn a_disk_that_cannot_read_its_table_gets_none() {
        /// Fails for one sector, or for all writes.
        struct Bad(MemoryDisk, Option<u64>);

        impl BlockDevice for Bad {
            fn sector_count(&self) -> u64 {
                self.0.sector_count()
            }

            fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
                let end = lba + (buffer.len() / SECTOR_SIZE) as u64;
                match self.1 {
                    Some(bad) if (lba..end).contains(&bad) => Err(BlockError::DeviceError),
                    _ => self.0.read(lba, buffer),
                }
            }

            fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
                if self.1.is_none() { Err(BlockError::DeviceError) } else { self.0.write(lba, data) }
            }

            fn flush(&mut self) -> Result<(), BlockError> {
                self.0.flush()
            }
        }

        let mut sound = disk(4, 512);
        let mut table = Table::new(&sound, DISK).unwrap();
        table.add(&part(1, 2048, 4096)).unwrap();
        table.write(&mut sound).unwrap();
        let writes = sound.writes;
        for bad in [Some(1), Some(5), None] {
            let mut disk = Bad(without_copy(&sound, false), bad);
            if bad == Some(5) {
                // Not the header: that one is in order, an entry cannot be read.
                disk.0 = sound.clone();
            }
            assert!(gpt::read(&mut disk).unwrap().from_backup);
            assert_eq!(restore_primary(&mut disk), Err(RestoreError::Disk(BlockError::DeviceError)));
            assert_eq!(disk.0.writes, writes);
        }
    }

    #[test]
    fn disk_errors_are_passed_on() {
        let mut disk = disk(4, 512);
        let table = Table::new(&disk, DISK).unwrap();
        disk.fail_with = Some(BlockError::DeviceError);
        assert_eq!(table.write(&mut disk), Err(BlockError::DeviceError));
        assert_eq!(Table::read(&mut disk).unwrap_err(), GptError::Disk(BlockError::DeviceError));
    }
}
