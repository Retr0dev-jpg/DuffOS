//! The partition for memory that is moved to the disk.
//!
//! The installer makes it, the kernel uses it. A partition of its own needs
//! nothing of the file system, and can be encrypted with a key that nobody
//! writes down.

use duffos_fs::crc::crc32;
use duffos_fs::gpt::Guid;

use crate::device::MIB;

/// The type of the partition.
pub const PARTITION_TYPE: Guid = Guid::from_fields(0xD0FF0500, 0x5C20, 0x4D1F, [0x80, 0x20, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
/// What it is called in the partition table.
pub const PARTITION_NAME: &str = "DuffOS swap";

/// Bytes in a page, and in the header.
const PAGE: usize = 4096;
/// Pages in a unit of `MIB`.
const PAGES_PER_MIB: u64 = 1024 * 1024 / PAGE as u64;
/// What the header begins with. Without it the kernel leaves a partition alone.
const MARK: &[u8] = b"DuffOS swap 1";

/// The smallest and the largest such partition, in sectors.
const LEAST: u64 = 512 * MIB;
const MOST: u64 = 8 * 1024 * MIB;
/// It takes one part in this many of the room there is, and no more.
const PART: u64 = 10;

/// How many sectors are set aside on a computer with `memory` bytes, out of
/// `room` sectors: as many as it has memory, within bounds. Zero if that would
/// be too little to be of use.
pub fn sectors_for(memory: u64, room: u64) -> u64 {
    let wanted = (memory / 512).clamp(LEAST, MOST).min(room / PART) / MIB * MIB;
    if wanted < LEAST { 0 } else { wanted }
}

/// The first 4 KiB of a partition of `sectors` sectors:
///
/// | Bytes | What |
/// |---|---|
/// | 0..16 | `DuffOS swap 1`, then zeros |
/// | 16..24 | how many pages of 4 KiB follow the header, the lowest byte first |
/// | 24..28 | the CRC-32 of the 24 bytes before |
/// | 28..4096 | zeros |
pub fn header(sectors: u64) -> [u8; PAGE] {
    let pages = (sectors / MIB * PAGES_PER_MIB).saturating_sub(1);
    let mut header = [0; PAGE];
    header[..MARK.len()].copy_from_slice(MARK);
    header[16..24].copy_from_slice(&pages.to_le_bytes());
    let sum = crc32(&header[..24]);
    header[24..28].copy_from_slice(&sum.to_le_bytes());
    header
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * MIB;

    #[test]
    fn it_is_as_large_as_the_memory_within_bounds() {
        let gib = |memory: u64, room: u64| sectors_for(memory * 1024 * 1024 * 1024, room * GIB);
        assert_eq!(gib(4, 500), 4 * GIB);
        assert_eq!(gib(64, 500), 8 * GIB);
        assert_eq!(sectors_for(96 * 1024 * 1024, 500 * GIB), 512 * MIB);
        // Not more than a tenth of the room, and then not less than what is of
        // use.
        assert_eq!(gib(16, 64), 64 * GIB / 10 / MIB * MIB);
        assert_eq!(sectors_for(u64::MAX, 5120 * MIB), 512 * MIB);
        assert_eq!(sectors_for(u64::MAX, 5119 * MIB), 0);
        assert_eq!(gib(16, 0), 0);
    }

    #[test]
    fn the_header_says_how_much_there_is() {
        let header = header(512 * MIB);
        assert!(header.starts_with(b"DuffOS swap 1\0\0\0"));
        assert_eq!(header[16..24], (512 * 256 - 1u64).to_le_bytes());
        assert_eq!(header[24..28], crc32(&header[..24]).to_le_bytes());
        assert!(header[28..].iter().all(|&byte| byte == 0));
        let mut disk = duffos_fs::block::MemoryDisk::from_vec(header.to_vec());
        assert_eq!(duffos_fs::probe::look(&mut disk), Ok(duffos_fs::probe::Content::Swap));
    }
}
