//! Nodes, one for each file and folder, and where their contents are.

use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use super::Duff;
use super::layout::{ATTIC, BLOCK_BYTES, Block, FIRST_FREE_NODE, MAP_BITS, NODE_BYTES, ROOT, VolumeId};
use super::maps::by_map_block;
use super::store::{Change, Part};
use crate::block::BlockDevice;
use crate::bytes::{put_u16, put_u32, put_u64, u16_at, u32_at, u64_at};
use crate::memory;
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
/// Every bit a mode can have.
pub const ALL_RIGHTS: u16 =
    Access::OWNER_READS | Access::OWNER_WRITES | Access::OTHERS_READ | Access::OTHERS_WRITE;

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
        put_extents(&mut raw[EXTENTS_AT..], self.first_extents[..self.in_node()].iter().copied());
        raw[NAME_AT..NAME_AT + self.name.len()].copy_from_slice(self.name.as_bytes());
        id.seal(self.number, &mut raw);
        raw
    }

    /// What is left of a node that is not in use any more. Whoever has lost the
    /// map sees by it that there is nothing.
    pub fn encode_free(number: u32, generation: u32, id: VolumeId) -> [u8; NODE_BYTES] {
        let mut raw = [0; NODE_BYTES];
        put_u32(&mut raw, 4, number);
        put_u32(&mut raw, 8, generation);
        id.seal(number, &mut raw);
        raw
    }
}

/// What there is at the place of a node.
pub enum Found {
    /// Something that is in use, and what is wrong with it if something is. The
    /// rest of it can be believed: its sum is right.
    Node(Box<Node>, Option<FsError>),
    /// A node that says it is free.
    Free,
    /// The sum is right, but there is no such kind of node.
    Nonsense,
    /// The sum is wrong. Where the node is in use that is damage, everywhere
    /// else there may never have been one.
    Damaged,
}

impl Found {
    fn read(raw: &[u8], number: u32, id: VolumeId) -> Self {
        if !id.is_whole(number, raw) {
            return Found::Damaged;
        }
        let kind = match raw[12] {
            0 => return Found::Free,
            1 => Kind::File,
            2 => Kind::Folder,
            _ => return Found::Nonsense,
        };
        let mut wrong = (u32_at(raw, 4) != number).then_some(FsError::Corrupt("node"));
        // Of two numbers that do not agree the larger one leads to more.
        let in_node = (raw[56] as usize).min(IN_NODE);
        let extents = u32_at(raw, 52).max(in_node as u32);
        let agree = in_node == (extents as usize).min(IN_NODE) && u32_at(raw, 52) == extents;
        if !agree || raw[56] as usize != in_node || (u32_at(raw, 48) == 0) != (extents as usize <= IN_NODE) {
            wrong = wrong.or(Some(FsError::Corrupt("number of extents")));
        }
        let mut first_extents = [(0, 0); IN_NODE];
        first_extents[..in_node].iter_mut().zip(extents_in(&raw[EXTENTS_AT..])).for_each(|(to, from)| *to = from);
        let name = core::str::from_utf8(&raw[NAME_AT..NAME_AT + raw[57] as usize]);
        if name.is_err() {
            wrong = wrong.or(Some(FsError::Corrupt("name of a file")));
        }
        let node = Node {
            number,
            generation: u32_at(raw, 8),
            kind,
            access: Access { owner: u32_at(raw, 16), mode: u16_at(raw, 14) },
            parent: u32_at(raw, 20),
            size: u64_at(raw, 24),
            made: u64_at(raw, 32) as i64,
            changed: u64_at(raw, 40) as i64,
            name: name.unwrap_or_default().into(),
            extent_block: u32_at(raw, 48),
            extents,
            first_extents,
        };
        Found::Node(Box::new(node), wrong)
    }
}

fn put_extents(raw: &mut [u8], extents: impl Iterator<Item = Extent>) {
    for (index, (start, blocks)) in extents.enumerate() {
        put_u32(raw, index * 8, start);
        put_u32(raw, index * 8 + 4, blocks);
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
    pub extent_blocks: Vec<u32>,
}

/// How many extent blocks it takes for so many runs.
fn extent_blocks_for(runs: usize) -> usize {
    runs.saturating_sub(IN_NODE).div_ceil(IN_BLOCK)
}

impl Contents {
    /// What is left of the contents when only these of their blocks are kept, in
    /// the order they are in. Extent blocks that are not needed any more are not
    /// among them.
    ///
    /// If all of them are kept nothing changes at all. The list can have extents
    /// that are neighbours: to make one of them could take one extent block less,
    /// and whoever does not write the list anew still has it.
    pub fn with_only(self, blocks: &[u32]) -> Result<Self, FsError> {
        if blocks.len() == self.blocks() as usize {
            return Ok(self);
        }
        let mut kept = Self { runs: Vec::new(), extent_blocks: self.extent_blocks };
        for block in blocks {
            kept.push(*block, 1)?;
        }
        kept.truncate(blocks.len() as u32);
        Ok(kept)
    }

    /// All blocks, in their order.
    pub fn each_block(&self) -> impl Iterator<Item = u32> + '_ {
        self.runs.iter().flat_map(|run| run.start..run.start + run.blocks)
    }

    /// How many blocks there are.
    pub fn blocks(&self) -> u32 {
        self.runs.last().map_or(0, |run| run.at + run.blocks)
    }

    /// The block behind the last one, where the contents would best go on.
    pub fn goal(&self) -> Option<u32> {
        self.runs.last().map(|run| run.start + run.blocks)
    }

    /// Adds blocks at the end. Returns the index of the run they are in.
    pub fn push(&mut self, start: u32, blocks: u32) -> Result<usize, FsError> {
        let at = self.blocks();
        match self.runs.last_mut() {
            Some(last) if last.start + last.blocks == start => last.blocks += blocks,
            _ => memory::push(&mut self.runs, Run { at, start, blocks })?,
        }
        Ok(self.runs.len() - 1)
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

    /// Takes away everything behind this many blocks, and the extent blocks that
    /// are not needed for the rest.
    pub fn truncate(&mut self, blocks: u32) {
        while let Some(more) = self.blocks().checked_sub(blocks).filter(|more| *more > 0) {
            self.cut(more.min(self.runs.last().map_or(0, |run| run.blocks)));
        }
        self.extent_blocks.truncate(extent_blocks_for(self.runs.len()));
    }

    /// Puts other blocks in the place of as many from the block `first` on, which are all
    /// there. Returns what was there, and which of the runs are not what they were: up to
    /// the end of the list if there are more or fewer of them than before.
    pub fn exchange(&mut self, first: u32, new: &[Extent]) -> Result<(Vec<Run>, Range<usize>), FsError> {
        let end = first + new.iter().map(|(_, blocks)| blocks).sum::<u32>();
        let mut from = self.runs.partition_point(|run| run.at + run.blocks <= first);
        let mut to = self.runs.partition_point(|run| run.at < end);
        let mut old = memory::copy(&self.runs[from..to])?;
        let mut there = Self::default();
        let mut begins = first;
        // The new ones may go on where the run in front of them ends.
        if let Some(run) = from.checked_sub(1).map(|index| self.runs[index])
            && new.first().is_some_and(|(start, _)| run.start + run.blocks == *start)
            && old.first().is_some_and(|run| run.at == first)
        {
            there.push(run.start, run.blocks)?;
            begins = run.at;
            from -= 1;
        }
        // Of the first run and of the last one a part may stay.
        if let Some(run) = old.first_mut().filter(|run| run.at < first) {
            let stays = first - run.at;
            there.push(run.start, stays)?;
            begins = run.at;
            *run = Run { at: first, start: run.start + stays, blocks: run.blocks - stays };
        }
        for (start, blocks) in new {
            there.push(*start, *blocks)?;
        }
        if let Some(run) = old.last_mut().filter(|run| run.at + run.blocks > end) {
            let stays = run.at + run.blocks - end;
            run.blocks -= stays;
            there.push(run.start + run.blocks, stays)?;
        } else if let Some(run) = self.runs.get(to).copied()
            && there.goal() == Some(run.start)
        {
            there.push(run.start, run.blocks)?;
            to += 1;
        }
        there.runs.iter_mut().for_each(|run| run.at += begins);
        let changed = if there.runs.len() == to - from { from..to } else { from..usize::MAX };
        self.runs.try_reserve(there.runs.len())?;
        self.runs.splice(from..to, there.runs);
        Ok((old, changed))
    }

    /// Takes away everything behind this many blocks, and returns it as contents of their
    /// own. The extent blocks that are not needed for the rest are among them.
    pub fn split_off(&mut self, blocks: u32) -> Result<Self, FsError> {
        let from = self.runs.partition_point(|run| run.at + run.blocks <= blocks);
        let mut tail = Self { runs: memory::copy(&self.runs[from..])?, extent_blocks: Vec::new() };
        if let Some(run) = tail.runs.first_mut().filter(|run| run.at < blocks) {
            let stays = blocks - run.at;
            *run = Run { at: blocks, start: run.start + stays, blocks: run.blocks - stays };
        }
        tail.runs.iter_mut().for_each(|run| run.at -= blocks);
        let extent_blocks = memory::copy(&self.extent_blocks)?;
        self.truncate(blocks);
        memory::add(&mut tail.extent_blocks, extent_blocks[self.extent_blocks.len()..].iter().copied())?;
        Ok(tail)
    }

    /// How many extent blocks are missing for these runs.
    pub fn missing_extent_blocks(&self) -> usize {
        extent_blocks_for(self.runs.len()).saturating_sub(self.extent_blocks.len())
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

    /// Whether no more than `most` blocks of the block map say something about these
    /// contents.
    fn is_in_few_map_blocks(&self, most: usize) -> bool {
        let runs = self.runs.iter().map(|run| (run.start, run.blocks));
        let all = runs.chain(self.extent_blocks.iter().map(|block| (*block, 1)));
        let mut seen = BTreeSet::new();
        all.flat_map(|(start, blocks)| by_map_block(start, blocks)).all(|(index, _)| {
            seen.insert(index);
            seen.len() <= most
        })
    }
}

impl<D: BlockDevice> Duff<D> {
    /// Looks what is at the place of a node.
    pub(super) fn find_node(&mut self, change: &Change, number: u32) -> Result<Found, FsError> {
        let layout = self.store.layout;
        if number == 0 || number >= layout.nodes {
            return Err(FsError::Corrupt("a node that is not on the volume"));
        }
        let (block, place) = layout.node_place(number);
        let id = self.store.id;
        let nodes = self.store.view(change, block, Part::Nodes)?;
        Ok(Found::read(&nodes[place..place + NODE_BYTES], number, id))
    }

    /// Reads a node that is in use.
    pub(super) fn node(&mut self, change: &Change, number: u32) -> Result<Node, FsError> {
        let node = match self.find_node(change, number)? {
            Found::Node(node, None) => *node,
            Found::Node(_, Some(wrong)) => return Err(wrong),
            Found::Free => return Err(FsError::Corrupt("a folder leads to nothing")),
            Found::Nonsense => return Err(FsError::Corrupt("node of an unknown kind")),
            Found::Damaged => return Err(FsError::Corrupt("node")),
        };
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

    pub(super) fn put_node(&mut self, change: &mut Change, number: u32, raw: &[u8; NODE_BYTES]) -> Result<(), FsError> {
        let (block, place) = self.store.layout.node_place(number);
        let nodes = self.store.image(change, block, Part::Nodes)?;
        nodes[place..place + NODE_BYTES].copy_from_slice(raw);
        Ok(())
    }

    /// Finds out where the contents of a node are.
    pub(super) fn contents(&mut self, change: &Change, node: &Node) -> Result<Contents, FsError> {
        match self.contents_until_wrong(change, node)? {
            (contents, None) => Ok(contents),
            (_, Some(wrong)) => Err(wrong),
        }
    }

    /// The same up to the first thing that is wrong, and what that is. An error
    /// is one of the disk.
    pub(super) fn contents_until_wrong(
        &mut self,
        change: &Change,
        node: &Node,
    ) -> Result<(Contents, Option<FsError>), FsError> {
        match self.contents_until_unread(change, node)? {
            (_, Some(error @ FsError::Disk(_))) => Err(error),
            found => Ok(found),
        }
    }

    /// The same up to the first thing that is wrong or that the disk cannot read. An
    /// error is one that says nothing about a single place.
    pub(super) fn contents_until_unread(
        &mut self,
        change: &Change,
        node: &Node,
    ) -> Result<(Contents, Option<FsError>), FsError> {
        let mut contents = Contents::default();
        let wrong = match self.follow_extents(change, node, &mut contents) {
            Ok(()) if contents.blocks() as u64 == node.blocks() => None,
            Ok(()) => Some(FsError::Corrupt("a file does not have as many blocks as its size says")),
            Err(wrong) if wrong.is_of_one_place() => Some(wrong),
            Err(error) => return Err(error),
        };
        // The last extent block may have led to nothing that can be used.
        contents.truncate(contents.blocks());
        Ok((contents, wrong))
    }

    fn follow_extents(&mut self, change: &Change, node: &Node, contents: &mut Contents) -> Result<(), FsError> {
        let layout = self.store.layout;
        let wrong = FsError::Corrupt("list of extents");
        let mut left = node.extents as usize - node.in_node();
        // No more than the size asks for, nor than there are at all: that ends
        // whatever is wrong here.
        let most = node.blocks().min(layout.blocks as u64) as u32;
        let add = |contents: &mut Contents, (start, blocks): Extent| {
            let at = contents.blocks();
            if !layout.is_data(start, blocks) {
                return Err(wrong);
            }
            let there = blocks.min(most - at);
            if there > 0 {
                // There may be as many as there is room for on the disk.
                memory::push(&mut contents.runs, Run { at, start, blocks: there })?;
            }
            if there == blocks { Ok(()) } else { Err(wrong) }
        };
        for extent in &node.first_extents[..node.in_node()] {
            add(contents, *extent)?;
        }
        let mut next = node.extent_block;
        while next != 0 {
            let block = self.store.view(change, next, Part::Extents)?;
            let count = u32_at(block, 20) as usize;
            let index = contents.extent_blocks.len();
            if u32_at(block, 8) != node.number || u32_at(block, 12) as usize != index || count != left.min(IN_BLOCK) {
                return Err(wrong);
            }
            memory::push(&mut contents.extent_blocks, next)?;
            for extent in extents_in(&block[BLOCK_EXTENTS_AT..]).take(count) {
                add(contents, extent)?;
            }
            left -= count;
            next = u32_at(block, 16);
            if (next == 0) != (left == 0) {
                return Err(wrong);
            }
        }
        Ok(())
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
        self.store_runs(change, node, contents, from..usize::MAX)
    }

    /// The same where only these of the runs are not what they were.
    pub(super) fn store_runs(
        &mut self,
        change: &mut Change,
        node: &mut Node,
        contents: &mut Contents,
        runs: Range<usize>,
    ) -> Result<(), FsError> {
        let needed = extent_blocks_for(contents.runs.len());
        let mut changed = runs.start.saturating_sub(IN_NODE) / IN_BLOCK..extent_blocks_for(runs.end).min(needed);
        if needed != contents.extent_blocks.len() {
            // The last one that stays has another one behind it now, or none.
            changed.start = changed.start.min(needed.min(contents.extent_blocks.len()).saturating_sub(1));
            changed.end = needed;
        }
        while contents.extent_blocks.len() > needed {
            if let Some(block) = contents.extent_blocks.pop() {
                self.free_run(change, block, 1)?;
                change.images.remove(&block);
            }
        }
        let first_new = contents.extent_blocks.len();
        let new = self.allocate(change, None, (needed - first_new) as u32)?;
        memory::add(&mut contents.extent_blocks, new.iter().flat_map(|(start, blocks)| *start..start + blocks))?;
        self.put_contents(change, node, contents, changed)
    }

    /// Writes a node and those of its extent blocks that are in `changed`. There
    /// are as many of them as it takes.
    pub(super) fn put_contents(
        &mut self,
        change: &mut Change,
        node: &mut Node,
        contents: &Contents,
        changed: Range<usize>,
    ) -> Result<(), FsError> {
        for index in changed {
            let image: &mut Block = self.store.new_image(change, contents.extent_blocks[index], Part::Extents)?;
            let runs = contents.runs[IN_NODE + index * IN_BLOCK..].iter().take(IN_BLOCK);
            put_u32(image, 8, node.number);
            put_u32(image, 12, index as u32);
            put_u32(image, 16, contents.extent_blocks.get(index + 1).copied().unwrap_or(0));
            put_u32(image, 20, runs.len() as u32);
            put_extents(&mut image[BLOCK_EXTENTS_AT..], runs.map(|run| (run.start, run.blocks)));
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
        let most = self.most_images().checked_sub(OTHERS + change.images.len());
        most.is_some_and(|most| contents.is_in_few_map_blocks(most))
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

    /// Gives back a part of the contents of a node, which are in it no more. If that is too
    /// much for one change it goes into the attic, as the contents of a file of its own.
    pub(super) fn release_part(
        &mut self,
        change: &mut Change,
        node: &Node,
        mut part: Contents,
    ) -> Result<(), FsError> {
        if self.can_free(change, &part) {
            return self.free_contents(change, &part);
        }
        let first = part.runs.first().map_or(0, |run| run.at);
        part.runs.iter_mut().for_each(|run| run.at -= first);
        let mut moved = self.new_node(change, Kind::File, node, &node.name)?;
        moved.parent = ATTIC;
        moved.size = part.blocks() as u64 * BLOCK_BYTES as u64;
        self.enter(change, ATTIC, &moved)?;
        self.store_contents(change, &mut moved, &mut part, 0)?;
        self.attic_waits = true;
        Ok(())
    }

    /// The last of a node that has nothing any more.
    fn end_node(&mut self, change: &mut Change, node: &Node) -> Result<(), FsError> {
        self.put_node(change, node.number, &Node::encode_free(node.number, node.generation, self.store.id))?;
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
                let extent_blocks = extent_blocks_for(contents.runs.len() - 1);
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
    let root = Node::new(ROOT, Kind::Folder, ROOT, "", Access { owner, mode: ALL_RIGHTS }, now);
    let mut attic = Node::new(ATTIC, Kind::Folder, ATTIC, "", Access { owner: 0, mode: 0 }, now);
    attic.size = BLOCK_BYTES as u64;
    attic.extents = 1;
    attic.first_extents[0] = (attic_block, 1);
    [root, attic]
}
