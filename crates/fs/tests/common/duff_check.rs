//! Looks whether a DuffFS volume with an empty log is in order: everything in
//! section 8 of `docs/DUFFFS.md`, read from the blocks themselves and not by
//! the driver.
//!
//! This is for the tests of the driver, to notice what does not show in the
//! files: a block that is lost, one that is used twice, a wrong count.
//!
//! It is by the author of the driver, who may have misunderstood the document
//! twice in the same way. So the second reader (`tests/duff_reader`), which was
//! made by somebody else, looks at every volume as well, and has to find the
//! same.

use std::collections::{BTreeMap, BTreeSet};

use duffos_duff_reader as second;
use duffos_fs::crc::Crc32;
use duffos_fs::name::{names_equal, validate};

pub type Block = [u8; 4096];

/// What was found on a volume that is in order.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Checked {
    pub files: usize,
    pub folders: usize,
    pub free_blocks: u32,
    /// The first extent block and the first folder block there is.
    pub an_extent_block: Option<u32>,
    pub folder_blocks: Vec<u32>,
    pub extent_blocks: usize,
    /// The nodes in use, by their number: the block each is in, and where it
    /// begins there.
    pub nodes: BTreeMap<u32, (u32, usize)>,
    pub most_extents: usize,
    pub epoch: u64,
}

struct Node {
    folder: bool,
    parent: u32,
    name: String,
    blocks: Vec<u32>,
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

/// The sum of a structure (section 2.1).
pub fn sum(id: &[u8], number: u32, bytes: &[u8]) -> u32 {
    let mut crc = Crc32::new();
    crc.add(id);
    crc.add(&number.to_le_bytes());
    crc.add(&[0; 4]);
    crc.add(&bytes[4..]);
    crc.value()
}

/// The hash of a name (section 5.2), in other words than those of the driver.
fn hash(name: &str) -> u32 {
    let folded: String = name.chars().flat_map(char::to_lowercase).collect();
    let mut bytes: Vec<u8> = folded.bytes().map(|byte| if byte < 0x80 { byte } else { 0xFF }).collect();
    bytes.dedup_by(|a, b| *a == 0xFF && *b == 0xFF);
    bytes.iter().fold(0x811C_9DC5, |hash: u32, byte| (hash ^ *byte as u32).wrapping_mul(0x0100_0193))
}

/// Whether the first record of an epoch is at the beginning of the log and
/// counts (section 7.2).
fn is_record(read: &dyn Fn(u32) -> Block, id: &[u8], log: u32, epoch: u64) -> bool {
    let first = read(log);
    if !(first[4..].starts_with(b"DJRC") && u64_at(&first, 8) == epoch && u32_at(&first, 16) == 0) {
        return false;
    }
    let [bytes, images, pieces] = [20, 24, 28].map(|at| u32_at(&first, at) as usize);
    let blocks = bytes.div_ceil(4096) as u32;
    let head: Vec<u8> = (log..log + blocks).flat_map(read).collect();
    let crc = |bytes: &mut dyn Iterator<Item = u8>| {
        let mut crc = Crc32::new();
        bytes.for_each(|byte| crc.add(&[byte]));
        crc.value()
    };
    bytes == 64 + images * 8 + pieces * 16
        && u32_at(&head, 0) == sum(id, log, &head)
        && (0..images).all(|image| {
            u32_at(&head, 64 + image * 8 + 4) == crc(&mut read(log + blocks + image as u32).into_iter())
        })
        && (0..pieces).map(|piece| 64 + images * 8 + piece * 16).all(|at| {
            let place = u64_at(&head, at);
            let bytes = place..place + u32_at(&head, at + 8) as u64;
            // Byte by byte: they begin and end anywhere.
            let mut block = (u32::MAX, [0; 4096]);
            u32_at(&head, at + 12)
                == crc(&mut bytes.map(|byte| {
                    let number = (byte / 4096) as u32;
                    if block.0 != number {
                        block = (number, read(number));
                    }
                    block.1[byte as usize % 4096]
                }))
        })
}

macro_rules! demand {
    ($holds:expr, $($words:tt)*) => {
        if !$holds {
            return Err(format!($($words)*));
        }
    };
}

/// Looks at a volume, whose blocks `read` returns, and lets the second reader
/// look at it.
pub fn check(read: &dyn Fn(u32) -> Block) -> Result<Checked, String> {
    let checked = check_alone(read)?;
    second_opinion(read, &checked)?;
    Ok(checked)
}

/// The same without the second reader, who reads every node there is: for
/// where there are very many volumes to look at.
pub fn check_alone(read: &dyn Fn(u32) -> Block) -> Result<Checked, String> {
    let superblock = read(0);
    let id = &superblock[64..80].to_vec();
    let is_whole = |number: u32, bytes: &[u8]| u32_at(bytes, 0) == sum(id, number, bytes);
    demand!(is_whole(0, &superblock) && superblock[4..].starts_with(b"DUFFFS01"), "superblock");
    let fields: Vec<u32> = (12..64).step_by(4).map(|at| u32_at(&superblock, at)).collect();
    let [must_know, may_write, block_bytes, blocks, log, log_blocks] = fields[..6].try_into().unwrap();
    let [block_map, block_map_blocks, node_map, node_map_blocks, table, nodes, data] = fields[6..].try_into().unwrap();
    demand!((must_know, may_write, block_bytes) == (0, 0, 4096), "features");
    demand!((256..=8192).contains(&log_blocks) && log == 3, "log of {log_blocks} blocks");
    demand!(block_map == log + log_blocks && block_map_blocks == blocks.div_ceil(32_640), "place of the block map");
    demand!(node_map == block_map + block_map_blocks && node_map_blocks == nodes.div_ceil(32_640), "place of the node map");
    demand!(table == node_map + node_map_blocks && data == table + nodes.div_ceil(8), "place of the nodes");
    let copy = read(blocks - 1);
    demand!(is_whole(blocks - 1, &copy) && copy[4..] == superblock[4..], "copy of the superblock");

    // The log has to be empty, or this is not the state of the volume.
    let header = |number: u32| {
        let block = read(number);
        (is_whole(number, &block) && block[4..].starts_with(b"DJHD")).then(|| (u64_at(&block, 8), u32_at(&block, 16)))
    };
    let [first, second] = [header(1), header(2)];
    // A power cut may have spoiled the one that was being written.
    let Some((epoch, flags)) = first.max(second) else {
        return Err("both journal headers".into());
    };
    demand!(flags == 0, "the volume says that it needs a check");
    demand!(first.max(second) == header(1 + (epoch % 2) as u32), "a header in the wrong place");
    demand!(!is_record(read, id, log, epoch), "there is something in the log");

    let bits = |first: u32, which: u32, count: u32| -> Result<Vec<bool>, String> {
        let mut bits = Vec::new();
        for index in 0..count.div_ceil(32_640) {
            let block = read(first + index);
            let right = is_whole(first + index, &block)
                && block[4..].starts_with(b"DMAP")
                && u32_at(&block, 8) == index
                && u32_at(&block, 12) == which;
            demand!(right, "map {which}, block {index}");
            bits.extend((0..32_640).map(|bit| block[16 + bit / 8] >> (bit % 8) & 1 != 0));
        }
        demand!(bits[count as usize..].iter().all(|bit| *bit), "bits of map {which} that stand for nothing");
        bits.truncate(count as usize);
        Ok(bits)
    };
    let used_blocks = bits(block_map, 0, blocks)?;
    let used_nodes = bits(node_map, 1, nodes)?;

    let mut checked = Checked { epoch, ..Checked::default() };
    // The blocks in use, and by whom.
    let mut in_use: BTreeMap<u32, u32> = BTreeMap::new();
    let mut found: BTreeMap<u32, Node> = BTreeMap::new();
    for number in 0..nodes {
        let used = used_nodes[number as usize];
        let around = number / 8 * 8;
        if !used && !(around..(around + 8).min(nodes)).any(|other| used_nodes[other as usize]) {
            continue;
        }
        let place = (number % 8) as usize * 512;
        let block = read(table + number / 8);
        let raw = &block[place..place + 512];
        if number == 0 || !used {
            demand!(number != 0 || used, "node 0 is free");
            demand!(!is_whole(number, raw) || raw[12] == 0, "node {number} is in use, and free in the map");
            continue;
        }
        demand!(is_whole(number, raw) && u32_at(raw, 4) == number, "node {number}");
        demand!(matches!(raw[12], 1 | 2) && u16::from_le_bytes([raw[14], raw[15]]) < 16, "kind of node {number}");
        let folder = raw[12] == 2;
        let name = String::from_utf8(raw[176..176 + raw[57] as usize].to_vec()).map_err(|_| format!("name of {number}"))?;
        demand!(if number < 3 { name.is_empty() && folder } else { validate(&name).is_ok() }, "name of {number}");
        checked.nodes.insert(number, (table + number / 8, place));

        let size = u64_at(raw, 24);
        let (mut next, total, here) = (u32_at(raw, 48), u32_at(raw, 52) as usize, raw[56] as usize);
        demand!(here == total.min(14), "node {number} has {here} of {total} extents");
        let extents_of = |raw: &[u8], count: usize| -> Vec<(u32, u32)> {
            (0..count).map(|index| (u32_at(raw, index * 8), u32_at(raw, index * 8 + 4))).collect()
        };
        let mut extents = extents_of(&raw[64..], here);
        let mut index = 0;
        while next != 0 {
            let block = read(next);
            let count = u32_at(&block, 20) as usize;
            let right = is_whole(next, &block)
                && block[4..].starts_with(b"DEXT")
                && (u32_at(&block, 8), u32_at(&block, 12)) == (number, index)
                && count == (total - extents.len()).min(509)
                && count > 0;
            demand!(right, "extent block {next} of node {number}");
            demand!(in_use.insert(next, number).is_none(), "block {next} is used twice");
            checked.an_extent_block.get_or_insert(next);
            checked.extent_blocks += 1;
            extents.extend(extents_of(&block[24..], count));
            next = u32_at(&block, 16);
            index += 1;
        }
        demand!(extents.len() == total, "node {number} has {} of {total} extents", extents.len());
        checked.most_extents = checked.most_extents.max(total);
        let mut own = Vec::new();
        for (start, count) in extents {
            demand!(start >= data && count > 0 && start + count < blocks, "extent {start}, {count} of node {number}");
            own.extend(start..start + count);
        }
        demand!(own.len() as u64 == size.div_ceil(4096), "node {number}: {} blocks for {size} bytes", own.len());
        for block in &own {
            demand!(in_use.insert(*block, number).is_none(), "block {block} is used twice, by node {number} as well");
        }
        let most = nodes as usize / 510 + 1;
        demand!(!folder || size.is_multiple_of(4096) && own.len() <= most, "size of folder {number}");
        *if folder { &mut checked.folders } else { &mut checked.files } += 1;
        let blocks = if folder { own } else { Vec::new() };
        found.insert(number, Node { folder, parent: u32_at(raw, 20), name, blocks });
    }

    for number in 0..blocks {
        let fixed = number < data || number == blocks - 1;
        let used = fixed || in_use.contains_key(&number);
        demand!(used_blocks[number as usize] == used, "block {number}: in use {used}, the map says otherwise");
        checked.free_blocks += u32::from(!used);
    }

    let mut entered: BTreeSet<u32> = BTreeSet::from([1, 2]);
    for (number, folder) in found.iter().filter(|(_, node)| node.folder) {
        let mut names: Vec<&str> = Vec::new();
        for block_number in &folder.blocks {
            let block = read(*block_number);
            let right = is_whole(*block_number, &block) && block[4..].starts_with(b"DFLD") && u32_at(&block, 8) == *number;
            demand!(right, "folder block {block_number} of node {number}");
            checked.folder_blocks.push(*block_number);
            let mut taken = 0;
            for place in block[16..].as_chunks::<8>().0 {
                let (hashed, child) = (u32_at(place, 0), u32_at(place, 4));
                if child == 0 {
                    continue;
                }
                taken += 1;
                let Some(node) = found.get(&child) else {
                    return Err(format!("folder {number} leads to node {child}, which is free"));
                };
                demand!(entered.insert(child), "node {child} is entered twice");
                demand!(node.parent == *number, "node {child} is in {number} and says {}", node.parent);
                demand!(hash(&node.name) == hashed, "hash of {:?}", node.name);
                names.push(&node.name);
            }
            demand!(u32_at(&block, 12) == taken, "folder block {block_number} has {taken} places taken");
        }
        // Names that are the same have the same hash, but this does not rest
        // on it.
        names.sort_by_cached_key(|name| name.to_lowercase());
        demand!(*number == 2 || names.windows(2).all(|pair| !names_equal(pair[0], pair[1])), "a name twice in {number}");
    }
    demand!(entered.len() == found.len(), "{} nodes are entered nowhere", found.len() - entered.len());
    demand!(found[&1].parent == 1 && found[&2].parent == 2, "the parents of the first nodes");
    for number in found.keys() {
        let mut at = *number;
        let mut steps = 0;
        while at > 2 {
            at = found[&at].parent;
            steps += 1;
            demand!(steps <= found.len(), "node {number} is in itself");
        }
    }
    // Not the attic, and not the root.
    checked.folders -= 2;
    Ok(checked)
}

/// A volume for the second reader.
struct Blocks<'a> {
    read: &'a dyn Fn(u32) -> Block,
    blocks: u32,
}

impl second::Source for Blocks<'_> {
    fn bytes(&self) -> u64 {
        self.blocks as u64 * 4096
    }

    fn read_at(&mut self, at: u64, into: &mut [u8]) -> Result<(), String> {
        let mut done = 0;
        while done < into.len() {
            let place = at as usize + done;
            let block = (self.read)((place / 4096) as u32);
            let part = &block[place % 4096..];
            let length = part.len().min(into.len() - done);
            into[done..done + length].copy_from_slice(&part[..length]);
            done += length;
        }
        Ok(())
    }
}

/// Lets the second reader look at a volume in which nothing wrong was found.
fn second_opinion(read: &dyn Fn(u32) -> Block, checked: &Checked) -> Result<(), String> {
    let blocks = u32_at(&read(0), 24);
    let volume = second::read(&mut Blocks { read, blocks }).map_err(|error| format!("second reader: {error}"))?;
    // What a free node says of itself need not be found.
    let is_wrong = |fault: &&second::Finding| fault.section != "8, 9";
    if let Some(fault) = volume.faults.list.iter().find(is_wrong) {
        return Err(format!("second reader: {fault}"));
    }
    demand!(volume.journal.records.is_empty(), "second reader: the log is not empty");
    demand!(volume.nodes.keys().eq(checked.nodes.keys()), "second reader: other nodes are in use");
    let folders = volume.nodes.values().filter(|node| node.kind == second::Kind::Folder).count() - 2;
    let found = (folders, volume.free_blocks, volume.journal.epoch);
    let expected = (checked.folders, checked.free_blocks, checked.epoch);
    demand!(found == expected, "second reader: {found:?} folders, free blocks and epoch, not {expected:?}");
    Ok(())
}

/// The same for a volume that is in memory as a whole.
pub fn check_image(image: &[u8]) -> Result<Checked, String> {
    check(&|number| image[number as usize * 4096..][..4096].try_into().unwrap())
}
