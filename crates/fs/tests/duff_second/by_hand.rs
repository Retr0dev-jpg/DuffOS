//! Volumes made by somebody who had nothing but the document: every size that
//! is allowed and not only the usual ones, blocks and places taken from all
//! over, and rubbish wherever nothing is promised. Both the second reader and
//! the driver have to see in them what was meant.
//!
//! Changes go into the log and are not carried to their homes, so the log of
//! such a volume has as many records as it was changed.

use std::collections::{BTreeMap, BTreeSet};

use duffos_duff_reader::name::hash;
use duffos_duff_reader::sum::{Id, crc, sum};
use duffos_duff_reader::{BITS, BLOCK, usual_sizes};

use crate::cut::Rng;

/// The sizes of a volume, `J` and `N` as the maker likes them.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// Blocks of the volume.
    pub blocks: u32,
    pub log: u32,
    pub nodes: u32,
}

impl Shape {
    pub fn usual(blocks: u32) -> Self {
        let (log, nodes) = usual_sizes(blocks);
        Self { blocks, log, nodes }
    }

    fn block_map(self) -> u32 {
        3 + self.log
    }

    fn node_map(self) -> u32 {
        self.block_map() + self.blocks.div_ceil(BITS)
    }

    fn node_table(self) -> u32 {
        self.node_map() + self.nodes.div_ceil(BITS)
    }

    pub fn data(self) -> u32 {
        self.node_table() + self.nodes.div_ceil(8)
    }
}

/// A file or a folder.
#[derive(Clone, Debug)]
pub struct Thing {
    pub name: String,
    pub parent: u32,
    /// Nothing for a folder.
    pub contents: Option<Vec<u8>>,
    pub generation: u32,
    pub mode: u16,
    pub owner: u32,
    pub made: i64,
    pub changed: i64,
    extents: Vec<(u32, u32)>,
    extent_blocks: Vec<u32>,
    /// For each folder block the places that are taken.
    places: Vec<BTreeMap<usize, u32>>,
}

pub struct ByHand {
    pub shape: Shape,
    pub things: BTreeMap<u32, Thing>,
    /// The bytes of the partition, which can be a little longer than the
    /// volume.
    pub image: Vec<u8>,
    id: Id,
    pub epoch: u64,
    sequence: u32,
    /// Where the next record goes.
    log_at: u32,
    used: BTreeSet<u32>,
    /// What a record of this epoch may have the sum of.
    waiting: BTreeSet<u32>,
    /// Nodes that were in use once.
    freed: BTreeSet<u32>,
    /// All that goes through the log, as it was after the last change.
    meta: BTreeMap<u32, Vec<u8>>,
    /// The contents written since then: first byte and length.
    pieces: Vec<(u64, u32)>,
}

pub fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

pub fn put64(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

/// Gives a structure the sum it needs.
pub fn seal(id: &Id, number: u32, bytes: &mut [u8]) {
    let sum = sum(id, number, bytes);
    put32(bytes, 0, sum);
}

pub const ROOT: u32 = 1;
pub const ATTIC: u32 = 2;

impl ByHand {
    /// An empty volume. `spare` bytes behind it are too few for a block.
    pub fn new(shape: Shape, name: &str, dice: &mut Rng, spare: usize) -> Self {
        let id = dice.bytes(16).try_into().unwrap();
        let mut image = dice.bytes(shape.blocks as usize * BLOCK + spare);
        image[3 * BLOCK..256 * BLOCK].fill(0);
        let folder = |number, owner, mode| Thing {
            name: String::new(),
            parent: number,
            contents: None,
            generation: 0,
            mode,
            owner,
            made: 1_798_031_107,
            changed: 1_798_031_107,
            extents: Vec::new(),
            extent_blocks: Vec::new(),
            places: Vec::new(),
        };
        let mut volume = Self {
            shape,
            things: BTreeMap::from([(ROOT, folder(ROOT, 1000, 15)), (ATTIC, folder(ATTIC, 0, 0))]),
            image,
            id,
            epoch: 1,
            sequence: 0,
            log_at: 3,
            used: BTreeSet::new(),
            waiting: BTreeSet::new(),
            freed: BTreeSet::new(),
            meta: BTreeMap::new(),
            pieces: Vec::new(),
        };
        volume.add_folder_block(ATTIC, dice);

        for place in [0, shape.blocks - 1] {
            let mut bytes = vec![0; BLOCK];
            bytes[4..12].copy_from_slice(b"DUFFFS01");
            for (at, value) in [
                (20, 4096),
                (24, shape.blocks),
                (28, 3),
                (32, shape.log),
                (36, shape.block_map()),
                (40, shape.blocks.div_ceil(BITS)),
                (44, shape.node_map()),
                (48, shape.nodes.div_ceil(BITS)),
                (52, shape.node_table()),
                (56, shape.nodes),
                (60, shape.data()),
            ] {
                put32(&mut bytes, at, value);
            }
            bytes[64..80].copy_from_slice(&id);
            put64(&mut bytes, 80, 1_798_031_107);
            bytes[88] = name.len() as u8;
            bytes[89..89 + name.len()].copy_from_slice(name.as_bytes());
            seal(&id, place, &mut bytes);
            volume.put(place, &bytes);
        }
        volume.write_header(0, 0);
        volume.write_header(1, 0);
        volume.settle();
        volume
    }

    fn put(&mut self, block: u32, bytes: &[u8]) {
        let at = block as usize * BLOCK;
        self.image[at..at + bytes.len()].copy_from_slice(bytes);
    }

    pub fn write_header(&mut self, epoch: u64, flags: u32) {
        let block = 1 + (epoch % 2) as u32;
        let mut bytes = vec![0; BLOCK];
        bytes[4..8].copy_from_slice(b"DJHD");
        put64(&mut bytes, 8, epoch);
        put32(&mut bytes, 16, flags);
        seal(&self.id, block, &mut bytes);
        self.put(block, &bytes);
    }

    /// Carries all changes to their homes and begins a new epoch. This is what
    /// an empty log looks like.
    pub fn settle(&mut self) {
        self.meta = self.render();
        for (block, bytes) in std::mem::take(&mut self.meta) {
            self.put(block, &bytes);
            self.meta.insert(block, bytes);
        }
        self.pieces.clear();
        self.waiting.clear();
        self.epoch += 1;
        self.write_header(self.epoch, 0);
        self.put(3, &[0; BLOCK]);
        self.sequence = 0;
        self.log_at = 3;
    }

    /// Writes everything that was changed since the last time as one record,
    /// and nothing to its home.
    pub fn log(&mut self) {
        let meta = self.render();
        let images: Vec<(u32, &Vec<u8>)> =
            meta.iter().filter(|(block, bytes)| self.meta.get(block) != Some(bytes)).map(|(block, bytes)| (*block, bytes)).collect();
        let head_bytes = 64 + 8 * images.len() + 16 * self.pieces.len();
        let mut head = vec![0; head_bytes.next_multiple_of(BLOCK)];
        head[4..8].copy_from_slice(b"DJRC");
        put64(&mut head, 8, self.epoch);
        put32(&mut head, 16, self.sequence);
        put32(&mut head, 20, head_bytes as u32);
        put32(&mut head, 24, images.len() as u32);
        put32(&mut head, 28, self.pieces.len() as u32);
        let mut at = 64;
        for (home, bytes) in &images {
            put32(&mut head, at, *home);
            put32(&mut head, at + 4, crc(bytes));
            at += 8;
        }
        for (first, length) in &self.pieces {
            put64(&mut head, at, *first);
            put32(&mut head, at + 8, *length);
            put32(&mut head, at + 12, crc(&self.image[*first as usize..][..*length as usize]));
            at += 16;
        }
        seal(&self.id, self.log_at, &mut head);
        let blocks: Vec<u8> = images.iter().flat_map(|(_, bytes)| bytes.iter().copied()).collect();
        let record = [head, blocks].concat();
        assert!(self.log_at as usize + record.len() / BLOCK <= 3 + self.shape.log as usize, "the log is full");
        self.put(self.log_at, &record);
        self.log_at += (record.len() / BLOCK) as u32;
        self.sequence += 1;
        self.pieces.clear();
        self.meta = meta;
    }

    /// How many blocks of the log are left.
    pub fn log_left(&self) -> u32 {
        3 + self.shape.log - self.log_at
    }

    fn is_free(&self, block: u32) -> bool {
        block >= self.shape.data()
            && block < self.shape.blocks - 1
            && !self.used.contains(&block)
            && !self.waiting.contains(&block)
    }

    /// How many blocks can be taken.
    pub fn free(&self) -> usize {
        (self.shape.blocks - 1 - self.shape.data()) as usize - self.used.union(&self.waiting).count()
    }

    /// Takes a run of at most `most` blocks from anywhere.
    fn take(&mut self, most: u32, dice: &mut Rng) -> (u32, u32) {
        let data = self.shape.data();
        let mut first = data + dice.below((self.shape.blocks - 1 - data) as usize) as u32;
        while !self.is_free(first) {
            first = if first + 1 < self.shape.blocks { first + 1 } else { data };
        }
        let count = (0..most).take_while(|index| self.is_free(first + index)).count() as u32;
        self.used.extend(first..first + count);
        (first, count)
    }

    fn add_folder_block(&mut self, folder: u32, dice: &mut Rng) {
        let extent = self.take(1, dice);
        let folder = self.things.get_mut(&folder).unwrap();
        folder.extents.push(extent);
        folder.places.push(BTreeMap::new());
    }

    fn enter(&mut self, folder: u32, node: u32, dice: &mut Rng) {
        if self.things[&folder].places.iter().all(|block| block.len() == 510) {
            self.add_folder_block(folder, dice);
        }
        let blocks = &mut self.things.get_mut(&folder).unwrap().places;
        let block = blocks.iter_mut().find(|block| block.len() < 510).unwrap();
        let free: Vec<usize> = (0..510).filter(|place| !block.contains_key(place)).collect();
        block.insert(*dice.pick(&free), node);
    }

    fn take_out(&mut self, folder: u32, node: u32) {
        for block in &mut self.things.get_mut(&folder).unwrap().places {
            block.retain(|_, other| *other != node);
        }
    }

    /// Makes a file or a folder and returns its node. Its extents have at most
    /// `run` blocks.
    pub fn add(&mut self, parent: u32, name: &str, contents: Option<Vec<u8>>, run: u32, dice: &mut Rng) -> u32 {
        let free: Vec<u32> = (3..self.shape.nodes).filter(|node| !self.things.contains_key(node)).collect();
        let number = *dice.pick(&free);
        let made = 1_798_000_000 + dice.below(100_000_000) as i64;
        let thing = Thing {
            name: name.into(),
            parent,
            contents: contents.is_some().then(Vec::new),
            generation: dice.next() as u32,
            mode: dice.below(16) as u16,
            owner: dice.below(5000) as u32,
            made,
            changed: made + dice.below(1000) as i64,
            extents: Vec::new(),
            extent_blocks: Vec::new(),
            places: Vec::new(),
        };
        self.freed.remove(&number);
        self.things.insert(number, thing);
        self.enter(parent, number, dice);
        if let Some(contents) = contents {
            self.append(number, &contents, run, dice);
        }
        number
    }

    /// Writes contents behind the end of a file, straight to their place.
    pub fn append(&mut self, number: u32, data: &[u8], run: u32, dice: &mut Rng) {
        let mut thing = self.things.remove(&number).unwrap();
        let contents = thing.contents.as_mut().unwrap();
        let old = contents.len();
        contents.extend_from_slice(data);

        // The last block may have room.
        let mut from = old;
        if !old.is_multiple_of(BLOCK) && !data.is_empty() {
            let (first, count) = *thing.extents.last().unwrap();
            let to = contents.len().min(old.next_multiple_of(BLOCK));
            let byte = u64::from(first + count - 1) * BLOCK as u64 + (old % BLOCK) as u64;
            self.image[byte as usize..][..to - old].copy_from_slice(&contents[old..to]);
            self.pieces.push((byte, (to - old) as u32));
            from = to;
        }
        while from < contents.len() {
            let need = (contents.len() - from).div_ceil(BLOCK) as u32;
            let most = need.min(1 + dice.below(run as usize) as u32);
            let (first, count) = self.take(most, dice);
            let to = contents.len().min(from + count as usize * BLOCK);
            let byte = u64::from(first) * BLOCK as u64;
            self.image[byte as usize..][..to - from].copy_from_slice(&contents[from..to]);
            self.pieces.push((byte, (to - from) as u32));
            thing.extents.push((first, count));
            from = to;
        }
        let extent_blocks = thing.extents.len().saturating_sub(14).div_ceil(509);
        while thing.extent_blocks.len() < extent_blocks {
            let (block, _) = self.take(1, dice);
            thing.extent_blocks.push(block);
        }
        self.things.insert(number, thing);
    }

    pub fn rename(&mut self, number: u32, parent: u32, name: &str, dice: &mut Rng) {
        let old = self.things[&number].parent;
        self.take_out(old, number);
        let thing = self.things.get_mut(&number).unwrap();
        thing.parent = parent;
        thing.name = name.into();
        self.enter(parent, number, dice);
    }

    /// Takes away a file or an empty folder, in one change.
    pub fn remove(&mut self, number: u32) {
        let thing = self.things.remove(&number).unwrap();
        self.take_out(thing.parent, number);
        let blocks = thing.extents.iter().flat_map(|&(first, count)| first..first + count).chain(thing.extent_blocks);
        for block in blocks {
            self.used.remove(&block);
            self.waiting.insert(block);
        }
        self.freed.insert(number);
    }

    /// All blocks that go through the log, as they are now.
    fn render(&self) -> BTreeMap<u32, Vec<u8>> {
        let mut blocks = BTreeMap::new();
        self.render_map(&mut blocks, 0, self.shape.block_map(), self.shape.blocks, &|block| {
            block < self.shape.data() || block == self.shape.blocks - 1 || self.used.contains(&block)
        });
        self.render_map(&mut blocks, 1, self.shape.node_map(), self.shape.nodes, &|node| {
            node == 0 || self.things.contains_key(&node)
        });
        for number in self.freed.iter().chain(self.things.keys()) {
            let block = self.shape.node_table() + number / 8;
            // What is beside a node was never written, or is there.
            let at = block as usize * BLOCK;
            let table = blocks.entry(block).or_insert_with(|| self.image[at..at + BLOCK].to_vec());
            let bytes = &mut table[(number % 8) as usize * 512..][..512];
            bytes.fill(0);
            put32(bytes, 4, *number);
            if let Some(thing) = self.things.get(number) {
                self.render_node(thing, bytes);
                self.render_contents(&mut blocks, *number, thing);
            }
            let bytes = &mut blocks.get_mut(&block).unwrap()[(number % 8) as usize * 512..][..512];
            seal(&self.id, *number, bytes);
        }
        blocks
    }

    fn render_map(
        &self,
        blocks: &mut BTreeMap<u32, Vec<u8>>,
        kind: u32,
        first: u32,
        count: u32,
        in_use: &dyn Fn(u32) -> bool,
    ) {
        for index in 0..count.div_ceil(BITS) {
            let mut bytes = vec![0; BLOCK];
            bytes[4..8].copy_from_slice(b"DMAP");
            put32(&mut bytes, 8, index);
            put32(&mut bytes, 12, kind);
            for bit in 0..BITS {
                let item = index * BITS + bit;
                if item >= count || in_use(item) {
                    bytes[16 + (bit / 8) as usize] |= 1 << (bit % 8);
                }
            }
            seal(&self.id, first + index, &mut bytes);
            blocks.insert(first + index, bytes);
        }
    }

    fn render_node(&self, thing: &Thing, bytes: &mut [u8]) {
        let size = match &thing.contents {
            Some(contents) => contents.len(),
            None => thing.places.len() * BLOCK,
        };
        put32(bytes, 8, thing.generation);
        bytes[12] = if thing.contents.is_some() { 1 } else { 2 };
        bytes[14..16].copy_from_slice(&thing.mode.to_le_bytes());
        put32(bytes, 16, thing.owner);
        put32(bytes, 20, thing.parent);
        put64(bytes, 24, size as u64);
        put64(bytes, 32, thing.made as u64);
        put64(bytes, 40, thing.changed as u64);
        put32(bytes, 48, thing.extent_blocks.first().copied().unwrap_or(0));
        put32(bytes, 52, thing.extents.len() as u32);
        bytes[56] = thing.extents.len().min(14) as u8;
        bytes[57] = thing.name.len() as u8;
        for (index, (first, count)) in thing.extents.iter().take(14).enumerate() {
            put32(bytes, 64 + 8 * index, *first);
            put32(bytes, 68 + 8 * index, *count);
        }
        bytes[176..176 + thing.name.len()].copy_from_slice(thing.name.as_bytes());
    }

    /// Extent blocks, and the blocks of a folder.
    fn render_contents(&self, blocks: &mut BTreeMap<u32, Vec<u8>>, number: u32, thing: &Thing) {
        for (index, extents) in thing.extents.get(14..).unwrap_or(&[]).chunks(509).enumerate() {
            let mut bytes = vec![0; BLOCK];
            bytes[4..8].copy_from_slice(b"DEXT");
            put32(&mut bytes, 8, number);
            put32(&mut bytes, 12, index as u32);
            put32(&mut bytes, 16, thing.extent_blocks.get(index + 1).copied().unwrap_or(0));
            put32(&mut bytes, 20, extents.len() as u32);
            for (index, (first, count)) in extents.iter().enumerate() {
                put32(&mut bytes, 24 + 8 * index, *first);
                put32(&mut bytes, 28 + 8 * index, *count);
            }
            let block = thing.extent_blocks[index];
            seal(&self.id, block, &mut bytes);
            blocks.insert(block, bytes);
        }
        let folder_blocks = thing.extents.iter().flat_map(|&(first, count)| first..first + count);
        for (block, places) in folder_blocks.zip(&thing.places) {
            let mut bytes = vec![0; BLOCK];
            bytes[4..8].copy_from_slice(b"DFLD");
            put32(&mut bytes, 8, number);
            put32(&mut bytes, 12, places.len() as u32);
            for (place, node) in places {
                put32(&mut bytes, 16 + 8 * place, hash(&self.things[node].name));
                put32(&mut bytes, 20 + 8 * place, *node);
            }
            seal(&self.id, block, &mut bytes);
            blocks.insert(block, bytes);
        }
    }

    fn number(&self, path: &str) -> u32 {
        *self.things.keys().find(|number| self.path(**number).as_deref() == Some(path)).unwrap()
    }

    /// The path of something, or nothing if it is in the attic.
    pub fn path(&self, number: u32) -> Option<String> {
        let mut path = String::new();
        let mut at = number;
        while at != ROOT {
            if at == ATTIC {
                return None;
            }
            path = format!("/{}{path}", self.things[&at].name);
            at = self.things[&at].parent;
        }
        Some(path)
    }
}

/// Names of every kind there is: long ones, some of the same hash, some that
/// the lower case makes longer.
fn a_name(dice: &mut Rng) -> String {
    const LETTERS: [&str; 16] =
        ["a", "B", "z", "7", ".", " ", "é", "É", "Ж", "ß", "\u{130}", "\u{212A}", "日", "😀", "%", "Σ"];
    let length = if dice.chance(5) { 60 } else { 1 + dice.below(6) };
    let mut name: String = (0..length).map(|_| *dice.pick(&LETTERS)).collect();
    // What a name may not begin or end with.
    name.insert(0, 'n');
    name.push('d');
    name
}

/// Everything in a random volume by hand.
pub fn random(dice: &mut Rng) -> ByHand {
    let blocks = 2048 + dice.below(4000) as u32;
    let mut shape = Shape::usual(blocks);
    if dice.chance(60) {
        shape.log = 256 + dice.below(600) as u32;
        shape.nodes = match dice.below(4) {
            0 => 8 + dice.below(20) as u32,
            1 => 600 + dice.below(1000) as u32,
            _ => 8 + dice.below(blocks as usize) as u32,
        };
    }
    let spare = dice.below(8) * 512;
    let mut volume = ByHand::new(shape, "By hand", dice, spare);
    let mut names = BTreeSet::new();
    for _ in 0..dice.below(120) {
        change(&mut volume, &mut names, dice);
        if volume.log_left() < 60 || dice.chance(5) {
            volume.settle();
        } else if dice.chance(60) {
            volume.log();
        }
    }
    volume.log();
    volume
}

/// One random change that has room.
fn change(volume: &mut ByHand, names: &mut BTreeSet<String>, dice: &mut Rng) {
    let numbers: Vec<u32> = volume.things.keys().copied().filter(|number| *number > ATTIC).collect();
    let is_file = |number: &u32| volume.things[number].contents.is_some();
    // What is in the attic is only waited for.
    let there = |number: &u32| volume.things[number].parent != ATTIC;
    let mut folders: Vec<u32> = numbers.iter().copied().filter(|number| !is_file(number)).collect();
    folders.retain(there);
    folders.push(ROOT);
    let files: Vec<u32> = numbers.iter().copied().filter(|number| is_file(number) && there(number)).collect();
    let size = [0, 1, 4096, dice.below(9000), dice.below(60_000), dice.below(300_000)][dice.below(6)];
    let run = [1, 3, 100][dice.below(3)];
    let has_room = volume.free() > 200;

    match dice.below(11) {
        // An empty folder can have blocks as well.
        10 => {
            let is_empty = |number: &&u32| !volume.things.values().any(|thing| thing.parent == **number);
            let empty: Vec<u32> = folders.iter().filter(|number| **number != ROOT && there(number)).filter(is_empty).copied().collect();
            if !empty.is_empty() && volume.free() > 0 {
                let folder = *dice.pick(&empty);
                let name = volume.things[&folder].name.clone();
                volume.rename(folder, ATTIC, &name, dice);
            }
        }
        0..5 if has_room && numbers.len() + 3 < volume.shape.nodes as usize => {
            let name = a_name(dice);
            // The names are not the same anywhere, so that all can be moved.
            if names.insert(duffos_duff_reader::name::lower(&name)) {
                let contents = dice.chance(75).then(|| dice.bytes(size));
                let parent = *dice.pick(&folders);
                volume.add(parent, &name, contents, run, dice);
            }
        }
        5 if has_room && !files.is_empty() => {
            let data = dice.bytes(size);
            volume.append(*dice.pick(&files), &data, run, dice);
        }
        6..8 if !files.is_empty() => {
            let file = *dice.pick(&files);
            let name = a_name(dice);
            let parent = if dice.chance(10) { ATTIC } else { *dice.pick(&folders) };
            if volume.free() > 0 && names.insert(duffos_duff_reader::name::lower(&name)) {
                volume.rename(file, parent, &name, dice);
            }
        }
        8 if !files.is_empty() => volume.remove(*dice.pick(&files)),
        _ => {}
    }
}

mod tests {
    use duffos_duff_reader::{Date, Header, Kind, Source};
    use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, Whole};
    use duffos_fs::duff::Duff;
    use duffos_fs::{FileSystem, FsError, fat32};

    use super::*;
    use crate::common::{bytes_at, driver_operation, refused_operations};
    use crate::{Seen, Tree, as_model, assert_tidy, difference, image_of, mount, read_by_both};

    /// What was meant.
    fn meant(volume: &ByHand) -> Tree {
        let mut tree = Tree::new();
        for (number, thing) in &volume.things {
            let Some(path) = volume.path(*number).filter(|path| !path.is_empty()) else { continue };
            let seen = Seen {
                contents: thing.contents.clone(),
                changed: Some(Date::of(thing.changed)),
                access: (thing.owner, thing.mode),
            };
            tree.insert(path, seen);
        }
        tree
    }

    /// Both readers see what was meant, and the driver goes on with it.
    fn check(volume: &ByHand, dice: &mut Rng) {
        let sector = *dice.pick(&[512, 1024, 2048, 4096]);
        let (found, tree) = read_by_both(&volume.image, sector);
        assert_eq!(difference(&meant(volume), &tree), None);
        assert_tidy(&found);

        // What the driver does not tell.
        assert_eq!(found.nodes.len(), volume.things.len());
        for (number, thing) in &volume.things {
            let node = &found.nodes[number];
            assert_eq!(node.kind, if thing.contents.is_some() { Kind::File } else { Kind::Folder });
            assert_eq!((node.generation, node.made, node.parent), (thing.generation, thing.made, thing.parent));
            assert_eq!((&node.extents, &node.extent_blocks), (&thing.extents, &thing.extent_blocks));
        }
        let attic = volume.things.values().filter(|thing| thing.parent == ATTIC).count() - 1;
        assert_eq!(found.attic().len(), attic);
        assert_eq!(found.free_blocks as usize, volume.free() + volume.waiting.len());

        let mut driver = mount(volume.image.clone(), sector);
        for (path, seen) in &tree {
            // The driver tells where a file is, and does not move it.
            if let Some(contents) = &seen.contents {
                let runs = driver.runs(path).unwrap();
                assert!(bytes_at(&runs, &volume.image, contents.len()) == *contents, "{path}");
            }
        }
        let mut model = as_model(&tree);
        if found.free_blocks > 1700 && volume.shape.nodes > 300 {
            for _ in 0..20 {
                driver_operation(&mut driver, &mut model, dice);
            }
        }
        // The attic is empty now, and whatever the driver did can be read.
        let image = image_of(driver);
        let (found, tree) = read_by_both(&image, sector);
        assert_tidy(&found);
        assert_eq!(found.attic().len(), 0);
        assert!(as_model(&tree) == model);
    }

    fn many(seeds: std::ops::Range<u64>) {
        for seed in seeds {
            let mut dice = Rng::new(seed);
            let volume = random(&mut dice);
            println!("volume {seed}: {:?}, {} things", volume.shape, volume.things.len());
            check(&volume, &mut dice);
        }
    }

    #[test]
    fn volumes_by_hand_are_what_was_meant() {
        many(0..60);
    }

    /// Sizes at the edges of what the document allows.
    #[test]
    fn volumes_by_hand_at_the_edges() {
        let mut dice = Rng::new(5);
        let small = Shape { blocks: 2048, log: 256, nodes: 8 };
        for shape in [
            small,
            Shape { log: 1700, ..small },
            Shape { nodes: 9, ..small },
            // One data block, which the attic has.
            Shape { nodes: (2048 - 263) * 8, ..small },
            // Two blocks of each map, the last of them with one bit that counts.
            Shape { blocks: 32_641, log: 8192, nodes: 32_641 },
            Shape { blocks: 65_280, log: 300, nodes: 65_280 },
        ] {
            println!("{shape:?}");
            let mut volume = ByHand::new(shape, "", &mut dice, 0);
            volume.write_header(volume.epoch, 0);
            if volume.free() > 700 {
                // As many extents as there is room for in the node, and one
                // more; the same for the first extent block.
                for (name, extents) in [("a", 14), ("b", 15), ("c", 14 + 509), ("d", 15 + 509)] {
                    if volume.things.len() < shape.nodes as usize - 1 && volume.free() > extents + 10 {
                        let contents = dice.bytes(extents * BLOCK);
                        volume.add(ROOT, name, Some(contents), 1, &mut dice);
                        volume.log();
                    }
                }
            }
            check(&volume, &mut dice);
        }
    }

    /// A folder over several blocks, and records whose heads have more than one.
    #[test]
    fn a_large_folder_by_hand() {
        let mut dice = Rng::new(6);
        let mut volume = ByHand::new(Shape { log: 1400, ..Shape::usual(8000) }, "Crowd", &mut dice, 0);
        let folder = volume.add(ROOT, "crowd", None, 1, &mut dice);
        volume.log();
        // More than 504 images, and more than 252 pieces.
        for index in 0..1400 {
            volume.add(folder, &format!("{index}"), (index % 3 > 0).then(|| vec![7; index]), 1, &mut dice);
        }
        let contents = dice.bytes(600 * BLOCK);
        volume.append(volume.number("/crowd/1"), &contents, 1, &mut dice);
        volume.log();
        volume.rename(folder, ROOT, "Crowd", &mut dice);
        volume.log();
        let (found, _) = read_by_both(&volume.image, 512);
        assert_eq!(found.journal.records.len(), 3);
        assert!(found.journal.records[1].blocks as usize - found.journal.records[1].homes.len() > 1);
        assert_eq!(found.find("/CROWD").unwrap().extents.len(), 3);
        check(&volume, &mut dice);
    }

    /// A volume with an empty log, then three records; and what was there after
    /// each of them.
    fn with_three_records(dice: &mut Rng) -> (ByHand, Vec<(u32, Tree)>) {
        let mut volume = random(dice);
        while volume.shape.nodes < 100 || volume.free() < 300 {
            volume = random(dice);
        }
        volume.settle();
        let mut states = vec![(volume.log_at, meant(&volume))];
        for name in ["one", "two", "three"] {
            let size = 1 + dice.below(30_000);
            let contents = dice.bytes(size);
            volume.add(ROOT, name, Some(contents), 3, dice);
            volume.log();
            states.push((volume.log_at, meant(&volume)));
        }
        (volume, states)
    }

    /// One wrong byte in a record, and it never happened; nor did the ones that
    /// are behind it.
    #[test]
    fn a_record_counts_as_a_whole_or_not_at_all() {
        let mut dice = Rng::new(7);
        for _ in 0..60 {
            let (mut volume, states) = with_three_records(&mut dice);
            let first = dice.below(3);
            let (from, to) = (states[first].0 as usize * BLOCK, states[first + 1].0 as usize * BLOCK);
            let mut places = vec![from + dice.below(4096), from + dice.below(to - from), to - 1];
            let (byte, length) = *dice.pick(&reader_pieces(&volume, first));
            places.push(byte as usize + dice.below(length as usize));
            volume.image[*dice.pick(&places)] ^= 1 << dice.below(8);
            let (found, tree) = read_by_both(&volume.image, 512);
            assert_eq!(found.journal.records.len(), first);
            assert_eq!(difference(&states[first].1, &tree), None);
        }
    }

    /// The contents that a record has the sums of.
    fn reader_pieces(volume: &ByHand, record: usize) -> Vec<(u64, u32)> {
        let found = duffos_duff_reader::read(&mut &volume.image[..]).unwrap();
        found.journal.records[record].pieces.clone()
    }

    /// The header of the epoch is lost, or the one before it. What is in the log
    /// says which epoch it is.
    #[test]
    fn the_epoch_is_found_without_its_header() {
        let mut dice = Rng::new(8);
        for later in [0, 1, 2, 3, 1 << 32, u64::MAX - 1000] {
            let (mut volume, states) = with_three_records(&mut dice);
            volume.settle();
            // Records of older epochs are still in the log.
            volume.epoch += later;
            let epoch = volume.epoch;
            volume.write_header(epoch - 1, 0);
            volume.write_header(epoch, 0);
            volume.rename(volume.number("/one"), ROOT, "eins", &mut dice);
            volume.log();
            let logged = meant(&volume);
            assert!(difference(&states[3].1, &logged).is_some());
            let block = 1 + (epoch % 2) as usize;
            for lost in [&[block][..], &[3 - block], &[1, 2]] {
                let mut image = volume.image.clone();
                lost.iter().for_each(|block| image[block * BLOCK + 9] ^= 1);
                let found = duffos_duff_reader::read(&mut &image[..]).unwrap();
                assert_eq!(found.journal.headers[lost[0] - 1], Header::Damaged);
                assert_eq!(found.journal.epoch, epoch);
                let tree = crate::seen_by_reader(&mut &image[..], &found);
                assert_eq!(difference(&logged, &tree), None);
                let mut driver = mount(image, 512);
                assert_eq!(difference(&logged, &crate::seen_by_driver(&mut driver)), None);
                // Nobody knows any more what the flags were.
                assert_eq!(driver.needs_check(), lost.len() == 2);
                assert_eq!(found.faults.is_empty(), lost.len() < 2);
            }
        }
    }

    /// Other places where the document decides.
    #[test]
    fn what_a_volume_needs_to_be_one() {
        let mut dice = Rng::new(9);
        // So small that everything would fit into one that is too small, too.
        let mut volume = ByHand::new(Shape { blocks: 2300, log: 256, nodes: 64 }, "", &mut dice, 0);
        volume.add(ROOT, "a", Some(vec![1; 5000]), 1, &mut dice);
        volume.log();
        let meant = &meant(&volume);
        let end = volume.shape.blocks as usize - 1;
        let both = |image: &[u8]| {
            let read = duffos_duff_reader::read(&mut &image[..]).inspect(|found| {
                assert_eq!(difference(meant, &crate::seen_by_reader(&mut &image[..], found)), None);
            });
            let mounted = Duff::mount(Whole::new(MemoryDisk::from_vec(image.to_vec())).unwrap(), crate::clock);
            if let Err(error) = &mounted {
                println!("{error}; {}", read.as_ref().err().unwrap());
            }
            assert_eq!(read.is_ok(), mounted.is_ok());
            read.ok().zip(mounted.ok())
        };
        // The partition may be longer, but without block 0 nobody finds the
        // copy then.
        let mut image = volume.image.clone();
        image.extend([0; 5 * BLOCK]);
        assert!(both(&image).is_some());
        image[40] ^= 1;
        assert!(both(&image).is_none());
        image.truncate(volume.image.len());
        assert!(both(&image).is_some());
        // It may not be shorter.
        image[40] ^= 1;
        image.truncate(end * BLOCK);
        assert!(both(&image).is_none());

        let with_field = |at: usize, value: u32| {
            let mut image = volume.image.clone();
            for block in [0, end] {
                put32(&mut image[block * BLOCK..][..BLOCK], at, value);
                seal(&volume.id, block as u32, &mut image[block * BLOCK..][..BLOCK]);
            }
            image
        };
        // Features that a reader must know, other places, other sizes.
        let fields = [(12, 1), (20, 512), (24, end as u32 + 2), (24, 2047), (28, 4), (32, 255), (36, 9), (40, 2), (52, 0), (56, 7)];
        for (at, value) in fields {
            assert!(both(&with_field(at, value)).is_none(), "{at}");
        }
        // Features that only a writer must know: nothing at all is written.
        let image = with_field(16, 0x8000_0000);
        let (found, mut driver) = both(&image).unwrap();
        assert_eq!(found.superblock.writer_features, 0x8000_0000);
        assert_eq!(difference(meant, &crate::seen_by_driver(&mut driver)), None);
        assert!(matches!(driver.create_dir("/new"), Err(FsError::Unsupported(_))));
        assert!(matches!(driver.check(true, &mut |_| ()), Err(FsError::Unsupported(_))));
        driver.unmount().unwrap();
        assert!(image_of(driver) == image);
    }

    /// Another file system was made over a volume and has left the copy of the
    /// superblock alone. That is not a volume with a damaged beginning.
    #[test]
    fn a_volume_that_something_else_was_made_over() {
        let mut dice = Rng::new(12);
        let volume = ByHand::new(Shape::usual(20_000), "Old", &mut dice, 0);
        let both = |begins: &[u8]| {
            let mut image = volume.image.clone();
            image[..begins.len()].copy_from_slice(begins);
            let read = duffos_duff_reader::read(&mut &image[..]);
            let mounted = Duff::mount(MemoryDisk::from_vec(image), crate::clock);
            assert_eq!(read.is_ok(), mounted.is_ok(), "{:?}", read.err());
            read.is_ok()
        };
        let mark = |at: usize, mark: &[u8]| {
            let mut begins = vec![0; BLOCK];
            begins[at..at + mark.len()].copy_from_slice(mark);
            begins
        };
        assert!(both(&mark(0, b"")));
        assert!(both(&mark(510, &[0x55, 0xAA])));
        assert!(!both(&mark(3, b"NTFS    ")));
        assert!(!both(&mark(3, b"EXFAT   ")));
        assert!(!both(&mark(3, b"-FVE-FS-")));
        assert!(!both(&mark(0, b"LUKS\xBA\xBE")));
        assert!(!both(&mark(0, b"DUFFLOCK")));
        assert!(!both(&mark(0, b"DuffOS swap")));
        assert!(!both(&mark(4086, b"SWAPSPACE2")));
        assert!(!both(&mark(1080, &[0x53, 0xEF])));

        let mut disk = MemoryDisk::from_vec(volume.image.clone());
        let wanted =
            fat32::Format { label: "New", serial: 1, hidden_sectors: 0, made: crate::clock(), cluster_bytes: None };
        fat32::format(&mut disk, &wanted, &mut |_, _| ()).unwrap();
        assert!(!both(&disk.into_vec()));
    }

    /// A disk with a block that it cannot read.
    struct Scarred {
        image: Vec<u8>,
        block: u32,
    }

    impl BlockDevice for Scarred {
        fn sector_count(&self) -> u64 {
            self.image.len() as u64 / 512
        }

        fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
            self.read_at(lba * 512, buffer).map_err(|_| BlockError::DeviceError)
        }

        fn write(&mut self, _: u64, _: &[u8]) -> Result<(), BlockError> {
            Err(BlockError::DeviceError)
        }

        fn flush(&mut self) -> Result<(), BlockError> {
            Ok(())
        }
    }

    impl Source for Scarred {
        fn bytes(&self) -> u64 {
            self.image.len() as u64
        }

        fn read_at(&mut self, at: u64, into: &mut [u8]) -> Result<(), String> {
            let blocks = at / BLOCK as u64..(at + into.len() as u64).div_ceil(BLOCK as u64);
            if blocks.contains(&u64::from(self.block)) {
                return Err("a scar".into());
            }
            (&self.image[..]).read_at(at, into)
        }
    }

    /// What cannot be read is something else than what is damaged: both go as
    /// far as they get, and say so.
    #[test]
    fn a_block_that_cannot_be_read() {
        let mut dice = Rng::new(11);
        let (volume, states) = with_three_records(&mut dice);
        let records = duffos_duff_reader::read(&mut &volume.image[..]).unwrap().journal.records;
        let contents = (records[2].pieces[0].0 / BLOCK as u64) as u32;
        for (what, block, records, unsure) in [
            ("a superblock", volume.shape.blocks - 1, 3, false),
            ("the other superblock", 0, 3, false),
            ("a journal header", 1, 3, true),
            ("the other header", 2, 3, true),
            ("the first record", records[0].block, 0, true),
            ("an image of the second record", records[1].block + records[1].blocks - 1, 1, true),
            ("the third record", records[2].block, 2, true),
            ("contents of the third record", contents, 2, true),
            ("the log behind them", volume.log_at, 3, true),
            // Nobody needs what is there.
            ("the home of an image", volume.shape.node_map(), 3, false),
            ("the log further behind", volume.log_at + 1, 3, false),
        ] {
            let mut disk = Scarred { image: volume.image.clone(), block };
            let found = duffos_duff_reader::read(&mut disk).unwrap();
            assert_eq!(found.journal.records.len(), records, "{what}");
            assert_eq!(difference(&states[records].1, &crate::seen_by_reader(&mut disk, &found)), None, "{what}");
            let sections: Vec<&str> = found.faults.list.iter().map(|fault| fault.section).collect();
            let expected: &[&str] = if unsure { &["7.3"] } else if what.contains("superblock") { &["8, 1"] } else { &[] };
            assert_eq!(sections, expected, "{what}");

            let driver = Duff::mount(disk, crate::clock);
            // This one the driver does not mount at all.
            assert_eq!(driver.is_err(), block == 0, "{what}");
            if let Ok(mut driver) = driver {
                assert_eq!(difference(&states[records].1, &crate::seen_by_driver(&mut driver)), None, "{what}");
            }
        }
    }

    #[test]
    fn what_the_driver_refuses_leaves_a_volume_by_hand_as_it_is() {
        let mut dice = Rng::new(10);
        let mut volume = ByHand::new(Shape::usual(2048), "", &mut dice, 0);
        let docs = volume.add(ROOT, "docs", None, 1, &mut dice);
        volume.add(docs, "note.txt", Some(b"note".to_vec()), 1, &mut dice);
        volume.add(ROOT, "file.txt", Some(b"file".to_vec()), 1, &mut dice);
        volume.settle();
        let mut driver = mount(volume.image.clone(), 4096);
        refused_operations(&mut driver);
        driver.unmount().unwrap();
        assert!(image_of(driver) == volume.image);
    }

    #[test]
    #[ignore = "takes minutes"]
    fn a_thousand_volumes_by_hand_are_what_was_meant() {
        many(1000..2000);
    }
}
