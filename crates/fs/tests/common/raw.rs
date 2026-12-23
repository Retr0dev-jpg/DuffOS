//! A DuffFS volume as bytes, looked at and changed by hand: this is how the
//! tests damage one. It goes by `docs/DUFFFS.md` and knows nothing of the
//! driver. The log of the volume has to be empty.

use std::collections::BTreeMap;

use super::cut::Rng;
use super::duff_check;

pub const BLOCK: usize = 4096;
const NODE: usize = 512;

/// Offsets in a node.
pub const KIND: usize = 12;
pub const MODE: usize = 14;
pub const PARENT: usize = 20;
pub const SIZE: usize = 24;
pub const CHANGED: usize = 40;
pub const EXTENTS: usize = 52;
pub const EXTENTS_HERE: usize = 56;
pub const NAME_BYTES: usize = 57;
pub const FIRST_EXTENT: usize = 64;
pub const NAME: usize = 176;

pub fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

pub fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

#[derive(Clone)]
pub struct Raw {
    pub bytes: Vec<u8>,
    /// The superblock as it was in the beginning, so that it can be damaged too.
    superblock: Vec<u8>,
}

impl Raw {
    /// One of the two superblocks has to be whole.
    pub fn new(bytes: Vec<u8>) -> Self {
        let whole = [0, bytes.len() / BLOCK - 1].into_iter().find_map(|number| {
            let block = &bytes[number * BLOCK..][..BLOCK];
            (u32_at(block, 0) == duff_check::sum(&block[64..80], number as u32, block)).then(|| block.to_vec())
        });
        Self { superblock: whole.unwrap(), bytes }
    }

    /// A number in the superblock, by its offset there.
    pub fn field(&self, at: usize) -> u32 {
        u32_at(&self.superblock, at)
    }

    pub fn block(&self, number: u32) -> &[u8] {
        &self.bytes[number as usize * BLOCK..][..BLOCK]
    }

    fn sum(&self, number: u32, bytes: &[u8]) -> u32 {
        duff_check::sum(&self.superblock[64..80], number, bytes)
    }

    fn seal(&mut self, number: u32, place: usize, length: usize) {
        let sum = self.sum(number, &self.bytes[place..place + length]);
        put_u32(&mut self.bytes, place, sum);
    }

    /// Where a node begins.
    pub fn node_place(&self, number: u32) -> usize {
        self.field(52) as usize * BLOCK + number as usize * NODE
    }

    pub fn node(&self, number: u32) -> &[u8] {
        &self.bytes[self.node_place(number)..][..NODE]
    }

    /// Whether the sum of a node is right.
    pub fn is_whole(&self, number: u32) -> bool {
        let node = self.node(number);
        u32_at(node, 0) == self.sum(number, node)
    }

    pub fn is_in_use(&self, number: u32) -> bool {
        self.is_whole(number) && self.node(number)[KIND] != 0
    }

    /// Changes a node, which has a right sum afterwards.
    pub fn change_node(&mut self, number: u32, change: impl FnOnce(&mut [u8])) {
        let place = self.node_place(number);
        change(&mut self.bytes[place..place + NODE]);
        self.seal(number, place, NODE);
    }

    /// The same for a block.
    pub fn change_block(&mut self, number: u32, change: impl FnOnce(&mut [u8])) {
        let place = number as usize * BLOCK;
        change(&mut self.bytes[place..place + BLOCK]);
        self.seal(number, place, BLOCK);
    }

    /// Everything that can be reached, by its path: the numbers of the nodes.
    pub fn numbers(&self) -> BTreeMap<String, u32> {
        let mut numbers = BTreeMap::new();
        for number in (3..self.field(56)).filter(|number| self.is_in_use(*number)) {
            let mut path = String::new();
            let mut at = number;
            while at > 2 {
                let node = self.node(at);
                let name = &node[NAME..NAME + node[NAME_BYTES] as usize];
                path = format!("/{}{path}", std::str::from_utf8(name).unwrap());
                at = u32_at(node, PARENT);
            }
            numbers.insert(path, number);
        }
        numbers
    }
}

/// Gives a node a name.
pub fn put_name(node: &mut [u8], name: &[u8]) {
    node[NAME_BYTES] = name.len() as u8;
    node[NAME..NAME + 255].fill(0);
    node[NAME..NAME + name.len()].copy_from_slice(name);
}

/// The extents a node leads to as far as that makes sense, and its extent
/// blocks.
pub fn extents_of(raw: &Raw, number: u32) -> (Vec<(u32, u32)>, Vec<u32>) {
    let (data, end) = (raw.field(60), raw.field(24) - 1);
    let node = raw.node(number);
    let pairs = |bytes: &[u8], count: usize| -> Vec<(u32, u32)> {
        (0..count).map(|index| (u32_at(bytes, index * 8), u32_at(bytes, index * 8 + 4))).collect()
    };
    let mut extents = pairs(&node[FIRST_EXTENT..], node[EXTENTS_HERE].min(14) as usize);
    let mut blocks = Vec::new();
    let mut next = u32_at(node, 48);
    while (data..end).contains(&next) && !blocks.contains(&next) {
        blocks.push(next);
        let block = raw.block(next);
        extents.extend(pairs(&block[24..], u32_at(block, 20).min(509) as usize));
        next = u32_at(block, 16);
    }
    extents.retain(|(start, count)| *start >= data && start.checked_add(*count).is_some_and(|last| last <= end));
    (extents, blocks)
}

/// Something on the volume that is damaged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    /// A block that is not about any node.
    Block(u32),
    Node(u32),
    /// A block with nodes: these eight.
    Nodes(u32),
    /// A block of a folder. All that is in it is in the nodes as well.
    Folder(u32),
    /// An extent block of a node.
    Extents(u32, u32),
}

/// What happens to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blow {
    /// Zeros, as from a disk that has lost a sector and gave another one for
    /// it.
    Zeros,
    /// One bit is the other way round.
    Bit,
    /// Something else was written there, with a right sum for another place.
    Misplaced,
}

pub const BLOWS: [Blow; 3] = [Blow::Zeros, Blow::Bit, Blow::Misplaced];

pub fn damage(raw: &mut Raw, part: Part, blow: Blow, rng: &mut Rng) {
    let (start, length) = match part {
        Part::Node(number) => (raw.node_place(number), 512),
        Part::Nodes(first) => (raw.node_place(first), BLOCK),
        Part::Block(number) | Part::Folder(number) | Part::Extents(_, number) => (number as usize * BLOCK, BLOCK),
    };
    let other = if length == 512 { raw.node_place(1) } else { (start / BLOCK + 1) * BLOCK % raw.bytes.len() };
    let other = raw.bytes[if other == start { other + length } else { other }..][..length].to_vec();
    let there = &mut raw.bytes[start..start + length];
    match blow {
        Blow::Zeros => there.fill(0),
        Blow::Bit => there[4 + rng.below(length - 4)] ^= 1 << rng.below(8),
        Blow::Misplaced => there.copy_from_slice(&other),
    }
}

/// Does something to a volume that a faulty driver, a bad disk or somebody who
/// means harm might do, and says what it was.
pub fn hit(raw: &mut Raw, nodes: &[u32], rng: &mut Rng) -> String {
    let (data, end) = (raw.field(60) as usize, raw.field(24) as usize - 1);
    let some_block = |rng: &mut Rng| (data + rng.below(end - data)) as u32;
    let node = *rng.pick(nodes);
    let what = rng.below(100);
    match what {
        // Whole blocks, at once or one after the other.
        0..15 => {
            let start = rng.below(end) as u32;
            let count = if rng.chance(80) { 1 } else { 1 + rng.below(20) };
            for number in start as usize..(start as usize + count).min(end) {
                damage(raw, Part::Block(number as u32), *rng.pick(&BLOWS), rng);
            }
            format!("{count} blocks from {start}")
        }
        15..25 => {
            let part = *rng.pick(&[Part::Node(node), Part::Nodes(node / 8 * 8)]);
            damage(raw, part, *rng.pick(&BLOWS), rng);
            format!("{part:?}")
        }
        // A number in a node, with a right sum afterwards.
        25..75 => {
            let field = *rng.pick(&[
                4, 8, KIND, MODE, 16, PARENT, PARENT, PARENT, SIZE, SIZE, SIZE + 4, 32, CHANGED, 48, 48, EXTENTS,
                EXTENTS_HERE, FIRST_EXTENT, FIRST_EXTENT, FIRST_EXTENT + 4, FIRST_EXTENT + 8, FIRST_EXTENT + 12, NAME,
                NAME + 4,
            ]);
            let value = match rng.below(7) {
                0 => 0,
                1 => u32::MAX,
                2 => rng.next() as u32,
                3 => rng.below(8) as u32,
                4 => some_block(rng),
                5 => *rng.pick(nodes),
                _ => u32_at(raw.node(node), field) ^ 1 << rng.below(32),
            };
            raw.change_node(node, |bytes| put_u32(bytes, field, value));
            format!("{value:#x} at {field} of node {node}")
        }
        // What belongs to another one.
        75..90 => {
            let other = *rng.pick(nodes);
            let parts = [(FIRST_EXTENT, 8), (FIRST_EXTENT, 112), (48, 4), (KIND, 1), (NAME, 255), (4, 508)];
            let (from, bytes) = *rng.pick(&parts);
            let there = raw.node(other)[from..from + bytes].to_vec();
            let length = raw.node(other)[NAME_BYTES];
            raw.change_node(node, |raw| {
                raw[from..from + bytes].copy_from_slice(&there);
                if from == NAME {
                    raw[NAME_BYTES] = length;
                }
            });
            format!("{bytes} bytes at {from} of node {node}, from {other}")
        }
        // A number in some other block, with a right sum afterwards.
        _ => {
            let blocks: Vec<u32> = (raw.field(36)..raw.field(52))
                .chain(nodes.iter().flat_map(|node| {
                    let (extents, blocks) = extents_of(raw, *node);
                    let is_folder = raw.node(*node)[KIND] == 2;
                    blocks.into_iter().chain(extents.into_iter().filter(move |_| is_folder).map(|(start, _)| start))
                }))
                .collect();
            let block = *rng.pick(&blocks);
            let end = if rng.chance(50) { 40 } else { 1023 };
            let at = 4 * (1 + rng.below(end));
            let value = match rng.below(5) {
                0 => 0,
                1 => u32::MAX,
                2 => some_block(rng),
                3 => *rng.pick(nodes),
                _ => u32_at(&raw.bytes, block as usize * BLOCK + at) ^ 1 << rng.below(32),
            };
            raw.change_block(block, |raw| put_u32(raw, at, value));
            format!("{value:#x} at {at} of block {block}")
        }
    }
}
