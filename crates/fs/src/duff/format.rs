//! Making an empty DuffFS volume.
//!
//! The old superblocks go first and the new ones are written last, each with a
//! flush in between: a power cut leaves a volume or none. Little else has to
//! be written, however large the volume is: the nodes are not touched until
//! they are used, and nothing of an older volume can be taken for a part of
//! this one, because the volume id is in every sum.

use alloc::vec::Vec;
use core::fmt;

use super::layout::{
    ATTIC, BLOCK_BYTES, BLOCK_SECTORS, Header, Layout, MAX_LABEL_BYTES, NODE_BYTES, SUPERBLOCK, Superblock,
    VolumeId, empty_block, seconds,
};
use super::maps::{BLOCKS, NODES, by_map_block, fill};
use super::node::first_nodes;
use super::store::{REQUEST_BYTES, map_block};
use crate::Timestamp;
use crate::block::{BlockDevice, BlockError};
use crate::bytes::put_u32;
use crate::name::validate;

/// The smallest volume: 8 MiB.
const LEAST_BLOCKS: u64 = 2048;
/// The beginning of the volume is cleared up to here. That is where programs
/// look for the marks of other file systems, and probably for no other reason.
const CLEARED_BLOCKS: u32 = 256;

/// What a new volume is to be like.
#[derive(Debug, Clone, Copy)]
pub struct Format<'a> {
    /// The name of the volume: up to 64 bytes that could be the name of a
    /// folder. Empty for a volume without a name.
    pub label: &'a str,
    /// A number that no volume had that was ever on this disk, and that no
    /// other one is likely to have.
    pub id: [u8; 16],
    /// The time the volume gets as that of its making.
    pub made: Timestamp,
    /// The user the root folder belongs to.
    pub owner: u32,
}

/// Why no volume could be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatError {
    /// The device has less than 8 MiB.
    TooSmall,
    /// The device has more blocks than can be numbered: 16 TiB or more.
    TooLarge,
    /// The name is too long or has a character that is not allowed.
    BadLabel,
    /// The disk reported an error. The new volume is not there, and the old
    /// one only if nothing at all could be written.
    Disk(BlockError),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormatError::TooSmall => f.write_str("too small for DuffFS"),
            FormatError::TooLarge => f.write_str("too large for DuffFS"),
            FormatError::BadLabel => f.write_str("the name cannot be the name of a volume"),
            FormatError::Disk(error) => write!(f, "disk error ({error})"),
        }
    }
}

impl From<BlockError> for FormatError {
    fn from(error: BlockError) -> Self {
        FormatError::Disk(error)
    }
}

/// Makes an empty DuffFS volume that takes the whole of `device`, which has to
/// begin at a multiple of 4096 bytes on its disk. What was on it is gone,
/// although only a part of it is written over.
///
/// `say` is told how far it is: how many sectors are written, and how many
/// there are to write.
pub fn format<D: BlockDevice>(
    device: &mut D,
    format: &Format<'_>,
    say: &mut dyn FnMut(u64, u64),
) -> Result<(), FormatError> {
    if !format.label.is_empty() && (validate(format.label).is_err() || format.label.len() > MAX_LABEL_BYTES) {
        return Err(FormatError::BadLabel);
    }
    let blocks = device.sector_count() / BLOCK_SECTORS;
    if blocks < LEAST_BLOCKS {
        return Err(FormatError::TooSmall);
    }
    let layout = Layout::new(u32::try_from(blocks).map_err(|_| FormatError::TooLarge)?);
    let id = VolumeId(format.id);
    let made = seconds(format.made);
    let last = layout.blocks - 1;

    let empty = empty_block();
    for superblock in [SUPERBLOCK, last] {
        device.write(superblock as u64 * BLOCK_SECTORS, &empty[..])?;
    }
    device.flush()?;

    // The blocks that are not zero, from the beginning on. The folder block of
    // the attic is the first one behind the nodes.
    let content = |number: u32| {
        let mut block = empty_block();
        if (layout.block_map..layout.node_map).contains(&number) {
            block = map_block(BLOCKS, number - layout.block_map, layout.blocks);
            let in_use = [(0, layout.data + 1), (last, 1)];
            for (index, bits) in in_use.into_iter().flat_map(|(start, count)| by_map_block(start, count)) {
                if index == number - layout.block_map {
                    fill(&mut block, bits, true);
                }
            }
        } else if (layout.node_map..layout.node_table).contains(&number) {
            block = map_block(NODES, number - layout.node_map, layout.nodes);
            if number == layout.node_map {
                fill(&mut block, 0..ATTIC + 1, true);
            }
        } else if number == layout.node_table {
            for node in first_nodes(format.owner, made, layout.data) {
                let place = layout.node_place(node.number).1;
                block[place..place + NODE_BYTES].copy_from_slice(&node.encode(id));
            }
            return block;
        } else if number == layout.data {
            block[4..8].copy_from_slice(b"DFLD");
            put_u32(&mut block[..], 8, ATTIC);
        } else {
            return match number {
                1 | 2 => Header { epoch: number as u64 - 1, flags: 0, last_check: 0 }.encode(id),
                _ => block,
            };
        }
        id.seal(number, &mut block[..]);
        block
    };
    let parts = [1..CLEARED_BLOCKS, layout.block_map..layout.node_table + 1, layout.data..layout.data + 1];
    let total = parts.iter().map(|part| part.len() as u64).sum::<u64>() * BLOCK_SECTORS;
    let mut done = 0;
    for part in parts {
        for first in part.clone().step_by(REQUEST_BYTES / BLOCK_BYTES) {
            let numbers = first..part.end.min(first + (REQUEST_BYTES / BLOCK_BYTES) as u32);
            let mut request = Vec::with_capacity(REQUEST_BYTES);
            numbers.for_each(|number| request.extend_from_slice(&content(number)[..]));
            device.write(first as u64 * BLOCK_SECTORS, &request)?;
            done += (request.len() / BLOCK_BYTES) as u64 * BLOCK_SECTORS;
            say(done, total);
        }
    }
    device.flush()?;

    let superblock = Superblock {
        layout,
        id: format.id,
        made,
        label: format.label.into(),
        only_to_read: false,
    };
    for number in [last, SUPERBLOCK] {
        device.write(number as u64 * BLOCK_SECTORS, &superblock.encode(number)[..])?;
    }
    device.flush()?;
    Ok(())
}
