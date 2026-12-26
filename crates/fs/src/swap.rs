//! The partition for memory that is moved to the disk (swap): how it is told from others.
//!
//! The installer makes it, and the kernel uses it. It is a partition of its own and no file,
//! so that it needs nothing of the file system. It has its own type in the partition
//! table, and says once more at its beginning that it is one and how much of it may be
//! used. A partition that does not is not written to, whatever its type says.
//!
//! The first page is this header and the pages of programs are behind it. They are encrypted
//! with a key that the kernel makes at each start and keeps nowhere. So there is nothing on
//! the partition that anybody could read afterwards, and nothing that has to be kept.

use core::fmt;

use crate::block::{BlockDevice, BlockError, SECTOR_SIZE};
use crate::bytes::{put_u32, put_u64, u32_at, u64_at};
use crate::crc::crc32;
use crate::gpt::Guid;

/// The type of the partition.
pub const PARTITION_TYPE: Guid = Guid::DUFFOS_SWAP;
/// What it is called in the partition table.
pub const PARTITION_NAME: &str = "DuffOS swap";

/// Bytes in a page, and in the header.
pub const PAGE_BYTES: usize = 4096;
/// Sectors in a page.
pub const PAGE_SECTORS: u64 = (PAGE_BYTES / SECTOR_SIZE) as u64;
/// What the header of any version begins with, also of one to come: enough to say what is on a
/// partition, and not to write there.
pub(crate) const MARK_OF_ANY: &[u8] = b"DuffOS swap";
/// What the header begins with; what follows up to [`PAGES_AT`] is zero.
const MARK: &[u8] = b"DuffOS swap 1";
const PAGES_AT: usize = 16;
const SUM_AT: usize = 24;
const USED_BYTES: usize = 28;

/// The first 4 KiB of a partition of `sectors` sectors:
///
/// | Bytes | What |
/// |---|---|
/// | 0..16 | `DuffOS swap 1`, then zeros |
/// | 16..24 | how many pages of 4 KiB follow the header, the lowest byte first |
/// | 24..28 | the CRC-32 of the 24 bytes before |
/// | 28..4096 | zeros |
pub fn header(sectors: u64) -> [u8; PAGE_BYTES] {
    header_of((sectors / PAGE_SECTORS).saturating_sub(1))
}

fn header_of(pages: u64) -> [u8; PAGE_BYTES] {
    let mut header = [0; PAGE_BYTES];
    header[..MARK.len()].copy_from_slice(MARK);
    put_u64(&mut header, PAGES_AT, pages);
    let sum = crc32(&header[..SUM_AT]);
    put_u32(&mut header, SUM_AT, sum);
    header
}

/// Why a partition with the right type is not used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotUsed {
    /// Its beginning cannot be read.
    Unreadable(BlockError),
    /// It does not begin with a header, or with one that is damaged.
    NoHeader,
    /// The header speaks of more pages than there are, or of none.
    WrongSize,
}

impl fmt::Display for NotUsed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotUsed::Unreadable(error) => error.fmt(f),
            NotUsed::NoHeader => f.write_str("it does not begin with what the installation writes there"),
            NotUsed::WrongSize => f.write_str("its beginning speaks of another size than it has"),
        }
    }
}

/// Reads the header of a partition. Returns how many pages there are behind it.
pub fn look<D: BlockDevice>(partition: &mut D) -> Result<u64, NotUsed> {
    let mut sector = [0; SECTOR_SIZE];
    partition.read(0, &mut sector).map_err(NotUsed::Unreadable)?;
    let is_empty = |bytes: &[u8]| bytes.iter().all(|&byte| byte == 0);
    let is_marked = sector.starts_with(MARK) && is_empty(&sector[MARK.len()..PAGES_AT]);
    if !is_marked || u32_at(&sector, SUM_AT) != crc32(&sector[..SUM_AT]) || !is_empty(&sector[USED_BYTES..]) {
        return Err(NotUsed::NoHeader);
    }
    let pages = u64_at(&sector, PAGES_AT);
    match pages.checked_add(1) {
        Some(all) if pages > 0 && all <= partition.sector_count() / PAGE_SECTORS => Ok(pages),
        _ => Err(NotUsed::WrongSize),
    }
}

#[cfg(test)]
mod tests {
    use std::vec::Vec;

    use super::*;
    use crate::block::MemoryDisk;
    use crate::probe::{self, Content};

    const MIB: u64 = 1024 * 1024 / SECTOR_SIZE as u64;

    /// A partition of `sectors` sectors that begins with `header`.
    fn partition(header: &[u8], sectors: u64) -> MemoryDisk {
        let mut bytes = Vec::from(header);
        bytes.resize(sectors as usize * SECTOR_SIZE, 0);
        MemoryDisk::from_vec(bytes)
    }

    #[test]
    fn the_header_says_how_much_there_is() {
        let written = header(MIB);
        assert!(written.starts_with(b"DuffOS swap 1\0\0\0"));
        assert_eq!(written[16..24], 255u64.to_le_bytes());
        assert_eq!(written[24..28], crc32(&written[..24]).to_le_bytes());
        assert!(written[28..].iter().all(|&byte| byte == 0));
        assert_eq!(look(&mut partition(&written, MIB)), Ok(255));
        assert_eq!(probe::look(&mut partition(&written, MIB)), Ok(Content::Swap));
        // A larger partition than the header knows of is one that somebody has made larger.
        assert_eq!(look(&mut partition(&written, 2 * MIB)), Ok(255));
    }

    #[test]
    fn a_partition_that_is_shorter_than_its_header_says_is_left_alone() {
        assert_eq!(look(&mut partition(&header(MIB), MIB - 1)), Err(NotUsed::WrongSize));
        assert_eq!(look(&mut partition(&header(PAGE_SECTORS), MIB)), Err(NotUsed::WrongSize));
        for pages in [0, 256, u64::MAX] {
            assert_eq!(look(&mut partition(&header_of(pages), MIB)), Err(NotUsed::WrongSize), "{pages} pages");
        }
    }

    #[test]
    fn a_header_with_a_wrong_bit_is_none() {
        let written = header(MIB);
        for byte in 0..SECTOR_SIZE {
            for bit in 0..8 {
                let mut wrong = written;
                wrong[byte] ^= 1 << bit;
                assert_eq!(look(&mut partition(&wrong, MIB)), Err(NotUsed::NoHeader), "byte {byte}, bit {bit}");
            }
        }
        assert_eq!(look(&mut partition(&[], MIB)), Err(NotUsed::NoHeader));
        // One of a version to come is known for what it is, and left alone.
        let mut later = written;
        later[MARK.len() - 1] = b'2';
        let sum = crc32(&later[..SUM_AT]);
        put_u32(&mut later, SUM_AT, sum);
        assert_eq!(look(&mut partition(&later, MIB)), Err(NotUsed::NoHeader));
        assert_eq!(probe::look(&mut partition(&later, MIB)), Ok(Content::Swap));
    }

    #[test]
    fn a_partition_that_cannot_be_read_says_so() {
        assert_eq!(look(&mut MemoryDisk::from_vec(Vec::new())), Err(NotUsed::Unreadable(BlockError::OutOfRange)));
    }
}
