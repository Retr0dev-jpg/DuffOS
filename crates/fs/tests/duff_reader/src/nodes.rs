//! Nodes, extents and folder blocks as they are written down (sections 4 and 5
//! of the document).

use crate::BLOCK;
use crate::blocks::Blocks;
use crate::findings::{Notes, Place};
use crate::sum::{Id, i64_at, is_whole, u16_at, u32_at, u64_at};
use crate::superblock::Superblock;

/// How many bytes a node has.
pub const NODE: usize = 512;
/// How many extents a node has room for, and how many an extent block.
const IN_NODE: u32 = 14;
const IN_BLOCK: u32 = 509;
/// How many places a folder block has.
const PLACES: usize = 510;

/// The root folder and the attic.
pub const ROOT: u32 = 1;
pub const ATTIC: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
}

/// A run of blocks: the first one, and how many.
pub type Extent = (u32, u32);

/// A file or a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub number: u32,
    pub generation: u32,
    pub kind: Kind,
    /// The rights: 1 and 2 for the owner to read and to write, 4 and 8 for all
    /// others.
    pub mode: u16,
    pub owner: u32,
    /// The folder it is in.
    pub parent: u32,
    pub size: u64,
    /// When it was made, in seconds since the beginning of 1970.
    pub made: i64,
    /// When its contents were last changed.
    pub changed: i64,
    pub name: String,
    pub extents: Vec<Extent>,
    pub extent_blocks: Vec<u32>,
    /// The size and the extents fit together, and every block of the extents
    /// is where contents can be.
    pub contents_are_there: bool,
}

/// A place in a folder that is taken.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub hash: u32,
    pub node: u32,
    /// The folder block it stands in, and which of its places it is.
    pub block: u32,
    pub index: usize,
}

/// What is at the place of a node.
pub enum Found {
    /// The sum is wrong: nothing in it counts.
    Damaged,
    /// A node of kind 0.
    Free,
    /// One of a kind that there is not.
    Unknown(u8),
    Used(Kind),
}

/// Looks at the 512 bytes that are at the place of the node `number`.
pub fn look(id: &Id, number: u32, bytes: &[u8]) -> Found {
    if !is_whole(id, number, bytes) {
        return Found::Damaged;
    }
    match bytes[12] {
        0 => Found::Free,
        1 => Found::Used(Kind::File),
        2 => Found::Used(Kind::Folder),
        kind => Found::Unknown(kind),
    }
}

/// Looks at a free node that was in use once. Nobody reads more of it than its
/// kind and its sum, so this does no harm.
pub fn check_free(notes: &mut Notes, number: u32, bytes: &[u8]) {
    let own = u32_at(bytes, 4);
    if own != number {
        notes.remark("4", Place::Node(number), format!("is free, and says that it is node {own}"));
    }
}

/// Reads and checks a node that is in use, and its extent blocks.
pub fn read(
    volume: &Superblock,
    blocks: &mut Blocks,
    notes: &mut Notes,
    number: u32,
    kind: Kind,
    bytes: &[u8],
) -> Node {
    let place = Place::Node(number);
    let own = u32_at(bytes, 4);
    if own != number {
        notes.fault("8, 2", place, format!("says that it is node {own}"));
    }
    let mode = u16_at(bytes, 14);
    if mode & !0xF != 0 {
        notes.fault("8, 2", place, format!("has unknown bits in its mode ({mode:#x})"));
    }
    let name = &bytes[176..176 + usize::from(bytes[57])];
    notes.zeros(place, "what is unused in it", &bytes[58..64]);
    notes.zeros(place, "the byte behind its kind", &bytes[13..14]);
    notes.zeros(place, "what is behind its name", &bytes[176 + name.len()..]);
    if str::from_utf8(name).is_err() {
        notes.fault("8, 2", place, "has a name that is not UTF-8");
    }
    let name = String::from_utf8_lossy(name).into_owned();
    if number == ROOT || number == ATTIC {
        if !name.is_empty() {
            notes.fault("8, 2", place, format!("has the name {name:?}, but must have none"));
        }
        if kind != Kind::Folder {
            notes.fault("8, 2", place, "is a file, but must be a folder");
        }
    } else if let Some(wrong) = crate::name::wrong(&name) {
        notes.fault("8, 2", place, format!("has a name that {wrong}: {name:?}"));
    }

    let mut node = Node {
        number,
        generation: u32_at(bytes, 8),
        kind,
        mode,
        owner: u32_at(bytes, 16),
        parent: u32_at(bytes, 20),
        size: u64_at(bytes, 24),
        made: i64_at(bytes, 32),
        changed: i64_at(bytes, 40),
        name,
        extents: Vec::new(),
        extent_blocks: Vec::new(),
        contents_are_there: false,
    };
    let all_there = read_extents(volume, blocks, notes, &mut node, bytes);
    if kind == Kind::Folder && !node.size.is_multiple_of(BLOCK as u64) {
        notes.fault("8, 3", place, format!("is a folder of {} bytes, which are no whole blocks", node.size));
    }

    let mut all_in_data = true;
    for &(first, count) in &node.extents {
        if count == 0 {
            notes.fault("8, 3", place, format!("has an extent without a block, at block {first}"));
        } else if !volume.is_data(first, count) {
            notes.fault("8, 3", place, format!("has an extent of {count} blocks from block {first} on, which leads out of the data"));
            all_in_data = false;
        }
    }
    let have: u64 = node.extents.iter().map(|(_, count)| u64::from(*count)).sum();
    let need = node.size.div_ceil(BLOCK as u64);
    // Of a list that breaks off it was said already.
    if all_there && have != need {
        notes.fault("8, 3", place, format!("has {} bytes, which are {need} blocks, but its extents have {have}", node.size));
    }
    node.contents_are_there = all_there && all_in_data && have == need;
    node
}

/// Collects the extents of a node. The answer is false if the list breaks off.
fn read_extents(volume: &Superblock, blocks: &mut Blocks, notes: &mut Notes, node: &mut Node, bytes: &[u8]) -> bool {
    let place = Place::Node(node.number);
    let first_block = u32_at(bytes, 48);
    let count = u32_at(bytes, 52);
    let in_node = count.min(IN_NODE);
    if u32::from(bytes[56]) != in_node {
        notes.fault("8, 3", place, format!("has {count} extents, but says that {} of them are in the node", bytes[56]));
    }
    if count <= IN_NODE && first_block != 0 {
        notes.fault("8, 3", place, format!("has {count} extents, but an extent block, block {first_block}"));
    }
    node.extents.extend(extents(&bytes[64..], in_node));
    notes.zeros(place, "what is behind its extents", &bytes[64 + 8 * in_node as usize..176]);

    let mut left = count - in_node;
    let mut block = first_block;
    while left > 0 {
        let index = node.extent_blocks.len() as u32;
        if block == 0 {
            notes.fault("8, 3", place, format!("lacks its extent block {index}: {left} extents are missing"));
            return false;
        }
        if !volume.is_data(block, 1) {
            notes.fault("8, 3", place, format!("has its extent block {index} in block {block}, which is not in the data"));
            return false;
        }
        let here = Place::Block(block);
        let what = format!("extent block {index} of node {}", node.number);
        let bytes = match blocks.read(block) {
            Ok(bytes) => bytes,
            Err(error) => {
                notes.fault("8, 1", here, format!("the {what}, cannot be read ({error})"));
                return false;
            }
        };
        if !is_whole(&volume.id, block, &bytes) || bytes[4..8] != *b"DEXT" {
            notes.fault("8, 1", here, format!("should be the {what}, but its sum or its mark is wrong"));
            return false;
        }
        let owner = u32_at(&bytes, 8);
        let own_index = u32_at(&bytes, 12);
        if (owner, own_index) != (node.number, index) {
            notes.fault("8, 3", here, format!("should be the {what}, but is number {own_index} of node {owner}"));
            return false;
        }
        node.extent_blocks.push(block);
        let here_must = left.min(IN_BLOCK);
        let here_are = u32_at(&bytes, 20);
        if here_are != here_must {
            notes.fault("8, 3", here, format!("the {what}, has {here_are} extents, but should have {here_must}"));
            return false;
        }
        node.extents.extend(extents(&bytes[24..], here_must));
        notes.zeros(here, "what is behind the extents", &bytes[24 + 8 * here_must as usize..]);
        left -= here_must;
        block = u32_at(&bytes, 16);
        if left == 0 && block != 0 {
            notes.fault("8, 3", here, format!("the {what}, is the last, but names block {block} as the next"));
        }
    }
    true
}

fn extents(bytes: &[u8], count: u32) -> impl Iterator<Item = Extent> {
    bytes.as_chunks::<8>().0.iter().take(count as usize).map(|extent| (u32_at(extent, 0), u32_at(extent, 4)))
}

/// Reads the places of a folder, block by block.
pub fn read_folder(volume: &Superblock, blocks: &mut Blocks, notes: &mut Notes, folder: &Node) -> Vec<Entry> {
    let mut entries = Vec::new();
    let place = Place::Node(folder.number);
    let count: u64 = folder.extents.iter().map(|(_, count)| u64::from(*count)).sum();
    if count > u64::from(volume.folder_blocks()) {
        notes.fault("8, 5", place, format!("is a folder of {count} blocks, but {} are the most", volume.folder_blocks()));
        return entries;
    }
    let in_data = folder.extents.iter().filter(|(first, count)| volume.is_data(*first, *count));
    for block in in_data.flat_map(|&(first, count)| first..first + count) {
        let here = Place::Block(block);
        let what = format!("folder block of node {}", folder.number);
        let bytes = match blocks.read(block) {
            Ok(bytes) => bytes,
            Err(error) => {
                notes.fault("8, 1", here, format!("a {what}, cannot be read ({error})"));
                continue;
            }
        };
        if !is_whole(&volume.id, block, &bytes) || bytes[4..8] != *b"DFLD" {
            notes.fault("8, 1", here, format!("should be a {what}, but its sum or its mark is wrong"));
            continue;
        }
        let owner = u32_at(&bytes, 8);
        if owner != folder.number {
            notes.fault("8, 5", here, format!("should be a {what}, but is one of node {owner}"));
            continue;
        }
        let before = entries.len();
        for (index, bytes) in bytes[16..].as_chunks::<8>().0.iter().take(PLACES).enumerate() {
            let (hash, node) = (u32_at(bytes, 0), u32_at(bytes, 4));
            if node != 0 {
                entries.push(Entry { hash, node, block, index });
            } else if hash != 0 {
                notes.remark("2", here, format!("has a hash in its free place {index}"));
            }
        }
        let taken = entries.len() - before;
        let says = u32_at(&bytes, 12);
        if u64::from(says) != taken as u64 {
            notes.fault("8, 6", here, format!("a {what}, says that {says} of its places are taken, but {taken} are"));
        }
    }
    entries
}
