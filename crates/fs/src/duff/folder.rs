//! Folders: which names are in them, by the hash of each.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use super::layout::{BLOCK_BYTES, Block};
use super::node::{MAX_NAME_BYTES, Node};
use super::store::{Change, Part};
use super::{Duff, describe};
use crate::block::BlockDevice;
use crate::bytes::{put_u32, u32_at};
use crate::memory;
use crate::name::names_equal;
use crate::{FsError, Listing, Metadata};

/// How many names one block of a folder has room for.
pub const PLACES: usize = 510;
const PLACES_AT: usize = 16;

/// The hash a name is found by. Names that differ only in case have the same
/// one, and it does not depend on which letters outside of ASCII are known to
/// be the same: all of those that follow one another count as one.
pub fn hash(name: &str) -> u32 {
    let mut hash = 0x811C_9DC5u32;
    let mut in_run = false;
    for folded in name.chars().flat_map(char::to_lowercase) {
        let byte = if folded.is_ascii() { folded as u8 } else { 0xFF };
        if !(in_run && byte == 0xFF) {
            hash = (hash ^ byte as u32).wrapping_mul(0x0100_0193);
        }
        in_run = byte == 0xFF;
    }
    hash
}

/// Where a folder has a name: the block, and the place in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    block: u32,
    index: usize,
}

/// Something in a folder, and where it is entered.
pub type Child = (Place, Node);

/// What stands at a place: a hash and a node.
pub fn entry(block: &Block, index: usize) -> (u32, u32) {
    (u32_at(block, PLACES_AT + index * 8), u32_at(block, PLACES_AT + index * 8 + 4))
}

pub fn put_entry(block: &mut Block, index: usize, (hash, node): (u32, u32)) {
    put_u32(block, PLACES_AT + index * 8, hash);
    put_u32(block, PLACES_AT + index * 8 + 4, node);
}

/// Everything that is entered in a block of a folder.
pub fn entries(block: &Block) -> impl Iterator<Item = (usize, (u32, u32))> + '_ {
    (0..PLACES).map(|index| (index, entry(block, index))).filter(|(_, (_, node))| *node != 0)
}

/// The most blocks a folder can have on a volume with so many nodes. It gets
/// another one when every place is taken, by a node each. So there is an end to
/// them, however large the disk is or says that it is.
pub fn most_blocks(nodes: u32) -> u32 {
    nodes / PLACES as u32 + 1
}

impl<D: BlockDevice> Duff<D> {
    /// The blocks of a folder, for whoever needs all of them.
    fn folder_blocks(&mut self, change: &Change, folder: &Node) -> Result<Vec<u32>, FsError> {
        match self.readable_blocks(change, folder)? {
            (blocks, None) => Ok(blocks),
            (_, Some(missing)) => Err(missing),
        }
    }

    /// Those that can be found, and why there may be more.
    fn readable_blocks(&mut self, change: &Change, folder: &Node) -> Result<(Vec<u32>, Option<FsError>), FsError> {
        let most = most_blocks(self.store.layout.nodes) as u64;
        if !folder.size.is_multiple_of(BLOCK_BYTES as u64) || folder.size / BLOCK_BYTES as u64 > most {
            return Err(FsError::Corrupt("size of a folder"));
        }
        let (contents, mut missing) = self.contents_until_unread(change, folder)?;
        let mut blocks = memory::list(contents.each_block())?;
        let mut sorted = memory::list(contents.each_block())?;
        sorted.sort_unstable();
        // Nobody writes a folder with a block that is in it twice, unless it is to look
        // as if there were more in it than there is.
        if sorted.windows(2).any(|pair| pair[0] == pair[1]) {
            missing.get_or_insert(FsError::Corrupt("a folder has a block twice"));
            let mut once = BTreeSet::new();
            blocks.retain(|block| once.insert(*block));
        }
        Ok((blocks, missing))
    }

    /// One of them. It has to belong to this folder.
    pub(super) fn folder_block<'a>(
        &'a mut self,
        change: &'a Change,
        folder: u32,
        block: u32,
    ) -> Result<&'a Block, FsError> {
        let block = self.store.view(change, block, Part::Folder)?;
        if u32_at(block, 8) != folder || u32_at(block, 12) as usize > PLACES {
            return Err(FsError::Corrupt("folder"));
        }
        Ok(block)
    }

    /// Reads a node that a folder leads to.
    fn child(&mut self, change: &Change, folder: u32, number: u32) -> Result<Node, FsError> {
        let node = self.node(change, number)?;
        if node.parent != folder {
            return Err(FsError::Corrupt("a folder leads to what is not in it"));
        }
        Ok(node)
    }

    // Where a part of a folder is damaged, or the disk cannot read it, the rest is found
    // and listed all the same, and whoever asked is told that it is not all. Nothing can be
    // changed on a volume that is damaged, and whoever wants to save it needs to get at it.

    /// Looks a name up. An error if there is no such name in what can be read, and there
    /// may be more.
    pub(super) fn find(&mut self, change: &Change, folder: &Node, name: &str) -> Result<Option<Child>, FsError> {
        let wanted = hash(name);
        let (mut blocks, mut missing) = self.readable_blocks(change, folder)?;
        // A disk takes seconds to say that it cannot read something. So what it could not
        // read the last time comes last: most names are found before.
        blocks.sort_by_key(|block| self.unread.contains(block));
        let mut found = None;
        'blocks: for block in blocks {
            let with_hash = match self.folder_block(change, folder.number, block) {
                Ok(view) => memory::list(entries(view).filter(|(_, (hash, _))| *hash == wanted))?,
                Err(why) if why.is_of_one_place() => {
                    if matches!(why, FsError::Disk(_)) {
                        self.unread.insert(block);
                    }
                    missing.get_or_insert(why);
                    continue;
                }
                Err(error) => return Err(error),
            };
            for (index, (_, number)) in with_hash {
                match self.child(change, folder.number, number) {
                    Ok(node) if names_equal(&node.name, name) => {
                        found = Some((Place { block, index }, node));
                        break 'blocks;
                    }
                    Ok(_) => {}
                    Err(why) if why.is_of_one_place() => drop(missing.get_or_insert(why)),
                    Err(error) => return Err(error),
                }
            }
        }
        match missing {
            Some(why) if found.is_none() => Err(why),
            Some(why) => {
                self.note(why);
                Ok(found)
            }
            None => Ok(found),
        }
    }

    /// Everything in a folder that can be read. There can be very much of it, so the nodes
    /// themselves, which are several times as large, are not kept.
    pub(super) fn children(&mut self, folder: &Node) -> Result<Listing, FsError> {
        let mut entries = Vec::new();
        let room = MAX_NAME_BYTES + 2 * size_of::<Metadata>();
        let missing = self.each_child(folder, room, |child| memory::push(&mut entries, describe(child)))?;
        Ok(Listing { entries, missing })
    }

    /// Hands `work` everything in a folder that can be read, one after the other, and says
    /// why there may be more. `room` is how much memory it takes for each at most: where
    /// there is not as much this is an error.
    pub(super) fn each_child(
        &mut self,
        folder: &Node,
        room: usize,
        mut work: impl FnMut(&Node) -> Result<(), FsError>,
    ) -> Result<Option<FsError>, FsError> {
        let none = Change::default();
        let mut seen = BTreeSet::new();
        let (blocks, mut missing) = self.readable_blocks(&none, folder)?;
        for block in blocks {
            let numbers = match self.folder_block(&none, folder.number, block) {
                Ok(view) => memory::list(entries(view).map(|(_, (_, node))| node))?,
                Err(why) if why.is_of_one_place() => {
                    missing.get_or_insert(why);
                    continue;
                }
                Err(error) => return Err(error),
            };
            memory::check_room(numbers.len() * room)?;
            for number in numbers {
                // As with the blocks.
                if !seen.insert(number) {
                    missing.get_or_insert(FsError::Corrupt("a folder leads to something twice"));
                    continue;
                }
                match self.child(&none, folder.number, number) {
                    Ok(child) => work(&child)?,
                    Err(why) if why.is_of_one_place() => drop(missing.get_or_insert(why)),
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(missing)
    }

    /// The first thing that is entered in a folder; `None` if it is empty.
    pub(super) fn first_in(&mut self, folder: u32) -> Result<Option<(Place, u32)>, FsError> {
        let none = Change::default();
        let node = self.node(&none, folder)?;
        for block in self.folder_blocks(&none, &node)? {
            let view = self.folder_block(&none, folder, block)?;
            if let Some((index, (_, node))) = entries(view).next() {
                return Ok(Some((Place { block, index }, node)));
            }
        }
        Ok(None)
    }

    /// Enters something into a folder.
    pub(super) fn enter(&mut self, change: &mut Change, folder: u32, node: &Node) -> Result<(), FsError> {
        let new = (hash(&node.name), node.number);
        let mut folder = self.node(change, folder)?;
        for block in self.folder_blocks(change, &folder)? {
            if (u32_at(self.folder_block(change, folder.number, block)?, 12) as usize) < PLACES {
                let image = self.store.image(change, block, Part::Folder)?;
                let free = (0..PLACES).find(|index| entry(image, *index).1 == 0);
                put_new(image, free.ok_or(FsError::Corrupt("folder"))?, new);
                return Ok(());
            }
        }
        // Every place is taken: another block.
        let mut contents = self.contents(change, &folder)?;
        let goal = contents.goal();
        let block = self.allocate(change, goal, 1)?[0].0;
        let image = self.store.new_image(change, block, Part::Folder)?;
        put_u32(image, 8, folder.number);
        put_new(image, 0, new);
        folder.size += BLOCK_BYTES as u64;
        let from = contents.push(block, 1)?;
        self.store_contents(change, &mut folder, &mut contents, from)
    }

    /// Takes something out of a folder.
    pub(super) fn leave(&mut self, change: &mut Change, place: Place) -> Result<(), FsError> {
        let image = self.store.image(change, place.block, Part::Folder)?;
        put_entry(image, place.index, (0, 0));
        let taken = u32_at(image, 12).checked_sub(1).ok_or(FsError::Corrupt("folder"))?;
        put_u32(image, 12, taken);
        Ok(())
    }

    /// Lets a place lead to another node, or to the same one with another name.
    pub(super) fn change_entry(&mut self, change: &mut Change, place: Place, node: &Node) -> Result<(), FsError> {
        let image = self.store.image(change, place.block, Part::Folder)?;
        put_entry(image, place.index, (hash(&node.name), node.number));
        Ok(())
    }
}

/// Enters something at a place that is free.
fn put_new(block: &mut Block, index: usize, new: (u32, u32)) {
    put_entry(block, index, new);
    let taken = u32_at(block, 12) + 1;
    put_u32(block, 12, taken);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table of `docs/DUFFFS.md`, section 5.2.
    #[test]
    fn hashes_are_those_of_the_document() {
        let cases = [
            ("a", 0xE40C_292C),
            ("A", 0xE40C_292C),
            ("System", 0x491E_0A9C),
            ("readme.txt", 0x966D_CB41),
            ("README.TXT", 0x966D_CB41),
            ("caf\u{e9}", 0x2108_A226),
            ("CAF\u{c9}", 0x2108_A226),
            ("k", 0xEE0C_38EA),
            ("\u{212a}", 0xEE0C_38EA),
            ("\u{e9}\u{e8}.txt", 0xBB4A_30E8),
            ("\u{416}.txt", 0xBB4A_30E8),
            ("a\u{e9}b\u{e9}", 0xE7B6_67AA),
            ("\u{130}stanbul", 0x1F42_1788),
        ];
        for (name, expected) in cases {
            assert_eq!(hash(name), expected, "{name:?}");
        }
    }

    #[test]
    fn names_that_are_the_same_have_the_same_hash() {
        // Every character there is, beside the letters it can be folded to.
        for ch in '\0'..=char::MAX {
            let name = format!("x{ch}.y");
            let lower: String = name.chars().flat_map(char::to_lowercase).collect();
            assert_eq!(hash(&name), hash(&lower), "{ch:?}");
            assert!(names_equal(&name, &lower), "{ch:?}");
        }
    }
}
