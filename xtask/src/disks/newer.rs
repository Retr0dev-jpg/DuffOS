//! Makes the DuffFS volume of the system one of a version that does not exist yet
//! (`option newer-volume`): its superblocks have a mark that nobody knows.

use std::ops::Range;
use std::path::Path;

use duffos_fs::block::BlockDevice;
use duffos_fs::crc::Crc32;

use super::{ImageFile, SYSTEM_PARTITION, partition_named};
use crate::Result;

const BLOCK: usize = 4096;
const BLOCK_SECTORS: u64 = 8;

/// What an older version can still do with such a volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Newer {
    /// Read it, but not write to it.
    OnlyToRead,
    /// Nothing at all.
    Unreadable,
}

impl Newer {
    /// The name a script uses for it.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "only-to-read" => Some(Newer::OnlyToRead),
            "unreadable" => Some(Newer::Unreadable),
            _ => None,
        }
    }

    /// Where the superblock says it (section 3.1 of `docs/DUFFFS.md`).
    fn place(self) -> usize {
        match self {
            Newer::Unreadable => 12,
            Newer::OnlyToRead => 16,
        }
    }
}

/// Puts the mark into both superblocks of the volume of the system. Returns which
/// bytes of the disk are others now.
pub fn make_newer(image: &Path, newer: Newer) -> Result<Vec<Range<u64>>> {
    let partition = partition_named(image, SYSTEM_PARTITION)?;
    let mut disk = ImageFile::open_to_change(image)?;
    let last = partition.sectors() / BLOCK_SECTORS - 1;
    let mut changed = Vec::new();
    for number in [0, last] {
        let place = partition.first_lba + number * BLOCK_SECTORS;
        let mut block = vec![0; BLOCK];
        disk.read(place, &mut block).map_err(|e| e.to_string())?;
        if !block[4..].starts_with(b"DUFFFS01") {
            return Err(format!("{} has no DuffFS volume for the system", image.display()).into());
        }
        block[newer.place() + 3] = 0x80;
        // The sum is over the id of the volume, the number of the block, and the
        // block with zeros in the place of the sum.
        block[..4].fill(0);
        let mut sum = Crc32::new();
        sum.add(&block[64..80]);
        sum.add(&(number as u32).to_le_bytes());
        sum.add(&block);
        block[..4].copy_from_slice(&sum.value().to_le_bytes());
        changed.extend(disk.write_changes(place, &block)?);
    }
    Ok(changed)
}
