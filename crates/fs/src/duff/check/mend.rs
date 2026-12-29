//! Putting a volume in order: every block that is not as it has to be is written
//! anew, in an order that lets a repair be done again from any point.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use super::super::folder::{PLACES, entries, entry, put_entry};
use super::super::layout::{
    ATTIC, BLOCK_BYTES, Block, FIRST_FREE_NODE, IN_REPAIR, Layout, MAP_BITS, MAP_HEAD, ROOT, copy_of, empty_block,
};
use super::super::maps::{BLOCKS, NODES, fill};
use super::super::node::{ALL_RIGHTS, Found, Kind, Node};
use super::super::store::{Change, Part, make_map_block};
use super::super::Duff;
#[cfg(not(test))]
use super::super::journal;
use super::Progress;
use super::survey::{Survey, Thing};
use crate::block::BlockDevice;
use crate::bytes::{put_u32, u32_at};
use crate::memory::{self, filled};
use crate::{Access, FsError};

/// How many blocks a repair writes with one record: as many as the log has room
/// for.
#[cfg(not(test))]
fn most_images(layout: &Layout) -> usize {
    journal::most_images_in_log(layout)
}

/// The tests with power cuts need repairs of many records.
#[cfg(test)]
fn most_images(_: &Layout) -> usize {
    crate::duff::tests::repair::MOST_IMAGES.get()
}

/// The blocks that a repair writes with the next record.
struct Work {
    change: Change,
    /// Whether they are written. A check drops them.
    for_real: bool,
}

/// A block of a folder with nothing in it.
fn empty_folder_block(folder: u32) -> Result<Box<Block>, FsError> {
    let mut block = empty_block()?;
    block[4..8].copy_from_slice(b"DFLD");
    put_u32(&mut block[..], 8, folder);
    Ok(block)
}

impl<D: BlockDevice> Duff<D> {
    /// Writes everything that is not as it has to be, or finds out what that
    /// would be.
    ///
    /// The order matters where this takes more than one record, for then a
    /// repair can begin with what another one has left:
    ///
    /// 0. The nodes of what is given up to make room. Their blocks may be in use again for
    ///    something else after that.
    /// 1. The node of `/Recovered` is there before something says that it is in
    ///    it, or it would be taken for a folder that is gone.
    /// 2. The nodes of files. They give up the blocks that belong to others, and
    ///    what decides who has to is in the folders and the node map, which are
    ///    still as they were ([`Duff::divide`]). Those that give up what is an
    ///    extent block come first, and all at once if there is room: it may be one
    ///    no longer when the others are written.
    /// 3. Folders, each with its node and its blocks.
    /// 4. Nodes that are nothing, and the maps.
    pub(super) fn mend(
        &mut self,
        survey: &mut Survey,
        for_real: bool,
        progress: &mut Progress<'_>,
    ) -> Result<(), FsError> {
        let mut work = Work { change: Change::default(), for_real };
        let given_up = memory::list(survey.given_up.iter().copied())?;
        for number in given_up {
            self.make_room(survey, &mut work, 1)?;
            self.put_free(&mut work, number)?;
        }
        if let Some(recovered) = survey.recovered.and_then(|number| survey.thing(number)).filter(|thing| thing.is_new) {
            let recovered = *recovered;
            let node = self.node_of(survey, &work.change, &recovered)?;
            self.make_room(survey, &mut work, 1)?;
            self.store_node(&mut work.change, &node)?;
        }
        // A node and an extent block for each.
        self.make_room(survey, &mut work, survey.to_extents.len() * 2)?;
        let to_extents = core::mem::take(&mut survey.to_extents);
        to_extents.iter().try_for_each(|number| self.mend_file(survey, &mut work, *number))?;
        survey.to_extents = to_extents;
        let count = survey.things.len();
        for index in 0..count {
            progress.at(index as u64 / 2, count as u64);
            let thing = survey.things[index];
            if !thing.is_folder && !survey.to_extents.contains(&thing.number) {
                self.mend_file(survey, &mut work, thing.number)?;
            }
        }
        for index in 0..count {
            progress.at((count + index) as u64 / 2, count as u64);
            if survey.things[index].is_folder {
                self.mend_folder(survey, &mut work, survey.things[index])?;
            }
        }
        for index in 0..survey.nonsense.len() {
            let number = survey.nonsense[index];
            if survey.position(number).is_none() {
                self.make_room(survey, &mut work, 1)?;
                self.put_free(&mut work, number)?;
            }
        }
        self.mend_maps(survey, &mut work)?;
        survey.most_images = survey.most_images.max(work.change.images.len());
        if for_real && !work.change.images.is_empty() {
            self.commit_any(work.change, None)?;
        }
        Ok(())
    }

    /// Writes a node that is not in use.
    fn put_free(&mut self, work: &mut Work, number: u32) -> Result<(), FsError> {
        let free = Node::encode_free(number, self.journal.moment(), self.store.id);
        self.put_node(&mut work.change, number, &free)
    }

    /// Makes room for so many more blocks. What is there already becomes a
    /// change of its own if there is not enough.
    fn make_room(&mut self, survey: &mut Survey, work: &mut Work, blocks: usize) -> Result<(), FsError> {
        let there = work.change.images.len();
        if there == 0 || there + blocks <= most_images(&self.store.layout) {
            return Ok(());
        }
        survey.most_images = survey.most_images.max(there);
        let change = core::mem::take(&mut work.change);
        if !work.for_real {
            return Ok(());
        }
        if self.journal.flags & IN_REPAIR == 0 {
            self.journal.flags |= IN_REPAIR;
            self.empty_log()?;
        }
        self.commit_any(change, None)
    }

    /// The node of something as it has to be, but for its contents.
    fn node_of(&mut self, survey: &Survey, change: &Change, thing: &Thing) -> Result<Node, FsError> {
        let mut node = if thing.is_new {
            let access = self.access_of_new(survey, change, thing)?;
            let mut node = Node::new(thing.number, Kind::Folder, thing.parent, "", access, self.now());
            node.generation = self.journal.moment();
            node
        } else {
            self.known_node(change, thing.number)?
        };
        node.parent = thing.parent;
        node.access.mode &= ALL_RIGHTS;
        if thing.number < FIRST_FREE_NODE {
            (node.parent, node.name) = (thing.number, String::new());
        } else if let Some(name) = survey.names.get(&thing.number) {
            node.name.clone_from(name);
        }
        Ok(node)
    }

    /// Whose a folder is that is made again, and who may do what with it. That
    /// is gone with the node. What is made in a folder has the same as the
    /// folder, unless somebody has changed it: so the other way round it is that
    /// of something that is in it.
    fn access_of_new(&mut self, survey: &Survey, change: &Change, thing: &Thing) -> Result<Access, FsError> {
        let like = match thing.number {
            // Everybody has to be able to use it, and nobody owns it.
            ROOT => None,
            ATTIC => return Ok(Access { owner: 0, mode: 0 }),
            // There are things of everybody in it, and the folder that has kept them from
            // the others is gone.
            number if survey.recovered == Some(number) => {
                return Ok(Access { owner: 0, mode: Access::OWNER_READS | Access::OWNER_WRITES });
            }
            number => survey.entries_of(number).iter().map(|entry| entry.2).min(),
        };
        let like = like.and_then(|number| survey.thing(number)).filter(|like| !like.is_new);
        let access = match like {
            Some(like) => self.known_node(change, like.number)?.access,
            None => Access { owner: 0, mode: ALL_RIGHTS },
        };
        Ok(Access { mode: access.mode & ALL_RIGHTS, ..access })
    }

    /// Writes the node of a file if it has to be another one, and the end of the
    /// list of its extents.
    fn mend_file(&mut self, survey: &mut Survey, work: &mut Work, number: u32) -> Result<(), FsError> {
        let Some(thing) = survey.thing(number).copied() else { return Ok(()) };
        if !(thing.is_wrong || thing.is_moved || survey.names.contains_key(&number)) {
            return Ok(());
        }
        let mut node = self.node_of(survey, &work.change, &thing)?;
        let contents = self.contents_kept(survey, &work.change, &node)?;
        let bytes = contents.blocks() as u64 * BLOCK_BYTES as u64;
        if bytes < node.size {
            node.size = bytes;
            survey.shortened.insert(number);
        }
        // All of them but the last one were followed to the next.
        let extent_blocks = contents.extent_blocks.len();
        let changed = if thing.is_wrong { extent_blocks.saturating_sub(1) } else { extent_blocks };
        self.make_room(survey, work, extent_blocks - changed + 1)?;
        self.put_contents(&mut work.change, &mut node, &contents, changed..extent_blocks)
    }

    /// Sees to it that a folder has everything that is in it, and nothing else.
    /// What is right stays where it is.
    fn mend_folder(&mut self, survey: &mut Survey, work: &mut Work, thing: Thing) -> Result<(), FsError> {
        let layout = self.store.layout;
        let number = thing.number;
        let mut node = self.node_of(survey, &work.change, &thing)?;
        let (contents, _) = self.contents_until_wrong(&work.change, &node)?;
        let mut blocks = self.folder_blocks_kept(survey, &work.change, number, &contents)?;
        let mut is_changed = thing.is_wrong || thing.is_new || blocks.len() != contents.blocks() as usize;
        let mut kept = contents.with_only(&blocks)?;

        // What is in its blocks, and what is wrong with them.
        let wanted = survey.entries_of(number);
        let mut is_there = filled(false, wanted.len())?;
        let mut images: BTreeMap<u32, Box<Block>> = BTreeMap::new();
        let mut taken = Vec::new();
        let mut strays = Vec::new();
        let mut damage = None;
        for block in &blocks {
            let view = match self.folder_block(&work.change, number, *block) {
                Ok(view) => view,
                Err(FsError::Corrupt(what)) => {
                    damage.get_or_insert(what);
                    images.insert(*block, empty_folder_block(number)?);
                    memory::push(&mut taken, 0)?;
                    continue;
                }
                Err(error) => return Err(error),
            };
            let mut right = 0;
            let mut wrong = Vec::new();
            for (index, (hash, child)) in entries(view) {
                match wanted.binary_search(&(number, hash, child)) {
                    Ok(position) if !is_there[position] => {
                        is_there[position] = true;
                        right += 1;
                    }
                    _ => {
                        memory::push(&mut wrong, index)?;
                        memory::push(&mut strays, child)?;
                    }
                }
            }
            if !wrong.is_empty() || u32_at(view, 12) != right {
                damage.get_or_insert("a folder leads to what is not in it");
                let mut image = copy_of(view)?;
                wrong.into_iter().for_each(|index| put_entry(&mut image, index, (0, 0)));
                put_u32(&mut image[..], 12, right);
                images.insert(*block, image);
            }
            memory::push(&mut taken, right)?;
        }
        let missing = wanted.iter().zip(&is_there).filter(|(_, is_there)| !**is_there);
        let missing = memory::list(missing.map(|((_, hash, child), _)| (*hash, *child)))?;
        if !missing.is_empty() {
            damage.get_or_insert("something is not in its folder");
        }
        if let Some(damage) = damage {
            survey.note(damage);
        }
        for child in strays {
            if !(FIRST_FREE_NODE..layout.nodes).contains(&child)
                || survey.position(child).is_some()
                || survey.given_up.contains(&child)
            {
                continue;
            }
            // It leads to a node of which nothing else is known any more. One
            // that says that it is free was never written if the map says
            // otherwise as well: it takes two writes that a disk has lost to
            // look like that when something was removed. (In the attic there is nothing
            // that anybody could lose.)
            let is_lost = match self.find_node(&work.change, child)? {
                Found::Damaged | Found::Nonsense => true,
                Found::Free => number != ATTIC && self.is_marked(&work.change, child)?,
                Found::Node(..) => false,
            };
            if is_lost {
                survey.lost.insert(child, Some(number));
            }
        }

        // What is missing goes to where there is room.
        let (mut at, mut place) = (0, 0);
        for new in missing {
            while at < blocks.len() && taken[at] as usize == PLACES {
                (at, place) = (at + 1, 0);
            }
            if at == blocks.len() {
                let block = survey.allocate(&layout)?;
                images.insert(block, empty_folder_block(number)?);
                memory::push(&mut blocks, block)?;
                kept.push(block, 1)?;
                memory::push(&mut taken, 0)?;
                is_changed = true;
            }
            let image = match images.get_mut(&blocks[at]) {
                Some(image) => image,
                None => {
                    let copy = copy_of(self.folder_block(&work.change, number, blocks[at])?)?;
                    images.entry(blocks[at]).or_insert(copy)
                }
            };
            while entry(image, place).1 != 0 {
                place += 1;
            }
            put_entry(image, place, new);
            taken[at] += 1;
            put_u32(&mut image[..], 12, taken[at]);
        }
        if number == ATTIC && blocks.is_empty() {
            // It has one always, so that something can be removed from a volume
            // that is full.
            survey.note("size of a folder");
            let block = survey.allocate(&layout)?;
            images.insert(block, empty_folder_block(number)?);
            memory::push(&mut blocks, block)?;
            kept.push(block, 1)?;
            is_changed = true;
        }

        if is_changed || thing.is_moved || survey.names.contains_key(&number) {
            for _ in 0..kept.missing_extent_blocks() {
                memory::push(&mut kept.extent_blocks, survey.allocate(&layout)?)?;
            }
            node.size = blocks.len() as u64 * BLOCK_BYTES as u64;
            self.make_room(survey, work, kept.extent_blocks.len() + 1)?;
            self.put_contents(&mut work.change, &mut node, &kept, 0..kept.extent_blocks.len())?;
        }
        // Each of them is made again by itself, so they need not come together
        // with the node, nor with each other.
        for (block, image) in images {
            self.make_room(survey, work, 1)?;
            work.change.images.insert(block, image);
        }
        Ok(())
    }

    /// Makes the two maps say what is in use.
    fn mend_maps(&mut self, survey: &mut Survey, work: &mut Work) -> Result<(), FsError> {
        let layout = self.store.layout;
        for index in 0..layout.block_map_blocks {
            let mut map = empty_block()?;
            make_map_block(&mut map, BLOCKS, index, layout.blocks);
            if let Some(used) = survey.used.0.get(&index) {
                map[MAP_HEAD..].iter_mut().zip(&used[MAP_HEAD..]).for_each(|(map, used)| *map |= used);
            }
            self.mend_map(survey, work, BLOCKS, layout.block_map + index, map)?;
        }
        let mut in_use = 0;
        for index in 0..layout.node_map_blocks {
            let mut map = empty_block()?;
            make_map_block(&mut map, NODES, index, layout.nodes);
            if index == 0 {
                fill(&mut map, 0..1, true);
            }
            while let Some(thing) = survey.things.get(in_use).filter(|thing| thing.number / MAP_BITS == index) {
                let bit = thing.number % MAP_BITS;
                fill(&mut map, bit..bit + 1, true);
                in_use += 1;
            }
            self.mend_map(survey, work, NODES, layout.node_map + index, map)?;
        }
        Ok(())
    }

    fn mend_map(
        &mut self,
        survey: &mut Survey,
        work: &mut Work,
        which: usize,
        number: u32,
        map: Box<Block>,
    ) -> Result<(), FsError> {
        let is_right = self.store.view(&work.change, number, Part::Map(which)).map(|there| there[4..] == map[4..]);
        if survey.sound(is_right)? != Some(true) {
            survey.note(if which == BLOCKS { "block map" } else { "node map" });
            self.make_room(survey, work, 1)?;
            work.change.images.insert(number, map);
        }
        Ok(())
    }
}
