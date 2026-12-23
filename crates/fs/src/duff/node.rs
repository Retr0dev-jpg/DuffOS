//! Nodes, one for each file and folder, and where their contents are.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use super::Duff;
use super::layout::{ATTIC, BLOCK_BYTES, Block, FIRST_FREE_NODE, MAP_BITS, NODE_BYTES, ROOT, VolumeId};
use super::maps::by_map_block;
use super::store::{Change, Part};
use crate::block::BlockDevice;
use crate::bytes::{put_u16, put_u32, put_u64, u16_at, u32_at, u64_at};
use crate::name::validate;
use crate::{Access, FsError};

/// How many extents are in the node itself, and how many in an extent block.
const IN_NODE: usize = 14;
const IN_BLOCK: usize = 509;
const EXTENTS_AT: usize = 64;
const BLOCK_EXTENTS_AT: usize = 24;
const NAME_AT: usize = 176;
/// Longest name in bytes.
pub const MAX_NAME_BYTES: usize = 255;

/// What a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File = 1,
    Folder = 2,
}

/// A run of blocks: the first one, and how many there are.
type Extent = (u32, u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub number: u32,
    pub generation: u32,
    pub kind: Kind,
    pub access: Access,
    pub parent: u32,
    pub size: u64,
    pub made: i64,
    pub changed: i64,
    pub name: String,
    /// The first extent block, zero if there is none.
    extent_block: u32,
    /// How many extents there are in all, and those that are in the node.
    extents: u32,
    first_extents: [Extent; IN_NODE],
}

impl Node {
    /// A node with nothing in it.
    pub fn new(number: u32, kind: Kind, parent: u32, name: &str, access: Access, now: i64) -> Self {
        Self {
            number,
            generation: 0,
            kind,
            access,
            parent,
            size: 0,
            made: now,
            changed: now,
            name: name.into(),
            extent_block: 0,
            extents: 0,
            first_extents: [(0, 0); IN_NODE],
        }
    }

    pub fn is_folder(&self) -> bool {
        self.kind == Kind::Folder
    }

    /// How many blocks the contents take.
    fn blocks(&self) -> u64 {
        self.size.div_ceil(BLOCK_BYTES as u64)
    }

    fn in_node(&self) -> usize {
        (self.extents as usize).min(IN_NODE)
    }

    pub fn encode(&self, id: VolumeId) -> [u8; NODE_BYTES] {
        let mut raw = [0; NODE_BYTES];
        put_u32(&mut raw, 4, self.number);
        put_u32(&mut raw, 8, self.generation);
        raw[12] = self.kind as u8;
        put_u16(&mut raw, 14, self.access.mode);
        put_u32(&mut raw, 16, self.access.owner);
        put_u32(&mut raw, 20, self.parent);
        put_u64(&mut raw, 24, self.size);
        put_u64(&mut raw, 32, self.made as u64);
        put_u64(&mut raw, 40, self.changed as u64);
        put_u32(&mut raw, 48, self.extent_block);
        put_u32(&mut raw, 52, self.extents);
        raw[56] = self.in_node() as u8;
        raw[57] = self.name.len() as u8;
        put_extents(&mut raw[EXTENTS_AT..], &self.first_extents[..self.in_node()]);
        raw[NAME_AT..NAME_AT + self.name.len()].copy_from_slice(self.name.as_bytes());
        id.seal(self.number, &mut raw);
        raw
    }

    /// What is left of a node that is not in use any more. Whoever has lost the
    /// map sees by it that there is nothing.
    fn encode_free(&self, id: VolumeId) -> [u8; NODE_BYTES] {
        let mut raw = [0; NODE_BYTES];
        put_u32(&mut raw, 4, self.number);
        put_u32(&mut raw, 8, self.generation);
        id.seal(self.number, &mut raw);
        raw
    }

    fn decode(raw: &[u8], number: u32, id: VolumeId) -> Result<Self, FsError> {
        if !id.is_whole(number, raw) || u32_at(raw, 4) != number {
            return Err(FsError::Corrupt("node"));
        }
        let kind = match raw[12] {
            0 => return Err(FsError::Corrupt("a folder leads to nothing")),
            1 => Kind::File,
            2 => Kind::Folder,
            _ => return Err(FsError::Corrupt("node of an unknown kind")),
        };
        let extents = u32_at(raw, 52);
        let in_node = raw[56] as usize;
        if in_node != (extents as usize).min(IN_NODE) || (u32_at(raw, 48) == 0) != (extents as usize <= IN_NODE) {
            return Err(FsError::Corrupt("number of extents"));
        }
        let mut first_extents = [(0, 0); IN_NODE];
        first_extents[..in_node].iter_mut().zip(extents_in(&raw[EXTENTS_AT..])).for_each(|(to, from)| *to = from);
        let name = &raw[NAME_AT..NAME_AT + raw[57] as usize];
        Ok(Self {
            number,
            generation: u32_at(raw, 8),
            kind,
            access: Access { owner: u32_at(raw, 16), mode: u16_at(raw, 14) },
            parent: u32_at(raw, 20),
            size: u64_at(raw, 24),
            made: u64_at(raw, 32) as i64,
            changed: u64_at(raw, 40) as i64,
            name: core::str::from_utf8(name).map_err(|_| FsError::Corrupt("name of a file"))?.into(),
            extent_block: u32_at(raw, 48),
            extents,
            first_extents,
        })
    }
}

fn put_extents(raw: &mut [u8], extents: &[Extent]) {
    for (index, (start, blocks)) in extents.iter().enumerate() {
        put_u32(raw, index * 8, *start);
        put_u32(raw, index * 8 + 4, *blocks);
    }
}

fn extents_in(raw: &[u8]) -> impl Iterator<Item = Extent> + '_ {
    raw.as_chunks::<8>().0.iter().map(|extent| (u32_at(extent, 0), u32_at(extent, 4)))
}

/// Some of the contents of a node that lie in one piece on the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    /// Which block of the contents the first one is.
    pub at: u32,
    pub start: u32,
    pub blocks: u32,
}

/// Where the contents of a node are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contents {
    pub runs: Vec<Run>,
    /// The extent blocks, in their order.
    extent_blocks: Vec<u32>,
}

impl Contents {
    /// How many blocks there are.
    pub fn blocks(&self) -> u32 {
        self.runs.last().map_or(0, |run| run.at + run.blocks)
    }

    /// The block behind the last one, where the contents would best go on.
    pub fn goal(&self) -> Option<u32> {
        self.runs.last().map(|run| run.start + run.blocks)
    }

    /// Adds blocks at the end. Returns the index of the run they are in.
    pub fn push(&mut self, start: u32, blocks: u32) -> usize {
        let at = self.blocks();
        match self.runs.last_mut() {
            Some(last) if last.start + last.blocks == start => last.blocks += blocks,
            _ => self.runs.push(Run { at, start, blocks }),
        }
        self.runs.len() - 1
    }

    /// Takes blocks away at the end, no more than the last run has.
    fn cut(&mut self, blocks: u32) {
        if let Some(last) = self.runs.last_mut() {
            last.blocks -= blocks;
            if last.blocks == 0 {
                self.runs.pop();
            }
        }
    }

    /// The parts of these bytes of the contents that lie in one piece each:
    /// the first byte on the volume, and how many there are.
    pub fn places(&self, offset: u64, bytes: u64) -> impl Iterator<Item = (u64, u64)> + '_ {
        const BLOCK: u64 = BLOCK_BYTES as u64;
        let end = offset + bytes;
        let first = self.runs.partition_point(|run| (run.at as u64 + run.blocks as u64) * BLOCK <= offset);
        self.runs[first..]
            .iter()
            .map(move |run| {
                let begins = run.at as u64 * BLOCK;
                let from = offset.max(begins);
                let to = end.min(begins + run.blocks as u64 * BLOCK);
                (run.start as u64 * BLOCK + from - begins, to.saturating_sub(from))
            })
            .take_while(|(_, bytes)| *bytes > 0)
    }

    /// The blocks of the block map that say something about these contents.
    fn map_blocks(&self) -> BTreeSet<u32> {
        let runs = self.runs.iter().map(|run| (run.start, run.blocks));
        let all = runs.chain(self.extent_blocks.iter().map(|block| (*block, 1)));
        all.flat_map(|(start, blocks)| by_map_block(start, blocks).map(|(index, _)| index)).collect()
    }
}

impl<D: BlockDevice> Duff<D> {
    /// Reads a node that is in use.
    pub(super) fn node(&mut self, change: &Change, number: u32) -> Result<Node, FsError> {
        let layout = self.store.layout;
        if number == 0 || number >= layout.nodes {
            return Err(FsError::Corrupt("a node that is not on the volume"));
        }
        let (block, place) = layout.node_place(number);
        let id = self.store.id;
        let nodes = self.store.view(change, block, Part::Nodes)?;
        let node = Node::decode(&nodes[place..place + NODE_BYTES], number, id)?;
        let right = if number < FIRST_FREE_NODE {
            // The two that are always there are entered nowhere.
            node.is_folder() && node.name.is_empty() && node.parent == number
        } else {
            // A name with a separator in it would lead somewhere else.
            validate(&node.name).is_ok()
        };
        if right { Ok(node) } else { Err(FsError::Corrupt("name of a file")) }
    }

    pub(super) fn store_node(&mut self, change: &mut Change, node: &Node) -> Result<(), FsError> {
        let raw = node.encode(self.store.id);
        self.put_node(change, node.number, &raw)
    }

    fn put_node(&mut self, change: &mut Change, number: u32, raw: &[u8; NODE_BYTES]) -> Result<(), FsError> {
        let (block, place) = self.store.layout.node_place(number);
        let nodes = self.store.image(change, block, Part::Nodes)?;
        nodes[place..place + NODE_BYTES].copy_from_slice(raw);
        Ok(())
    }

    /// Finds out where the contents of a node are.
    pub(super) fn contents(&mut self, change: &Change, node: &Node) -> Result<Contents, FsError> {
        let layout = self.store.layout;
        let wrong = FsError::Corrupt("list of extents");
        let mut contents = Contents::default();
        let mut left = node.extents as usize - node.in_node();
        let add = |contents: &mut Contents, (start, blocks): Extent| {
            // No more than the size asks for, nor than there are at all: that
            // ends whatever is wrong here.
            let total = contents.blocks() as u64 + blocks as u64;
            if !layout.is_data(start, blocks) || total > node.blocks().min(layout.blocks as u64) {
                return Err(wrong);
            }
            let at = contents.blocks();
            contents.runs.push(Run { at, start, blocks });
            Ok(())
        };
        for extent in &node.first_extents[..node.in_node()] {
            add(&mut contents, *extent)?;
        }
        let mut next = node.extent_block;
        while next != 0 {
            let block = self.store.view(change, next, Part::Extents)?;
            let count = u32_at(block, 20) as usize;
            let index = contents.extent_blocks.len();
            if u32_at(block, 8) != node.number || u32_at(block, 12) as usize != index || count != left.min(IN_BLOCK) {
                return Err(wrong);
            }
            contents.extent_blocks.push(next);
            for extent in extents_in(&block[BLOCK_EXTENTS_AT..]).take(count) {
                add(&mut contents, extent)?;
            }
            left -= count;
            next = u32_at(block, 16);
            if (next == 0) != (left == 0) {
                return Err(wrong);
            }
        }
        if contents.blocks() as u64 != node.blocks() {
            return Err(FsError::Corrupt("a file does not have as many blocks as its size says"));
        }
        Ok(contents)
    }

    /// Writes a node and where its contents are. `from` is the first of the
    /// runs that are not what they were.
    pub(super) fn store_contents(
        &mut self,
        change: &mut Change,
        node: &mut Node,
        contents: &mut Contents,
        from: usize,
    ) -> Result<(), FsError> {
        let needed = contents.runs.len().saturating_sub(IN_NODE).div_ceil(IN_BLOCK);
        let mut changed = from.saturating_sub(IN_NODE) / IN_BLOCK;
        if needed != contents.extent_blocks.len() {
            // The last one that stays has another one behind it now, or none.
            changed = changed.min(needed.min(contents.extent_blocks.len()).saturating_sub(1));
        }
        while contents.extent_blocks.len() > needed {
            if let Some(block) = contents.extent_blocks.pop() {
                self.free_run(change, block, 1)?;
                change.images.remove(&block);
            }
        }
        let first_new = contents.extent_blocks.len();
        let new = self.allocate(change, None, (needed - first_new) as u32)?;
        contents.extent_blocks.extend(new.iter().flat_map(|(start, blocks)| *start..start + blocks));

        for index in changed..needed {
            let block = contents.extent_blocks[index];
            let image: &mut Block = if index < first_new {
                self.store.image(change, block, Part::Extents)?
            } else {
                self.store.new_image(change, block, Part::Extents)
            };
            let runs = contents.runs[IN_NODE + index * IN_BLOCK..].iter().take(IN_BLOCK);
            let extents: Vec<Extent> = runs.map(|run| (run.start, run.blocks)).collect();
            put_u32(image, 8, node.number);
            put_u32(image, 12, index as u32);
            put_u32(image, 16, contents.extent_blocks.get(index + 1).copied().unwrap_or(0));
            put_u32(image, 20, extents.len() as u32);
            image[BLOCK_EXTENTS_AT..].fill(0);
            put_extents(&mut image[BLOCK_EXTENTS_AT..], &extents);
        }

        node.extents = contents.runs.len() as u32;
        node.extent_block = contents.extent_blocks.first().copied().unwrap_or(0);
        node.first_extents = [(0, 0); IN_NODE];
        node.first_extents.iter_mut().zip(&contents.runs).for_each(|(to, run)| *to = (run.start, run.blocks));
        self.store_node(change, node)
    }

    /// Whether all of these contents can be given back in this change, beside
    /// what is in it already.
    fn can_free(&self, change: &Change, contents: &Contents) -> bool {
        // The nodes, their map, folders: what the caller still has to do.
        const OTHERS: usize = 8;
        contents.map_blocks().len() + OTHERS + change.images.len() <= self.most_images()
    }

    fn free_contents(&mut self, change: &mut Change, contents: &Contents) -> Result<(), FsError> {
        for run in &contents.runs {
            self.free_run(change, run.start, run.blocks)?;
        }
        for block in &contents.extent_blocks {
            self.free_run(change, *block, 1)?;
        }
        Ok(())
    }

    /// Lets a file have nothing in it, if that is possible in one change. The
    /// caller stores the node, with its new contents.
    pub(super) fn clear(&mut self, change: &mut Change, node: &mut Node) -> Result<bool, FsError> {
        let contents = self.contents(change, node)?;
        if !self.can_free(change, &contents) {
            return Ok(false);
        }
        self.free_contents(change, &contents)?;
        node.size = 0;
        Ok(true)
    }

    /// Gives back a node that is in no folder any more, and all it has. If that
    /// is too much for one change it goes into the attic instead, and
    /// [`Self::empty_attic`] does the rest.
    pub(super) fn release(&mut self, change: &mut Change, node: &Node) -> Result<(), FsError> {
        let contents = self.contents(change, node)?;
        if self.can_free(change, &contents) {
            self.free_contents(change, &contents)?;
            return self.end_node(change, node);
        }
        let mut moved = node.clone();
        moved.parent = ATTIC;
        self.store_node(change, &moved)?;
        self.enter(change, ATTIC, &moved)?;
        self.attic_waits = true;
        Ok(())
    }

    /// The last of a node that has nothing any more.
    fn end_node(&mut self, change: &mut Change, node: &Node) -> Result<(), FsError> {
        self.put_node(change, node.number, &node.encode_free(self.store.id))?;
        self.free_node(change, node.number)
    }

    /// Goes on with what is in the attic, until nothing is.
    pub(super) fn empty_attic(&mut self) -> Result<(), FsError> {
        while let Some((place, number)) = self.first_in(ATTIC)? {
            self.begin()?;
            let mut change = Change::default();
            let mut node = self.node(&change, number)?;
            let mut contents = self.contents(&change, &node)?;
            // The node, its last extent block, the map of the nodes, and the
            // folder.
            const OTHERS: usize = 4;
            let limit = self.most_images() - OTHERS;
            let mut maps = BTreeSet::new();
            while let Some(last) = contents.runs.last().copied() {
                // Of the last run what one block of the map is about.
                let end = last.start + last.blocks;
                let start = last.start.max((end - 1) / MAP_BITS * MAP_BITS);
                maps.insert(start / MAP_BITS);
                // The extent block goes with the last extent that is in it.
                let extent_blocks = (contents.runs.len() - 1).saturating_sub(IN_NODE).div_ceil(IN_BLOCK);
                maps.extend(contents.extent_blocks[extent_blocks..].iter().map(|block| block / MAP_BITS));
                if maps.len() > limit {
                    break;
                }
                self.free_run(&mut change, start, end - start)?;
                contents.cut(end - start);
            }
            if contents.runs.is_empty() {
                self.free_contents(&mut change, &contents)?;
                self.end_node(&mut change, &node)?;
                self.leave(&mut change, place)?;
            } else {
                node.size = node.size.min(contents.blocks() as u64 * BLOCK_BYTES as u64);
                let last = contents.runs.len() - 1;
                self.store_contents(&mut change, &mut node, &mut contents, last)?;
            }
            self.commit(change, None)?;
        }
        self.attic_waits = false;
        Ok(())
    }
}

/// The nodes a new volume has: its root folder and the attic, whose folder
/// block is `attic_block`.
pub fn first_nodes(owner: u32, now: i64, attic_block: u32) -> [Node; 2] {
    let all = Access::OWNER_READS | Access::OWNER_WRITES | Access::OTHERS_READ | Access::OTHERS_WRITE;
    let root = Node::new(ROOT, Kind::Folder, ROOT, "", Access { owner, mode: all }, now);
    let mut attic = Node::new(ATTIC, Kind::Folder, ATTIC, "", Access { owner: 0, mode: 0 }, now);
    attic.size = BLOCK_BYTES as u64;
    attic.extents = 1;
    attic.first_extents[0] = (attic_block, 1);
    [root, attic]
}
