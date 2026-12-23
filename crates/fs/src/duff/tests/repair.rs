//! Power cuts in the middle of a repair, and journals without their headers.
//!
//! A repair writes as few records as the log has room for. Here it has to make
//! do with a few blocks for each ([`MOST_IMAGES`]), so that it is many records,
//! and the power goes in the middle of it, after any request. The next repair has to make of
//! what is left what the first one would have made of the whole: the same files
//! in the same places, with the same names, contents and rights. That repair is
//! cut short as well, now and then.
//!
//! [`MOST_IMAGES`]: crate::duff::check::mend

use std::collections::BTreeMap;

use super::cut::disk::Event;
use super::raw::{BLOWS, Blow, Part, Raw, damage, extents_of, hit};
use super::raw::{CHANGED, EXTENTS, EXTENTS_HERE, FIRST_EXTENT, KIND, PARENT, SIZE};
use super::raw::{put_name, put_u32, u32_at};
use super::*;
use crate::duff::DuffReport;
use crate::{Access, path};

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
}

const SOME: Tried = Tried { every: 5, again: 97 };
const ALL: Tried = Tried { every: 1, again: 211 };

/// Repairs a volume, and lets the power go while that is done. Returns at how
/// many moments.
fn try_repair(damaged: &Raw, tried: Tried) -> Result<usize, String> {
    let before = Contents::new(damaged.bytes.clone());
    let disk = CutDisk::new(before.clone());
    let (expected, mounted) = repaired(&disk)?;
    // What a look at the volume shows as long as nothing was repaired.
    let look = |contents: &Contents| {
        Duff::mount(CutDisk::new(contents.clone()), clock).map_err(|error| error.to_string())
    };
    let unrepaired = all_of(&mut look(&before)?);
    let is_right = |cut: &cut::disk::Cut, found: &All| {
        let error = || format!("{cut}: {}", difference(&expected.tree, &found.tree));
        if *found == expected { Ok(()) } else { Err(error()) }
    };
    let (mut turn, mut count) = (0, 0);
    each_cut(&before, &disk.events(), Order::Any, &mut |cut, left| {
        turn += 1;
        if turn % tried.every != 0 {
            return Ok(());
        }
        count += 1;
        let mut volume = look(&left)?;
        if cut.told > mounted && !volume.needs_check() {
            // Nobody will ask for a repair. So it is over, or nothing at all has
            // happened, which was not noticed before either.
            let found = all_of(&mut volume);
            let is_over = found.as_ref().is_ok_and(|found| *found == expected) && in_order(&left).is_ok();
            if !is_over && found != unrepaired {
                return Err(format!("{cut}: the volume does not say that it is half repaired"));
            }
        }
        let next = CutDisk::new(left.clone());
        let (found, _) = repaired(&next).map_err(|error| format!("{cut}: {error}"))?;
        is_right(cut, &found)?;
        if count % tried.again != 0 {
            return Ok(());
        }
        each_cut(&left, &next.events(), Order::Any, &mut |second, left| {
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

/// Damage of every kind there is a rule for. Each of these is a repair of more
/// than one record, but for the first.
fn damaged_volumes(base: &Raw) -> Vec<(&'static str, Raw)> {
    let numbers = base.numbers();
    let mut dice = Rng::new(21);
    let mut volumes = Vec::new();
    let mut add = |name, change: &mut dyn FnMut(&mut Raw, &mut Rng)| {
        let mut raw = base.clone();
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
    add("the second repair of a volume", &mut |raw, dice| {
        let steps = [
            Step::CreateDir("/recovered".into()),
            Step::Write("/recovered/b".into(), vec![1; 5000]),
            Step::CreateDir(format!("/recovered/folder {}", numbers["/docs"])),
            Step::Write("/recovered/3.txt".into(), Vec::new()),
        ];
        *raw = Raw::new(after_steps(std::mem::take(&mut raw.bytes), &steps));
        for path in ["/docs", "/a", "/crowd"] {
            damage(raw, Part::Node(numbers[path]), Blow::Zeros, dice);
        }
        parent(raw, "/a/b", 2_000_000);
        parent(raw, "/docs/3.txt", 0);
    });
    volumes
}

fn repairs_of_every_kind(tried: Tried) -> usize {
    let mut count = 0;
    for (name, raw) in damaged_volumes(&volume_with_much()) {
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
    for (index, (name, raw)) in damaged_volumes(&base).iter().enumerate() {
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
            "the second repair of a volume" => [0, 0, 4, 0],
            _ => [0; 4],
        };
        assert!(counts.iter().zip(least).all(|(count, least)| *count >= least), "{name}: {report:?}");
    }
}
