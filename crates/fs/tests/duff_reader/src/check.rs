//! What must be true of a whole volume (section 8 of the document).

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use crate::blocks::{Blocks, Images};
use crate::findings::{FREE_NODES, Notes, Place};
use crate::journal::Journal;
use crate::nodes::{self, ATTIC, Entry, Found, Kind, NODE, Node, ROOT};
use crate::source::Source;
use crate::sum::{is_whole, u32_at};
use crate::superblock::{BITS, Superblock};
use crate::{BLOCK, Volume, name};

/// Reads all that is behind the log and checks it.
pub fn volume(
    source: &mut dyn Source,
    superblock: Superblock,
    journal: Journal,
    images: &Images,
    notes: Notes,
) -> Volume {
    let mut check = Check {
        volume: &superblock,
        blocks: Blocks::new(source, images),
        notes,
        nodes: BTreeMap::new(),
        not_in_map: BTreeMap::new(),
        entries: BTreeMap::new(),
    };
    check.read_nodes();
    check.read_folders();
    check.check_places();
    check.check_ways();
    check.check_names();
    check.check_contents_and_log(images);
    let free_blocks = check.check_blocks();

    let Check { nodes, entries, notes: Notes { faults, remarks }, .. } = check;
    let children = entries
        .into_iter()
        .map(|(folder, entries)| (folder, entries.iter().map(|entry| entry.node).collect()))
        .collect();
    Volume { superblock, journal, nodes, free_blocks, faults, remarks, children }
}

/// Which of the two maps.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Map {
    Blocks,
    Nodes,
}

struct Check<'a> {
    volume: &'a Superblock,
    blocks: Blocks<'a>,
    notes: Notes,
    nodes: BTreeMap<u32, Node>,
    /// Nodes that say that they are in use, but the map has them as free.
    not_in_map: BTreeMap<u32, (Kind, Vec<u8>)>,
    /// What stands in each folder.
    entries: BTreeMap<u32, Vec<Entry>>,
}

/// Some blocks that belong to a node.
struct Run {
    first: u32,
    count: u32,
    node: u32,
}

impl Check<'_> {
    /// The bits of one block of a map, or nothing if it is damaged.
    fn map_block(&mut self, map: Map, index: u32) -> Option<Vec<u8>> {
        let (first, kind, what) = match map {
            Map::Blocks => (self.volume.block_map, 0, "block map"),
            Map::Nodes => (self.volume.node_map, 1, "node map"),
        };
        let block = first + index;
        let here = Place::Block(block);
        let mut bytes = match self.blocks.read(block) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.notes.fault("8, 1", here, format!("block {index} of the {what}, cannot be read ({error})"));
                return None;
            }
        };
        if !is_whole(&self.volume.id, block, &bytes) || bytes[4..8] != *b"DMAP" {
            self.notes.fault("8, 1", here, format!("should be block {index} of the {what}, but its sum or its mark is wrong"));
            return None;
        }
        let own = (u32_at(&bytes, 8), u32_at(&bytes, 12));
        if own != (index, kind) {
            self.notes.fault("8, 1", here, format!("should be block {index} of the {what}, but is block {} of map {}", own.0, own.1));
            return None;
        }
        Some(bytes.split_off(16))
    }

    /// Reads the node map and all nodes, the free ones too.
    fn read_nodes(&mut self) {
        const AT_ONCE: u32 = 256;
        let map: Vec<Option<Vec<u8>>> =
            (0..self.volume.node_map_blocks).map(|index| self.map_block(Map::Nodes, index)).collect();
        // Whether the map has a node in use, if that is known.
        let in_use = |number: u32| Some(bit(map[(number / BITS) as usize].as_ref()?, number % BITS));

        let table = self.volume.node_table..self.volume.data;
        for first in table.clone().step_by(AT_ONCE as usize) {
            let mut used = Vec::new();
            let (id, nodes, notes) = (&self.volume.id, self.volume.nodes, &mut self.notes);
            let not_in_map = &mut self.not_in_map;
            self.blocks.show(first, AT_ONCE.min(table.end - first), |block, bytes| {
                let bytes = match bytes {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        return notes.fault("8, 1", Place::Block(block), format!("of the node table, cannot be read ({error})"));
                    }
                };
                // There can be as many as 32 bits can number.
                let number = (block - table.start) * 8;
                let numbers = number..nodes.min(number.saturating_add(8));
                for (number, bytes) in numbers.zip(bytes.as_chunks::<NODE>().0) {
                    let place = Place::Node(number);
                    let in_use = in_use(number);
                    // Most of a large volume was never written. The sum of
                    // zeros is not looked at, because it means nothing here.
                    if in_use == Some(false) && bytes[..16] == [0; 16] {
                        continue;
                    }
                    let found = nodes::look(id, number, bytes);
                    if number == 0 {
                        if let Found::Used(_) | Found::Unknown(_) = found {
                            notes.remark("4", place, "is in use, but its number stands for none");
                        }
                        continue;
                    }
                    match (found, in_use) {
                        (Found::Damaged, Some(true)) => notes.fault("8, 1", place, "is damaged: its sum is wrong"),
                        // Never written, or nothing that could be told.
                        (Found::Damaged, _) => {}
                        (Found::Free, Some(true)) => notes.fault("8, 5", place, "is free, but the node map has it in use"),
                        (Found::Free, _) => nodes::check_free(notes, number, bytes),
                        (Found::Unknown(kind), Some(true)) => {
                            notes.fault("8, 2", place, format!("is of the unknown kind {kind}"));
                        }
                        (Found::Unknown(kind), _) => {
                            notes.fault(FREE_NODES, place, format!("is free, but whole and of the unknown kind {kind}"));
                        }
                        // The two that are always there need no map.
                        (Found::Used(kind), Some(false)) if number != ROOT && number != ATTIC => {
                            not_in_map.insert(number, (kind, bytes.to_vec()));
                        }
                        (Found::Used(kind), in_use) => {
                            if in_use == Some(false) {
                                notes.fault("8, 5", place, "is in use, but the node map has it as free");
                            }
                            used.push((number, kind, bytes.to_vec()));
                        }
                    }
                }
            });
            for (number, kind, bytes) in used {
                self.read_node(number, kind, &bytes);
            }
        }

        if in_use(0) == Some(false) {
            self.notes.fault("8, 5", Place::Node(0), "is free in the node map, where it is always in use");
        }
        for (number, what) in [(ROOT, "root folder"), (ATTIC, "attic")] {
            if !self.nodes.contains_key(&number) {
                self.notes.fault("8, 2", Place::Node(number), format!("the {what}, is not there"));
            }
        }
        if let Some(Some(bits)) = map.last() {
            let behind = self.volume.nodes - (self.volume.node_map_blocks - 1) * BITS..BITS;
            if behind.clone().any(|index| !bit(bits, index)) {
                let last = Place::Block(self.volume.node_map + self.volume.node_map_blocks - 1);
                self.notes.fault("8, 5", last, "the node map, has nodes behind the last one as free");
            }
        }
    }

    fn read_node(&mut self, number: u32, kind: Kind, bytes: &[u8]) {
        let node = nodes::read(self.volume, &mut self.blocks, &mut self.notes, number, kind, bytes);
        self.nodes.insert(number, node);
    }

    /// Reads all folders, and the nodes that only a folder knows of.
    fn read_folders(&mut self) {
        let folders = self.nodes.values().filter(|node| node.kind == Kind::Folder);
        let mut ahead: VecDeque<u32> = folders.map(|node| node.number).collect();
        while let Some(number) = ahead.pop_front() {
            let folder = &self.nodes[&number];
            let entries = nodes::read_folder(self.volume, &mut self.blocks, &mut self.notes, folder);
            for entry in &entries {
                if let Some((kind, bytes)) = self.not_in_map.remove(&entry.node) {
                    self.notes.fault("8, 5", Place::Node(entry.node), "is in use, but the node map has it as free");
                    self.read_node(entry.node, kind, &bytes);
                    ahead.extend((kind == Kind::Folder).then_some(entry.node));
                }
            }
            self.entries.insert(number, entries);
        }
        for (number, (kind, _)) in std::mem::take(&mut self.not_in_map) {
            let what = format!("is free, and no folder leads to it, but it is whole and a {kind:?}").to_lowercase();
            self.notes.fault(FREE_NODES, Place::Node(number), what);
        }
        if let Some(attic) = self.nodes.get(&ATTIC) {
            if attic.extents.is_empty() {
                self.notes.fault("8, 5", Place::Node(ATTIC), "the attic, has no folder block");
            }
            if (attic.owner, attic.mode) != (0, 0) {
                self.notes.remark("9", Place::Node(ATTIC), "the attic, belongs to somebody, or somebody has rights to it");
            }
        }
    }

    /// Everything stands in one place, in its folder, under its hash.
    fn check_places(&mut self) {
        let mut places: HashMap<u32, Vec<(u32, Entry)>> = HashMap::new();
        for (folder, entries) in &self.entries {
            for entry in entries {
                let Entry { node, block, index, .. } = *entry;
                if self.nodes.contains_key(&node) && node != ROOT && node != ATTIC {
                    places.entry(node).or_default().push((*folder, *entry));
                } else {
                    let why = match node {
                        ROOT => "which is the root folder",
                        ATTIC => "which is the attic",
                        _ if node >= self.volume.nodes => "which is more than there are",
                        _ => "which is free or damaged",
                    };
                    let what = format!("a folder block of node {folder}, leads in place {index} to node {node}, {why}");
                    self.notes.fault("8, 5", Place::Block(block), what);
                }
            }
        }
        for (number, node) in &self.nodes {
            if *number == ROOT || *number == ATTIC {
                continue;
            }
            let here = Place::Node(*number);
            let name = &node.name;
            let places = places.get(number).map_or(&[][..], Vec::as_slice);
            match places.len() {
                0 => self.notes.fault("8, 5", here, format!("{name:?}, stands in no folder")),
                1 => {}
                count => self.notes.fault("8, 5", here, format!("{name:?}, stands in {count} places of folders")),
            }
            for (folder, Entry { hash, block, .. }) in places {
                if *folder != node.parent {
                    let what = format!("{name:?}, stands in node {folder}, but names node {} as its folder", node.parent);
                    self.notes.fault("8, 5", here, what);
                }
                let must = name::hash(name);
                if *hash != must {
                    let what = format!("{name:?}, stands in block {block} with the hash {hash:#010x}, but has {must:#010x}");
                    self.notes.fault("8, 5", here, what);
                }
            }
        }
    }

    /// From everything the parents lead to the root folder, but for what is in
    /// the attic itself.
    fn check_ways(&mut self) {
        for (number, name) in [(ROOT, "root folder"), (ATTIC, "attic")] {
            if let Some(node) = self.nodes.get(&number)
                && node.parent != number
            {
                let what = format!("the {name}, names node {} as its parent, but must name itself", node.parent);
                self.notes.fault("8, 2", Place::Node(number), what);
            }
        }
        // Whatever has been looked at once is not gone through again, so this
        // ends however the parents lead.
        let mut seen = BTreeSet::from([ROOT, ATTIC]);
        for number in self.nodes.keys() {
            let mut way = Vec::new();
            let mut at = *number;
            while seen.insert(at) {
                way.push(at);
                let parent = self.nodes[&at].parent;
                match self.nodes.get(&parent) {
                    // The two are always known by name; if one is damaged,
                    // that was said.
                    None if parent == ROOT || parent == ATTIC => break,
                    None => {
                        let what = format!("names node {parent} as its folder, which is free or damaged");
                        self.notes.fault("8, 7", Place::Node(at), what);
                        break;
                    }
                    Some(folder) if folder.kind == Kind::File => {
                        self.notes.fault("8, 7", Place::Node(at), format!("names node {parent} as its folder, which is a file"));
                        break;
                    }
                    Some(folder) if folder.parent == ATTIC && parent != ATTIC => {
                        self.notes.fault("8, 7", Place::Node(at), format!("is in node {parent}, which is in the attic"));
                        break;
                    }
                    Some(_) => at = parent,
                }
            }
            if let Some(begin) = way.iter().position(|node| *node == at)
                && self.nodes[way.last().unwrap()].parent == at
            {
                // Said of the lowest number, wherever the way came from.
                let circle = &mut way[begin..];
                let lowest = (0..circle.len()).min_by_key(|index| circle[*index]).unwrap();
                circle.rotate_left(lowest);
                self.notes.fault("8, 7", Place::Node(circle[0]), format!("is in a circle of folders: {circle:?}"));
            }
        }
    }

    /// No two things in a folder have the same name, but for the attic.
    fn check_names(&mut self) {
        for (folder, entries) in &self.entries {
            if *folder == ATTIC {
                continue;
            }
            let mut names: HashMap<String, u32> = HashMap::new();
            for entry in entries {
                let Some(node) = self.nodes.get(&entry.node) else { continue };
                if let Some(other) = names.insert(name::lower(&node.name), node.number)
                    && other != node.number
                {
                    let what = format!("has two things called {:?}: the nodes {other} and {}", node.name, node.number);
                    self.notes.fault("8, 8", Place::Node(*folder), what);
                }
            }
        }
    }

    /// A free block waits for the next epoch before it gets contents: an image
    /// for it would come over them when the log is emptied.
    fn check_contents_and_log(&mut self, images: &Images) {
        for node in self.nodes.values().filter(|node| node.kind == Kind::File) {
            let runs = node.extents.iter().filter(|(first, count)| self.volume.is_data(*first, *count));
            for home in runs.flat_map(|&(first, count)| images.range(first..first + count)).map(|(home, _)| *home) {
                let what = format!("has contents of node {}, but the log has an image for it", node.number);
                self.notes.fault("7.5, 4", Place::Block(home), what);
            }
        }
    }

    /// No block is used twice, and the block map says so. The answer is how
    /// many are free.
    fn check_blocks(&mut self) -> u32 {
        let mut runs = Vec::new();
        for node in self.nodes.values() {
            let extents = node.extents.iter().filter(|(first, count)| *count > 0 && self.volume.is_data(*first, *count));
            runs.extend(extents.map(|&(first, count)| Run { first, count, node: node.number }));
            runs.extend(node.extent_blocks.iter().map(|&first| Run { first, count: 1, node: node.number }));
        }
        runs.sort_by_key(|run| run.first);

        // The blocks in use, as runs that do not touch: first, and the one
        // behind the last.
        let mut used = vec![(0, self.volume.data)];
        // The run that goes furthest of those before.
        let mut furthest: Option<&Run> = None;
        for run in &runs {
            let end = run.first + run.count;
            if let Some(before) = furthest
                && before.first + before.count > run.first
            {
                let twice = end.min(before.first + before.count) - run.first;
                let what = if before.node == run.node {
                    format!("used twice by node {}", run.node)
                } else {
                    format!("used by the nodes {} and {}", before.node, run.node)
                };
                self.notes.fault("8, 4", Place::blocks(run.first, twice), what);
            }
            if furthest.is_none_or(|before| before.first + before.count < end) {
                furthest = Some(run);
            }
            match used.last_mut() {
                Some((_, behind)) if *behind >= run.first => *behind = end.max(*behind),
                _ => used.push((run.first, end)),
            }
        }
        used.push((self.volume.blocks - 1, self.volume.blocks));

        self.compare_block_map(&used);
        self.volume.blocks - used.iter().map(|(first, behind)| behind - first).sum::<u32>()
    }

    /// Holds the block map against the runs that are in use.
    fn compare_block_map(&mut self, used: &[(u32, u32)]) {
        let mut wrong = Wrong::default();
        let mut next = 0;
        for index in 0..self.volume.block_map_blocks {
            let first = u64::from(index) * u64::from(BITS);
            let behind = first + u64::from(BITS);
            let mut must = vec![0; BLOCK - 16];
            while let Some((run, run_behind)) = used.get(next) {
                let from = u64::from(*run).max(first);
                let to = u64::from(*run_behind).min(behind);
                if from < to {
                    set(&mut must, (from - first) as usize, (to - first) as usize);
                }
                // One that goes on in the next block of the map is needed there
                // again.
                if u64::from(*run_behind) > behind {
                    break;
                }
                next += 1;
            }
            let last = u64::from(self.volume.blocks);
            if last < behind {
                set(&mut must, (last - first) as usize, BITS as usize);
            }
            let Some(bits) = self.map_block(Map::Blocks, index) else {
                wrong.end(&mut self.notes);
                continue;
            };
            if bits == must {
                wrong.end(&mut self.notes);
                continue;
            }
            for offset in 0..BITS {
                let (is, must) = (bit(&bits, offset), bit(&must, offset));
                let block = first + u64::from(offset);
                if block >= last {
                    if !is {
                        let map = Place::Block(self.volume.block_map + index);
                        self.notes.fault("8, 4", map, "the block map, has blocks behind the last one as free");
                        break;
                    }
                } else if is != must {
                    wrong.block(&mut self.notes, block as u32, must);
                } else {
                    wrong.end(&mut self.notes);
                }
            }
        }
        wrong.end(&mut self.notes);
    }
}

/// Blocks with a wrong bit, collected as long as they follow each other and are
/// wrong in the same way.
#[derive(Default)]
struct Wrong(
    /// The first one, how many there are, and whether they are in use.
    Option<(u32, u32, bool)>,
);

impl Wrong {
    fn block(&mut self, notes: &mut Notes, block: u32, in_use: bool) {
        if let Some((first, count, same)) = &mut self.0
            && *same == in_use
            && *first + *count == block
        {
            *count += 1;
            return;
        }
        self.end(notes);
        self.0 = Some((block, 1, in_use));
    }

    fn end(&mut self, notes: &mut Notes) {
        if let Some((first, count, in_use)) = self.0.take() {
            let what = if in_use {
                "in use, but free in the block map"
            } else {
                "used by nothing, but in use in the block map"
            };
            notes.fault("8, 4", Place::blocks(first, count), what);
        }
    }
}

fn bit(bits: &[u8], index: u32) -> bool {
    bits[(index / 8) as usize] & (1 << (index % 8)) != 0
}

/// Sets the bits from `from` on, up to the one before `to`.
fn set(bits: &mut [u8], from: usize, to: usize) {
    for index in from..to.min(from.next_multiple_of(8)) {
        bits[index / 8] |= 1 << (index % 8);
    }
    let (first, last) = (from.div_ceil(8), to / 8);
    if first <= last {
        bits[first..last].fill(0xFF);
        for index in last * 8..to {
            bits[index / 8] |= 1 << (index % 8);
        }
    }
}
