//! What is free: the block map and the node map, and how a place is found in
//! them.
//!
//! A new thing gets the free run behind the one that was given out last if it
//! is long enough, or else the longest of the next few. A file that grows goes
//! on behind its end as long as there is room.
//!
//! Blocks that were set free are marked as free at once, but they *wait* until
//! the log was emptied: the journal may have the sum of what was in them, and
//! would no longer count if something else were written there.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::collections::btree_map::Entry;
use alloc::vec::Vec;
use core::ops::Range;

use super::layout::{BLOCK_BYTES, Block, FIRST_FREE_NODE, MAP_BITS, MAP_HEAD, NODES_IN_BLOCK, block_in};
use super::store::{Change, Part, REQUEST_BYTES, Store};
use super::{Duff, Rule, broken};
use crate::FsError;
use crate::block::{BlockDevice, BlockError};
use crate::bytes::u64_at;
use crate::memory::{self, filled, zeros};

/// The two maps.
pub const BLOCKS: usize = 0;
pub const NODES: usize = 1;

const WORDS: u32 = MAP_BITS / 64;
const ALL: u64 = u64::MAX;
/// How many free runs are looked at before the longest of them is taken.
const CANDIDATES: usize = 64;

/// So many blocks are kept aside: whoever writes files gets none of them. A repair can have to
/// make a folder again, and with it `/Recovered` and more places in the folders these are in;
/// without a free block a full volume could not be repaired. And something can still be
/// removed when nothing fits on the volume any more.
pub const BLOCKS_ASIDE: u32 = 8;
/// The same of the nodes, for `/Recovered`.
pub const NODES_ASIDE: u32 = 1;

/// The bits of a block of a map, 64 at a time: the lowest one comes first.
fn word(block: &Block, index: u32) -> u64 {
    u64_at(block, MAP_HEAD + index as usize * 8)
}

/// Sets or clears the bits of a range. Says whether each of them was as it
/// had to be before: the other way round.
pub fn fill(block: &mut Block, bits: Range<u32>, value: bool) -> bool {
    let mut as_expected = true;
    let mut at = bits.start;
    while at < bits.end {
        let within = at % 64;
        let count = (64 - within).min(bits.end - at);
        let mask = ALL >> (64 - count) << within;
        let old = word(block, at / 64);
        as_expected &= old & mask == if value { 0 } else { mask };
        let new = if value { old | mask } else { old & !mask };
        let place = MAP_HEAD + (at / 64) as usize * 8;
        block[place..place + 8].copy_from_slice(&new.to_le_bytes());
        at += count;
    }
    as_expected
}

/// The first bit of a range that is set (`value`), or the first that is not.
pub fn find(block: &Block, bits: Range<u32>, value: bool) -> Option<u32> {
    let mut at = bits.start;
    while at < bits.end {
        let used = word(block, at / 64);
        let wanted = if value { used } else { !used } >> (at % 64);
        let left = (64 - at % 64).min(bits.end - at);
        let skipped = wanted.trailing_zeros().min(left);
        at += skipped;
        if skipped < left {
            return Some(at);
        }
    }
    None
}

fn free_bits(block: &Block) -> u16 {
    (0..WORDS).map(|index| word(block, index).count_zeros()).sum::<u32>() as u16
}

/// The parts of a run that lie in one block of the map each: the block, and
/// the bits there.
pub fn by_map_block(start: u32, count: u32) -> impl Iterator<Item = (u32, Range<u32>)> {
    let end = start + count;
    (start / MAP_BITS..end.div_ceil(MAP_BITS)).map(move |index| {
        let first = index * MAP_BITS;
        (index, start.max(first) - first..end.min(first.saturating_add(MAP_BITS)) - first)
    })
}

/// What is known about both maps without reading them.
#[derive(Default)]
pub struct Space {
    /// How many are free in each block of the two maps, with those that wait.
    free: [Vec<u16>; 2],
    /// And in all of each.
    total: [u32; 2],
    /// The blocks that wait: bits, by the block of the block map.
    waiting: BTreeMap<u32, Box<Block>>,
    waiting_blocks: u32,
    /// Where the search for a free block begins.
    next: u32,
}

impl Space {
    /// How many blocks are free for whoever writes files.
    pub fn free_blocks(&self) -> u32 {
        self.total[BLOCKS].saturating_sub(BLOCKS_ASIDE)
    }

    /// How many more files and folders there can be.
    pub fn free_nodes(&self) -> u32 {
        self.total[NODES].saturating_sub(NODES_ASIDE)
    }

    pub fn is_any_waiting(&self) -> bool {
        self.waiting_blocks > 0
    }

    /// The log is empty: nobody has to wait any more.
    pub fn end_waiting(&mut self) {
        self.waiting.clear();
        self.waiting_blocks = 0;
    }

    /// Takes over what a change that counts has done.
    pub fn apply(&mut self, change: &mut Change) {
        for (which, more) in change.more_free.iter().enumerate() {
            for (&index, &more) in more {
                let free = &mut self.free[which][index as usize];
                *free = free.wrapping_add_signed(more as i16);
                self.total[which] = self.total[which].wrapping_add_signed(more);
            }
        }
        for (index, freed) in core::mem::take(&mut change.freed) {
            match self.waiting.entry(index) {
                Entry::Vacant(place) => drop(place.insert(freed)),
                Entry::Occupied(mut waiting) => {
                    waiting.get_mut().iter_mut().zip(&freed[..]).for_each(|(waiting, freed)| *waiting |= freed);
                }
            }
        }
        self.waiting_blocks += change.freed_blocks;
    }
}

/// The next run of blocks from `from` up to `end` that are free and need not
/// wait. It is cut off at `want` blocks.
fn next_run<D: BlockDevice>(
    store: &mut Store<D>,
    space: &Space,
    change: &Change,
    from: u32,
    end: u32,
    want: u32,
) -> Result<Option<(u32, u32)>, FsError> {
    let mut run: Option<(u32, u32)> = None;
    let mut at = from;
    while at < end {
        let index = at / MAP_BITS;
        let first = index * MAP_BITS;
        let stop = first.saturating_add(MAP_BITS).min(end);
        let more = change.more_free[BLOCKS].get(&index).copied().unwrap_or(0);
        if space.free[BLOCKS][index as usize] as i32 + more <= 0 {
            if run.is_some() {
                return Ok(run);
            }
            at = stop;
            continue;
        }
        let map = store.view(change, store.layout.block_map + index, Part::Map(BLOCKS))?;
        let waiting = if broken(Rule::Waiting) { None } else { space.waiting.get(&index) };
        let freed = if broken(Rule::Waiting) { None } else { change.freed.get(&index) };
        while at < stop {
            let bit = at - first;
            let mut used = word(map, bit / 64);
            for others in [waiting, freed].into_iter().flatten() {
                used |= word(others, bit / 64);
            }
            // From here to the end of the word, or of the search.
            let left = (64 - bit % 64).min(stop - at);
            let used = used >> (bit % 64);
            match &mut run {
                None => {
                    let skipped = (!used).trailing_zeros().min(left);
                    at += skipped;
                    if skipped < left {
                        run = Some((at, 0));
                    }
                }
                Some((_, length)) => {
                    let free = used.trailing_zeros().min(left);
                    *length += free;
                    at += free;
                    if *length >= want {
                        *length = want;
                        return Ok(run);
                    }
                    if free < left {
                        return Ok(run);
                    }
                }
            }
        }
    }
    Ok(run)
}

impl<D: BlockDevice> Duff<D> {
    /// Counts what is free. A block of a map that is damaged has nothing free;
    /// that there was one is the error that comes back.
    pub(super) fn count_free(&mut self) -> Result<(), FsError> {
        let layout = self.store.layout;
        self.space.next = layout.data;
        let mut damage = Ok(());
        let mut buffer = zeros(REQUEST_BYTES)?;
        for (which, start, blocks) in
            [(BLOCKS, layout.block_map, layout.block_map_blocks), (NODES, layout.node_map, layout.node_map_blocks)]
        {
            let mut counts = filled(0, blocks as usize)?;
            let mut number = start;
            while number < start + blocks {
                let length = ((start + blocks - number) as usize * BLOCK_BYTES).min(REQUEST_BYTES);
                self.read_maps(number, &mut buffer[..length])?;
                for block in buffer[..length].as_chunks::<BLOCK_BYTES>().0 {
                    match self.store.count_in(which, number, block) {
                        Ok(free) => counts[(number - start) as usize] = free,
                        Err(error) => damage = Err(error),
                    }
                    number += 1;
                }
            }
            self.space.total[which] = counts.iter().map(|free| *free as u32).sum();
            self.space.free[which] = counts;
        }
        damage
    }

    /// Reads blocks of a map. If the disk cannot, it may be for one that was
    /// being written to its place when the power went. The journal has that one:
    /// it is in memory, and written once more it can be read again.
    fn read_maps(&mut self, first: u32, buffer: &mut [u8]) -> Result<(), BlockError> {
        if self.store.read_blocks(first, buffer).is_err() {
            for (number, block) in (first..).zip(buffer.chunks_mut(BLOCK_BYTES)) {
                if self.store.away(number).is_none() {
                    self.store.read_blocks(number, block)?;
                }
            }
        }
        Ok(())
    }

    /// Takes `want` free blocks, in as few runs as can be found soon. With
    /// `goal`, the first of them is that block if it is free.
    pub(super) fn allocate(
        &mut self,
        change: &mut Change,
        goal: Option<u32>,
        want: u32,
    ) -> Result<Vec<(u32, u32)>, FsError> {
        let mut runs = Vec::new();
        if want == 0 {
            return Ok(runs);
        }
        self.make_available(change, want)?;
        let mut left = want;
        if let Some(goal) = goal.filter(|goal| self.store.layout.is_data(*goal, 1)) {
            let end = goal.saturating_add(left).min(self.store.layout.data_blocks().end);
            if let Some((start, blocks)) = next_run(&mut self.store, &self.space, change, goal, end, left)?
                && start == goal
            {
                self.take_run(change, start, blocks)?;
                memory::push(&mut runs, (start, blocks))?;
                left -= blocks;
            }
        }
        while left > 0 {
            let (start, blocks) = self.find_run(change, left, CANDIDATES)?.ok_or(FsError::NoSpace)?;
            self.take_run(change, start, blocks)?;
            memory::push(&mut runs, (start, blocks))?;
            left -= blocks;
        }
        Ok(runs)
    }

    /// Takes `want` blocks that follow one another.
    pub(super) fn allocate_in_one_piece(&mut self, change: &mut Change, want: u32) -> Result<(u32, u32), FsError> {
        self.make_available(change, want)?;
        let mut run = self.find_run(change, want, usize::MAX)?;
        if run.is_none_or(|(_, blocks)| blocks < want) && self.space.is_any_waiting() {
            self.empty_log()?;
            run = self.find_run(change, want, usize::MAX)?;
        }
        let (start, blocks) = run.filter(|(_, blocks)| *blocks == want).ok_or(FsError::NoSpace)?;
        self.take_run(change, start, blocks)?;
        Ok((start, blocks))
    }

    /// Sees to it that there are `want` free blocks that need not wait, if
    /// there are as many at all.
    fn make_available(&mut self, change: &Change, want: u32) -> Result<(), FsError> {
        let taken: i64 = change.more_free[BLOCKS].values().map(|more| *more as i64).sum();
        // What this change sets free is not for this change.
        let aside = if change.takes_all { 0 } else { BLOCKS_ASIDE as i64 };
        let free = self.space.total[BLOCKS] as i64 + taken - change.freed_blocks as i64 - aside;
        if free < want as i64 {
            return Err(FsError::NoSpace);
        }
        if free - (self.space.waiting_blocks as i64) < want as i64 && !broken(Rule::Waiting) {
            self.empty_log()?;
        }
        Ok(())
    }

    /// The first free run that is long enough, from where the last one was
    /// given out, or the longest of the first few.
    fn find_run(&mut self, change: &Change, want: u32, candidates: usize) -> Result<Option<(u32, u32)>, FsError> {
        let data = self.store.layout.data_blocks();
        let begin = if data.contains(&self.space.next) { self.space.next } else { data.start };
        let mut best: Option<(u32, u32)> = None;
        let mut seen = 0;
        // The run that goes across the beginning may be the one.
        let end = begin.saturating_add(want - 1).min(data.end);
        for part in [begin..data.end, data.start..end] {
            let mut at = part.start;
            while seen < candidates
                && let Some((start, blocks)) = next_run(&mut self.store, &self.space, change, at, part.end, want)?
            {
                if best.is_none_or(|(_, longest)| blocks > longest) {
                    best = Some((start, blocks));
                }
                if blocks == want {
                    return Ok(best);
                }
                at = start + blocks;
                seen += 1;
            }
        }
        Ok(best)
    }

    fn take_run(&mut self, change: &mut Change, start: u32, blocks: u32) -> Result<(), FsError> {
        for (index, bits) in by_map_block(start, blocks) {
            let count = bits.len() as i32;
            let map = self.store.image(change, self.store.layout.block_map + index, Part::Map(BLOCKS))?;
            fill(map, bits, true);
            *change.more_free[BLOCKS].entry(index).or_default() -= count;
        }
        self.space.next = start + blocks;
        // What was in them before they were set free may still be in memory.
        self.store.forget_all(start, blocks);
        Ok(())
    }

    /// Gives blocks back, which must be in use.
    pub(super) fn free_run(&mut self, change: &mut Change, start: u32, blocks: u32) -> Result<(), FsError> {
        for (index, bits) in by_map_block(start, blocks) {
            let count = bits.len() as u32;
            let map = self.store.image(change, self.store.layout.block_map + index, Part::Map(BLOCKS))?;
            if !fill(map, bits.clone(), false) {
                return Err(FsError::Corrupt("a block that is in use is marked as free"));
            }
            fill(block_in(&mut change.freed, index)?, bits, true);
            change.freed_blocks += count;
            *change.more_free[BLOCKS].entry(index).or_default() += count as i32;
        }
        Ok(())
    }

    /// Takes the free node with the lowest number, so that those in use stay
    /// close together. Its place holds nothing but zeros afterwards.
    pub(super) fn take_node(&mut self, change: &mut Change) -> Result<u32, FsError> {
        let layout = self.store.layout;
        let taken: i64 = change.more_free[NODES].values().map(|more| *more as i64).sum();
        if self.space.total[NODES] as i64 + taken <= NODES_ASIDE as i64 {
            return Err(FsError::TooManyFiles);
        }
        let more = |index: u32| change.more_free[NODES].get(&index).copied().unwrap_or(0);
        let index = (0..layout.node_map_blocks)
            .find(|index| self.space.free[NODES][*index as usize] as i32 + more(*index) > 0)
            .ok_or(FsError::TooManyFiles)?;
        let map = self.store.image(change, layout.node_map + index, Part::Map(NODES))?;
        let at = (0..WORDS)
            .find_map(|at| Some(word(map, at)).filter(|used| *used != ALL).map(|used| at * 64 + used.trailing_ones()))
            .ok_or(FsError::Corrupt("node map"))?;
        // More than can be numbered if a map says that nodes behind the last one
        // are free.
        let node = (index * MAP_BITS).saturating_add(at);
        if !(FIRST_FREE_NODE..layout.nodes).contains(&node) {
            return Err(FsError::Corrupt("node map"));
        }
        // The nodes that share a block share a byte of the map as well.
        let alone = map[MAP_HEAD + (at / 8) as usize] == 0;
        fill(map, at..at + 1, true);
        *change.more_free[NODES].entry(index).or_default() -= 1;
        let (block, place) = layout.node_place(node);
        if alone && !change.images.contains_key(&block) {
            // None of the nodes of this block is in use, so there may never
            // have been any: what is there is not to be read.
            self.store.new_image(change, block, Part::Nodes)?;
        } else {
            let nodes = self.store.image(change, block, Part::Nodes)?;
            nodes[place..place + BLOCK_BYTES / NODES_IN_BLOCK as usize].fill(0);
        }
        Ok(node)
    }

    /// Marks a node as free.
    pub(super) fn free_node(&mut self, change: &mut Change, node: u32) -> Result<(), FsError> {
        let (index, bit) = (node / MAP_BITS, node % MAP_BITS);
        let map = self.store.image(change, self.store.layout.node_map + index, Part::Map(NODES))?;
        if !fill(map, bit..bit + 1, false) {
            return Err(FsError::Corrupt("a node that is in use is marked as free"));
        }
        *change.more_free[NODES].entry(index).or_default() += 1;
        Ok(())
    }
}

impl<D: BlockDevice> Store<D> {
    /// How many are free in a block of a map that was read, or in the one that
    /// is in memory in its place.
    fn count_in(&self, which: usize, number: u32, block: &Block) -> Result<u16, FsError> {
        if let Some(away) = self.away(number) {
            return Ok(free_bits(away));
        }
        if !self.id.is_whole(number, block) {
            return Err(FsError::Corrupt(if which == BLOCKS { "block map" } else { "node map" }));
        }
        Ok(free_bits(block))
    }
}

#[cfg(test)]
mod tests {
    use super::super::layout::empty_block;
    use super::super::tests::{Rng, clock, new_volume};
    use super::*;
    use crate::block::MemoryDisk;

    #[test]
    fn bits_are_set_and_cleared() {
        let mut block = empty_block().unwrap();
        let mut plain = vec![false; MAP_BITS as usize];
        let ranges = [(0, 1), (0, 64), (63, 65), (5, 9), (64, 128), (100, 300), (32_639, 32_640), (0, 32_640), (7, 7)];
        for (value, (start, end)) in [true, false].into_iter().cycle().zip(ranges.into_iter().cycle().take(100)) {
            let there = plain[start as usize..end as usize].iter().all(|bit| *bit != value);
            assert_eq!(fill(&mut block, start..end, value), there, "{start}..{end}");
            plain[start as usize..end as usize].fill(value);
            for (index, expected) in plain.iter().enumerate() {
                assert_eq!(block[MAP_HEAD + index / 8] >> (index % 8) & 1 != 0, *expected);
            }
            assert_eq!(free_bits(&block) as usize, plain.iter().filter(|bit| !**bit).count());
            for (start, end) in ranges {
                for value in [true, false] {
                    let there = (start..end).find(|index| plain[*index as usize] == value);
                    assert_eq!(find(&block, start..end, value), there, "{start}..{end}");
                }
            }
        }
        assert!(block[..MAP_HEAD].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn runs_are_cut_where_a_block_of_the_map_ends() {
        let parts = |start, count| by_map_block(start, count).collect::<Vec<_>>();
        assert_eq!(parts(5, 3), [(0, 5..8)]);
        assert_eq!(parts(32_639, 2), [(0, 32_639..32_640), (1, 0..1)]);
        assert_eq!(parts(32_640, 65_280), [(1, 0..32_640), (2, 0..32_640)]);
        assert_eq!(parts(u32::MAX - 10, 10), [(131_586, 245..255)]);
    }

    /// What a block is, in a model that has one of these for each of them.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Is {
        Free,
        Used,
        Waiting,
    }

    #[test]
    fn blocks_are_given_out_that_are_free() {
        // Three blocks of the map, most of them taken by something that stays.
        const BLOCKS: u32 = 70_000;
        let mut volume = Duff::mount(MemoryDisk::from_vec(new_volume(BLOCKS as u64)), clock).unwrap();
        let data = volume.store.layout.data_blocks();
        let mut model = vec![Is::Used; BLOCKS as usize];
        model[data.start as usize + 1..data.end as usize].fill(Is::Free);
        let mut dice = Rng::new(11);
        let mut taken: Vec<(u32, u32)> = Vec::new();
        volume.begin().unwrap();
        for part in [data.start + 1..20_000, 20_300..52_000, 53_000..data.end - 200] {
            let mut change = Change::default();
            volume.take_run(&mut change, part.start, part.end - part.start).unwrap();
            model[part.start as usize..part.end as usize].fill(Is::Used);
            volume.commit(change, None).unwrap();
        }

        let (mut full, mut waited) = (0, 0);
        for _ in 0..4000 {
            let epoch = volume.journal.moment() >> 12;
            let mut change = Change { takes_all: true, ..Change::default() };
            let mut now = Vec::new();
            // Something is set free, and something is taken in the same change.
            for _ in 0..dice.below(3).min(taken.len()) {
                let (start, blocks) = taken.swap_remove(dice.below(taken.len()));
                volume.free_run(&mut change, start, blocks).unwrap();
                now.push((start, blocks));
            }
            let most = if dice.chance(25) { 700 } else { 60 };
            let want = 1 + dice.below(most) as u32;
            let free = model.iter().filter(|is| **is != Is::Used).count();
            let goal = dice.chance(50).then(|| 20_000 + dice.below(400) as u32);
            let in_one_piece = dice.chance(20);
            let runs = match in_one_piece {
                true => volume.allocate_in_one_piece(&mut change, want).map(|run| vec![run]),
                false => volume.allocate(&mut change, goal, want),
            };
            if volume.journal.moment() >> 12 != epoch {
                waited += 1;
                model.iter_mut().filter(|is| **is == Is::Waiting).for_each(|is| *is = Is::Free);
            }
            let Ok(runs) = runs else {
                assert_eq!(runs, Err(FsError::NoSpace));
                full += 1;
                let longest = model.split(|is| *is != Is::Free).map(<[Is]>::len).max().unwrap();
                assert!(if in_one_piece { longest < want as usize } else { free < want as usize });
                // Nothing has happened: what was set free is still there.
                taken.extend(now);
                continue;
            };
            assert_eq!(runs.iter().map(|(_, blocks)| blocks).sum::<u32>(), want);
            if let Some(goal) = goal.filter(|goal| !in_one_piece && model[*goal as usize] == Is::Free) {
                assert_eq!(runs[0].0, goal);
            }
            for (start, blocks) in &runs {
                let range = *start as usize..(start + blocks) as usize;
                assert!(model[range.clone()].iter().all(|is| *is == Is::Free), "{start}, {blocks}");
                model[range].fill(Is::Used);
            }
            for (start, blocks) in now {
                model[start as usize..(start + blocks) as usize].fill(Is::Waiting);
            }
            taken.extend(runs);
            volume.commit(change, None).unwrap();
            if volume.journal.moment() & 0xFFF == 0 {
                model.iter_mut().filter(|is| **is == Is::Waiting).for_each(|is| *is = Is::Free);
            }
            let free = model.iter().filter(|is| **is != Is::Used).count();
            assert_eq!(volume.space.total[super::BLOCKS] as usize, free);
        }
        assert!(full > 100 && waited > 20, "{full} times full, {waited} times emptied for room");
        // The counts are those of the map.
        volume.empty_log().unwrap();
        let (total, free) = (volume.space.total, volume.space.free.clone());
        volume.count_free().unwrap();
        assert_eq!((volume.space.total, &volume.space.free), (total, &free));
    }
}
