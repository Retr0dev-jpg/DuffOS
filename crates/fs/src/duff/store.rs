//! The blocks of a volume: read from the disk with their sums looked at, kept
//! in memory, and gathered for a change.
//!
//! What is in memory is of two kinds. A block that is *at home* is the same
//! on the disk and can be dropped at any time. One that is *away* was changed:
//! the journal has it, its place on the disk does not yet, and it stays in
//! memory until it was written there.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;
use alloc::vec::Vec;

use super::maps::BLOCKS;
use super::layout::{BLOCK_BYTES, BLOCK_SECTORS, Block, Layout, MAP_BITS, NODES_IN_BLOCK, VolumeId, empty_block};
use crate::FsError;
use crate::block::{BlockDevice, BlockError, SECTOR_SIZE};
use crate::bytes::{put_u32, u32_at};
use crate::crc::Crc32;

/// How many blocks that are at home are kept: 4 MiB.
const MOST_AT_HOME: usize = 1024;
/// How many blocks of nodes are read at once. A folder leads to nodes that
/// were made one after the other, more often than not.
const NODE_BLOCKS_AT_ONCE: u32 = 8;
/// The most that is asked of the disk with one request where the bytes have to
/// be put together in memory.
pub const REQUEST_BYTES: usize = 64 * 1024;

/// What a block is meant to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// A block of the block map (0) or of the node map (1).
    Map(usize),
    Nodes,
    Extents,
    Folder,
}

impl Part {
    /// The mark at the beginning. The nodes of a block have a sum each and no
    /// mark.
    fn mark(self) -> &'static [u8] {
        match self {
            Part::Map(_) => b"DMAP",
            Part::Nodes => b"",
            Part::Extents => b"DEXT",
            Part::Folder => b"DFLD",
        }
    }

    fn damaged(self) -> FsError {
        FsError::Corrupt(match self {
            Part::Map(BLOCKS) => "block map",
            Part::Map(_) => "node map",
            Part::Nodes => "node",
            Part::Extents => "list of extents",
            Part::Folder => "folder",
        })
    }
}

/// A run of bytes that was written as contents of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    /// The first byte, counted from the beginning of the volume.
    pub place: u64,
    pub bytes: u32,
    pub sum: u32,
}

/// Everything a change of the volume does, before any of it counts.
#[derive(Default)]
pub struct Change {
    /// The blocks as they are to be.
    pub images: BTreeMap<u32, Box<Block>>,
    pub pieces: Vec<Piece>,
    /// How many bytes of contents were written for it.
    pub contents: u64,
    /// The blocks that it sets free: bits, by the block of the block map.
    pub freed: BTreeMap<u32, Box<Block>>,
    pub freed_blocks: u32,
    /// How many more are free in the blocks of the two maps, or fewer.
    pub more_free: [BTreeMap<u32, i32>; 2],
}

struct Kept {
    block: Box<Block>,
    away: bool,
    /// When it was last asked for.
    used: u64,
}

/// The blocks that are in memory.
#[derive(Default)]
pub struct Memory {
    kept: BTreeMap<u32, Kept>,
    at_home: usize,
}

/// The device, and the blocks that are in memory.
pub struct Store<D> {
    device: D,
    /// Whether something was written since the cache of the disk was last
    /// emptied.
    unsynced: bool,
    pub id: VolumeId,
    pub layout: Layout,
    kept: BTreeMap<u32, Kept>,
    at_home: usize,
    clock: u64,
}

impl<D: BlockDevice> Store<D> {
    pub fn new(device: D, id: VolumeId, layout: Layout) -> Self {
        Self {
            device,
            unsynced: false,
            id,
            layout,
            kept: BTreeMap::new(),
            at_home: 0,
            clock: 0,
        }
    }

    pub fn into_device(self) -> D {
        self.device
    }

    // --- The device ---------------------------------------------------------

    pub fn is_unsynced(&self) -> bool {
        self.unsynced
    }

    /// Reads whole blocks.
    pub fn read_blocks(&mut self, first: u32, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.device.read(first as u64 * BLOCK_SECTORS, buffer)
    }

    /// Writes whole blocks.
    pub fn write_blocks(&mut self, first: u32, data: &[u8]) -> Result<(), BlockError> {
        self.write_sectors(first as u64 * BLOCK_SECTORS, data)
    }

    pub fn write_sectors(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        // A write that failed may have been carried out in part.
        self.unsynced = true;
        self.device.write(lba, data)
    }

    pub fn flush(&mut self) -> Result<(), BlockError> {
        self.device.flush()?;
        self.unsynced = false;
        Ok(())
    }

    /// Bytes of the pieces the disk can write. Contents are written in units
    /// of these, so that nobody below has to read before it writes.
    pub fn unit(&self) -> usize {
        (self.device.native_sector_bytes() as usize).clamp(SECTOR_SIZE, BLOCK_BYTES)
    }

    /// Reads bytes at any place of the volume.
    pub fn read_bytes(&mut self, mut place: u64, mut buffer: &mut [u8]) -> Result<(), BlockError> {
        let unit = self.unit();
        while !buffer.is_empty() {
            let skip = (place % unit as u64) as usize;
            let whole = buffer.len() / unit * unit;
            let taken = if skip == 0 && whole > 0 && (whole == buffer.len() || whole > REQUEST_BYTES) {
                self.device.read(place / SECTOR_SIZE as u64, &mut buffer[..whole])?;
                whole
            } else {
                // One request for the whole of it, with what is around it.
                let taken = buffer.len().min(REQUEST_BYTES - skip);
                let mut around = vec![0u8; (skip + taken).next_multiple_of(unit)];
                self.device.read((place - skip as u64) / SECTOR_SIZE as u64, &mut around)?;
                buffer[..taken].copy_from_slice(&around[skip..skip + taken]);
                taken
            };
            place += taken as u64;
            buffer = &mut buffer[taken..];
        }
        Ok(())
    }

    /// The CRC-32 of bytes on the disk.
    pub fn sum_of(&mut self, place: u64, bytes: u32) -> Result<u32, BlockError> {
        let mut crc = Crc32::new();
        let end = place + bytes as u64;
        let mut at = place;
        let mut buffer = vec![0u8; (bytes as usize).min(REQUEST_BYTES)];
        while at < end {
            // From the second request on they begin with a block.
            let length = (REQUEST_BYTES as u64 - at % BLOCK_BYTES as u64).min(end - at) as usize;
            self.read_bytes(at, &mut buffer[..length])?;
            crc.add(&buffer[..length]);
            at += length as u64;
        }
        Ok(crc.value())
    }

    // --- Blocks in memory ---------------------------------------------------

    /// Makes sure that a block is in memory.
    fn load(&mut self, number: u32, part: Part) -> Result<(), FsError> {
        if self.kept.contains_key(&number) {
            return Ok(());
        }
        if part == Part::Nodes {
            return self.load_nodes(number);
        }
        // Folders and extents are found by numbers that are on the disk.
        if matches!(part, Part::Extents | Part::Folder) && !self.layout.is_data(number, 1) {
            return Err(FsError::Corrupt("a block that is not on the volume"));
        }
        let mut block = empty_block();
        self.read_blocks(number, &mut block[..])?;
        if !self.id.is_whole(number, &block[..]) {
            return Err(part.damaged());
        }
        self.keep(number, block, false);
        Ok(())
    }

    /// Reads a block of nodes and those beside it. Which nodes in them count
    /// is seen when one is looked at.
    fn load_nodes(&mut self, number: u32) -> Result<(), FsError> {
        let table = self.layout.node_blocks();
        let first = number - (number - table.start) % NODE_BLOCKS_AT_ONCE;
        let count = (table.end - first).min(NODE_BLOCKS_AT_ONCE);
        let mut buffer = vec![0u8; count as usize * BLOCK_BYTES];
        if self.read_blocks(first, &mut buffer).is_err() {
            // It may be one of the others that cannot be read.
            let mut block = empty_block();
            self.read_blocks(number, &mut block[..])?;
            self.keep(number, block, false);
            return Ok(());
        }
        for (number, block) in (first..).zip(buffer.as_chunks::<BLOCK_BYTES>().0) {
            if !self.kept.contains_key(&number) {
                self.keep(number, Box::new(*block), false);
            }
        }
        Ok(())
    }

    /// Puts a block into memory, in the place of what is there of it.
    pub fn keep(&mut self, number: u32, block: Box<Block>, away: bool) {
        self.clock += 1;
        self.forget(number);
        if !away {
            if self.at_home >= MOST_AT_HOME {
                self.make_room();
            }
            self.at_home += 1;
        }
        self.kept.insert(number, Kept { block, away, used: self.clock });
    }

    /// Drops the quarter of the blocks at home that nobody has asked for the
    /// longest.
    fn make_room(&mut self) {
        let mut used: Vec<u64> = self.kept.values().filter(|kept| !kept.away).map(|kept| kept.used).collect();
        let quarter = used.len() / 4;
        let (_, limit, _) = used.select_nth_unstable(quarter);
        let limit = *limit;
        self.kept.retain(|_, kept| kept.away || kept.used >= limit);
        self.at_home = self.kept.values().filter(|kept| !kept.away).count();
    }

    /// Drops what is in memory of a block: it is something else now.
    pub fn forget(&mut self, number: u32) {
        if let Some(kept) = self.kept.remove(&number) {
            self.at_home -= usize::from(!kept.away);
        }
    }

    /// The same for a run of blocks.
    pub fn forget_all(&mut self, start: u32, blocks: u32) {
        while let Some((&number, _)) = self.kept.range(start..start + blocks).next() {
            self.forget(number);
        }
    }

    /// Takes everything out of memory, also what is not at home yet, and puts
    /// what was there at another time in its place.
    pub fn exchange(&mut self, other: Memory) -> Memory {
        Memory {
            kept: core::mem::replace(&mut self.kept, other.kept),
            at_home: core::mem::replace(&mut self.at_home, other.at_home),
        }
    }

    /// A block that the journal has and its place on the disk does not have yet.
    pub fn away(&self, number: u32) -> Option<&Block> {
        self.kept.get(&number).filter(|kept| kept.away).map(|kept| &*kept.block)
    }

    /// Takes those of these blocks that are away out of memory. Some may not be
    /// there: they were given back since.
    pub fn take_away(&mut self, numbers: &BTreeSet<u32>) -> BTreeMap<u32, Box<Block>> {
        let mut taken = BTreeMap::new();
        for number in numbers {
            if let Some(kept) = self.kept.remove(number) {
                if kept.away {
                    taken.insert(*number, kept.block);
                } else {
                    self.kept.insert(*number, kept);
                }
            }
        }
        taken
    }

    /// Writes everything that is away to its place. It stays away until
    /// [`Self::all_at_home`] is called.
    pub fn bring_home(&mut self) -> Result<(), BlockError> {
        let mut request = Vec::new();
        let mut first = 0;
        let away: Vec<u32> = self.kept.iter().filter(|(_, kept)| kept.away).map(|(number, _)| *number).collect();
        for number in away {
            let end = first + (request.len() / BLOCK_BYTES) as u32;
            if number != end || request.len() >= REQUEST_BYTES {
                if !request.is_empty() {
                    self.write_blocks(first, &request)?;
                    request.clear();
                }
                first = number;
            }
            request.extend_from_slice(&self.kept[&number].block[..]);
        }
        if request.is_empty() { Ok(()) } else { self.write_blocks(first, &request) }
    }

    /// Everything that was away has arrived for good.
    pub fn all_at_home(&mut self) {
        self.kept.values_mut().for_each(|kept| kept.away = false);
        self.at_home = self.kept.len();
        while self.at_home > MOST_AT_HOME {
            self.make_room();
        }
    }

    /// A block as it is after `change`.
    pub fn view<'a>(&'a mut self, change: &'a Change, number: u32, part: Part) -> Result<&'a Block, FsError> {
        let block = match change.images.get(&number) {
            Some(image) => &**image,
            None => {
                self.load(number, part)?;
                self.clock += 1;
                let kept = self.kept.get_mut(&number).ok_or(part.damaged())?;
                kept.used = self.clock;
                &*kept.block
            }
        };
        check_part(block, part, number, &self.layout)?;
        Ok(block)
    }

    /// The same block, to be changed.
    pub fn image<'c>(&mut self, change: &'c mut Change, number: u32, part: Part) -> Result<&'c mut Block, FsError> {
        if !change.images.contains_key(&number) {
            let copy = Box::new(*self.view(change, number, part)?);
            change.images.insert(number, copy);
        }
        let image = change.images.get_mut(&number).ok_or(part.damaged())?;
        check_part(image, part, number, &self.layout)?;
        Ok(image)
    }

    /// A block that was free until now, with nothing in it but its mark.
    pub fn new_image<'c>(&self, change: &'c mut Change, number: u32, part: Part) -> &'c mut Block {
        let image = change.images.entry(number).or_insert_with(empty_block);
        image.fill(0);
        image[4..4 + part.mark().len()].copy_from_slice(part.mark());
        image
    }

    /// Puts the sums into the images of a change. Nodes have theirs already.
    pub fn seal(&self, change: &mut Change) {
        let nodes = self.layout.node_blocks();
        for (number, image) in change.images.iter_mut().filter(|(number, _)| !nodes.contains(number)) {
            self.id.seal(*number, &mut image[..]);
        }
    }
}

/// Looks whether a block is what it is asked for as. That the sum is right was
/// seen when it was read, but a number on the disk that is wrong can lead to a
/// block of another kind.
fn check_part(block: &Block, part: Part, number: u32, layout: &Layout) -> Result<(), FsError> {
    let right = block[4..].starts_with(part.mark())
        && match part {
            Part::Map(which) => {
                let first = [layout.block_map, layout.node_map][which];
                u32_at(block, 8) == number - first && u32_at(block, 12) == which as u32
            }
            _ => true,
        };
    if right { Ok(()) } else { Err(part.damaged()) }
}

/// A block of a map with nothing in use. The bits behind the last of `count`
/// are set, for they stand for nothing.
pub fn map_block(which: usize, index: u32, count: u32) -> Box<Block> {
    let mut block = empty_block();
    block[4..8].copy_from_slice(b"DMAP");
    put_u32(&mut block[..], 8, index);
    put_u32(&mut block[..], 12, which as u32);
    let there = count.saturating_sub(index * MAP_BITS).min(MAP_BITS);
    super::maps::fill(&mut block, there..MAP_BITS, true);
    block
}

const _: () = assert!(MAP_BITS.is_multiple_of(64) && NODES_IN_BLOCK == 8);
