//! GUID partition table.
//!
//! The primary table at LBA 1 is used if it is valid; otherwise the backup
//! table in the last sector of the disk. Both the header and the entry array
//! carry a CRC-32, which is verified.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use crate::block::{BlockDevice, BlockError, SECTOR_SIZE};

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
    pub first_lba: u64,
    /// Last sector of the partition (inclusive).
    pub last_lba: u64,
    pub name: String,
}

impl GptPartition {
    /// Size of the partition in sectors.
    pub fn sectors(&self) -> u64 {
        self.last_lba - self.first_lba + 1
    }

    /// A short description of the partition type.
    pub fn type_name(&self) -> &'static str {
        if self.type_guid == Guid::EFI_SYSTEM {
            "EFI system partition"
        } else if self.type_guid == Guid::BASIC_DATA {
            "basic data partition"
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
}

impl fmt::Display for GptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GptError::Disk(error) => write!(f, "disk error ({error})"),
            GptError::NoTable => f.write_str("no GUID partition table found"),
            GptError::Corrupt(what) => write!(f, "partition table is damaged ({what})"),
        }
    }
}

impl From<BlockError> for GptError {
    fn from(error: BlockError) -> Self {
        GptError::Disk(error)
    }
}

/// CRC-32 (IEEE 802.3, reflected), as used by GPT.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]])
}

fn u64_at(bytes: &[u8], offset: usize) -> u64 {
    let mut raw = [0u8; 8];
    raw.copy_from_slice(&bytes[offset..offset + 8]);
    u64::from_le_bytes(raw)
}

fn guid_at(bytes: &[u8], offset: usize) -> Guid {
    let mut raw = [0u8; 16];
    raw.copy_from_slice(&bytes[offset..offset + 16]);
    Guid(raw)
}

/// Smallest header the specification allows.
const MIN_HEADER_SIZE: usize = 92;
/// Smallest partition entry the specification allows.
const MIN_ENTRY_SIZE: usize = 128;
/// Upper bound for the entry array, to keep a damaged header from asking for
/// an absurd amount of memory.
const MAX_ENTRY_ARRAY_BYTES: usize = 1024 * 1024;

fn read_table<D: BlockDevice>(device: &mut D, header_lba: u64) -> Result<Gpt, GptError> {
    let mut header = [0u8; SECTOR_SIZE];
    device.read(header_lba, &mut header)?;
    if &header[0..8] != b"EFI PART" {
        return Err(GptError::NoTable);
    }
    let header_size = u32_at(&header, 12) as usize;
    if !(MIN_HEADER_SIZE..=SECTOR_SIZE).contains(&header_size) {
        return Err(GptError::Corrupt("header size"));
    }
    let stored_crc = u32_at(&header, 16);
    let mut unsigned = header;
    unsigned[16..20].fill(0);
    if crc32(&unsigned[..header_size]) != stored_crc {
        return Err(GptError::Corrupt("header checksum"));
    }
    if u64_at(&header, 24) != header_lba {
        return Err(GptError::Corrupt("header location"));
    }

    let entries_lba = u64_at(&header, 72);
    let entry_count = u32_at(&header, 80) as usize;
    let entry_size = u32_at(&header, 84) as usize;
    if entry_size < MIN_ENTRY_SIZE || !entry_size.is_multiple_of(8) {
        return Err(GptError::Corrupt("entry size"));
    }
    let array_bytes = entry_count
        .checked_mul(entry_size)
        .filter(|&bytes| bytes <= MAX_ENTRY_ARRAY_BYTES)
        .ok_or(GptError::Corrupt("entry count"))?;
    let mut array = vec![0u8; array_bytes.div_ceil(SECTOR_SIZE) * SECTOR_SIZE];
    match device.read(entries_lba, &mut array) {
        Ok(()) => {}
        Err(BlockError::OutOfRange) => return Err(GptError::Corrupt("entry array location")),
        Err(error) => return Err(error.into()),
    }
    if crc32(&array[..array_bytes]) != u32_at(&header, 88) {
        return Err(GptError::Corrupt("entry array checksum"));
    }

    let disk_sectors = device.sector_count();
    let mut partitions = Vec::new();
    for (index, entry) in array[..array_bytes].chunks_exact(entry_size).enumerate() {
        let type_guid = guid_at(entry, 0);
        if type_guid == Guid::UNUSED {
            continue;
        }
        let first_lba = u64_at(entry, 32);
        let last_lba = u64_at(entry, 40);
        if first_lba > last_lba || last_lba >= disk_sectors {
            return Err(GptError::Corrupt("partition outside of the disk"));
        }
        let units = entry[56..128]
            .as_chunks::<2>().0.iter()
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|&unit| unit != 0);
        let name = char::decode_utf16(units)
            .map(|result| result.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        partitions.push(GptPartition {
            number: index as u32 + 1,
            type_guid,
            unique_guid: guid_at(entry, 16),
            first_lba,
            last_lba,
            name,
        });
    }
    Ok(Gpt {
        disk_guid: guid_at(&header, 56),
        partitions,
        from_backup: false,
    })
}

/// Reads the partition table of a disk.
pub fn read<D: BlockDevice>(device: &mut D) -> Result<Gpt, GptError> {
    let primary_error = match read_table(device, 1) {
        Ok(gpt) => return Ok(gpt),
        Err(error) => error,
    };
    let Some(last_lba) = device.sector_count().checked_sub(1).filter(|&lba| lba > 1) else {
        return Err(primary_error);
    };
    match read_table(device, last_lba) {
        Ok(gpt) => Ok(Gpt {
            from_backup: true,
            ..gpt
        }),
        // The primary table's problem is the more useful one to report.
        Err(_) => Err(primary_error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::MemoryDisk;

    const DISK_SECTORS: u64 = 4096;
    const ENTRY_SECTORS: u64 = 32;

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

    fn header(my_lba: u64, other_lba: u64, entries_lba: u64, entries: &[u8]) -> [u8; 512] {
        let mut header = [0u8; 512];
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

    fn sample_disk() -> MemoryDisk {
        let mut disk = MemoryDisk::new(DISK_SECTORS);
        let entries = entry_array();
        let last = DISK_SECTORS - 1;
        disk.write(1, &header(1, last, 2, &entries)).unwrap();
        disk.write(2, &entries).unwrap();
        disk.write(last - ENTRY_SECTORS, &entries).unwrap();
        disk.write(last, &header(last, 1, last - ENTRY_SECTORS, &entries)).unwrap();
        disk
    }

    #[test]
    fn crc32_reference_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn guid_text_form() {
        assert_eq!(Guid::EFI_SYSTEM.to_string(), "C12A7328-F81F-11D2-BA4B-00A0C93EC93B");
        assert_eq!(Guid::BASIC_DATA.to_string(), "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7");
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
        disk.write(1, &header(1, DISK_SECTORS - 1, 2, &entries)).unwrap();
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
