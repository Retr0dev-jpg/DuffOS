//! What there is on a volume, and what it has to become: the nodes, the blocks
//! that belong to them, the folder each is in and the name it gets there. Nothing
//! is written here.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::super::Duff;
use super::super::folder::{entries, hash, most_blocks};
use super::super::layout::{
    ATTIC, BLOCK_BYTES, Block, FIRST_FREE_NODE, Layout, MAP_BITS, MAP_HEAD, NODES_IN_BLOCK, ROOT, block_in,
};
use super::super::maps::{NODES, by_map_block, fill, find};
use super::super::node::{ALL_RIGHTS, Contents, Found, MAX_NAME_BYTES, Node};
use super::super::store::{Change, Part};
use super::Progress;
use crate::FsError;
use crate::block::BlockDevice;
use crate::memory::{self, filled};
use crate::name::{names_equal, validate};
use crate::path::RECOVERED;

/// Before every so many blocks of nodes it is looked whether there is room for what is
/// noted of all that are in them, and as how much of it that counts for each.
const NOTED_TOGETHER: u32 = 512;
const MOST_NOTED_BYTES: usize = 64;
/// What a name takes that something without one gets, and a second time to find it by.
const MOST_NAME_KEPT: usize = 128;

/// A set of blocks of the volume, with the bits as they are in the block map.
#[derive(Default)]
pub struct Blocks(pub BTreeMap<u32, Box<Block>>);

impl Blocks {
    fn insert(&mut self, start: u32, blocks: u32) -> Result<(), FsError> {
        for (index, bits) in by_map_block(start, blocks) {
            fill(block_in(&mut self.0, index)?, bits, true);
        }
        Ok(())
    }

    fn remove(&mut self, number: u32) {
        if let Some(block) = self.0.get_mut(&(number / MAP_BITS)) {
            let bit = number % MAP_BITS;
            fill(block, bit..bit + 1, false);
        }
    }

    /// The first blocks of a run that are in the set, up to the next one that is
    /// not.
    fn first_in(&self, start: u32, blocks: u32) -> Option<(u32, u32)> {
        by_map_block(start, blocks).find_map(|(index, bits)| {
            let block = self.0.get(&index)?;
            let from = find(block, bits.clone(), true)?;
            let to = find(block, from..bits.end, false).unwrap_or(bits.end);
            Some((index * MAP_BITS + from, to - from))
        })
    }

    /// Adds those blocks of a run to `to` that are in this set.
    fn copy_in(&self, start: u32, blocks: u32, to: &mut Self) -> Result<(), FsError> {
        let (mut at, end) = (start, start + blocks);
        while let Some((from, count)) = self.first_in(at, end - at) {
            to.insert(from, count)?;
            at = from + count;
        }
        Ok(())
    }

    fn contains(&self, number: u32) -> bool {
        self.first_in(number, 1).is_some()
    }
}

/// Something that is in use, or has to be.
#[derive(Clone, Copy)]
pub struct Thing {
    pub number: u32,
    /// The folder it is in, in the end.
    pub parent: u32,
    /// The hash of its name, in the end.
    pub hash: u32,
    pub is_folder: bool,
    /// Its node or the list of its extents cannot stay as it is.
    pub is_wrong: bool,
    /// It has no name, or none that can be.
    pub is_nameless: bool,
    /// The folder it says it is in cannot be the one.
    pub is_moved: bool,
    /// There is no node yet: a folder that is made again, or `/Recovered`.
    pub is_new: bool,
}

/// What is on a volume, going by its nodes, and what it has to become.
#[derive(Default)]
pub struct Survey {
    /// Everything there is, by the number.
    pub things: Vec<Thing>,
    /// The folder, the hash of the name and the number of each: what has to be
    /// in the folders.
    pub entries: Vec<(u32, u32, u32)>,
    /// The names that things get.
    pub names: BTreeMap<u32, String>,
    /// The blocks that belong to something, and those that belong to more than
    /// one thing at first.
    pub used: Blocks,
    pub shared: Blocks,
    /// Files that lose their end to another one: how many blocks they keep.
    pub kept: BTreeMap<u32, u32>,
    /// Those of them that lose it to an extent block.
    pub to_extents: BTreeSet<u32>,
    /// Nodes that were in use and are damaged, and the folder each was in.
    pub lost: BTreeMap<u32, Option<u32>>,
    /// Nodes with a right sum that are nothing, in their order.
    pub nonsense: Vec<u32>,
    pub shortened: BTreeSet<u32>,
    /// `/Recovered`, if it is needed.
    pub recovered: Option<u32>,
    /// The first thing that was found.
    pub damage: Option<&'static str>,
    /// The blocks that new folder blocks and extent blocks are to be in, and
    /// where the search for the next one goes on.
    pub allocated: Vec<u32>,
    pub next: u32,
    /// The most blocks that a repair writes with one record.
    pub most_images: usize,
    /// Files that are not on the volume any more after the repair, so that there is room for it
    /// ([`Duff::find_room`]). Whatever else is found is found as if they were gone already.
    pub given_up: BTreeSet<u32>,
    /// How many blocks more it takes than there are.
    pub missing: u32,
    /// Whether there was no node for `/Recovered`. The names are not settled then.
    pub has_no_node: bool,
}

impl Survey {
    /// Whether there is not enough room for the repair.
    pub fn has_no_room(&self) -> bool {
        self.has_no_node || self.missing > 0
    }

    pub fn note(&mut self, damage: &'static str) {
        self.damage.get_or_insert(damage);
    }

    /// Passes a result on, but for one that says that something is damaged:
    /// that is noted.
    pub fn sound<T>(&mut self, result: Result<T, FsError>) -> Result<Option<T>, FsError> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(FsError::Corrupt(what)) => {
                self.note(what);
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub fn position(&self, number: u32) -> Option<usize> {
        self.things.binary_search_by_key(&number, |thing| thing.number).ok()
    }

    pub fn thing(&self, number: u32) -> Option<&Thing> {
        self.position(number).map(|position| &self.things[position])
    }

    /// Adds a run of blocks that something says is its own.
    fn claim(&mut self, start: u32, blocks: u32) -> Result<(), FsError> {
        // A bit for each of them, in two sets, and those around them.
        memory::check_room(2 * (blocks as usize / 8 + 2 * BLOCK_BYTES))?;
        self.used.copy_in(start, blocks, &mut self.shared)?;
        self.used.insert(start, blocks)
    }

    /// Adds the blocks that belong to the volume itself.
    fn claim_fixed(&mut self, layout: &Layout) -> Result<(), FsError> {
        self.used.insert(0, layout.data)?;
        self.used.insert(layout.blocks - 1, 1)
    }

    /// A free block, for something that is made again. If there is none left it is one behind
    /// the end of the volume, and [`Self::missing`] says so: whoever only looks wants to know
    /// how many it takes, and nothing is ever written with that.
    pub fn allocate(&mut self, layout: &Layout) -> Result<u32, FsError> {
        let end = layout.data_blocks().end;
        let mut at = self.next.max(layout.data);
        while let Some((start, blocks)) = (at < end).then(|| self.used.first_in(at, end - at)).flatten() {
            if start > at {
                break;
            }
            at = start + blocks;
        }
        if at >= end {
            let block = layout.blocks.checked_add(self.missing).ok_or(FsError::NoSpace)?;
            self.missing += 1;
            return Ok(block);
        }
        memory::push(&mut self.allocated, at)?;
        self.used.insert(at, 1)?;
        self.next = at + 1;
        Ok(at)
    }

    /// Everything that was allocated is free again.
    pub fn give_back(&mut self) {
        for block in core::mem::take(&mut self.allocated) {
            self.used.remove(block);
        }
        self.next = 0;
    }

    /// Lists again what has to be in the folders.
    fn sort_entries(&mut self) -> Result<(), FsError> {
        let is_entered = |thing: &&Thing| thing.number >= FIRST_FREE_NODE && thing.parent != 0 && !thing.is_nameless;
        self.entries.clear();
        let things = self.things.iter().filter(is_entered);
        memory::add(&mut self.entries, things.map(|thing| (thing.parent, thing.hash, thing.number)))?;
        self.entries.sort_unstable();
        Ok(())
    }

    /// What has to be in a folder.
    pub fn entries_of(&self, folder: u32) -> &[(u32, u32, u32)] {
        let start = self.entries.partition_point(|entry| entry.0 < folder);
        let end = self.entries.partition_point(|entry| entry.0 <= folder);
        &self.entries[start..end]
    }
}

/// Whether a number is in a list of what a folder leads to.
fn is_entered(entered: &[(u32, u32)], number: u32) -> bool {
    entered.binary_search_by_key(&number, |entry| entry.0).is_ok()
}

/// What two names have to have in common to be the same.
fn folded(name: &str) -> String {
    name.chars().flat_map(char::to_lowercase).collect()
}

/// Whether this is the name `/Recovered` has or would have, if a file has it.
fn is_recovered(folder: u32, name: &str) -> bool {
    let name = folded(name);
    let number = name.rsplit_once(' ').and_then(|(_, number)| number.parse().ok()).unwrap_or(1);
    folder == ROOT && (name == folded(RECOVERED) || name == folded(&numbered(RECOVERED, number)))
}

/// Of several things with one name in a folder the first one by this keeps it:
/// not one that was moved there, but one that the folder leads to under this
/// name, and then the one with the lower number. `/Recovered` is always a folder
/// if one has that name, though it may not be needed.
///
/// A repair that begins where another one was cut off has to come to the same.
/// So it matters that the folder leads to it under this name: it may lead to the
/// others already, under those that they were to get.
fn rank(thing: &Thing, folder: u32, name: &str, entered: &[(u32, u32)]) -> (bool, bool, bool, u32) {
    let is_file_in_the_way = !thing.is_folder && is_recovered(folder, name);
    let is_unknown = entered.binary_search(&(thing.number, hash(name))).is_err();
    (thing.is_moved, is_file_in_the_way, is_unknown, thing.number)
}

/// The name with a number in it, as everywhere in the system: `plan 2.txt`.
fn numbered(name: &str, number: u32) -> String {
    /// Longer than any ending that says what kind of file it is.
    const MOST_ENDING: usize = 32;
    let dot = name.rfind('.').filter(|dot| *dot > 0 && name.len() - dot <= MOST_ENDING);
    let (stem, ending) = name.split_at(dot.unwrap_or(name.len()));
    let tail = format!(" {number}{ending}");
    let mut length = stem.len().min(MAX_NAME_BYTES - tail.len());
    while !stem.is_char_boundary(length) {
        length -= 1;
    }
    format!("{}{tail}", &stem[..length])
}

impl<D: BlockDevice> Duff<D> {
    // --- What there is ------------------------------------------------------

    /// Reads all nodes, and finds out which blocks belong to them.
    pub(super) fn take_stock(
        &mut self,
        survey: &mut Survey,
        all: bool,
        progress: &mut Progress<'_>,
    ) -> Result<(), FsError> {
        let layout = self.store.layout;
        let none = Change::default();
        survey.claim_fixed(&layout)?;
        let mut damaged_map = 0;
        for block in layout.node_blocks() {
            // What is noted of the nodes in the next of them is in many small pieces.
            if (block - layout.node_table).is_multiple_of(NOTED_TOGETHER) {
                let blocks = (layout.data - block).min(NOTED_TOGETHER);
                memory::check_room((blocks * NODES_IN_BLOCK) as usize * MOST_NOTED_BYTES)?;
            }
            progress.at(u64::from(block - layout.node_table), layout.node_blocks().len() as u64);
            let nodes = layout.nodes_in(block);
            let first = nodes.start;
            // The eight of one block share a byte of the map.
            let map = layout.node_map + first / MAP_BITS;
            let marked = if map == damaged_map {
                None
            } else {
                let marked = self.store.view(&none, map, Part::Map(NODES)).map(|map| {
                    map[MAP_HEAD + (first % MAP_BITS / 8) as usize]
                });
                survey.sound(marked)?
            };
            if marked.is_none() {
                // It is not kept in memory, and thousands of blocks ask for it.
                damaged_map = map;
            }
            if marked == Some(0) && !all {
                continue;
            }
            for number in first.max(ROOT)..nodes.end {
                let is_marked = marked.is_some_and(|marked| marked >> (number - first) & 1 != 0);
                match self.find_node(&none, number)? {
                    Found::Node(..) if survey.given_up.contains(&number) => {}
                    Found::Node(node, wrong) => self.take_in(survey, &node, wrong)?,
                    Found::Free => {}
                    Found::Nonsense => {
                        survey.note("node of an unknown kind");
                        memory::push(&mut survey.nonsense, number)?;
                        survey.lost.extend(is_marked.then_some((number, None)));
                    }
                    Found::Damaged if is_marked => {
                        survey.note("node");
                        survey.lost.insert(number, None);
                    }
                    Found::Damaged => {}
                }
            }
        }
        // These two are there on every volume.
        for number in [ATTIC, ROOT] {
            survey.lost.remove(&number);
            if survey.position(number).is_none() {
                survey.note("node");
                let thing = Thing {
                    number,
                    parent: number,
                    hash: 0,
                    is_folder: true,
                    is_wrong: true,
                    is_nameless: false,
                    is_moved: false,
                    is_new: true,
                };
                let position = survey.things.partition_point(|thing| thing.number < number);
                survey.things.try_reserve(1)?;
                survey.things.insert(position, thing);
            }
        }
        Ok(())
    }

    /// Takes a node that is in use into the survey.
    fn take_in(&mut self, survey: &mut Survey, node: &Node, wrong: Option<FsError>) -> Result<(), FsError> {
        let is_special = node.number < FIRST_FREE_NODE;
        let is_right = !is_special || node.is_folder() && node.name.is_empty() && node.parent == node.number;
        if is_special && !node.is_folder() {
            // One that is in order is made in its place.
            return Ok(());
        }
        let (contents, damage) = self.contents_until_wrong(&Change::default(), node)?;
        let mut wrong = wrong.or(damage);
        if node.access.mode & !ALL_RIGHTS != 0 || !is_right {
            wrong = wrong.or(Some(FsError::Corrupt("node")));
        }
        let most = most_blocks(self.store.layout.nodes);
        if node.is_folder() && (!node.size.is_multiple_of(BLOCK_BYTES as u64) || contents.blocks() > most) {
            wrong = wrong.or(Some(FsError::Corrupt("size of a folder")));
        }
        let is_nameless = !is_special && validate(&node.name).is_err();
        if is_nameless {
            wrong = wrong.or(Some(FsError::Corrupt("name of a file")));
        }
        if let Some(FsError::Corrupt(what)) = wrong {
            survey.note(what);
        }
        self.claim_contents(survey, node, contents)?;
        memory::push(&mut survey.things, Thing {
            number: node.number,
            parent: node.parent,
            hash: hash(&node.name),
            is_folder: node.is_folder(),
            is_wrong: wrong.is_some(),
            is_nameless,
            is_moved: false,
            is_new: false,
        })
    }

    fn claim_contents(&self, survey: &mut Survey, node: &Node, mut contents: Contents) -> Result<(), FsError> {
        if node.is_folder() {
            // As in [`Self::contents_kept`]: nobody knows yet of a block that two
            // have.
            let most = most_blocks(self.store.layout.nodes) as usize;
            let blocks = memory::list(contents.each_block().take(most))?;
            contents = contents.with_only(&blocks)?;
        }
        contents.runs.iter().try_for_each(|run| survey.claim(run.start, run.blocks))?;
        contents.extent_blocks.iter().try_for_each(|block| survey.claim(*block, 1))
    }

    /// Reads a node that is in the survey.
    pub(super) fn known_node(&mut self, change: &Change, number: u32) -> Result<Node, FsError> {
        match self.find_node(change, number)? {
            Found::Node(node, _) => Ok(*node),
            _ => Err(FsError::Corrupt("node")),
        }
    }

    // --- Blocks that belong to two ------------------------------------------

    /// Gives each block that more than one thing says is its own to one of them.
    ///
    /// * An extent block, and a folder block, says itself whose it is, under a
    ///   sum. That is certain.
    /// * Of files the one goes first that the map or its folder know of as well:
    ///   a node that is left from something that was removed does not have that.
    ///   Among others it is the one that was changed last. That one was written
    ///   when the other one had to be out of the way. What is in the attic comes
    ///   after all others, for it is gone in the end, and the block with it.
    /// * A folder has nothing in its blocks that is not made again. So it lets go
    ///   of all others.
    ///
    /// None of what this goes by is changed by a repair as long as there is a
    /// block that belongs to two, but for the extent blocks: a file that is
    /// shorter may not need all of them any more, and then nobody says that it is
    /// one. So the files that lose a block to one of them are written first.
    pub(super) fn divide(&mut self, survey: &mut Survey) -> Result<(), FsError> {
        if survey.shared.0.is_empty() {
            return Ok(());
        }
        survey.note("a block that belongs to two files");
        let none = Change::default();
        let layout = self.store.layout;
        let mut taken = Blocks::default();
        let mut extent_blocks = Blocks::default();
        let mut files = Vec::new();
        let mut in_folder = (0, Vec::new());
        for index in 0..survey.things.len() {
            let thing = survey.things[index];
            if thing.is_new {
                continue;
            }
            let node = self.known_node(&none, thing.number)?;
            let (contents, _) = self.contents_until_wrong(&none, &node)?;
            for block in &contents.extent_blocks {
                survey.shared.copy_in(*block, 1, &mut taken)?;
                extent_blocks.insert(*block, 1)?;
            }
            let is_shared = contents.runs.iter().any(|run| survey.shared.first_in(run.start, run.blocks).is_some());
            if !is_shared {
                continue;
            }
            if thing.is_folder {
                survey.things[index].is_wrong = true;
                for block in self.folder_blocks_kept(survey, &none, thing.number, &contents)? {
                    survey.shared.copy_in(block, 1, &mut taken)?;
                }
                continue;
            }
            let is_marked = self.is_marked(&none, thing.number)?;
            if in_folder.0 != node.parent {
                in_folder = (node.parent, self.entered_in(node.parent)?);
            }
            let is_in_folder = is_entered(&in_folder.1, thing.number);
            let is_removed = is_in_folder && node.parent == ATTIC;
            let known = u32::from(is_marked) + u32::from(is_in_folder);
            let last = (Reverse(node.changed), Reverse(node.generation), thing.number);
            memory::push(&mut files, (is_removed, Reverse(known), last))?;
        }

        files.sort_unstable();
        for (.., (.., number)) in files {
            let node = self.known_node(&none, number)?;
            let (contents, _) = self.contents_until_wrong(&none, &node)?;
            let mut kept = 0;
            for run in &contents.runs {
                let other = taken.first_in(run.start, run.blocks).map(|(other, _)| other);
                let blocks = other.map_or(run.blocks, |other| other - run.start);
                if blocks > 0 {
                    survey.shared.copy_in(run.start, blocks, &mut taken)?;
                }
                kept += blocks;
                if let Some(other) = other {
                    survey.kept.insert(number, kept);
                    if extent_blocks.contains(other) {
                        survey.to_extents.insert(number);
                    }
                    break;
                }
            }
            if survey.kept.contains_key(&number) && let Some(position) = survey.position(number) {
                survey.things[position].is_wrong = true;
            }
        }

        // Which blocks are in use is another matter now.
        let shared = core::mem::take(&mut survey.shared);
        survey.used = Blocks::default();
        survey.claim_fixed(&layout)?;
        survey.shared = shared;
        for index in 0..survey.things.len() {
            let thing = survey.things[index];
            if thing.is_new {
                continue;
            }
            let node = self.known_node(&none, thing.number)?;
            let contents = self.contents_kept(survey, &none, &node)?;
            contents.runs.iter().try_for_each(|run| survey.used.insert(run.start, run.blocks))?;
            contents.extent_blocks.iter().try_for_each(|block| survey.used.insert(*block, 1))?;
        }
        Ok(())
    }

    /// Whether the map says that a node is in use. One that is damaged says
    /// nothing.
    pub(super) fn is_marked(&mut self, change: &Change, node: u32) -> Result<bool, FsError> {
        let (map, bit) = (self.store.layout.node_map + node / MAP_BITS, node % MAP_BITS);
        match self.store.view(change, map, Part::Map(NODES)) {
            Ok(map) => Ok(find(map, bit..bit + 1, true).is_some()),
            Err(FsError::Corrupt(_)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// What a folder leads to, as far as that can be read: the numbers, in their
    /// order, each with the hash it has there.
    fn entered_in(&mut self, folder: u32) -> Result<Vec<(u32, u32)>, FsError> {
        let none = Change::default();
        let mut entered = Vec::new();
        let node = match self.known_node(&none, folder) {
            Ok(node) if node.is_folder() => node,
            Ok(_) | Err(FsError::Corrupt(_)) => return Ok(entered),
            Err(error) => return Err(error),
        };
        let (contents, _) = self.contents_until_wrong(&none, &node)?;
        for block in contents.each_block().take(most_blocks(self.store.layout.nodes) as usize) {
            match self.folder_block(&none, folder, block) {
                Ok(view) => memory::add(&mut entered, entries(view).map(|(_, (hash, number))| (number, hash)))?,
                Err(FsError::Corrupt(_)) => {}
                Err(error) => return Err(error),
            }
        }
        entered.sort_unstable();
        Ok(entered)
    }

    /// The blocks a folder keeps.
    pub(super) fn folder_blocks_kept(
        &mut self,
        survey: &Survey,
        change: &Change,
        folder: u32,
        contents: &Contents,
    ) -> Result<Vec<u32>, FsError> {
        let most = most_blocks(self.store.layout.nodes) as usize;
        let mut kept = Vec::new();
        for block in contents.each_block().take(most) {
            if survey.shared.contains(block) {
                match self.folder_block(change, folder, block) {
                    Ok(_) if !kept.contains(&block) => {}
                    Ok(_) | Err(FsError::Corrupt(_)) => continue,
                    Err(error) => return Err(error),
                }
            }
            memory::push(&mut kept, block)?;
        }
        Ok(kept)
    }

    /// Where the contents of something are that it keeps.
    pub(super) fn contents_kept(&mut self, survey: &Survey, change: &Change, node: &Node) -> Result<Contents, FsError> {
        let (mut contents, _) = self.contents_until_wrong(change, node)?;
        if node.is_folder() {
            let blocks = self.folder_blocks_kept(survey, change, node.number, &contents)?;
            contents = contents.with_only(&blocks)?;
        } else if let Some(kept) = survey.kept.get(&node.number) {
            contents.truncate(*kept);
        }
        Ok(contents)
    }

    // --- Folders and names --------------------------------------------------

    /// Finds out what is in no folder that can be reached from the root folder,
    /// or from the attic without another one between. A folder that is gone is
    /// made again where its number is free. Everything else goes to `/Recovered`
    /// itself.
    ///
    /// Something is in the attic only if the attic leads to it as well: a removal
    /// writes both at once. A node that says so alone was not removed by
    /// anybody, and what is in the attic is destroyed after the repair.
    pub(super) fn settle_parents(&mut self, survey: &mut Survey) -> Result<(), FsError> {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Way {
            Unknown,
            /// It is on the way that is being walked.
            Walked,
            /// It leads to the root folder, now or in the end.
            Right,
            /// It is in the attic itself. There is nothing in what is there.
            Attic,
        }
        let removed = self.entered_in(ATTIC)?;
        let mut ways = filled(Way::Unknown, survey.things.len())?;
        let mut again = BTreeSet::new();
        let mut moved = Vec::new();
        let mut walked: Vec<usize> = Vec::new();
        for start in 0..survey.things.len() {
            let mut at = start;
            while survey.things[at].number >= FIRST_FREE_NODE {
                match ways[at] {
                    Way::Right => break,
                    Way::Attic => {
                        memory::add(&mut moved, walked.last().copied())?;
                        break;
                    }
                    Way::Walked => {
                        // The way has come back to where it was. The one with the
                        // lowest number leaves the circle, and the others are in
                        // it or below it.
                        let begins = walked.iter().position(|other| *other == at).unwrap_or(0);
                        memory::add(&mut moved, walked[begins..].iter().min().copied())?;
                        break;
                    }
                    Way::Unknown => {}
                }
                let Thing { number, parent, .. } = survey.things[at];
                if parent == ATTIC && is_entered(&removed, number) {
                    ways[at] = Way::Attic;
                    continue;
                }
                ways[at] = Way::Walked;
                memory::push(&mut walked, at)?;
                match survey.position(parent) {
                    Some(folder) if parent != ATTIC && survey.things[folder].is_folder => at = folder,
                    None if (FIRST_FREE_NODE..self.store.layout.nodes).contains(&parent) => {
                        again.insert(parent);
                        break;
                    }
                    _ => {
                        memory::push(&mut moved, at)?;
                        break;
                    }
                }
            }
            if walked.is_empty() {
                continue;
            }
            walked.drain(..).for_each(|index| ways[index] = Way::Right);
        }
        for index in &moved {
            survey.note("something is in no folder");
            (survey.things[*index].is_moved, survey.things[*index].parent) = (true, 0);
        }
        survey.sort_entries()?;
        if moved.is_empty() && again.is_empty() {
            return Ok(());
        }
        survey.note("a folder that is gone");

        let recovered = self.settle_recovered(survey, &again)?;
        moved.into_iter().for_each(|index| survey.things[index].parent = recovered.number);
        let again = again.iter().map(|number| Thing {
            number: *number,
            parent: recovered.number,
            hash: 0,
            is_folder: true,
            is_wrong: false,
            is_nameless: true,
            is_moved: false,
            is_new: true,
        });
        memory::add(&mut survey.things, again.chain(recovered.is_new.then_some(recovered)))?;
        survey.things.sort_unstable_by_key(|thing| thing.number);
        survey.recovered = Some(recovered.number);
        survey.sort_entries()
    }

    /// Finds the folder for what has lost its own, or says which node it is to
    /// be. One of an earlier repair is used again.
    fn settle_recovered(&mut self, survey: &mut Survey, again: &BTreeSet<u32>) -> Result<Thing, FsError> {
        let entered = self.entered_in(ROOT)?;
        let mut number = 1;
        let name = loop {
            let name = if number == 1 { RECOVERED.into() } else { numbered(RECOVERED, number) };
            let same = self.with_name(survey, ROOT, &name, usize::MAX)?;
            // The one that keeps the name, if it is a folder.
            let first = same.iter().filter_map(|number| survey.thing(*number)).min_by_key(|thing| {
                rank(thing, ROOT, &name, &entered)
            });
            match first {
                Some(folder) if folder.is_folder => return Ok(*folder),
                Some(_) => number += 1,
                None => break name,
            }
        };
        // Not one that was in use, as long as there is another one: a folder may
        // lead to it, which says that something was lost. If the map is damaged
        // nothing else is known of that. The nodes at the end are used last.
        let is_free = |number: &u32| survey.position(*number).is_none() && !again.contains(number);
        let mut free = (FIRST_FREE_NODE..self.store.layout.nodes).rev().filter(is_free);
        let last = free.next().ok_or(FsError::TooManyFiles)?;
        let was_used = |number: &u32| survey.lost.contains_key(number) || survey.nonsense.binary_search(number).is_ok();
        let number = core::iter::once(last).chain(free).find(|number| !was_used(number)).unwrap_or(last);
        let hash = hash(&name);
        survey.names.insert(number, name);
        Ok(Thing {
            number,
            parent: ROOT,
            hash,
            is_folder: true,
            is_wrong: false,
            is_nameless: false,
            is_moved: false,
            is_new: true,
        })
    }

    // --- Room for the repair ------------------------------------------------

    /// What was removed and only waits in the attic for its blocks to be set free. That is
    /// done after a repair, so there is nothing to lose if it is done with it.
    pub(super) fn removed(&mut self, survey: &Survey) -> Result<BTreeSet<u32>, FsError> {
        let entered = self.entered_in(ATTIC)?;
        let is_removed = |thing: &&Thing| {
            thing.number >= FIRST_FREE_NODE && thing.parent == ATTIC && is_entered(&entered, thing.number)
        };
        let removed = survey.things.iter().filter(is_removed).map(|thing| thing.number);
        // It is kept twice for a moment.
        memory::check_room(entered.len() * 2 * MOST_NOTED_BYTES)?;
        Ok(removed.collect())
    }

    /// Of the files that have lost their end, or all that was in them, the one that costs
    /// least: the smallest one that makes enough room, or else the largest. It depends on
    /// nothing but what was found, for a repair that was cut off has to come to the same.
    pub(super) fn least_of_the_damaged(&mut self, survey: &Survey) -> Result<Option<u32>, FsError> {
        let mut best = None;
        for thing in survey.things.iter().filter(|thing| thing.is_wrong && !thing.is_folder) {
            let node = self.known_node(&Change::default(), thing.number)?;
            let contents = self.contents_kept(survey, &Change::default(), &node)?;
            let is_whole = contents.blocks() as u64 * BLOCK_BYTES as u64 >= node.size;
            let blocks = contents.blocks() + contents.extent_blocks.len() as u32;
            if is_whole || blocks == 0 && !survey.has_no_node {
                continue;
            }
            let is_enough = blocks >= survey.missing;
            let rank = (!is_enough, if is_enough { blocks } else { u32::MAX - blocks }, thing.number);
            best = Some(best.map_or(rank, |best: (bool, u32, u32)| best.min(rank)));
        }
        Ok(best.map(|(.., number)| number))
    }

    // --- Names --------------------------------------------------------------

    pub(super) fn name_of(&mut self, survey: &Survey, number: u32) -> Result<String, FsError> {
        match survey.names.get(&number) {
            Some(name) => Ok(name.clone()),
            None => Ok(self.known_node(&Change::default(), number)?.name),
        }
    }

    /// What has a name in a folder: so many of them at most.
    fn with_name(&mut self, survey: &Survey, folder: u32, name: &str, most: usize) -> Result<Vec<u32>, FsError> {
        let wanted = (folder, hash(name));
        let start = survey.entries.partition_point(|entry| (entry.0, entry.1) < wanted);
        let mut found = Vec::new();
        for (.., number) in survey.entries[start..].iter().take_while(|entry| (entry.0, entry.1) == wanted) {
            if found.len() == most {
                break;
            }
            if names_equal(&self.name_of(survey, *number)?, name) {
                memory::push(&mut found, *number)?;
            }
        }
        Ok(found)
    }

    /// Gives a name to what has none, and another one to what has the same as
    /// something else in its folder.
    pub(super) fn settle_names(&mut self, survey: &mut Survey) -> Result<(), FsError> {
        let mut given = BTreeSet::new();
        let mut at = 0;
        while let Some(&(folder, hash, _)) = survey.entries.get(at) {
            let same = survey.entries[at..].iter().take_while(|entry| (entry.0, entry.1) == (folder, hash)).count();
            // Two things in the attic may have the same name.
            if same > 1 && folder != ATTIC {
                self.tell_apart(survey, &mut given, folder, at..at + same)?;
            }
            at += same;
        }
        let nameless = survey.things.iter().filter(|thing| thing.is_nameless).count();
        memory::check_room(nameless * MOST_NAME_KEPT)?;
        for index in 0..survey.things.len() {
            let thing = survey.things[index];
            if thing.is_nameless {
                let name = format!("{} {}", if thing.is_folder { "folder" } else { "file" }, thing.number);
                let name = self.free_name(survey, &mut given, thing.parent, &name, &mut 1)?;
                survey.names.insert(thing.number, name);
            }
        }
        for thing in &mut survey.things {
            thing.is_nameless = false;
            if let Some(name) = survey.names.get(&thing.number) {
                thing.hash = hash(name);
            }
        }
        survey.sort_entries()
    }

    /// Looks at the things of a folder whose names have the same hash. Very many
    /// can have that and different names all the same.
    fn tell_apart(
        &mut self,
        survey: &mut Survey,
        given: &mut BTreeSet<(u32, String)>,
        folder: u32,
        range: core::ops::Range<usize>,
    ) -> Result<(), FsError> {
        // One text to compare each of them by, and two for one that gets another name.
        memory::check_room(range.len() * 3 * (MAX_NAME_BYTES + size_of::<(String, u32)>()))?;
        let mut names = Vec::new();
        for index in range {
            let number = survey.entries[index].2;
            memory::push(&mut names, (folded(&self.name_of(survey, number)?), number))?;
        }
        names.sort_unstable();
        let mut in_folder = None;
        for same in names.chunk_by(|a, b| a.0 == b.0).filter(|same| same.len() > 1) {
            survey.note("a name that is there twice");
            let in_folder = match &mut in_folder {
                Some(entered) => entered,
                none => none.insert(self.entered_in(folder)?),
            };
            let things = same.iter().filter_map(|(_, number)| survey.thing(*number));
            let first = things.min_by_key(|thing| rank(thing, folder, &same[0].0, in_folder)).map(|thing| thing.number);
            // The others in the order of their numbers, whatever their folder knows of
            // them, for that changes in the middle of a repair.
            let mut count = 2;
            for number in same.iter().map(|(_, number)| *number).filter(|number| Some(*number) != first) {
                let name = self.name_of(survey, number)?;
                let name = self.free_name(survey, given, folder, &name, &mut count)?;
                survey.names.insert(number, name);
            }
        }
        Ok(())
    }

    /// A name like this one that nothing in the folder has: the name itself if
    /// `count` is 1, or else with that number in it, or a higher one.
    fn free_name(
        &mut self,
        survey: &Survey,
        given: &mut BTreeSet<(u32, String)>,
        folder: u32,
        name: &str,
        count: &mut u32,
    ) -> Result<String, FsError> {
        loop {
            let wanted = if *count == 1 { name.into() } else { numbered(name, *count) };
            *count += 1;
            let key = (folder, folded(&wanted));
            if !given.contains(&key) && self.with_name(survey, folder, &wanted, 1)?.is_empty() {
                given.insert(key);
                return Ok(wanted);
            }
        }
    }
}
