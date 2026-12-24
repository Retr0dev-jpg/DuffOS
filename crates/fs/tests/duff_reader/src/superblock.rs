//! The superblock, and with it where everything is (section 3 of the document).

use crate::BLOCK;
use crate::findings::{Notes, Place};
use crate::source::Source;
use crate::sum::{Id, i64_at, is_whole, u32_at};

/// How many bits a block of a map has.
pub const BITS: u32 = 32_640;

/// What the superblock says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Superblock {
    /// `B`, the number of blocks.
    pub blocks: u32,
    /// The first block of the log and `J`, the number of its blocks.
    pub log: u32,
    pub log_blocks: u32,
    pub block_map: u32,
    pub block_map_blocks: u32,
    pub node_map: u32,
    pub node_map_blocks: u32,
    pub node_table: u32,
    /// `N`, the number of nodes.
    pub nodes: u32,
    /// The first data block.
    pub data: u32,
    pub id: Id,
    /// When the volume was made, in seconds since the beginning of 1970.
    pub made: i64,
    pub name: String,
    /// Features that only a writer must know. Not one is known: with any of
    /// them nothing must be written to the volume.
    pub writer_features: u32,
}

impl Superblock {
    /// Finds the superblock of a volume (section 3.1). The error says why
    /// there is none, or why the volume cannot be read.
    pub fn find(source: &mut dyn Source, notes: &mut Notes) -> Result<Self, String> {
        let first = read(source, 0);
        let last_place = u32::try_from(source.bytes() / BLOCK as u64).ok().and_then(|blocks| blocks.checked_sub(1));

        let (place, bytes) = match &first {
            Ok(bytes) if is_superblock(bytes, 0) => (0, bytes.clone()),
            _ => {
                if let Some(name) = first.as_ref().ok().and_then(|bytes| other_system(bytes)) {
                    return Err(format!("this is {name}"));
                }
                let what = match &first {
                    Ok(_) => "is not a whole superblock".into(),
                    Err(error) => format!("cannot be read ({error})"),
                };
                let copy = last_place.and_then(|place| Some((place, read(source, place).ok()?)));
                let copy = copy.filter(|(place, bytes)| {
                    is_superblock(bytes, *place) && u32_at(bytes, 24).checked_sub(1) == Some(*place)
                });
                let Some(copy) = copy else {
                    return Err(format!("block 0 {what}, and there is no copy of it at the end"));
                };
                notes.fault("8, 1", Place::Block(0), what);
                copy
            }
        };
        let superblock = Self::parse(&bytes, place, source.bytes(), notes)?;
        let behind_name = 89 + usize::from(bytes[88]).min(64);
        notes.zeros(Place::Block(place), "what is behind the name in the superblock", &bytes[behind_name..]);

        // The copy is held against the first one. If it was used itself, there
        // is nothing to hold it against.
        let end = superblock.blocks - 1;
        if place == 0 {
            match read(source, end) {
                Err(error) => notes.fault(
                    "8, 1",
                    Place::Block(end),
                    format!("the copy of the superblock, cannot be read ({error})"),
                ),
                Ok(copy) if !is_superblock(&copy, end) => {
                    notes.fault("8, 1", Place::Block(end), "is not a whole superblock, but should be the copy");
                }
                Ok(copy) if copy[4..] != bytes[4..] => {
                    notes.fault("8, 1", Place::Block(end), "is another superblock than the one in block 0");
                }
                Ok(_) => {}
            }
        }
        Ok(superblock)
    }

    fn parse(bytes: &[u8], place: u32, partition: u64, notes: &mut Notes) -> Result<Self, String> {
        let must_know = u32_at(bytes, 12);
        if must_know != 0 {
            return Err(format!("the volume has features that are not known here ({must_know:#x})"));
        }
        let block_bytes = u32_at(bytes, 20);
        if block_bytes as usize != BLOCK {
            return Err(format!("the superblock speaks of blocks of {block_bytes} bytes"));
        }
        // The name is nothing that a reader needs, and nobody can repair it.
        let name = &bytes[89..89 + usize::from(bytes[88]).min(64)];
        let is_name = |name| str::from_utf8(name).is_ok_and(|name| name.is_empty() || crate::name::wrong(name).is_none());
        if bytes[88] > 64 || !is_name(name) {
            notes.remark("3.1", Place::Block(place), "has a name for the volume that cannot be one");
        }
        let superblock = Self {
            blocks: u32_at(bytes, 24),
            log: u32_at(bytes, 28),
            log_blocks: u32_at(bytes, 32),
            block_map: u32_at(bytes, 36),
            block_map_blocks: u32_at(bytes, 40),
            node_map: u32_at(bytes, 44),
            node_map_blocks: u32_at(bytes, 48),
            node_table: u32_at(bytes, 52),
            nodes: u32_at(bytes, 56),
            data: u32_at(bytes, 60),
            id: bytes[64..80].try_into().unwrap(),
            made: i64_at(bytes, 80),
            name: String::from_utf8_lossy(name).into_owned(),
            writer_features: u32_at(bytes, 16),
        };
        superblock.agrees(partition)?;
        Ok(superblock)
    }

    /// Whether the sizes and places are the ones the document gives.
    fn agrees(&self, partition: u64) -> Result<(), String> {
        if self.blocks < 2048 {
            return Err(format!("a volume has at least 2048 blocks, not {}", self.blocks));
        }
        if u64::from(self.blocks) * BLOCK as u64 > partition {
            return Err(format!("the volume has {} blocks, which is more than there is room for", self.blocks));
        }
        if !(256..=8192).contains(&self.log_blocks) {
            return Err(format!("a log has 256 to 8192 blocks, not {}", self.log_blocks));
        }
        if self.nodes < 8 {
            return Err(format!("a volume has at least 8 nodes, not {}", self.nodes));
        }
        // In 64 bits, because the numbers are not known to be sensible yet.
        let mut at = 3;
        for (what, first, blocks, must) in [
            ("log", self.log, self.log_blocks, self.log_blocks),
            ("block map", self.block_map, self.block_map_blocks, self.blocks.div_ceil(BITS)),
            ("node map", self.node_map, self.node_map_blocks, self.nodes.div_ceil(BITS)),
            ("node table", self.node_table, self.nodes.div_ceil(8), self.nodes.div_ceil(8)),
        ] {
            if u64::from(first) != at || blocks != must {
                return Err(format!("the {what} has {must} blocks from block {at} on, not {blocks} from block {first} on"));
            }
            at += u64::from(blocks);
        }
        if u64::from(self.data) != at {
            return Err(format!("the first data block is block {at}, not block {}", self.data));
        }
        if at >= u64::from(self.blocks - 1) {
            return Err("there is no room for data behind the node table".into());
        }
        Ok(())
    }

    /// Whether `count` blocks from the block `first` on are in the data part.
    pub fn is_data(&self, first: u32, count: u32) -> bool {
        first >= self.data && u64::from(first) + u64::from(count) < u64::from(self.blocks)
    }

    /// How many blocks a folder has at most.
    pub fn folder_blocks(&self) -> u32 {
        self.nodes / 510 + 1
    }
}

fn read(source: &mut dyn Source, block: u32) -> Result<Vec<u8>, String> {
    let mut bytes = vec![0; BLOCK];
    source.read_at(u64::from(block) * BLOCK as u64, &mut bytes)?;
    Ok(bytes)
}

fn is_superblock(bytes: &[u8], place: u32) -> bool {
    bytes[4..12] == *b"DUFFFS01" && is_whole(&bytes[64..80].try_into().unwrap(), place, bytes)
}

/// The file system that begins with this block, if it is one that is known and
/// not DuffFS. Its marks are where its maker has put them. Whoever made it need
/// not have touched the end of the partition, where the copy of an older DuffFS
/// volume may still be.
fn other_system(bytes: &[u8]) -> Option<&'static str> {
    let marks: [(usize, &[u8], &'static str); 8] = [
        (3, b"NTFS    ", "NTFS"),
        (3, b"EXFAT   ", "exFAT"),
        (3, b"-FVE-FS-", "encrypted by BitLocker"),
        (0, b"LUKS\xBA\xBE", "encrypted by LUKS"),
        (0, b"DUFFLOCK", "encrypted by DuffOS"),
        (0, b"DuffOS swap", "swap of DuffOS"),
        (4086, b"SWAPSPACE2", "swap of Linux"),
        (1080, b"\x53\xEF", "ext2, ext3 or ext4"),
    ];
    // The mark of FAT is that of any sector a computer can be started from, so
    // the numbers behind the name have to be possible as well: bytes in a
    // sector, sectors in a cluster, reserved sectors, copies of the table.
    let sector = u32_at(bytes, 11) & 0xFFFF;
    let is_fat = sector.is_power_of_two()
        && (512..=4096).contains(&sector)
        && bytes[13].is_power_of_two()
        && bytes[14..16] != [0; 2]
        && bytes[16] != 0
        && bytes[510..512] == *b"\x55\xAA";
    let marked = marks.iter().find(|(at, mark, _)| bytes[*at..].starts_with(mark));
    marked.map(|(.., name)| *name).or(is_fat.then_some("FAT"))
}

/// The two sizes that are free to choose, as whoever makes a volume takes them:
/// `J` and `N`.
pub fn usual_sizes(blocks: u32) -> (u32, u32) {
    const GIB: u32 = 262_144;
    ((blocks / 128).clamp(256, 8192), blocks.min(GIB) / 4 + blocks.saturating_sub(GIB) / 64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table at the end of section 3.
    #[test]
    fn the_volumes_of_the_document() {
        for (blocks, log_blocks, block_map, node_map, node_table, nodes, data) in [
            (2_048, 256, (259, 1), (260, 1), 261, 512, 325),
            (22_016, 256, (259, 1), (260, 1), 261, 5_504, 949),
            (262_144, 2_048, (2_051, 9), (2_060, 3), 2_063, 65_536, 10_255),
            (1_048_576, 8_192, (8_195, 33), (8_228, 3), 8_231, 77_824, 17_959),
            (244_140_625, 8_192, (8_195, 7_480), (15_675, 119), 15_794, 3_876_137, 500_312),
        ] {
            assert_eq!(usual_sizes(blocks), (log_blocks, nodes));
            let mut superblock = Superblock {
                blocks,
                log: 3,
                log_blocks,
                block_map: block_map.0,
                block_map_blocks: block_map.1,
                node_map: node_map.0,
                node_map_blocks: node_map.1,
                node_table,
                nodes,
                data,
                id: [0; 16],
                made: 0,
                name: String::new(),
                writer_features: 0,
            };
            let partition = u64::from(blocks) * BLOCK as u64;
            assert_eq!(superblock.agrees(partition), Ok(()));
            assert!(superblock.agrees(partition - 1).is_err());
            superblock.data += 1;
            assert!(superblock.agrees(partition).is_err());
        }
    }
}
