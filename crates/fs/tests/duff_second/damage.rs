//! Volumes with something wrong. The second reader has to find each thing that
//! can be wrong, at the place where it is; the driver has to find something as
//! well, and after its repair the second reader has to be content.

use duffos_duff_reader::{self as reader, BLOCK, Kind, Place, Volume};
use duffos_fs::block::{MemoryDisk, Whole};
use duffos_fs::duff::Duff;
use duffos_fs::{FileSystem, FsError};

use crate::by_hand::{self, ATTIC, ByHand, ROOT, Shape, put32, put64, seal};
use crate::cut::Rng;
use crate::{assert_tidy, clock, image_of, mount, read_by_both, read_whole};

/// A volume that something is going to be done to.
#[derive(Clone)]
struct Patient {
    image: Vec<u8>,
    /// What was on it before.
    before: Volume,
}

impl Patient {
    /// The same volume every time: folders in folders, files with no, some and
    /// very many extents.
    fn new() -> Self {
        let mut dice = Rng::new(77);
        let mut volume = ByHand::new(Shape::usual(2600), "Patient", &mut dice, 0);
        let docs = volume.add(ROOT, "docs", None, 1, &mut dice);
        let inner = volume.add(docs, "inner", None, 1, &mut dice);
        volume.add(ROOT, "empty", None, 1, &mut dice);
        for (folder, name, blocks) in [
            (ROOT, "many", 600),
            (ROOT, "nothing", 0),
            (docs, "a.txt", 3),
            (docs, "b.txt", 14),
            (inner, "c.txt", 15),
            (inner, "\u{212A}", 1),
        ] {
            let contents = dice.bytes((blocks * BLOCK).saturating_sub(100));
            volume.add(folder, name, Some(contents), 1, &mut dice);
        }
        volume.settle();
        Self::of(volume.image)
    }

    fn of(image: Vec<u8>) -> Self {
        let before = reader::read(&mut &image[..]).unwrap();
        Self { image, before }
    }

    fn node(&self, path: &str) -> &reader::Node {
        self.before.find(path).unwrap()
    }

    fn number(&self, path: &str) -> u32 {
        self.node(path).number
    }

    /// The first block of a file or a folder.
    fn first_block(&self, path: &str) -> u32 {
        self.node(path).extents[0].0
    }

    /// Changes a block and gives it the sum that fits.
    fn change(&mut self, block: u32, change: impl FnOnce(&mut [u8])) -> Place {
        let bytes = &mut self.image[block as usize * BLOCK..][..BLOCK];
        change(bytes);
        seal(&self.before.superblock.id, block, bytes);
        Place::Block(block)
    }

    /// The same for a node.
    fn change_node(&mut self, number: u32, change: impl FnOnce(&mut [u8])) -> Place {
        let at = self.before.superblock.node_table as usize * BLOCK + number as usize * 512;
        let bytes = &mut self.image[at..at + 512];
        change(bytes);
        seal(&self.before.superblock.id, number, bytes);
        Place::Node(number)
    }

    /// Turns over one bit of a block, and leaves the sum as it is.
    fn spoil(&mut self, block: u32, at: usize) -> Place {
        self.image[block as usize * BLOCK + at] ^= 0x10;
        Place::Block(block)
    }

    /// Turns over the bit of an item in one of the maps.
    fn turn(&mut self, map: u32, item: u32) {
        let bit = item % reader::BITS;
        self.change(map + item / reader::BITS, |bytes| bytes[16 + (bit / 8) as usize] ^= 1 << (bit % 8));
    }

    /// Changes the place of a folder that leads to a node.
    fn change_entry(&mut self, folder: &str, node: u32, change: impl FnOnce(&mut [u8])) -> Place {
        self.change(self.first_block(folder), |bytes| {
            let entry = (16..BLOCK).step_by(8).find(|at| bytes[at + 4..at + 8] == node.to_le_bytes()).unwrap();
            change(&mut bytes[entry..entry + 8]);
        })
    }

    /// Fills a free place of a folder.
    fn enter(&mut self, folder: &str, name: &str, node: u32) -> Place {
        self.change(self.first_block(folder), |bytes| {
            let entry = (16..BLOCK).step_by(8).find(|at| bytes[at + 4..at + 8] == [0; 4]).unwrap();
            put32(bytes, entry, reader::name::hash(name));
            put32(bytes, entry + 4, node);
            let taken = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
            put32(bytes, 12, taken + 1);
        })
    }
}

/// Something that is wrong: in words, the point of section 8 of the document it
/// is against, and what has to be done for it. The answer is the place at which
/// it has to be found.
type Case = (&'static str, &'static str, fn(&mut Patient) -> Place);

const CASES: &[Case] = &[
    // Superblocks and journal headers.
    ("the superblock is damaged", "8, 1", |it| it.spoil(0, 30)),
    ("its copy is damaged", "8, 1", |it| it.spoil(it.before.superblock.blocks - 1, 30)),
    ("its copy has another name", "8, 1", |it| it.change(it.before.superblock.blocks - 1, |bytes| bytes[89] = b'p')),
    ("both headers are damaged", "8, 1", |it| {
        it.spoil(1, 9);
        it.spoil(2, 9);
        Place::Journal
    }),
    ("the volume needs a check", "8, 1", |it| {
        let block = 1 + (it.before.journal.epoch % 2) as u32;
        it.change(block, |bytes| bytes[16] = 1);
        Place::Journal
    }),
    ("a repair was not finished", "8, 1", |it| {
        let block = 1 + (it.before.journal.epoch % 2) as u32;
        it.change(block, |bytes| bytes[16] = 2);
        Place::Journal
    }),
    // The maps.
    ("the block map is damaged", "8, 1", |it| it.spoil(it.before.superblock.block_map, 2000)),
    ("a block of the block map says that it is another one", "8, 1", |it| {
        it.change(it.before.superblock.block_map, |bytes| bytes[8] = 1)
    }),
    ("the block map says that it is the node map", "8, 1", |it| {
        it.change(it.before.superblock.block_map, |bytes| bytes[12] = 1)
    }),
    ("a block that is in use is free in the map", "8, 4", |it| {
        let block = it.first_block("/docs/a.txt");
        it.turn(it.before.superblock.block_map, block);
        Place::Block(block)
    }),
    ("a block of the log is free in the map", "8, 4", |it| {
        it.turn(it.before.superblock.block_map, 77);
        Place::Block(77)
    }),
    ("the second superblock is free in the map", "8, 4", |it| {
        let block = it.before.superblock.blocks - 1;
        it.turn(it.before.superblock.block_map, block);
        Place::Block(block)
    }),
    ("a free block is in use in the map", "8, 4", |it| {
        let map = it.before.superblock.block_map as usize * BLOCK + 16;
        let is_free = |block: &u32| it.image[map + *block as usize / 8] & (1 << (block % 8)) == 0;
        let block = (0..it.before.superblock.blocks).find(is_free).unwrap();
        it.turn(it.before.superblock.block_map, block);
        Place::Block(block)
    }),
    ("a block behind the last one is free in the map", "8, 4", |it| {
        it.turn(it.before.superblock.block_map, it.before.superblock.blocks);
        Place::Block(it.before.superblock.block_map)
    }),
    ("the node map is damaged", "8, 1", |it| it.spoil(it.before.superblock.node_map, 17)),
    ("a file is free in the node map", "8, 5", |it| {
        it.turn(it.before.superblock.node_map, it.number("/many"));
        Place::Node(it.number("/many"))
    }),
    ("a node that was never used is in use in the node map", "8, 1", |it| {
        let node = (3..).find(|node| !it.before.nodes.contains_key(node)).unwrap();
        it.turn(it.before.superblock.node_map, node);
        Place::Node(node)
    }),
    ("node 0 is free in the node map", "8, 5", |it| {
        it.turn(it.before.superblock.node_map, 0);
        Place::Node(0)
    }),
    ("a node behind the last one is free in the node map", "8, 5", |it| {
        it.turn(it.before.superblock.node_map, it.before.superblock.nodes + 9);
        Place::Block(it.before.superblock.node_map)
    }),
    // Nodes.
    ("a file is damaged", "8, 1", |it| {
        let node = it.number("/docs/b.txt");
        it.spoil(it.before.superblock.node_table + node / 8, (node % 8) as usize * 512 + 200);
        Place::Node(node)
    }),
    ("the root folder is damaged", "8, 1", |it| {
        it.spoil(it.before.superblock.node_table, 512 + 30);
        Place::Node(ROOT)
    }),
    ("the attic is damaged", "8, 1", |it| {
        it.spoil(it.before.superblock.node_table, 1024 + 30);
        Place::Node(ATTIC)
    }),
    ("a node has the number of another", "8, 2", |it| it.change_node(it.number("/many"), |bytes| bytes[4] ^= 1)),
    ("a node is of a third kind", "8, 2", |it| it.change_node(it.number("/many"), |bytes| bytes[12] = 3)),
    ("a node in use says that it is free", "8, 5", |it| it.change_node(it.number("/many"), |bytes| bytes[12] = 0)),
    ("a free node is of a third kind", "8, 9", |it| {
        let node = (3..).find(|node| !it.before.nodes.contains_key(node)).unwrap();
        it.change_node(node, |bytes| bytes[12] = 3)
    }),
    ("a free node says that it is a file", "8, 9", |it| {
        let node = (3..).find(|node| !it.before.nodes.contains_key(node)).unwrap();
        it.change_node(node, |bytes| bytes[12] = 1)
    }),
    ("a mode has a fifth bit", "8, 2", |it| it.change_node(it.number("/many"), |bytes| bytes[14] |= 16)),
    ("a name has a slash", "8, 2", |it| it.change_node(it.number("/many"), |bytes| bytes[177] = b'/')),
    ("a name is empty", "8, 2", |it| it.change_node(it.number("/many"), |bytes| bytes[57] = 0)),
    ("a name is not UTF-8", "8, 2", |it| it.change_node(it.number("/many"), |bytes| bytes[177] = 0xFF)),
    ("the root folder has a name", "8, 2", |it| {
        it.change_node(ROOT, |bytes| {
            bytes[57] = 1;
            bytes[176] = b'r';
        })
    }),
    ("the root folder is a file", "8, 2", |it| it.change_node(ROOT, |bytes| bytes[12] = 1)),
    ("the root folder is in another folder", "8, 2", |it| {
        let docs = it.number("/docs");
        it.change_node(ROOT, |bytes| put32(bytes, 20, docs))
    }),
    ("the attic is in the root folder", "8, 2", |it| it.change_node(ATTIC, |bytes| put32(bytes, 20, ROOT))),
    ("the attic has no folder block", "8, 5", |it| {
        let block = it.before.nodes[&ATTIC].extents[0].0;
        it.turn(it.before.superblock.block_map, block);
        it.change_node(ATTIC, |bytes| bytes[24..176].fill(0))
    }),
    // Extents.
    ("a file is longer than its extents", "8, 3", |it| {
        it.change_node(it.number("/docs/a.txt"), |bytes| put64(bytes, 24, 3 * BLOCK as u64 + 1))
    }),
    ("a file is shorter than its extents", "8, 3", |it| {
        it.change_node(it.number("/docs/a.txt"), |bytes| put64(bytes, 24, 2 * BLOCK as u64))
    }),
    ("an extent leads out of the volume", "8, 3", |it| {
        let last = it.before.superblock.blocks - 1;
        it.change_node(it.number("/docs/a.txt"), |bytes| put32(bytes, 72, last))
    }),
    ("an extent leads into the node table", "8, 3", |it| {
        let table = it.before.superblock.node_table;
        it.change_node(it.number("/docs/a.txt"), |bytes| put32(bytes, 72, table))
    }),
    ("an extent has no block", "8, 3", |it| {
        it.change_node(it.number("/docs/a.txt"), |bytes| {
            put32(bytes, 52, 4);
            bytes[56] = 4;
            put32(bytes, 88, 1000);
        })
    }),
    ("the first extents are counted wrong", "8, 3", |it| {
        it.change_node(it.number("/docs/a.txt"), |bytes| bytes[56] = 2)
    }),
    ("a file with few extents has an extent block", "8, 3", |it| {
        let block = it.node("/many").extent_blocks[0];
        it.change_node(it.number("/docs/b.txt"), |bytes| put32(bytes, 48, block))
    }),
    ("a file with many extents has no extent block", "8, 3", |it| {
        it.change_node(it.number("/docs/inner/c.txt"), |bytes| put32(bytes, 48, 0))
    }),
    ("a block is in two files", "8, 4", |it| {
        let block = it.first_block("/many");
        it.change_node(it.number("/docs/a.txt"), |bytes| put32(bytes, 72, block));
        Place::Block(block)
    }),
    ("a block is in one file twice", "8, 4", |it| {
        let block = it.first_block("/docs/a.txt");
        it.change_node(it.number("/docs/a.txt"), |bytes| put32(bytes, 72, block));
        Place::Block(block)
    }),
    ("an extent block is damaged", "8, 1", |it| it.spoil(it.node("/many").extent_blocks[1], 40)),
    ("an extent block has another mark", "8, 1", |it| it.change(it.node("/many").extent_blocks[1], |bytes| bytes[7] = b'd')),
    ("an extent block belongs to another node", "8, 3", |it| {
        it.change(it.node("/many").extent_blocks[1], |bytes| bytes[8] ^= 1)
    }),
    ("an extent block is another one in the row", "8, 3", |it| {
        it.change(it.node("/many").extent_blocks[1], |bytes| bytes[12] = 0)
    }),
    ("an extent block has fewer extents", "8, 3", |it| {
        it.change(it.node("/many").extent_blocks[0], |bytes| put32(bytes, 20, 508))
    }),
    ("the extent blocks lead in a circle", "8, 3", |it| {
        let blocks = it.node("/many").extent_blocks.clone();
        it.change(blocks[0], |bytes| put32(bytes, 16, blocks[0]))
    }),
    ("the last extent block names one more", "8, 3", |it| {
        let blocks = it.node("/many").extent_blocks.clone();
        it.change(blocks[1], |bytes| put32(bytes, 16, blocks[0]))
    }),
    // Folders.
    ("a folder has a size that is no blocks", "8, 3", |it| {
        it.change_node(it.number("/docs"), |bytes| put64(bytes, 24, 4000))
    }),
    ("a folder has too many blocks", "8, 5", |it| {
        // Those of a file, which has more than a folder may.
        let file = it.node("/docs/a.txt").clone();
        it.change_node(it.number("/empty"), |bytes| {
            put64(bytes, 24, 3 * BLOCK as u64);
            put32(bytes, 52, 3);
            bytes[56] = 3;
            for (index, (first, count)) in file.extents.iter().enumerate() {
                put32(bytes, 64 + 8 * index, *first);
                put32(bytes, 68 + 8 * index, *count);
            }
        })
    }),
    ("a folder block is damaged", "8, 1", |it| it.spoil(it.first_block("/docs"), 9)),
    ("a folder block has another mark", "8, 1", |it| it.change(it.first_block("/docs"), |bytes| bytes[4] = b'd')),
    ("a folder block belongs to another folder", "8, 5", |it| it.change(it.first_block("/docs"), |bytes| bytes[8] ^= 1)),
    ("the places taken are counted wrong", "8, 6", |it| it.change(it.first_block("/docs"), |bytes| bytes[12] += 1)),
    ("a file stands in its folder with a wrong hash", "8, 5", |it| {
        let node = it.number("/docs/a.txt");
        it.change_entry("/docs", node, |entry| entry[1] ^= 1);
        Place::Node(node)
    }),
    ("a file stands in no folder", "8, 5", |it| {
        let node = it.number("/docs/a.txt");
        it.change_entry("/docs", node, |entry| entry.fill(0));
        it.change(it.first_block("/docs"), |bytes| bytes[12] -= 1);
        Place::Node(node)
    }),
    ("a file stands in its folder twice", "8, 5", |it| {
        it.enter("/docs", "a.txt", it.number("/docs/a.txt"));
        Place::Node(it.number("/docs/a.txt"))
    }),
    ("a file stands in another folder as well", "8, 5", |it| {
        it.enter("/docs/inner", "a.txt", it.number("/docs/a.txt"));
        Place::Node(it.number("/docs/a.txt"))
    }),
    ("a file names another folder", "8, 5", |it| {
        let docs = it.number("/docs");
        it.change_node(it.number("/many"), |bytes| put32(bytes, 20, docs))
    }),
    ("a folder leads to a node that is free", "8, 5", |it| {
        let node = (3..).find(|node| !it.before.nodes.contains_key(node)).unwrap();
        it.enter("/docs", "gone", node)
    }),
    ("a folder leads to a node that cannot be", "8, 5", |it| {
        it.enter("/docs", "gone", it.before.superblock.nodes)
    }),
    ("a folder leads to the root folder", "8, 5", |it| it.enter("/docs", "", ROOT)),
    ("a folder leads to the attic", "8, 5", |it| it.enter("/docs", "", ATTIC)),
    // What is where.
    ("a folder is in itself", "8, 7", |it| {
        let docs = it.number("/docs");
        it.change_node(docs, |bytes| put32(bytes, 20, docs))
    }),
    ("a folder is in a folder that is in it", "8, 7", |it| {
        let inner = it.number("/docs/inner");
        it.change_node(it.number("/docs"), |bytes| put32(bytes, 20, inner));
        // Whichever has the lower number.
        Place::Node(inner.min(it.number("/docs")))
    }),
    ("a file is in a file", "8, 7", |it| {
        let file = it.number("/docs/a.txt");
        it.change_node(it.number("/many"), |bytes| put32(bytes, 20, file))
    }),
    ("a file is in a folder that is in the attic", "8, 7", |it| {
        // The folder is moved there with everything in it.
        let inner = it.number("/docs/inner");
        it.change_node(inner, |bytes| put32(bytes, 20, ATTIC));
        it.change_entry("/docs", inner, |entry| entry.fill(0));
        it.change(it.first_block("/docs"), |bytes| bytes[12] -= 1);
        it.change(it.before.nodes[&ATTIC].extents[0].0, |bytes| {
            put32(bytes, 12, 1);
            put32(bytes, 16, reader::name::hash("inner"));
            put32(bytes, 20, inner);
        });
        Place::Node(it.number("/docs/inner/c.txt"))
    }),
    ("a file is in a folder that is free", "8, 7", |it| {
        let node = (3..).find(|node| !it.before.nodes.contains_key(node)).unwrap();
        it.change_node(it.number("/many"), |bytes| put32(bytes, 20, node))
    }),
    ("two files have the same name", "8, 8", |it| {
        rename(it, "/docs", "/docs/b.txt", "A.TXT");
        Place::Node(it.number("/docs"))
    }),
    ("two names are the same but for a sign", "8, 8", |it| {
        rename(it, "/docs/inner", "/docs/inner/c.txt", "K");
        Place::Node(it.number("/docs/inner"))
    }),
];

/// Bytes changed at random in what is not contents, now with a sum that fits
/// and now without. The superblock keeps its sum: what a whole one says cannot
/// be repaired, and nothing on the disk can change it.
fn hurt(it: &mut Patient, dice: &mut Rng) {
    let volume = &it.before.superblock;
    let (blocks, table, data) = (volume.blocks, volume.node_table, volume.data);
    let mut meta: Vec<u32> = Vec::new();
    for node in it.before.nodes.values() {
        meta.extend(&node.extent_blocks);
        meta.push(table + node.number / 8);
        if node.kind == Kind::Folder {
            meta.extend(node.extents.iter().flat_map(|&(first, count)| first..first + count));
        }
    }
    meta.extend([1, 2, volume.block_map, volume.node_map]);
    let block = *dice.pick(&meta);
    if block > 2 && dice.chance(25) {
        return put_edge(it, block, dice);
    }
    let values = [0, 1, 2, 3, 0x2F, 0xFF, dice.below(256) as u8];
    let value = *dice.pick(&values);
    if dice.chance(5) {
        it.spoil(if dice.chance(50) { 0 } else { blocks - 1 }, dice.below(BLOCK));
    } else if dice.chance(5) {
        // A write that went to another place, or never arrived.
        let from = dice.below(data as usize) * BLOCK;
        it.image.copy_within(from..from + BLOCK, block as usize * BLOCK);
    } else if dice.chance(20) {
        it.spoil(block, dice.below(BLOCK));
    } else if (table..data).contains(&block) {
        let used: Vec<u32> = it.before.nodes.range((block - table) * 8..).map(|(node, _)| *node).take(2).collect();
        let node = if dice.chance(80) { *dice.pick(&used) } else { (block - table) * 8 + dice.below(8) as u32 };
        let at = if dice.chance(80) { dice.below(80) } else { dice.below(512) };
        it.change_node(node, |bytes| bytes[at] = value);
    } else {
        let at = if dice.chance(80) { 4 + dice.below(40) } else { dice.below(BLOCK) };
        it.change(block, |bytes| bytes[at] = value);
    }
}

/// Puts a number at the edge of what it can be, or one that means something
/// else, into the place of a number of 32 or 64 bits.
fn put_edge(it: &mut Patient, block: u32, dice: &mut Rng) {
    let volume = &it.before.superblock;
    let (blocks, table, data, nodes) = (volume.blocks, volume.node_table, volume.data, volume.nodes);
    let numbers: Vec<u32> = it.before.nodes.keys().copied().collect();
    let edges = [0, 14, 509, 510, 4096, data - 1, data, blocks - 2, blocks - 1, blocks, nodes - 1, nodes, 1 << 31, u32::MAX];
    let edge = if dice.chance(20) { *dice.pick(&numbers) } else { *dice.pick(&edges) };
    if (table..data).contains(&block) {
        // Any of the numbers of a node: up to its first two extents, and the
        // last one.
        let at = if dice.chance(90) { 4 + 4 * dice.below(19) } else { 168 + 4 * dice.below(2) };
        it.change_node(*dice.pick(&numbers), |bytes| put32(bytes, at, edge));
    } else {
        let at = if dice.chance(80) { 4 + 4 * dice.below(12) } else { 4 * (1 + dice.below(1023)) };
        it.change(block, |bytes| put32(bytes, at, edge));
    }
}

/// Whatever is done to a volume, either both find something or none of them
/// does. And after the repair neither does.
fn agree(seeds: std::ops::Range<u64>) {
    let whole = Patient::new();
    let mut wrong = 0;
    for seed in seeds.clone() {
        let mut dice = Rng::new(seed);
        let mut it = whole.clone();
        while dice.chance(50) || !it.before.attic().is_empty() {
            // What is in the attic goes when the driver mounts the volume, and
            // damage with it (see the last test).
            let mut volume = by_hand::random(&mut dice);
            if dice.chance(70) {
                volume.settle();
            }
            it = Patient::of(volume.image);
        }
        for _ in 0..1 + dice.below(3) {
            hurt(&mut it, &mut dice);
        }
        let reader = reader::read(&mut &it.image[..]);
        let is_wrong = reader.as_ref().map_or(true, |volume| volume.faults.must_be_found());
        // What a check may find, and need not.
        let is_odd = reader.as_ref().is_ok_and(|volume| !volume.faults.is_empty()) && !is_wrong;
        let faults = reader.map_or_else(|error| error, |volume| volume.faults.to_string());
        let driver = std::panic::catch_unwind(|| driver_on(&it.image)).unwrap_or_else(|_| panic!("volume {seed}: {faults}"));
        assert!(driver.is_some() == is_wrong || is_odd, "volume {seed}: {driver:?} for the driver, but for the reader\n{faults}");
        wrong += u32::from(is_wrong);
    }
    println!("{wrong} of {} had something wrong", seeds.clone().count());
    assert!(wrong as usize * 2 > seeds.count(), "hardly anything was damaged");
}

#[test]
fn both_agree_on_any_damage() {
    agree(0..100);
}

#[test]
#[ignore = "takes most of an hour"]
fn both_agree_on_much_more_damage() {
    agree(1000..11_000);
}

/// Gives a file another name, in its node and in its folder.
fn rename(it: &mut Patient, folder: &str, path: &str, name: &str) {
    let node = it.number(path);
    it.change_node(node, |bytes| {
        bytes[57] = name.len() as u8;
        bytes[176..431].fill(0);
        bytes[176..176 + name.len()].copy_from_slice(name.as_bytes());
    });
    it.change_entry(folder, node, |entry| put32(entry, 0, reader::name::hash(name)));
}

/// What is wrong with a volume, if the driver is asked: a word for it, or
/// nothing. After its repair neither of the two may find anything.
fn driver_on(image: &[u8]) -> Option<String> {
    let disk = MemoryDisk::from_vec(image.to_vec());
    let mut driver = match Duff::mount(Whole::new(disk).unwrap(), clock) {
        Ok(driver) => driver,
        Err(error) => return Some(error.to_string()),
    };
    // These two are not put into the words of a check.
    let known = driver.superblock_restored().then_some("a superblock was damaged");
    let known = known.or((driver.needs_check() || driver.is_in_repair()).then_some("it says so itself"));
    let damage = driver.check(false, &mut |_| ()).unwrap().damage;

    let mut driver = mount(image.to_vec(), 512);
    match driver.check(true, &mut |_| ()) {
        // `/Recovered` needs a node and a block. The volume stays as it is.
        Err(FsError::NoSpace) => {}
        repaired => {
            repaired.unwrap();
            driver.unmount().unwrap();
            read_by_both(&image_of(driver), 512);
        }
    }
    known.or(damage).map(String::from)
}

#[test]
fn everything_that_can_be_wrong_is_found() {
    let whole = Patient::new();
    assert_tidy(&read_whole(&mut &whole.image[..]));
    assert_eq!(driver_on(&whole.image), None);

    let mut problems = Vec::new();
    for (what, section, spoil) in CASES {
        let mut it = whole.clone();
        let place = spoil(&mut it);
        let found = reader::read(&mut &it.image[..]).unwrap();
        let is_there = found.faults.list.iter().any(|fault| fault.section == *section && fault.place == place);
        if !is_there {
            problems.push(format!("{what}: not found at {place} [{section}], but\n{}", found.faults));
        }
        let driver = std::panic::catch_unwind(|| driver_on(&it.image));
        match driver {
            Ok(Some(_)) => {}
            // It is not meant to look for this.
            Ok(None) if *section == "8, 9" => {}
            Ok(None) => problems.push(format!("{what}: the driver finds nothing")),
            Err(_) => problems.push(format!("{what}: after the repair")),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A folder with a wrong count is damage, but not for long if it is in the
/// attic: it goes before the driver has looked at it.
#[test]
fn what_is_in_the_attic_takes_its_damage_with_it() {
    let mut dice = Rng::new(5);
    let mut volume = ByHand::new(Shape::usual(2600), "", &mut dice, 0);
    let kept = volume.add(ROOT, "kept", None, 1, &mut dice);
    volume.add(kept, "file", Some(vec![7; 9000]), 1, &mut dice);
    let gone = volume.add(ROOT, "gone", None, 1, &mut dice);
    let inside = volume.add(gone, "inside", None, 1, &mut dice);
    volume.remove(inside);
    volume.rename(gone, ATTIC, "gone", &mut dice);
    volume.settle();
    let mut it = Patient::of(volume.image);
    assert_tidy(&it.before);
    let place = it.change(it.before.nodes[&gone].extents[0].0, |bytes| put32(bytes, 12, 3));

    let found = reader::read(&mut &it.image[..]).unwrap();
    assert!(found.faults.list.iter().any(|fault| fault.section == "8, 6" && fault.place == place), "{}", found.faults);
    assert_eq!(driver_on(&it.image), None);
    let mut driver = mount(it.image, 512);
    driver.unmount().unwrap();
    let image = image_of(driver);
    let after = read_whole(&mut &image[..]);
    assert_tidy(&after);
    assert!(after.attic().is_empty() && !after.nodes.contains_key(&gone));
    assert_eq!(after.nodes[&kept].name, "kept");
}
