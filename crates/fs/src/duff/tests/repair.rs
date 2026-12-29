//! Power cuts in the middle of a repair, and journals without their headers.
//!
//! A repair writes as few records as the log has room for. Here it has to make
//! do with a few blocks for each ([`MOST_IMAGES`]), so that it is many records,
//! and the power goes in the middle of it, after any request. The next repair has to make of
//! what is left what the first one would have made of the whole: the same files
//! in the same places, with the same names, contents and rights. That repair is
//! cut short as well, now and then. The second reader looks at some of what comes
//! of it.

use std::cell::Cell;
use std::collections::BTreeMap;

use super::cut::disk::Event;
use super::full::fill_up;
use super::raw::{BLOWS, Blow, Part, Raw, damage, extents_of, hit};
use super::raw::{CHANGED, EXTENTS, EXTENTS_HERE, FIRST_EXTENT, KIND, PARENT, SIZE};
use super::raw::{put_name, put_u32, u32_at};
use super::*;
use crate::duff::DuffReport;
use crate::duff::folder::hash;
use crate::{Access, FsError, path};

thread_local! {
    /// How many blocks a repair writes with one record.
    pub static MOST_IMAGES: Cell<usize> = const { Cell::new(6) };
}

/// What is on a volume, with everybody's rights.
#[derive(PartialEq)]
struct All {
    tree: Tree,
    access: BTreeMap<String, Access>,
}

fn all_of<D: BlockDevice>(volume: &mut Duff<D>) -> Result<All, String> {
    let tree = try_driver_tree(volume).map_err(|error| error.to_string())?;
    let mut access = BTreeMap::new();
    for key in tree.keys().map(String::as_str).chain([path::ROOT]) {
        access.insert(key.into(), volume.access(key).map_err(|error| error.to_string())?);
    }
    Ok(All { tree, access })
}

/// Mounts a volume and repairs it. Says what is on it then, and how often it was
/// written to before the repair began.
fn repaired(disk: &CutDisk) -> Result<(All, usize), String> {
    let mut volume = Duff::mount(disk.clone(), clock).map_err(|error| format!("mount: {error}"))?;
    let mounted = disk.event_count();
    volume.may_leave_out();
    volume.check(true, &mut |_| {}).map_err(|error| format!("repair: {error}"))?;
    if volume.needs_check() || volume.health().read_only.is_some() {
        return Err("it is not in order after the repair".into());
    }
    // What is in the attic is removed now, as at any start.
    volume.settle().map_err(|error| format!("settle: {error}"))?;
    let all = all_of(&mut volume)?;
    in_order(&disk.contents())?;
    let again = volume.check(false, &mut |_| {}).map_err(|error| format!("check: {error}"))?;
    match again.damage {
        Some(damage) => Err(format!("there is still {damage}")),
        None => Ok((all, mounted)),
    }
}

/// How many of the moments at which the power can go are tried.
#[derive(Clone, Copy)]
struct Tried {
    /// One in so many.
    every: usize,
    /// After one in so many of these the next repair is cut short as well, at
    /// one in `every` of its moments.
    again: usize,
    order: Order,
}

const SOME: Tried = Tried { every: 5, again: 97, order: Order::Any };
const FEW: Tried = Tried { every: 37, again: 23, order: Order::Any };
const ALL: Tried = Tried { every: 1, again: 211, order: Order::Any };
/// After each request, with a disk that keeps the order.
const EACH_REQUEST: Tried = Tried { every: 1, again: 41, order: Order::Kept };

/// Repairs a volume, and lets the power go while that is done. Returns at how
/// many moments.
fn try_repair(damaged: &Raw, tried: Tried) -> Result<usize, String> {
    let before = Contents::new(damaged.bytes.clone());
    let disk = CutDisk::new(before.clone());
    let (expected, mounted) = repaired(&disk)?;
    second::finds(&disk.contents(), &expected.tree)?;
    // What a look at the volume shows as long as nothing was repaired.
    let look = |disk: &CutDisk| Duff::mount(disk.clone(), clock).map_err(|error| error.to_string());
    let unrepaired = all_of(&mut look(&CutDisk::new(before.clone()))?);
    let is_right = |cut: &cut::disk::Cut, found: &All| {
        let error = || format!("{cut}: {}", difference(&expected.tree, &found.tree));
        if *found == expected { Ok(()) } else { Err(error()) }
    };
    let (mut turn, mut count) = (0, 0);
    each_cut(&before, &disk.events(), tried.order, &mut |cut, left| {
        turn += 1;
        if turn % tried.every != 0 {
            return Ok(());
        }
        count += 1;
        let looked = CutDisk::new(left.clone());
        let mut volume = look(&looked)?;
        if cut.told > mounted && !volume.needs_check() {
            // Nobody will ask for a repair. So it is over, but for what is in the
            // attic, which the start has removed. Or nothing at all has happened,
            // which was not noticed before either.
            let found = all_of(&mut volume);
            volume.settle().map_err(|error| format!("{cut}: settle: {error}"))?;
            let is_over = found.as_ref().is_ok_and(|found| *found == expected) && in_order(&looked.contents()).is_ok();
            if !is_over && found != unrepaired {
                return Err(format!("{cut}: the volume does not say that it is half repaired"));
            }
        }
        let next = CutDisk::new(left.clone());
        let (found, _) = repaired(&next).map_err(|error| format!("{cut}: {error}"))?;
        is_right(cut, &found)?;
        if count % 29 == 0 {
            second::finds(&next.contents(), &expected.tree).map_err(|error| format!("{cut}: {error}"))?;
        }
        if count % tried.again != 0 {
            return Ok(());
        }
        each_cut(&left, &next.events(), tried.order, &mut |second, left| {
            turn += 1;
            if turn % tried.every != 0 {
                return Ok(());
            }
            let (found, _) = repaired(&CutDisk::new(left)).map_err(|error| format!("{cut}, then {second}: {error}"))?;
            is_right(second, &found).map_err(|error| format!("{cut}, then {error}"))
        })
    })?;
    Ok(count)
}

/// A volume with so many files that their nodes are in many blocks.
fn volume_with_much() -> Raw {
    let mut dice = Rng::new(20);
    let mut steps = Vec::new();
    for folder in ["/a", "/a/b", "/a/b/c", "/docs", "/docs/old", "/docs/old/older"] {
        steps.push(Step::CreateDir(folder.into()));
    }
    for number in 0..90 {
        let folder = ["/a", "/a/b", "/a/b/c", "/docs", "/docs/old", "/docs/old/older", "/crowd"][number % 7];
        steps.push(Step::Write(format!("{folder}/{number}.txt"), dice.bytes(number % 5 * 900)));
    }
    let raw = Raw::new(after_steps(volume_with_a_history(), &steps));
    let pieces = raw.numbers()["/pieces.bin"];
    assert_eq!(extents_of(&raw, pieces).1.len(), 1, "the file in many pieces has not enough of them");
    raw
}

/// The same with a file that has whatever is left if somebody fills the volume up.
fn volume_to_be_full() -> Raw {
    Raw::new(after_steps(volume_with_much().bytes, &[Step::Write(FILLER.into(), vec![7; 100])]))
}

const FILLER: &str = "/filler.bin";

/// Damage of every kind there is a rule for. Each of these is a repair of more
/// than one record, but for the first. `fill` may fill the volume up before.
fn damaged_volumes(base: &Raw, fill: &dyn Fn(&mut Raw)) -> Vec<(&'static str, Raw)> {
    let numbers = base.numbers();
    let mut dice = Rng::new(21);
    let mut volumes = Vec::new();
    let mut add = |name, change: &mut dyn FnMut(&mut Raw, &mut Rng)| {
        let mut raw = base.clone();
        if name != TWICE {
            fill(&mut raw);
        }
        change(&mut raw, &mut dice);
        volumes.push((name, raw));
    };
    let parent = |raw: &mut Raw, path: &str, parent: u32| {
        raw.change_node(numbers[path], |node| put_u32(node, PARENT, parent));
    };

    add("one file is lost", &mut |raw, dice| damage(raw, Part::Node(numbers["/hello.txt"]), Blow::Bit, dice));
    add("folders are lost", &mut |raw, dice| {
        for path in ["/docs", "/a/b", "/docs/old/older", "/dir"] {
            damage(raw, Part::Node(numbers[path]), *dice.pick(&BLOWS), dice);
        }
    });
    // The end of a file is not there, so it can go if there is no room without that. One of
    // these is enough for the folders, and of the small ones it takes more.
    let mut folders_and_files = |name, files: &[&str]| {
        add(name, &mut |raw: &mut Raw, dice: &mut Rng| {
            for path in ["/docs", "/a/b", "/docs/old/older", "/dir"] {
                damage(raw, Part::Node(numbers[path]), *dice.pick(&BLOWS), dice);
            }
            for path in files {
                raw.change_node(numbers[*path], |node| node[SIZE + 4] = 1);
            }
        });
    };
    folders_and_files("folders are lost, and the ends of files", &["/pieces.bin", "/doomed.bin", "/a/7.txt"]);
    folders_and_files("folders are lost, and the ends of small files", &["/a/7.txt", "/a/21.txt", "/docs/3.txt", "/crowd/6.txt", "/crowd/13.txt", "/a/b/c/2.txt"]);
    add("blocks of nodes, folders and extents", &mut |raw, dice| {
        damage(raw, Part::Nodes(numbers["/a/7.txt"] / 8 * 8), Blow::Zeros, dice);
        for path in ["/a/b/c", "/docs", "/crowd"] {
            let block = extents_of(raw, numbers[path]).0[0].0;
            damage(raw, Part::Folder(block), *dice.pick(&BLOWS), dice);
        }
        let pieces = numbers["/pieces.bin"];
        let block = extents_of(raw, pieces).1[0];
        damage(raw, Part::Extents(pieces, block), Blow::Bit, dice);
        damage(raw, Part::Block(raw.field(36)), Blow::Zeros, dice);
        damage(raw, Part::Block(raw.field(44)), Blow::Bit, dice);
    });
    add("the root folder and the attic", &mut |raw, dice| {
        damage(raw, Part::Nodes(0), Blow::Zeros, dice);
        damage(raw, Part::Node(numbers["/docs"]), Blow::Zeros, dice);
        parent(raw, "/a", numbers["/a/b/c"]);
    });
    // Each of these files has its own blocks and those of the next one, and it is
    // decided one after the other who lets go of what.
    add("files that share blocks in a row", &mut |raw, dice| {
        let files = numbers.iter().filter(|(path, _)| path.ends_with(".txt"));
        let first = |number: u32| extents_of(raw, number).0.first().map(|extent| (number, *extent));
        let files: Vec<(u32, (u32, u32))> = files.filter_map(|(_, number)| first(*number)).collect();
        for (index, (number, (_, own))) in files.iter().enumerate() {
            let (_, (start, blocks)) = files[(index + 1) % files.len()];
            let later = dice.below(5) as u8;
            raw.change_node(*number, |node| {
                (node[EXTENTS], node[EXTENTS_HERE]) = (2, 2);
                put_u32(node, FIRST_EXTENT + 8, start);
                put_u32(node, FIRST_EXTENT + 12, blocks);
                node[SIZE..SIZE + 8].copy_from_slice(&((own + blocks) as u64 * BLOCK_BYTES as u64).to_le_bytes());
                node[CHANGED] ^= later;
            });
        }
    });
    add("folders that have the blocks of others", &mut |raw, _| {
        let first = |path: &str| extents_of(raw, numbers[path]).0[0].0;
        let [file, other, own] = ["/doomed.bin", "/docs", "/a/b"].map(first);
        let block = extents_of(raw, numbers["/pieces.bin"]).1[0];
        let starts = [("/a/b/c", file), ("/a", other), ("/docs/old", own), ("/hello.txt", other), ("/a/7.txt", block)];
        for (path, start) in starts {
            raw.change_node(numbers[path], |node| put_u32(node, FIRST_EXTENT, start));
        }
    });
    add("circles", &mut |raw, _| {
        parent(raw, "/a", numbers["/a/b/c"]);
        parent(raw, "/docs/old", numbers["/docs/old"]);
        parent(raw, "/dir/sub", numbers["/hello.txt"]);
        parent(raw, "/docs/old/older", 0);
        for number in 0..9 {
            parent(raw, &format!("/crowd/{number}"), u32::MAX - number);
        }
    });
    add("names", &mut |raw, _| {
        for (index, (path, number)) in numbers.iter().enumerate() {
            let name = match index % 7 {
                0 | 1 => &b"same.txt"[..],
                2 => b"Same 3.TXT",
                3 => b"a/b",
                4 if !path.ends_with(".bin") => b"same 2.txt",
                _ => continue,
            };
            raw.change_node(*number, |node| put_name(node, name));
        }
    });
    add("many kinds at once", &mut |raw, dice| {
        damage(raw, Part::Node(numbers["/docs"]), Blow::Zeros, dice);
        damage(raw, Part::Block(raw.field(44)), Blow::Misplaced, dice);
        parent(raw, "/a", numbers["/a/b"]);
        for path in ["/crowd/1", "/crowd/2", "/crowd/6.txt", "/crowd/13.txt", "/a/b/c/2.txt", "/a/b/c/9.txt"] {
            raw.change_node(numbers[path], |node| put_name(node, b"same"));
        }
        let start = extents_of(raw, numbers["/doomed.bin"]).0[0].0;
        for path in ["/docs/3.txt", "/a/b/8.txt", "/hello.txt"] {
            raw.change_node(numbers[path], |node| put_u32(node, FIRST_EXTENT, start + 1));
        }
        raw.change_node(numbers["/a/14.txt"], |node| node[KIND] = 5);
        let root = extents_of(raw, 1).0[0].0;
        raw.change_block(root, |block| block[16..32].fill(0));
    });
    // There is a folder for what is found already, and names are taken in it.
    add(TWICE, &mut |raw, dice| {
        let steps = [
            Step::CreateDir("/recovered".into()),
            Step::Write("/recovered/b".into(), vec![1; 5000]),
            Step::CreateDir(format!("/recovered/folder {}", numbers["/docs"])),
            Step::Write("/recovered/3.txt".into(), Vec::new()),
        ];
        *raw = Raw::new(after_steps(std::mem::take(&mut raw.bytes), &steps));
        fill(raw);
        for path in ["/docs", "/a", "/crowd"] {
            damage(raw, Part::Node(numbers[path]), Blow::Zeros, dice);
        }
        parent(raw, "/a/b", 2_000_000);
        parent(raw, "/docs/3.txt", 0);
    });
    volumes
}

/// The one that has been repaired before.
const TWICE: &str = "the second repair of a volume";

fn repairs_of_every_kind(tried: Tried) -> usize {
    let mut count = 0;
    for (name, raw) in damaged_volumes(&volume_with_much(), &|_| {}) {
        let moments = try_repair(&raw, tried).unwrap_or_else(|error| panic!("{name}: {error}"));
        println!("{name}: {moments} moments");
        count += moments;
    }
    count
}

#[test]
fn a_repair_that_was_cut_short_is_done_again_with_the_same_result() {
    let count = repairs_of_every_kind(SOME);
    assert!(count > 800, "only {count} moments");
}

/// The same on volumes on which nobody can write a file any more. The few blocks that are kept
/// aside are enough for every one of them, and no file has to go.
#[test]
fn a_full_volume_is_repaired_with_what_is_kept_aside() {
    let base = volume_to_be_full();
    let write_all = |raw: &mut Raw| {
        let mut volume = Duff::mount(MemoryDisk::from_vec(std::mem::take(&mut raw.bytes)), clock).unwrap();
        for bytes in [BLOCK_BYTES * 16, BLOCK_BYTES] {
            while volume.write(FILLER, &vec![7; bytes], WriteMode::Append).is_ok() {}
        }
        assert_eq!(volume.info().unwrap().free_bytes, 0);
        volume.unmount().unwrap();
        *raw = Raw::new(volume.into_device().into_vec());
    };
    for (name, raw) in damaged_volumes(&base, &write_all) {
        assert!(records_of(&raw).2.left_out.count == 0, "{name}");
        for tried in [EACH_REQUEST, FEW] {
            let moments = try_repair(&raw, tried).unwrap_or_else(|error| panic!("{name}: {error}"));
            println!("{name}: {moments} moments");
        }
    }
}

/// And on volumes without a single free block. Where that is too little a file has to go that has
/// lost something anyway, if there is one. Whatever is cut off comes to the same.
#[test]
fn a_volume_without_a_free_block_is_repaired_if_a_damaged_file_goes() {
    let base = volume_to_be_full();
    let filler = base.numbers()[FILLER];
    // Those that cannot be repaired, those that need the room of a file, and the others.
    let mut kinds = [0; 3];
    for most in [6, 1] {
        MOST_IMAGES.set(most);
        for (name, raw) in damaged_volumes(&base, &|raw| fill_up(raw, filler)) {
            let mount = || Duff::mount(MemoryDisk::from_vec(raw.bytes.clone()), clock).unwrap();
            let mut volume = mount();
            assert_eq!(volume.space.free_blocks(), 0);
            let found = volume.check(false, &mut |_| {}).unwrap();
            println!("{name}: {} left out, no room: {}", found.left_out.count, found.has_no_room);
            if found.has_no_room || found.left_out.count > 0 {
                // Nobody has been asked, so nothing is done.
                assert_eq!(volume.check(true, &mut |_| {}), Err(FsError::NoSpace), "{name}");
                assert!(volume.into_device().into_vec() == mount().into_device().into_vec(), "{name}");
            }
            if found.has_no_room {
                kinds[0] += 1;
                continue;
            }
            kinds[if found.left_out.count > 0 { 1 } else { 2 }] += 1;
            for tried in [EACH_REQUEST, FEW] {
                let moments = try_repair(&raw, tried).unwrap_or_else(|error| panic!("{name}, {most}: {error}"));
                println!("{name}: {moments} moments");
            }
        }
    }
    // There is none that could go for the folders in one, and in the other for the circles.
    assert_eq!(kinds, [4, 4, 16]);
}

/// Takes something out of the block of a folder, and lets the place of something
/// else in it have the hash of its name.
fn enter_instead(raw: &mut Raw, folder: u32, out: u32, instead: u32) {
    raw.change_block(folder, |block| {
        let place = |block: &[u8], number| (16..BLOCK_BYTES).step_by(8).find(|at| u32_at(block, at + 4) == number).unwrap();
        let (out, instead) = (place(block, out), place(block, instead));
        block.copy_within(out..out + 4, instead);
        block[out..out + 8].fill(0);
        let taken = u32_at(block, 12) - 1;
        put_u32(block, 12, taken);
    });
}

/// Of two things with one name the one keeps it that the folder leads to. The
/// blocks of the folder are written before the nodes of the folders in it, and
/// they lead to both then.
#[test]
fn a_repair_that_was_cut_short_gives_the_same_names() {
    let base = volume_with_much();
    let numbers = base.numbers();
    let root = extents_of(&base, 1).0[0].0;
    let [first, second] = ["/dir", "/a"].map(|path| numbers[path]);
    assert!(first < second);
    let files: Vec<u32> = numbers.iter().filter(|(path, _)| path.ends_with(".txt")).map(|(_, number)| *number).collect();
    // Wherever the first record ends.
    for more in 0..8 {
        let mut raw = base.clone();
        enter_instead(&mut raw, root, first, second);
        raw.change_node(second, |node| put_name(node, b"dir"));
        let mut blocks: Vec<u32> = files.iter().map(|number| number / 8).collect();
        blocks.sort_unstable();
        blocks.dedup();
        for block in &blocks[1..1 + more] {
            let file = files.iter().find(|number| *number / 8 == *block).unwrap();
            raw.change_node(*file, |node| node[15] = 1);
        }
        for path in ["/docs", "/docs/old", "/a/b"] {
            raw.change_block(extents_of(&base, numbers[path]).0[0].0, |block| put_u32(block, 12, 500));
        }
        try_repair(&raw, EACH_REQUEST).unwrap_or_else(|error| panic!("{more}: {error}"));
    }
}

/// A file has the name of the folder for what was found, and so has a folder.
#[test]
fn a_repair_that_was_cut_short_finds_its_folder_again() {
    let mut steps = vec![Step::Write("/recovered".into(), vec![3; 100]), Step::CreateDir("/z".into())];
    steps.extend((0..70).map(|number| Step::Write(format!("/crowd/later {number}"), vec![number; 100])));
    let base = Raw::new(after_steps(volume_with_much().bytes, &steps));
    let numbers = base.numbers();
    let root = extents_of(&base, 1).0[0].0;
    let (file, folder) = (numbers["/recovered"], numbers["/z"]);
    let mut raw = base.clone();
    enter_instead(&mut raw, root, file, folder);
    raw.change_node(folder, |node| put_name(node, b"Recovered"));
    for (_, number) in numbers.iter().filter(|(path, _)| path.starts_with("/crowd/later")) {
        raw.change_node(*number, |node| put_u32(node, PARENT, 0));
    }
    try_repair(&raw, EACH_REQUEST).unwrap();
}

/// A file loses its end, and an extent block with it. Another one says that this
/// block has contents of its own. It has not, but nothing shows that any more
/// when the first one was written.
#[test]
fn a_repair_that_was_cut_short_shortens_the_same_files() {
    let base = volume_with_much();
    let numbers = base.numbers();
    let [first, second, newest] = ["/pieces.bin", "/a/7.txt", "/doomed.bin"].map(|path| numbers[path]);
    assert!(first < second);
    let (extents, blocks) = extents_of(&base, first);
    let mut raw = base.clone();
    raw.change_node(second, |node| put_u32(node, FIRST_EXTENT, blocks[0]));
    raw.change_node(newest, |node| {
        put_u32(node, FIRST_EXTENT, extents[1].0);
        put_u32(node, FIRST_EXTENT + 4, 1);
        node[SIZE..SIZE + 8].copy_from_slice(&4096u64.to_le_bytes());
        (node[EXTENTS], node[EXTENTS_HERE]) = (1, 1);
        node[CHANGED + 2] += 1;
    });
    for most in 1..4 {
        MOST_IMAGES.set(most);
        try_repair(&raw, EACH_REQUEST).unwrap_or_else(|error| panic!("{most}: {error}"));
    }
}

/// Damage that is about who is where, and under which name: a repair has to
/// decide between things then, and to decide the same once more when a part of it
/// is done. Says what it was.
fn jumble(raw: &mut Raw, numbers: &BTreeMap<String, u32>, dice: &mut Rng) -> String {
    let all: Vec<u32> = numbers.values().copied().collect();
    let folders: Vec<u32> = all.iter().copied().filter(|number| raw.node(*number)[KIND] == 2).chain([1, 2]).collect();
    let number = *dice.pick(&all);
    let folder = *dice.pick(&folders);
    let block = |raw: &Raw, folder| extents_of(raw, folder).0.first().map(|extent| extent.0);
    let names = ["same", "SAME", "same 2", "Recovered", "recovered 2", "a/b", "", "folder 9", "file 20", "folder"];
    match dice.below(100) {
        0..30 => {
            let name = match dice.below(12) {
                index @ 0..10 => names[index].into(),
                10 => format!("folder {}", dice.pick(&all)),
                _ => format!("file {}", dice.pick(&all)),
            };
            raw.change_node(number, |node| put_name(node, name.as_bytes()));
            // Its folder may know the name.
            let parent = u32_at(raw.node(number), PARENT);
            let is_known = dice.chance(50) && folders.contains(&parent);
            if let Some(block) = block(raw, parent).filter(|_| is_known) {
                raw.change_block(block, |block| {
                    let places = (16..BLOCK_BYTES).step_by(8).filter(|at| u32_at(block, at + 4) == number);
                    let places: Vec<usize> = places.collect();
                    places.into_iter().for_each(|at| put_u32(block, at, hash(&name)));
                });
            }
            format!("{number} is called {name:?}, known {is_known}")
        }
        30..60 => {
            let parent = match dice.below(10) {
                0 => 0,
                1 => *dice.pick(&all),
                2 => 300 + dice.below(4) as u32,
                3 => 1,
                _ => folder,
            };
            raw.change_node(number, |node| put_u32(node, PARENT, parent));
            format!("{number} is in {parent}")
        }
        // Something is in a folder, or not, or in the place of something else.
        60..80 => {
            let Some(block) = block(raw, folder) else { return "nothing".into() };
            let (from, to) = (16 + 8 * dice.below(24), 16 + 8 * dice.below(24));
            let new = [0, number, *dice.pick(&all)][dice.below(3)];
            raw.change_block(block, |block| {
                block.copy_within(from..from + 8, to);
                put_u32(block, from + 4, new);
            });
            format!("place {from} of {folder} has {new}, place {to} what was there")
        }
        80..90 => {
            let part = match dice.below(3) {
                0 => Part::Node(folder),
                1 => Part::Node(number),
                _ => block(raw, folder).map_or(Part::Block(raw.field(44)), Part::Folder),
            };
            damage(raw, part, *dice.pick(&BLOWS), dice);
            format!("{part:?} is damaged")
        }
        // Blocks of another one, which was changed later or not.
        _ => {
            let other = raw.node(*dice.pick(&all))[FIRST_EXTENT..FIRST_EXTENT + 8].to_vec();
            let later = dice.below(3) as u8;
            raw.change_node(number, |node| {
                node[FIRST_EXTENT..FIRST_EXTENT + 8].copy_from_slice(&other);
                node[CHANGED] ^= later;
            });
            format!("{number} has the blocks {} of another one", u32_at(&other, 0))
        }
    }
}

/// Volumes on which things have the wrong names and are in the wrong places. The
/// power goes after each request.
fn jumbled_volumes(count: u64, seed: u64) -> usize {
    // On every other one there is a folder already for what is found.
    let bases = ["/recovered", "/other"].map(|last| {
        let folders = ["/a", "/a/b", "/a/b/c", "/d", "/d/e", last, &format!("{last}/folder 9"), "/d/f"];
        let mut steps: Vec<Step> = folders.iter().map(|folder| Step::CreateDir(folder.to_string())).collect();
        steps.push(Step::CreateDir("/empty".into()));
        for number in 0..24u8 {
            let folder = ["", folders[0], folders[1], folders[2], folders[3], folders[4], last, folders[7]];
            let path = format!("{}/{number}", folder[number as usize % 8]);
            steps.push(Step::Write(path, vec![number; number as usize * 300]));
        }
        let base = Raw::new(after_steps(new_volume(2048), &steps));
        let numbers = base.numbers();
        (base, numbers)
    });
    let mut moments = 0;
    for number in seed..seed + count {
        let mut dice = Rng::new(number);
        let (base, numbers) = &bases[number as usize % 2];
        MOST_IMAGES.set(1 + dice.below(3));
        let mut raw = base.clone();
        let hits: Vec<String> = (0..2 + dice.below(12)).map(|_| jumble(&mut raw, numbers, &mut dice)).collect();
        if dice.chance(50) {
            [1, 2].into_iter().for_each(|header| raw.change_block(header, |block| put_u32(block, 16, 1)));
        }
        moments += try_repair(&raw, EACH_REQUEST).unwrap_or_else(|error| panic!("{number}, {hits:#?}: {error}"));
    }
    println!("{moments} moments");
    moments
}

#[test]
fn a_repair_that_was_cut_short_decides_the_same_once_more() {
    let moments = jumbled_volumes(200, 100_300);
    assert!(moments > 3000, "only {moments} moments");
}

/// The same with damage by random.
fn random_repairs(count: u64, seed: u64, tried: Tried) -> usize {
    let base = volume_with_much();
    let nodes: Vec<u32> = [1, 2].into_iter().chain(base.numbers().into_values()).collect();
    let mut moments = 0;
    for number in seed..seed + count {
        let mut dice = Rng::new(number);
        let mut raw = base.clone();
        let hits: Vec<String> = (0..3 + dice.below(12)).map(|_| hit(&mut raw, &nodes, &mut dice)).collect();
        if Duff::mount(MemoryDisk::from_vec(raw.bytes.clone()), clock).is_ok() {
            moments += try_repair(&raw, tried).unwrap_or_else(|error| panic!("{number}, {hits:#?}: {error}"));
        }
    }
    println!("{moments} moments");
    moments
}

#[test]
fn a_repair_of_any_damage_can_be_cut_short() {
    let moments = random_repairs(15, 0, SOME);
    assert!(moments > 500, "only {moments} moments");
}

#[test]
#[ignore = "takes many minutes"]
fn many_more_repairs_can_be_cut_short() {
    repairs_of_every_kind(ALL);
    random_repairs(300, 5000, ALL);
}

#[test]
#[ignore = "takes many minutes"]
fn many_more_repairs_decide_the_same_once_more() {
    jumbled_volumes(5000, 200_000);
    // A record for nearly every block.
    MOST_IMAGES.set(2);
    random_repairs(1000, 20_000, EACH_REQUEST);
}

/// Lets the power go at every moment of a session, and destroys headers of the
/// journal then. A repair has to find what the start of the system finds with
/// the headers: what it does not find it must not replace by something older.
fn lose_headers(session: &Session, every: usize) -> Result<usize, String> {
    let (mut turn, mut count) = (0, 0);
    session.each_cut(Order::Any, &mut |_, left| {
        turn += 1;
        if turn % every != 0 {
            return Ok(());
        }
        let expected = repaired(&CutDisk::new(left.clone()))?.0;
        let epoch = |number: u64| u64::from_le_bytes(left.sector(number * BLOCK_SECTORS)[8..16].try_into().unwrap());
        let newest = if epoch(1) > epoch(2) { 1 } else { 2 };
        for lost in [&[newest][..], &[3 - newest], &[1, 2]] {
            count += 1;
            let mut damaged = left.clone();
            lost.iter().for_each(|number| damaged.write(number * BLOCK_SECTORS, &[0; SECTOR_SIZE]));
            let (found, _) = repaired(&CutDisk::new(damaged)).map_err(|error| format!("without {lost:?}: {error}"))?;
            if found != expected {
                return Err(format!("without {lost:?}: {}", difference(&expected.tree, &found.tree)));
            }
        }
        Ok(())
    })?;
    Ok(count)
}

#[test]
fn a_journal_without_headers_takes_nothing_along() {
    let mut count = lose_headers(&session(story()), 7).unwrap();
    for (number, session) in more_sessions(500, 4).enumerate() {
        count += lose_headers(&session, 7).unwrap_or_else(|error| panic!("story {number}: {error}"));
    }
    println!("{count} volumes");
    assert!(count > 1000, "only {count} volumes");
}

#[test]
fn the_first_block_of_the_log_has_to_be_cleared() {
    // The volume was in order. What is told here is only missing afterwards.
    let image = volume_with_a_history();
    let session = while_broken(Rule::FirstBlock, || Session::record(image, start, story()));
    let error = lose_headers(&session, 1).unwrap_err();
    assert!(error.contains("without ["), "{error}");
}

#[test]
#[ignore = "takes many minutes"]
fn many_more_journals_without_headers() {
    lose_headers(&session(story()), 1).unwrap();
    for (number, session) in more_sessions(2000, 60).enumerate() {
        lose_headers(&session, 3).unwrap_or_else(|error| panic!("story {number}: {error}"));
    }
}

/// How many records a repair of the volume writes, whether it says in the journal
/// that it is under way, and what it has found.
fn records_of(raw: &Raw) -> (usize, bool, DuffReport) {
    let disk = CutDisk::new(Contents::new(raw.bytes.clone()));
    let mut volume = Duff::mount(disk.clone(), clock).unwrap();
    let mounted = disk.event_count();
    let report = volume.check(true, &mut |_| {}).unwrap();
    let (mut records, mut says_so) = (0, false);
    for event in &disk.events()[mounted..] {
        if let Event::Write { data, .. } = event {
            records += usize::from(data[4..].starts_with(b"DJRC"));
            says_so |= data[4..].starts_with(b"DJHD") && u32_at(data, 16) & 2 != 0;
        }
    }
    (records, says_so, report)
}

#[test]
fn a_repair_of_many_records_says_that_it_is_under_way() {
    let base = volume_with_much();
    for (index, (name, raw)) in damaged_volumes(&base, &|_| {}).iter().enumerate() {
        let (records, says_so, report) = records_of(raw);
        let counts = [&report.shortened, &report.lost, &report.recovered, &report.renamed].map(|paths| paths.count);
        println!("{name}: {records} records; {counts:?} shorter, lost, recovered, renamed");
        assert_eq!((records > 1, says_so), (index > 0, index > 0), "{name}: {records} records");
        // There is something of the kind that it is called after.
        let least = match *name {
            "one file is lost" => [0, 1, 0, 0],
            "folders are lost" => [0, 0, 4, 0],
            "blocks of nodes, folders and extents" => [1, 2, 0, 0],
            "files that share blocks in a row" => [40, 0, 0, 0],
            "folders that have the blocks of others" => [2, 0, 0, 0],
            "circles" => [0, 0, 12, 0],
            "names" => [0, 0, 0, 40],
            "many kinds at once" => [2, 1, 1, 3],
            TWICE => [0, 0, 4, 0],
            _ => [0; 4],
        };
        assert!(counts.iter().zip(least).all(|(count, least)| *count >= least), "{name}: {report:?}");
    }
}
