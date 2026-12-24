//! Makes the DuffFS volume of the system one that no volume of today is by itself: of a
//! version that does not exist yet (`option newer-volume`), its superblocks have a mark
//! that nobody knows; or one that a repair was cut off on (`option repair-cut-off`), for
//! which more would have to be damaged than an image has.

use std::ops::Range;
use std::path::Path;

use duffos_fs::block::BlockDevice;
use duffos_fs::crc::Crc32;
use duffos_fs::gpt::GptPartition;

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
    let last = partition.sectors() / BLOCK_SECTORS - 1;
    change_blocks(image, &partition, [0, last], b"DUFFFS01", |block| block[newer.place() + 3] = 0x80)
}

/// Has both headers of the journal of that volume say that a repair is under way
/// (section 7.1). Returns which bytes of the disk are others now.
pub fn cut_repair_off(image: &Path) -> Result<Vec<Range<u64>>> {
    let partition = partition_named(image, SYSTEM_PARTITION)?;
    change_blocks(image, &partition, [1, 2], b"DJHD", |block| block[16] |= 2)
}

/// Changes two blocks of the volume in `partition`, which have `mark` behind their
/// sums, and puts the sums in order.
fn change_blocks(
    image: &Path,
    partition: &GptPartition,
    numbers: [u64; 2],
    mark: &[u8],
    change: impl Fn(&mut [u8]),
) -> Result<Vec<Range<u64>>> {
    let mut disk = ImageFile::open_to_change(image)?;
    let read = |disk: &mut ImageFile, number: u64| {
        let mut block = vec![0; BLOCK];
        disk.read(partition.first_lba + number * BLOCK_SECTORS, &mut block).map_err(|e| e.to_string())?;
        Ok::<_, String>(block)
    };
    // The sum of a block is over the id of the volume, the number of the block, and the
    // block with zeros in the place of the sum.
    let id = read(&mut disk, 0)?[64..80].to_vec();
    let mut changed = Vec::new();
    for number in numbers {
        let mut block = read(&mut disk, number)?;
        if !block[4..].starts_with(mark) {
            return Err(format!("{} has no DuffFS volume for the system", image.display()).into());
        }
        change(&mut block);
        block[..4].fill(0);
        let mut sum = Crc32::new();
        sum.add(&id);
        sum.add(&(number as u32).to_le_bytes());
        sum.add(&block);
        block[..4].copy_from_slice(&sum.value().to_le_bytes());
        changed.extend(disk.write_changes(partition.first_lba + number * BLOCK_SECTORS, &block)?);
    }
    Ok(changed)
}
