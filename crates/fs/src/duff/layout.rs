//! Where everything is on a volume, and the blocks that say so: the
//! superblock and the two journal headers. `docs/DUFFFS.md` has the format in
//! full; the comments here say only what the code needs.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::collections::btree_map::Entry;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::block::SECTOR_SIZE;
use crate::bytes::{put_u32, put_u64, u32_at, u64_at};
use crate::crc::Crc32;
use crate::{FsError, Timestamp};

/// Bytes in a block, the unit of everything on a volume.
pub const BLOCK_BYTES: usize = 4096;
/// Sectors in a block.
pub const BLOCK_SECTORS: u64 = (BLOCK_BYTES / SECTOR_SIZE) as u64;
pub type Block = [u8; BLOCK_BYTES];

/// Where the bits begin in a block of a map, and how many there are.
pub const MAP_HEAD: usize = 16;
pub const MAP_BITS: u32 = ((BLOCK_BYTES - MAP_HEAD) * 8) as u32;
pub const NODE_BYTES: usize = 512;
pub const NODES_IN_BLOCK: u32 = (BLOCK_BYTES / NODE_BYTES) as u32;

/// The node of the root folder.
pub const ROOT: u32 = 1;
/// The folder for files that are too scattered to be removed in one change.
pub const ATTIC: u32 = 2;
/// Nodes with a smaller number than this are never given out.
pub const FIRST_FREE_NODE: u32 = 3;

pub const SUPERBLOCK: u32 = 0;
const LOG_START: u32 = 3;
/// Up to here there is a node for every four blocks of a new volume, and behind it one for
/// every 64: what makes a disk large is large files.
const DENSE: u32 = 1 << 18;
const BLOCKS_FOR_NODE: u32 = 4;
const BLOCKS_FOR_NODE_BEHIND: u32 = 64;
/// The smallest volume: 8 MiB.
pub const LEAST_BLOCKS: u32 = 2048;
/// How long the log can be.
pub const LOG_BLOCKS: Range<u32> = 256..8193;
const MARK: &[u8] = b"DUFFFS01";
const LABEL: usize = 89;
pub const MAX_LABEL_BYTES: usize = 64;

/// A block of zeros. A volume decides how many of them somebody needs, so there may
/// be no memory for one, and that is an error like any other.
pub fn empty_block() -> Result<Box<Block>, FsError> {
    copy_of(&[0; BLOCK_BYTES])
}

/// A copy of a block.
pub fn copy_of(block: &Block) -> Result<Box<Block>, FsError> {
    let mut copy = Vec::new();
    copy.try_reserve_exact(BLOCK_BYTES)?;
    copy.extend_from_slice(block);
    // It has as many bytes as a block, or there would have been no memory.
    copy.try_into().map_err(|_| FsError::NoMemory)
}

/// The block with this number among those there are, or one of zeros that is among
/// them from now on.
pub fn block_in(blocks: &mut BTreeMap<u32, Box<Block>>, number: u32) -> Result<&mut Block, FsError> {
    Ok(match blocks.entry(number) {
        Entry::Occupied(there) => there.into_mut(),
        Entry::Vacant(place) => place.insert(empty_block()?),
    })
}

/// The number that tells a volume from every other one. It goes into every sum,
/// so that nothing an older volume has left can be taken for a part of this one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct VolumeId(pub [u8; 16]);

impl VolumeId {
    /// The sum of a structure, which is to stand in its first four bytes.
    fn sum(&self, number: u32, bytes: &[u8]) -> u32 {
        let mut crc = Crc32::new();
        crc.add(&self.0);
        crc.add(&number.to_le_bytes());
        crc.add(&[0; 4]);
        crc.add(&bytes[4..]);
        crc.value()
    }

    /// Writes the sum into a structure that is complete otherwise.
    pub fn seal(&self, number: u32, bytes: &mut [u8]) {
        let sum = self.sum(number, bytes);
        put_u32(bytes, 0, sum);
    }

    /// Whether the sum of a structure is right.
    pub fn is_whole(&self, number: u32, bytes: &[u8]) -> bool {
        u32_at(bytes, 0) == self.sum(number, bytes)
    }
}

/// Where the parts of a volume are. All numbers are in blocks but for `nodes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub blocks: u32,
    pub log: u32,
    pub log_blocks: u32,
    pub block_map: u32,
    pub block_map_blocks: u32,
    pub node_map: u32,
    pub node_map_blocks: u32,
    pub node_table: u32,
    /// How many nodes there are, the first of which is never used.
    pub nodes: u32,
    pub data: u32,
}

impl Layout {
    /// The layout of a new volume of `blocks` blocks, of which there must be
    /// enough.
    pub fn new(blocks: u32) -> Self {
        let log_blocks = (blocks / 128).clamp(LOG_BLOCKS.start, LOG_BLOCKS.end - 1);
        let nodes = blocks.min(DENSE) / BLOCKS_FOR_NODE + blocks.saturating_sub(DENSE) / BLOCKS_FOR_NODE_BEHIND;
        Self::with(blocks, log_blocks, nodes)
    }

    /// The fewest blocks with which a new volume has so many nodes. That can be more than
    /// a volume can have.
    pub fn least_blocks(nodes: u64) -> u64 {
        let dense = (DENSE / BLOCKS_FOR_NODE) as u64;
        let behind = nodes.saturating_sub(dense).saturating_mul(BLOCKS_FOR_NODE_BEHIND as u64);
        (nodes.min(dense) * BLOCKS_FOR_NODE as u64).saturating_add(behind)
    }

    /// The parts follow one another, so three numbers say where everything is.
    /// They may be anything here; the result may be nonsense then.
    fn with(blocks: u32, log_blocks: u32, nodes: u32) -> Self {
        let block_map = LOG_START.saturating_add(log_blocks);
        let block_map_blocks = blocks.div_ceil(MAP_BITS);
        let node_map = block_map.saturating_add(block_map_blocks);
        let node_map_blocks = nodes.div_ceil(MAP_BITS);
        let node_table = node_map.saturating_add(node_map_blocks);
        Self {
            blocks,
            log: LOG_START,
            log_blocks,
            block_map,
            block_map_blocks,
            node_map,
            node_map_blocks,
            node_table,
            nodes,
            data: node_table.saturating_add(nodes.div_ceil(NODES_IN_BLOCK)),
        }
    }

    /// The blocks that contents, folders and extents can be in.
    pub fn data_blocks(&self) -> Range<u32> {
        self.data..self.blocks - 1
    }

    /// Whether all these blocks can be in use by files and folders.
    pub fn is_data(&self, start: u32, blocks: u32) -> bool {
        let end = start.checked_add(blocks);
        start >= self.data && blocks > 0 && end.is_some_and(|end| end < self.blocks)
    }

    /// The blocks of the node table.
    pub fn node_blocks(&self) -> Range<u32> {
        self.node_table..self.data
    }

    /// The nodes that are in one of these blocks: eight, but in the last one
    /// there may be fewer.
    pub fn nodes_in(&self, block: u32) -> Range<u32> {
        let first = (block - self.node_table) * NODES_IN_BLOCK;
        first..first.saturating_add(NODES_IN_BLOCK).min(self.nodes)
    }

    /// The block a node is in, and where it begins there.
    pub fn node_place(&self, node: u32) -> (u32, usize) {
        (self.node_table + node / NODES_IN_BLOCK, (node % NODES_IN_BLOCK) as usize * NODE_BYTES)
    }
}

/// What the superblock says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Superblock {
    pub layout: Layout,
    pub id: [u8; 16],
    pub made: i64,
    pub label: String,
    /// Whether the volume can do something that this driver does not know of
    /// and that has to be known to change it.
    pub only_to_read: bool,
}

impl Superblock {
    /// Reads the superblock that is in block `number` of a device with `room`
    /// blocks.
    pub fn parse(block: &Block, number: u32, room: u64) -> Result<Self, FsError> {
        let mut id = [0; 16];
        id.copy_from_slice(&block[64..80]);
        if !block[4..].starts_with(MARK) || !VolumeId(id).is_whole(number, block) {
            return Err(FsError::Corrupt("superblock"));
        }
        if u32_at(block, 12) != 0 || u32_at(block, 20) != BLOCK_BYTES as u32 {
            return Err(FsError::Unsupported("made by a newer version of DuffOS"));
        }
        let layout = Layout::with(u32_at(block, 24), u32_at(block, 32), u32_at(block, 56));
        let places = [
            layout.log,
            layout.log_blocks,
            layout.block_map,
            layout.block_map_blocks,
            layout.node_map,
            layout.node_map_blocks,
            layout.node_table,
            layout.nodes,
            layout.data,
        ];
        let agree = (0..).zip(places).all(|(index, place)| u32_at(block, 28 + index * 4) == place);
        // Room for the folder block of the attic at least.
        let fits = layout.data.saturating_add(2) <= layout.blocks && layout.blocks >= LEAST_BLOCKS;
        if !agree || !fits || !LOG_BLOCKS.contains(&layout.log_blocks) || layout.nodes < NODES_IN_BLOCK {
            return Err(FsError::Unsupported("the parts of the volume are not where they should be"));
        }
        if layout.blocks as u64 > room {
            return Err(FsError::Unsupported("the volume is larger than its partition"));
        }
        let label = &block[LABEL..LABEL + (block[88] as usize).min(MAX_LABEL_BYTES)];
        Ok(Self {
            layout,
            id,
            made: u64_at(block, 80) as i64,
            label: String::from_utf8_lossy(label).into_owned(),
            only_to_read: u32_at(block, 16) != 0,
        })
    }

    /// Makes the superblock for block `number` of a block. The label must not be too
    /// long.
    pub fn encode(&self, number: u32, block: &mut Block) {
        block.fill(0);
        block[4..4 + MARK.len()].copy_from_slice(MARK);
        let layout = &self.layout;
        let fields = [
            BLOCK_BYTES as u32,
            layout.blocks,
            layout.log,
            layout.log_blocks,
            layout.block_map,
            layout.block_map_blocks,
            layout.node_map,
            layout.node_map_blocks,
            layout.node_table,
            layout.nodes,
            layout.data,
        ];
        for (index, field) in fields.into_iter().enumerate() {
            put_u32(block, 20 + index * 4, field);
        }
        block[64..80].copy_from_slice(&self.id);
        put_u64(block, 80, self.made as u64);
        block[88] = self.label.len() as u8;
        block[LABEL..LABEL + self.label.len()].copy_from_slice(self.label.as_bytes());
        VolumeId(self.id).seal(number, block);
    }
}

/// Something was found to be damaged.
pub const NEEDS_CHECK: u32 = 1;
/// A repair is under way, and what can be made again is not there yet.
pub const IN_REPAIR: u32 = 2;

/// What a journal header says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub epoch: u64,
    pub flags: u32,
    /// When the volume was checked last, zero if never.
    pub last_check: i64,
}

impl Header {
    const MARK: &[u8] = b"DJHD";

    /// The block a header with this epoch goes to: the one that does not have
    /// the header that counts now.
    pub fn place(epoch: u64) -> u32 {
        1 + (epoch % 2) as u32
    }

    pub fn parse(block: &Block, number: u32, id: VolumeId) -> Option<Self> {
        let whole = block[4..].starts_with(Self::MARK) && id.is_whole(number, block);
        whole.then(|| Self {
            epoch: u64_at(block, 8),
            flags: u32_at(block, 16),
            last_check: u64_at(block, 24) as i64,
        })
    }

    /// Makes the header of a block.
    pub fn encode(&self, id: VolumeId, block: &mut Block) {
        block.fill(0);
        block[4..4 + Self::MARK.len()].copy_from_slice(Self::MARK);
        put_u64(block, 8, self.epoch);
        put_u32(block, 16, self.flags);
        put_u64(block, 24, self.last_check as u64);
        id.seal(Self::place(self.epoch), block);
    }
}

const DAY: i64 = 24 * 60 * 60;

/// Seconds from the beginning of 1970 to a time.
pub fn seconds(time: Timestamp) -> i64 {
    // Years that begin in March, so that the day that may be missing is the
    // last one of a year.
    let month = time.month as i64;
    let year = time.year as i64 - i64::from(month < 3);
    let day = (153 * (month + if month < 3 { 9 } else { -3 }) + 2) / 5 + time.day as i64 - 1;
    let days = year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + day - 719_468;
    days * DAY + time.hour as i64 * 3600 + time.minute as i64 * 60 + time.second as i64
}

/// The time that is so many seconds after the beginning of 1970. `None` if it
/// is in no year that has four digits or fewer.
pub fn timestamp(seconds: i64) -> Option<Timestamp> {
    let days = seconds.div_euclid(DAY).checked_add(719_468)?;
    let clock = seconds.rem_euclid(DAY);
    // Four hundred years are the shortest time after which the calendar
    // begins anew.
    let era = days.div_euclid(146_097);
    let day = days.rem_euclid(146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let number = if month < 10 { month + 3 } else { month - 9 };
    let year = era * 400 + year + i64::from(number < 3);
    (0..10_000).contains(&year).then_some(Timestamp {
        year: year as u16,
        month: number as u8,
        day: (day - (153 * month + 2) / 5 + 1) as u8,
        hour: (clock / 3600) as u8,
        minute: (clock / 60 % 60) as u8,
        second: (clock % 60) as u8,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: VolumeId = VolumeId([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);

    /// The numbers of `docs/DUFFFS.md`, section 3.
    #[test]
    fn the_parts_are_where_the_document_says() {
        let cases: [(u64, [u32; 8]); 6] = [
            (2048, [256, 259, 1, 260, 1, 261, 512, 325]),
            (22_016, [256, 259, 1, 260, 1, 261, 5504, 949]),
            (262_144, [2048, 2051, 9, 2060, 3, 2063, 65_536, 10_255]),
            (1_048_576, [8192, 8195, 33, 8228, 3, 8231, 77_824, 17_959]),
            (244_140_625, [8192, 8195, 7480, 15_675, 119, 15_794, 3_876_137, 500_312]),
            (u32::MAX as u64, [8192, 8195, 131_587, 139_782, 2058, 141_840, 67_170_303, 8_538_128]),
        ];
        for (blocks, expected) in cases {
            let layout = Layout::new(blocks as u32);
            let found = [
                layout.log_blocks,
                layout.block_map,
                layout.block_map_blocks,
                layout.node_map,
                layout.node_map_blocks,
                layout.node_table,
                layout.nodes,
                layout.data,
            ];
            assert_eq!(found, expected, "{blocks} blocks");
            assert_eq!(layout.log, 3);
            assert!(layout.is_data(layout.data, 1) && !layout.is_data(layout.data - 1, 2));
            assert!(layout.is_data(layout.blocks - 2, 1) && !layout.is_data(layout.blocks - 2, 2));
            assert!(!layout.is_data(layout.data, 0) && !layout.is_data(u32::MAX, u32::MAX));
            assert_eq!(layout.nodes_in(layout.node_table), 0..8);
            assert_eq!(layout.nodes_in(layout.data - 1), (layout.nodes - 1) / 8 * 8..layout.nodes);
        }
    }

    /// With so many blocks there are as many nodes as are wanted, and with one less there
    /// are not.
    #[test]
    fn a_volume_has_to_be_so_large_for_its_nodes() {
        for nodes in [512, 513, 5504, 65_535, 65_536, 65_537, 77_824, 200_003, 67_170_303] {
            let blocks = Layout::least_blocks(nodes);
            let nodes_with = |blocks: u64| Layout::new(u32::try_from(blocks).unwrap()).nodes as u64;
            assert_eq!(nodes_with(blocks), nodes, "{blocks} blocks");
            assert!(nodes_with(blocks - 1) < nodes, "{blocks} blocks");
        }
        assert!(Layout::least_blocks(67_170_304) > u32::MAX as u64);
        assert_eq!(Layout::least_blocks(u64::MAX), u64::MAX);
    }

    /// A table can be made with any number of nodes. The last one of all must not
    /// lead behind the end of 32 bits.
    #[test]
    fn a_table_with_as_many_nodes_as_can_be_numbered() {
        let layout = Layout::with(u32::MAX, 8192, u32::MAX);
        assert!(layout.data < layout.blocks);
        assert_eq!(layout.nodes_in(layout.data - 1), u32::MAX - 7..u32::MAX);
        assert_eq!(layout.node_place(u32::MAX - 1).0, layout.data - 1);
    }

    #[test]
    fn sums_are_those_of_the_document() {
        let mut block = [0; BLOCK_BYTES];
        assert_eq!(ID.sum(5, &block), 0x5E2A_923C);
        block[4..8].copy_from_slice(b"DFLD");
        for (offset, value) in [(8, 1), (12, 1), (16, 0x1234_5678), (20, 3)] {
            put_u32(&mut block[..], offset, value);
        }
        ID.seal(325, &mut block[..]);
        assert_eq!(u32_at(&block[..], 0), 0xDF9C_126B);
        assert!(ID.is_whole(325, &block[..]));
        // The same bytes in another place, or on another volume, are nothing.
        assert!(!ID.is_whole(326, &block[..]));
        assert!(!VolumeId([0; 16]).is_whole(325, &block[..]));
    }

    fn superblock() -> Superblock {
        Superblock {
            layout: Layout::new(22_016),
            id: ID.0,
            made: 1_798_031_107,
            label: "Duff\u{e9}".into(),
            only_to_read: false,
        }
    }

    #[test]
    fn a_superblock_is_read_as_it_was_written() {
        let superblock = superblock();
        for number in [0, 22_015] {
            let mut block = [0; BLOCK_BYTES];
            superblock.encode(number, &mut block);
            assert_eq!(Superblock::parse(&block, number, 22_016), Ok(superblock.clone()));
            assert_eq!(Superblock::parse(&block, number + 1, 30_000), Err(FsError::Corrupt("superblock")));
            assert!(matches!(Superblock::parse(&block, number, 22_015), Err(FsError::Unsupported(_))));
            for byte in [0, 4, 11, 24, 70, 100, 4095] {
                let mut damaged = block;
                damaged[byte] ^= 4;
                assert_eq!(Superblock::parse(&damaged, number, 22_016), Err(FsError::Corrupt("superblock")), "{byte}");
            }
        }
    }

    #[test]
    fn a_superblock_that_makes_no_sense_is_refused() {
        let changed = |offset: usize, value: u32| {
            let mut block = [0; BLOCK_BYTES];
            superblock().encode(0, &mut block);
            put_u32(&mut block, offset, value);
            ID.seal(0, &mut block);
            Superblock::parse(&block, 0, u64::MAX)
        };
        assert!(matches!(changed(12, 1), Err(FsError::Unsupported("made by a newer version of DuffOS"))));
        assert!(changed(16, 0x8000).unwrap().only_to_read);
        let mut right = [0; BLOCK_BYTES];
        superblock().encode(0, &mut right);
        for offset in (20..64).step_by(4) {
            for value in [0, 1, 950, 0x7FFF_FFFF, 0x8000_0000, u32::MAX] {
                let same = u32_at(&right[..], offset) == value;
                assert_eq!(changed(offset, value).is_ok(), same, "{value} at {offset}");
            }
        }
    }

    #[test]
    fn journal_headers() {
        let header = Header { epoch: 0x1_0000_0003, flags: NEEDS_CHECK, last_check: -5 };
        assert_eq!((Header::place(header.epoch), Header::place(8)), (2, 1));
        let mut block = [1; BLOCK_BYTES];
        header.encode(ID, &mut block);
        assert_eq!(Header::parse(&block, 2, ID), Some(header));
        assert_eq!(Header::parse(&block, 1, ID), None);
        assert_eq!(Header::parse(&[0; BLOCK_BYTES], 2, ID), None);
    }

    #[test]
    fn times_of_every_kind() {
        let at = |year, month, day, hour, minute, second| Timestamp { year, month, day, hour, minute, second };
        let cases = [
            (at(1970, 1, 1, 0, 0, 0), 0),
            (at(1980, 1, 1, 0, 0, 0), 315_532_800),
            (at(2000, 2, 29, 23, 59, 59), 951_868_799),
            (at(2026, 12, 23, 13, 5, 7), 1_798_031_107),
        ];
        for (time, expected) in cases {
            assert_eq!(seconds(time), expected, "{time}");
            assert_eq!(timestamp(expected), Some(time));
        }
        // Every day from 1600 to 2400, and each is one more than the one before.
        let mut expected = seconds(at(1600, 1, 1, 12, 0, 0));
        for year in 1600..2400u16 {
            for month in 1..=12 {
                let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
                let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month as usize - 1];
                for day in 1..=days {
                    let time = at(year, month, day, 12, 0, 0);
                    assert_eq!((seconds(time), timestamp(expected)), (expected, Some(time)));
                    expected += DAY;
                }
            }
        }
        // What is no time of a calendar does no harm.
        for wrong in [i64::MIN, i64::MAX, -1 << 40, 1 << 40] {
            assert_eq!(timestamp(wrong), None);
        }
        seconds(at(0, 0, 0, 255, 255, 255));
        seconds(at(u16::MAX, 255, 255, 0, 0, 0));
    }
}
