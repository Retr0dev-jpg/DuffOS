//! Making an empty DuffFS volume.
//!
//! The old superblocks go first and the new ones are written last, each with a
//! flush in between: a power cut leaves a volume or none. Little else has to
//! be written, however large the volume is: the nodes are not touched until
//! they are used, and nothing of an older volume can be taken for a part of
//! this one, because the volume id is in every sum.

use core::fmt;

use super::layout::{
    ATTIC, BLOCK_BYTES, BLOCK_SECTORS, Block, FIRST_FREE_NODE, Header, LEAST_BLOCKS, Layout, MAX_LABEL_BYTES, NODE_BYTES,
    SUPERBLOCK, Superblock, VolumeId, empty_block, seconds,
};
use super::maps::{BLOCKS, NODES, NODES_ASIDE, by_map_block, fill};
use super::node::first_nodes;
use super::store::{REQUEST_BYTES, make_map_block};
use crate::Timestamp;
use crate::block::{BlockDevice, BlockError};
use crate::bytes::put_u32;
use crate::memory::zeros;
use crate::name::validate;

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
    /// There is no memory for making it. The disk is as it was.
    NoMemory,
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
            FormatError::NoMemory => f.write_str("not enough memory"),
            FormatError::Disk(error) => write!(f, "disk error ({error})"),
        }
    }
}

impl From<BlockError> for FormatError {
    fn from(error: BlockError) -> Self {
        FormatError::Disk(error)
    }
}

/// How many sectors a device must have so that a new volume on it can hold this many files and
/// folders, whatever is in them. The room for what says of each where it is is set aside when
/// the volume is made, and does not grow later.
pub fn sectors_for(things: u64) -> u64 {
    let blocks = Layout::least_blocks(things.saturating_add((FIRST_FREE_NODE + NODES_ASIDE) as u64));
    blocks.max(LEAST_BLOCKS as u64).saturating_mul(BLOCK_SECTORS)
}

/// Whether [`format`] can make a volume of so many sectors, in units of 512 bytes, and give
/// it this name. Nobody needs to begin to find that out.
pub fn can_format(sectors: u64, label: &str) -> Result<(), FormatError> {
    blocks_for(sectors, label).map(|_| ())
}

/// How many blocks a volume of so many sectors has, if there can be one with this name.
fn blocks_for(sectors: u64, label: &str) -> Result<u32, FormatError> {
    if !label.is_empty() && (validate(label).is_err() || label.len() > MAX_LABEL_BYTES) {
        return Err(FormatError::BadLabel);
    }
    let blocks = sectors / BLOCK_SECTORS;
    if blocks < LEAST_BLOCKS as u64 {
        return Err(FormatError::TooSmall);
    }
    u32::try_from(blocks).map_err(|_| FormatError::TooLarge)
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
    let layout = Layout::new(blocks_for(device.sector_count(), format.label)?);
    let id = VolumeId(format.id);
    let made = seconds(format.made);
    let last = layout.blocks - 1;
    let mut request = zeros(REQUEST_BYTES).map_err(|_| FormatError::NoMemory)?;
    let mut block = empty_block().map_err(|_| FormatError::NoMemory)?;

    for superblock in [SUPERBLOCK, last] {
        device.write(superblock as u64 * BLOCK_SECTORS, &block[..])?;
    }
    device.flush()?;

    // The blocks that are not zero, from the beginning on. The folder block of
    // the attic is the first one behind the nodes.
    let make = |number: u32, block: &mut Block| {
        block.fill(0);
        if (layout.block_map..layout.node_map).contains(&number) {
            make_map_block(block, BLOCKS, number - layout.block_map, layout.blocks);
            let in_use = [(0, layout.data + 1), (last, 1)];
            for (index, bits) in in_use.into_iter().flat_map(|(start, count)| by_map_block(start, count)) {
                if index == number - layout.block_map {
                    fill(block, bits, true);
                }
            }
        } else if (layout.node_map..layout.node_table).contains(&number) {
            make_map_block(block, NODES, number - layout.node_map, layout.nodes);
            if number == layout.node_map {
                fill(block, 0..ATTIC + 1, true);
            }
        } else if number == layout.node_table {
            for node in first_nodes(format.owner, made, layout.data) {
                let place = layout.node_place(node.number).1;
                block[place..place + NODE_BYTES].copy_from_slice(&node.encode(id));
            }
            return;
        } else if number == layout.data {
            block[4..8].copy_from_slice(b"DFLD");
            put_u32(block, 8, ATTIC);
        } else {
            if let 1 | 2 = number {
                Header { epoch: number as u64 - 1, flags: 0, last_check: 0 }.encode(id, block);
            }
            return;
        }
        id.seal(number, block);
    };
    let parts = [1..CLEARED_BLOCKS, layout.block_map..layout.node_table + 1, layout.data..layout.data + 1];
    let total = parts.iter().map(|part| part.len() as u64).sum::<u64>() * BLOCK_SECTORS;
    let mut done = 0;
    for part in parts {
        for first in part.clone().step_by(REQUEST_BYTES / BLOCK_BYTES) {
            let numbers = first..part.end.min(first + (REQUEST_BYTES / BLOCK_BYTES) as u32);
            let request = &mut request[..numbers.len() * BLOCK_BYTES];
            numbers.zip(request.as_chunks_mut().0).for_each(|(number, block)| make(number, block));
            device.write(first as u64 * BLOCK_SECTORS, request)?;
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
        superblock.encode(number, &mut block);
        device.write(number as u64 * BLOCK_SECTORS, &block[..])?;
    }
    device.flush()?;
    Ok(())
}
