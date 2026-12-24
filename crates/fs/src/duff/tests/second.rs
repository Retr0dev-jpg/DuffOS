//! What a power cut has left, read by a second reader before the driver has
//! seen it: the log is as it was, with records that count, records that do not
//! and rubbish of older ones. The reader was made from `docs/DUFFFS.md` by
//! somebody who had not seen the driver (`tests/duff_reader`), so whatever the
//! two find is what the document says.

use duffos_duff_reader::{self as reader, End, Header, Kind, Volume};

use super::cut::disk::{Contents, CutDisk, Order, each_cut};
use super::cut::model::{Node, Tree, difference, try_driver_tree};
use super::cut::Rng;
use super::{more_sessions, session, start, story};
use crate::block::{BlockDevice, SECTOR_SIZE};

/// A disk for the reader, which asks for any bytes and not for sectors.
struct Bytes(CutDisk);

impl reader::Source for Bytes {
    fn bytes(&self) -> u64 {
        self.0.sector_count() * SECTOR_SIZE as u64
    }

    fn read_at(&mut self, at: u64, into: &mut [u8]) -> Result<(), String> {
        let in_front = (at % SECTOR_SIZE as u64) as usize;
        let mut around = vec![0; (in_front + into.len()).next_multiple_of(SECTOR_SIZE)];
        self.0.read(at / SECTOR_SIZE as u64, &mut around).map_err(|error| error.to_string())?;
        into.copy_from_slice(&around[in_front..in_front + into.len()]);
        Ok(())
    }
}

/// What the reader finds on a medium, in which nothing may be wrong.
fn read(left: &Contents) -> Result<(Volume, Tree), String> {
    let mut source = Bytes(CutDisk::new(left.clone()));
    let volume = reader::read(&mut source)?;
    if !volume.faults.is_empty() {
        return Err(format!("the reader finds {}", volume.faults));
    }
    let mut tree = Tree::new();
    for item in volume.tree() {
        let node = match item.node.kind {
            Kind::File => Node::File(volume.contents(&mut source, item.node)?),
            Kind::Folder => Node::Folder,
        };
        tree.insert(item.path.to_lowercase(), (item.node.name.clone(), node));
    }
    Ok((volume, tree))
}

/// The same for a volume that was never damaged. There is nothing on it that is
/// not written as it should be either.
fn read_tidy(left: &Contents) -> Result<(Volume, Tree), String> {
    let (volume, tree) = read(left)?;
    if volume.remarks.is_empty() { Ok((volume, tree)) } else { Err(format!("the reader finds {}", volume.remarks)) }
}

/// Whether this tree is on a medium, and nothing wrong. A repair leaves what does
/// no harm: a number behind the last extent, for one.
pub fn finds(left: &Contents, tree: &Tree) -> Result<(), String> {
    let (_, found) = read(left)?;
    if found == *tree { Ok(()) } else { Err(format!("the reader finds another tree: {}", difference(tree, &found))) }
}

/// How often the log was in which state.
#[derive(Debug, Default)]
struct Seen {
    records: usize,
    torn_records: usize,
    damaged_headers: usize,
    cut_starts: usize,
}

/// Lets both read a medium. Every now and then the start of the driver is cut
/// short as well, and what is left then is still the same.
fn compare(left: &Contents, seen: &mut Seen, cut_again: bool) -> Result<(), String> {
    let (volume, tree) = read_tidy(left)?;
    seen.records += volume.journal.records.len();
    seen.torn_records += usize::from(matches!(volume.journal.end, End::Image { .. } | End::Piece { .. }));
    seen.damaged_headers += usize::from(volume.journal.headers.contains(&Header::Damaged));

    let disk = CutDisk::new(left.clone());
    let mut driver = start(disk.clone())?;
    let events = disk.events();
    let found = try_driver_tree(&mut *driver).map_err(|error| error.to_string())?;
    if found != tree {
        return Err(format!("the driver and the reader differ: {}", difference(&tree, &found)));
    }
    if cut_again {
        each_cut(left, &events, Order::Any, &mut |cut, left| {
            seen.cut_starts += 1;
            let (_, found) = read_tidy(&left).map_err(|error| format!("the start, {cut}: {error}"))?;
            if found == tree { Ok(()) } else { Err(format!("the start, {cut}: {}", difference(&tree, &found))) }
        })?;
    }
    Ok(())
}

fn many(from: u64, count: u64) {
    let mut seen = Seen::default();
    let mut cuts = 0;
    for (number, session) in std::iter::once(session(story())).chain(more_sessions(from, count)).enumerate() {
        session
            .each_cut(Order::Any, &mut |moment, mut left| {
                cuts += 1;
                compare(&left, &mut seen, cuts % 97 == 0)?;
                // What was being written may be neither old nor new. Contents
                // have no second copy, so the driver promises nothing there.
                let data = read_tidy(&left)?.0.superblock.data as u64 * 8;
                if let Some((lba, sectors)) = moment.being_written().filter(|(lba, _)| *lba < data) {
                    let mut dice = Rng::new(cuts);
                    left.write(lba + dice.below(sectors) as u64, &dice.bytes(SECTOR_SIZE));
                    compare(&left, &mut seen, false)?;
                }
                Ok(())
            })
            .unwrap_or_else(|error| panic!("story {number}: {error}"));
    }
    println!("{cuts} cuts, {seen:?}");
    assert!(seen.records > 1000 && seen.torn_records > 100 && seen.damaged_headers > 100 && seen.cut_starts > 100);
}

#[test]
fn a_second_reader_sees_after_a_power_cut_what_the_driver_sees() {
    many(500, 1);
}

#[test]
#[ignore = "takes many minutes"]
fn a_second_reader_sees_after_many_more_power_cuts_what_the_driver_sees() {
    many(2000, 40);
}
