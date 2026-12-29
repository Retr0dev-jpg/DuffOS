//! GUID partition table.
//!
//! The primary table at LBA 1 is used if it is valid; otherwise the backup
//! table in the last sector of the disk. Both the header and the entry array
//! carry a CRC-32, which is verified.
//!
//! A table counts in sectors of the disk it was made on, and its header is
//! in the second of them. Everything that leaves this module is in units of
//! 512 bytes, as every address in this crate is.
//!
//! [`read`] is for whoever wants to know what is on a disk. [`Table`] is for
//! making a table and for changing one, and [`restore_primary`] for putting a
//! damaged one in order.

mod write;

pub use write::{RestoreError, Table, TableError, restore_primary};
use write::begins_with_something_else;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;
use core::str::FromStr;

use crate::block::{BlockDevice, BlockError, LARGEST_SECTOR, SECTOR_SIZE, units_in};
use crate::bytes::{u32_at, u64_at};
use crate::crc::{Crc32, crc32};
use crate::mbr;
use crate::memory::zeros;
use crate::probe::{self, Content};

/// A GUID in its on-disk (mixed-endian) byte order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Guid(pub [u8; 16]);

impl Guid {
    /// Builds a GUID from the groups of its usual text form
    /// `aaaaaaaa-bbbb-cccc-dddd-dddddddddddd`.
    pub const fn from_fields(a: u32, b: u16, c: u16, d: [u8; 8]) -> Self {
        let a = a.to_le_bytes();
        let b = b.to_le_bytes();
        let c = c.to_le_bytes();
        Self([
            a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7],
        ])
    }

    /// Marks an unused partition entry.
    pub const UNUSED: Self = Self([0; 16]);
    /// EFI System Partition.
    pub const EFI_SYSTEM: Self = Self::from_fields(0xC12A7328, 0xF81F, 0x11D2, [0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B]);
    /// Basic data partition (the type FAT volumes normally have).
    pub const BASIC_DATA: Self = Self::from_fields(0xEBD0A0A2, 0xB9E5, 0x4433, [0x87, 0xC0, 0x68, 0xB6, 0xB7, 0x26, 0x99, 0xC7]);
    /// The volume of DuffOS where it has a file system of its own, or is
    /// encrypted. Windows offers to format a basic data partition that it
    /// cannot read, so such a volume does not call itself one. A volume with
    /// FAT32 stays [`Self::BASIC_DATA`].
    pub const DUFFOS_DATA: Self = Self::from_fields(0xD0FF0500, 0x5C21, 0x4D1F, [0x80, 0x21, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
    /// DuffOS's own type for the partition that holds memory of programs
    /// ([`crate::swap`]).
    pub const DUFFOS_SWAP: Self = Self::from_fields(0xD0FF0500, 0x5C20, 0x4D1F, [0x80, 0x20, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
}

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = &self.0;
        write!(
            f,
            "{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
            b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
        )
    }
}

/// The usual text form, as [`fmt::Display`] writes it; small letters will do.
impl FromStr for Guid {
    type Err = NotAGuid;

    fn from_str(text: &str) -> Result<Self, NotAGuid> {
        // Which byte each two digits are. The first three groups are numbers,
        // and those have their lowest byte first on a disk.
        const ORDER: [usize; 16] = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
        const DASHES: [usize; 4] = [8, 13, 18, 23];
        let text = text.as_bytes();
        if text.len() != 36 || DASHES.iter().any(|&dash| text[dash] != b'-') {
            return Err(NotAGuid);
        }
        let mut digits = (0..text.len())
            .filter(|at| !DASHES.contains(at))
            .map(|at| (text[at] as char).to_digit(16).map(|digit| digit as u8));
        let mut guid = [0; 16];
        for byte in ORDER {
            let (Some(Some(high)), Some(Some(low))) = (digits.next(), digits.next()) else {
                return Err(NotAGuid);
            };
            guid[byte] = high << 4 | low;
        }
        Ok(Self(guid))
    }
}

/// What was to be read is not the text form of a GUID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotAGuid;

impl fmt::Debug for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// One used entry of the partition table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GptPartition {
    /// Position in the table, counted from 1.
    pub number: u32,
    pub type_guid: Guid,
    pub unique_guid: Guid,
    /// First sector of the partition, in units of 512 bytes.
    pub first_lba: u64,
    /// Last sector of the partition (inclusive), in units of 512 bytes.
    pub last_lba: u64,
    pub name: String,
}

impl GptPartition {
    /// Size of the partition in sectors of 512 bytes.
    pub fn sectors(&self) -> u64 {
        self.last_lba - self.first_lba + 1
    }

    /// A short description of the partition type.
    pub fn type_name(&self) -> &'static str {
        if self.type_guid == Guid::EFI_SYSTEM {
            "EFI system partition"
        } else if self.type_guid == Guid::BASIC_DATA {
            "basic data partition"
        } else if self.type_guid == Guid::DUFFOS_DATA {
            "DuffOS data partition"
        } else if self.type_guid == Guid::DUFFOS_SWAP {
            "DuffOS swap partition"
        } else {
            "partition of another type"
        }
    }
}

/// A parsed partition table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gpt {
    pub disk_guid: Guid,
    pub partitions: Vec<GptPartition>,
    /// Whether the backup table had to be used because the primary is damaged.
    pub from_backup: bool,
    /// The size of the sectors the table counts in. It is not that of the
    /// disk if the table was written through another adapter, one that makes
    /// the sectors of the disk look larger or smaller than they are.
    pub sector_bytes: u32,
}

impl Gpt {
    /// Whether this is only what is left of an older table of the disk it was read from:
    /// somebody has given the disk another kind of table since, or has made one volume of all
    /// of it, and did not clear this one away. Nothing it says is to be believed then, and
    /// nothing is to be written to where it says that something is.
    pub fn is_left_over<D: BlockDevice>(&self, device: &mut D) -> Result<bool, BlockError> {
        if !self.from_backup {
            return mbr::contradicts_a_newer_one(device);
        }
        // That a disk cannot read how it begins says nothing against the copy, which is whole. A
        // volume that is known all the same, by its own copy, does.
        match begins_with_something_else(device) {
            Err(BlockError::DeviceError) => {}
            result => return result,
        }
        match probe::look(device) {
            Err(BlockError::DeviceError) => Ok(false),
            result => Ok(!matches!(result?, Content::Unknown | Content::Empty)),
        }
    }
}

/// Why no partition table could be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GptError {
    /// The disk reported an error.
    Disk(BlockError),
    /// There is no GPT signature: the disk is not GPT partitioned.
    NoTable,
    /// The table exists but is inconsistent.
    Corrupt(&'static str),
    /// There is not enough memory to read it.
    NoMemory,
}

impl fmt::Display for GptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GptError::Disk(error) => write!(f, "disk error ({error})"),
            GptError::NoTable => f.write_str("no GUID partition table found"),
            GptError::Corrupt(what) => write!(f, "partition table is damaged ({what})"),
            GptError::NoMemory => f.write_str("not enough memory to read the partition table"),
        }
    }
}

impl From<BlockError> for GptError {
    fn from(error: BlockError) -> Self {
        GptError::Disk(error)
    }
}

fn guid_at(bytes: &[u8], offset: usize) -> Guid {
    let mut raw = [0u8; 16];
    raw.copy_from_slice(&bytes[offset..offset + 16]);
    Guid(raw)
}

/// Where a header and an entry have what this module reads and writes.
mod field {
    use core::ops::Range;

    pub const SIGNATURE: &[u8] = b"EFI PART";
    pub const HEADER_SIZE: usize = 12;
    pub const HEADER_CHECKSUM: Range<usize> = 16..20;
    /// The sector the header itself is in, and the one of the other copy.
    pub const THIS_HEADER: usize = 24;
    pub const OTHER_HEADER: usize = 32;
    /// The sectors that partitions may lie in, the last one included.
    pub const FIRST_USABLE: usize = 40;
    pub const LAST_USABLE: usize = 48;
    pub const DISK_GUID: usize = 56;
    pub const ENTRIES: usize = 72;
    pub const ENTRY_COUNT: usize = 80;
    pub const ENTRY_SIZE: usize = 84;
    pub const ENTRIES_CHECKSUM: usize = 88;

    pub const TYPE_GUID: usize = 0;
    pub const UNIQUE_GUID: usize = 16;
    pub const FIRST: usize = 32;
    pub const LAST: usize = 40;
    /// In UTF-16, filled up with zeros.
    pub const NAME: Range<usize> = 56..128;
}

/// Smallest header the specification allows.
const MIN_HEADER_SIZE: usize = 92;
/// Smallest partition entry the specification allows.
const MIN_ENTRY_SIZE: usize = 128;
/// Upper bound for the entry array, to keep a damaged header from asking for
/// an absurd amount of memory.
const MAX_ENTRY_ARRAY_BYTES: usize = 1024 * 1024;

/// The checksum of a header, which is worked out with its own place in the
/// header full of zeros.
fn header_checksum(header: &[u8]) -> u32 {
    let mut crc = Crc32::new();
    crc.add(&header[..field::HEADER_CHECKSUM.start]);
    crc.add(&[0; field::HEADER_CHECKSUM.end - field::HEADER_CHECKSUM.start]);
    crc.add(&header[field::HEADER_CHECKSUM.end..]);
    crc.value()
}

/// One of the two copies of a table, found to be in order.
#[derive(Debug, Clone)]
struct TableCopy {
    /// The size of the sectors the table counts in.
    sector_bytes: u32,
    /// The whole sector that holds the header.
    header: Vec<u8>,
    /// The array of entries, as long as the header says.
    entries: Vec<u8>,
    /// What the used entries say.
    partitions: Vec<GptPartition>,
}

impl TableCopy {
    /// Reads the copy whose header is in sector `header_lba` of a disk with
    /// sectors of `sector_bytes` bytes.
    fn read<D: BlockDevice>(device: &mut D, sector_bytes: u32, header_lba: u64) -> Result<Self, GptError> {
        let units = units_in(sector_bytes);
        let mut header = vec![0u8; sector_bytes as usize];
        device.read(header_lba * units, &mut header)?;
        if !header.starts_with(field::SIGNATURE) {
            return Err(GptError::NoTable);
        }
        let header_size = u32_at(&header, field::HEADER_SIZE) as usize;
        if !(MIN_HEADER_SIZE..=header.len()).contains(&header_size) {
            return Err(GptError::Corrupt("header size"));
        }
        if header_checksum(&header[..header_size]) != u32_at(&header, field::HEADER_CHECKSUM.start) {
            return Err(GptError::Corrupt("header checksum"));
        }
        if u64_at(&header, field::THIS_HEADER) != header_lba {
            return Err(GptError::Corrupt("header location"));
        }

        let entry_count = u32_at(&header, field::ENTRY_COUNT) as usize;
        let entry_size = u32_at(&header, field::ENTRY_SIZE) as usize;
        if entry_size < MIN_ENTRY_SIZE || !entry_size.is_multiple_of(8) {
            return Err(GptError::Corrupt("entry size"));
        }
        let array_bytes = entry_count
            .checked_mul(entry_size)
            .filter(|&bytes| bytes <= MAX_ENTRY_ARRAY_BYTES)
            .ok_or(GptError::Corrupt("entry count"))?;
        let outside = GptError::Corrupt("entry array location");
        let entries_lba = u64_at(&header, field::ENTRIES).checked_mul(units).ok_or(outside)?;
        let mut entries = zeros(array_bytes.next_multiple_of(header.len())).map_err(|_| GptError::NoMemory)?;
        match device.read(entries_lba, &mut entries) {
            Ok(()) => {}
            Err(BlockError::OutOfRange) => return Err(outside),
            Err(error) => return Err(error.into()),
        }
        entries.truncate(array_bytes);
        if crc32(&entries) != u32_at(&header, field::ENTRIES_CHECKSUM) {
            return Err(GptError::Corrupt("entry array checksum"));
        }

        let disk_sectors = device.sector_count() / units;
        let mut partitions = Vec::new();
        let used = entries.chunks_exact(entry_size).filter(|entry| guid_at(entry, field::TYPE_GUID) != Guid::UNUSED);
        partitions.try_reserve_exact(used.count()).map_err(|_| GptError::NoMemory)?;
        for (index, entry) in entries.chunks_exact(entry_size).enumerate() {
            let type_guid = guid_at(entry, field::TYPE_GUID);
            if type_guid == Guid::UNUSED {
                continue;
            }
            let (first, last) = (u64_at(entry, field::FIRST), u64_at(entry, field::LAST));
            if first > last || last >= disk_sectors {
                return Err(GptError::Corrupt("partition outside of the disk"));
            }
            let name = entry[field::NAME]
                .as_chunks::<2>().0.iter()
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .take_while(|&unit| unit != 0);
            partitions.push(GptPartition {
                number: index as u32 + 1,
                type_guid,
                unique_guid: guid_at(entry, field::UNIQUE_GUID),
                first_lba: first * units,
                last_lba: (last + 1) * units - 1,
                name: char::decode_utf16(name)
                    .map(|result| result.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect(),
            });
        }
        Ok(Self {
            sector_bytes,
            header,
            entries,
            partitions,
        })
    }

    /// Reads the table of a disk with sectors of `sector_bytes` bytes, the
    /// backup if the primary is not in order. Says which of them it was.
    fn find<D: BlockDevice>(device: &mut D, sector_bytes: u32) -> Result<(Self, bool), GptError> {
        let primary_error = match Self::read(device, sector_bytes, 1) {
            Ok(copy) => return Ok((copy, false)),
            Err(error) => error,
        };
        match (device.sector_count() / units_in(sector_bytes)).checked_sub(1) {
            Some(last) if last > 1 => match Self::read(device, sector_bytes, last) {
                Ok(copy) => Ok((copy, true)),
                // The primary table's problem is the more useful one to report.
                Err(_) => Err(primary_error),
            },
            _ => Err(primary_error),
        }
    }

    /// Reads the table of a disk, whatever sectors it was written for: those
    /// of the disk first. Only if there is no trace of a table then are the
    /// other usual sizes tried.
    fn find_any<D: BlockDevice>(device: &mut D) -> Result<(Self, bool), GptError> {
        let native = device.native_sector_bytes();
        let own = Self::find(device, native);
        if !matches!(own, Err(GptError::NoTable)) {
            return own;
        }
        for sector_bytes in [SECTOR_SIZE as u32, LARGEST_SECTOR] {
            // A disk that is too small for the two headers has no table.
            if sector_bytes == native || device.sector_count() <= 2 * units_in(sector_bytes) {
                continue;
            }
            match Self::find(device, sector_bytes) {
                Err(GptError::NoTable) => {}
                other => return other,
            }
        }
        own
    }
}

/// Reads the partition table of a disk.
pub fn read<D: BlockDevice>(device: &mut D) -> Result<Gpt, GptError> {
    let (copy, from_backup) = TableCopy::find_any(device)?;
    Ok(Gpt {
        disk_guid: guid_at(&copy.header, field::DISK_GUID),
        partitions: copy.partitions,
        from_backup,
        sector_bytes: copy.sector_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::{MemoryDisk, Whole};

    /// The disks here have this many sectors, whatever the size of those is.
    const DISK_SECTORS: u64 = 4096;

    fn entry_array() -> Vec<u8> {
        let mut array = vec![0u8; 128 * 128];
        let mut put = |index: usize, type_guid: Guid, first: u64, last: u64, name: &str| {
            let entry = &mut array[index * 128..(index + 1) * 128];
            entry[0..16].copy_from_slice(&type_guid.0);
            entry[16..32].copy_from_slice(&[index as u8 + 1; 16]);
            entry[32..40].copy_from_slice(&first.to_le_bytes());
            entry[40..48].copy_from_slice(&last.to_le_bytes());
            for (i, unit) in name.encode_utf16().enumerate() {
                entry[56 + i * 2..58 + i * 2].copy_from_slice(&unit.to_le_bytes());
            }
        };
        put(0, Guid::EFI_SYSTEM, 64, 1023, "EFI System");
        // Entry 1 is left unused on purpose.
        put(2, Guid::BASIC_DATA, 1024, 4000, "DuffOS");
        array
    }

    fn header(sector_bytes: usize, my_lba: u64, other_lba: u64, entries_lba: u64, entries: &[u8]) -> Vec<u8> {
        let mut header = vec![0u8; sector_bytes];
        header[0..8].copy_from_slice(b"EFI PART");
        header[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes());
        header[12..16].copy_from_slice(&92u32.to_le_bytes());
        header[24..32].copy_from_slice(&my_lba.to_le_bytes());
        header[32..40].copy_from_slice(&other_lba.to_le_bytes());
        header[56..72].copy_from_slice(&[0xD0; 16]);
        header[72..80].copy_from_slice(&entries_lba.to_le_bytes());
        header[80..84].copy_from_slice(&128u32.to_le_bytes());
        header[84..88].copy_from_slice(&128u32.to_le_bytes());
        header[88..92].copy_from_slice(&crc32(entries).to_le_bytes());
        let crc = crc32(&header[..92]);
        header[16..20].copy_from_slice(&crc.to_le_bytes());
        header
    }

    /// A disk with a table that counts in sectors of `sector_bytes` bytes.
    fn sample_disk_with(sector_bytes: usize) -> MemoryDisk {
        let mut bytes = vec![0u8; DISK_SECTORS as usize * sector_bytes];
        let entries = entry_array();
        let last = DISK_SECTORS - 1;
        let backup = last - (entries.len() / sector_bytes) as u64;
        let mut put = |sector: u64, contents: &[u8]| {
            let place = sector as usize * sector_bytes;
            bytes[place..place + contents.len()].copy_from_slice(contents);
        };
        put(1, &header(sector_bytes, 1, last, 2, &entries));
        put(2, &entries);
        put(backup, &entries);
        put(last, &header(sector_bytes, last, 1, backup, &entries));
        MemoryDisk::from_vec(bytes)
    }

    fn sample_disk() -> MemoryDisk {
        sample_disk_with(512)
    }

    #[test]
    fn guid_text_form() {
        assert_eq!(Guid::EFI_SYSTEM.to_string(), "C12A7328-F81F-11D2-BA4B-00A0C93EC93B");
        assert_eq!(Guid::BASIC_DATA.to_string(), "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7");
        assert_eq!(Guid::DUFFOS_DATA.to_string(), "D0FF0500-5C21-4D1F-8021-445546464F53");
        assert_eq!(Guid::DUFFOS_SWAP.to_string(), "D0FF0500-5C20-4D1F-8020-445546464F53");
    }

    #[test]
    fn guid_from_text() {
        let text = "C12A7328-F81F-11D2-BA4B-00A0C93EC93B";
        assert_eq!(text.parse(), Ok(Guid::EFI_SYSTEM));
        assert_eq!(text.to_lowercase().parse(), Ok(Guid::EFI_SYSTEM));
        let counting = Guid(core::array::from_fn(|index| index as u8 * 17));
        assert_eq!(counting.to_string().parse(), Ok(counting));
        for wrong in [
            "",
            "C12A7328",
            "C12A7328-F81F-11D2-BA4B-00A0C93EC93",
            "C12A7328-F81F-11D2-BA4B-00A0C93EC93B0",
            "C12A7328F-81F-11D2-BA4B-00A0C93EC93B",
            "C12A7328-F81F-11D2-BA4B-00A0C93EC93G",
            "+12A7328-F81F-11D2-BA4B-00A0C93EC93B",
            "{12A7328-F81F-11D2-BA4B-00A0C93EC93}",
            "C12A7328-F81F-11D2-BA4B-00A0C93EC9è",
        ] {
            assert_eq!(wrong.parse::<Guid>(), Err(NotAGuid), "{wrong:?}");
        }
    }

    #[test]
    fn reads_primary_table() {
        let mut disk = sample_disk();
        let gpt = read(&mut disk).unwrap();
        assert!(!gpt.from_backup);
        assert_eq!(gpt.disk_guid, Guid([0xD0; 16]));
        assert_eq!(gpt.partitions.len(), 2);
        let esp = &gpt.partitions[0];
        assert_eq!((esp.number, esp.first_lba, esp.last_lba, esp.sectors()), (1, 64, 1023, 960));
        assert_eq!(esp.name, "EFI System");
        assert_eq!(esp.type_guid, Guid::EFI_SYSTEM);
        let data = &gpt.partitions[1];
        assert_eq!(data.number, 3);
        assert_eq!(data.name, "DuffOS");
        assert_eq!(data.type_name(), "basic data partition");
        assert_eq!(gpt.sector_bytes, 512);
    }

    #[test]
    fn a_table_counts_in_sectors_of_the_disk_and_is_read_in_units_of_512_bytes() {
        for sector_bytes in [1024u32, 2048, 4096] {
            let units = sector_bytes as u64 / 512;
            // Nothing is asked of the disk that it would refuse, so no
            // `Whole` is needed for this.
            let mut disk = sample_disk_with(sector_bytes as usize).with_sectors_of(sector_bytes);
            let gpt = read(&mut disk).unwrap();
            assert_eq!((gpt.sector_bytes, gpt.from_backup), (sector_bytes, false));
            let esp = &gpt.partitions[0];
            assert_eq!((esp.first_lba, esp.last_lba, esp.sectors()), (64 * units, 1024 * units - 1, 960 * units));
            assert_eq!(gpt.partitions[1].first_lba, 1024 * units);

            // The backup is in the last sector of the disk's own size.
            disk.as_mut_slice()[sector_bytes as usize + 40] ^= 0xFF;
            let backup = read(&mut disk).unwrap();
            assert!(backup.from_backup);
            assert_eq!(backup.partitions, gpt.partitions);
        }
    }

    #[test]
    fn a_table_written_for_other_sectors_is_found_too() {
        // The same bytes behind an adapter that makes sectors of 512 bytes
        // out of large ones, and the other way round.
        for (written, native) in [(4096u32, 512u32), (512, 4096), (512, 2048), (4096, 1024)] {
            let expected = read(&mut sample_disk_with(written as usize).with_sectors_of(written)).unwrap();
            let disk = sample_disk_with(written as usize).with_sectors_of(native);
            let mut whole = Whole::new(disk).unwrap();
            assert_eq!(read(&mut whole), Ok(expected.clone()), "{written} on {native}");
            assert_eq!(expected.sector_bytes, written);

            let mut disk = whole.into_inner();
            disk.as_mut_slice()[written as usize] = b'X';
            let backup = read(&mut Whole::new(disk).unwrap()).unwrap();
            assert!(backup.from_backup, "{written} on {native}");
        }
    }

    #[test]
    fn a_damaged_table_for_the_sectors_of_the_disk_is_what_is_reported() {
        // Both copies are damaged. That there might be a table for sectors
        // of another size is not a reason to look for one.
        let mut disk = sample_disk();
        let end = disk.as_slice().len();
        disk.as_mut_slice()[512 + 40] ^= 0xFF;
        disk.as_mut_slice()[end - 512 + 40] ^= 0xFF;
        let foreign = sample_disk_with(4096);
        disk.as_mut_slice()[4096..4096 + 512].copy_from_slice(&foreign.as_slice()[4096..4096 + 512]);
        assert_eq!(read(&mut disk), Err(GptError::Corrupt("header checksum")));
        // A disk without a table for its own sectors, and with what is left
        // of one for others: that is said, and not that there is none.
        let mut disk = MemoryDisk::new(DISK_SECTORS);
        disk.as_mut_slice()[4096..4096 + 512].copy_from_slice(&foreign.as_slice()[4096..4096 + 512]);
        assert!(matches!(read(&mut disk), Err(GptError::Corrupt(_))));
    }

    #[test]
    fn disks_too_small_for_a_table_have_none() {
        for sectors in 2..40 {
            assert_eq!(read(&mut MemoryDisk::new(sectors)), Err(GptError::NoTable), "{sectors} sectors");
        }
        for sectors in 2..8 {
            let mut disk = Whole::new(MemoryDisk::new(sectors * 8).with_sectors_of(4096)).unwrap();
            assert_eq!(read(&mut disk), Err(GptError::NoTable), "{sectors} large sectors");
        }
    }

    #[test]
    fn falls_back_to_backup_table() {
        let mut disk = sample_disk();
        disk.as_mut_slice()[512 + 40] ^= 0xFF; // damage the primary header
        let gpt = read(&mut disk).unwrap();
        assert!(gpt.from_backup);
        assert_eq!(gpt.partitions.len(), 2);

        let mut disk = sample_disk();
        disk.as_mut_slice()[2 * 512 + 5] ^= 0xFF; // damage the primary entry array
        assert!(read(&mut disk).unwrap().from_backup);
    }

    #[test]
    fn reports_primary_problem_when_both_are_bad() {
        let mut disk = MemoryDisk::new(DISK_SECTORS);
        assert_eq!(read(&mut disk), Err(GptError::NoTable));

        let mut disk = sample_disk();
        let last = (DISK_SECTORS - 1) as usize;
        disk.as_mut_slice()[512 + 40] ^= 0xFF;
        disk.as_mut_slice()[last * 512] = b'X';
        assert_eq!(read(&mut disk), Err(GptError::Corrupt("header checksum")));
    }

    #[test]
    fn rejects_nonsense_without_panicking() {
        // Each case re-signs the header so only the targeted check can fail.
        let resign = |disk: &mut MemoryDisk| {
            let bytes = disk.as_mut_slice();
            bytes[512 + 16..512 + 20].fill(0);
            let crc = crc32(&bytes[512..512 + 92]);
            bytes[512 + 16..512 + 20].copy_from_slice(&crc.to_le_bytes());
            // Remove the backup so the primary's error is what comes back.
            let last = bytes.len() - 512;
            bytes[last] = 0;
        };
        let cases: [(usize, u32, &str); 4] = [
            (12, 40, "header size"),
            (84, 100, "entry size"),
            (80, u32::MAX, "entry count"),
            (88, 0x1234_5678, "entry array checksum"),
        ];
        for (offset, value, reason) in cases {
            let mut disk = sample_disk();
            disk.as_mut_slice()[512 + offset..512 + offset + 4].copy_from_slice(&value.to_le_bytes());
            resign(&mut disk);
            assert_eq!(read(&mut disk), Err(GptError::Corrupt(reason)), "case {reason}");
        }

        let mut disk = sample_disk();
        disk.as_mut_slice()[512 + 72..512 + 80].copy_from_slice(&u64::MAX.to_le_bytes());
        resign(&mut disk);
        assert_eq!(read(&mut disk), Err(GptError::Corrupt("entry array location")));
    }

    #[test]
    fn rejects_partition_beyond_the_disk() {
        let mut entries = entry_array();
        entries[2 * 128 + 40..2 * 128 + 48].copy_from_slice(&DISK_SECTORS.to_le_bytes());
        let mut disk = MemoryDisk::new(DISK_SECTORS);
        disk.write(1, &header(512, 1, DISK_SECTORS - 1, 2, &entries)).unwrap();
        disk.write(2, &entries).unwrap();
        assert_eq!(read(&mut disk), Err(GptError::Corrupt("partition outside of the disk")));
    }

    #[test]
    fn disk_errors_are_passed_on() {
        let mut disk = sample_disk();
        disk.fail_with = Some(BlockError::Timeout);
        assert_eq!(read(&mut disk), Err(GptError::Disk(BlockError::Timeout)));
        let mut tiny = MemoryDisk::new(1);
        assert_eq!(read(&mut tiny), Err(GptError::Disk(BlockError::OutOfRange)));
    }
}
