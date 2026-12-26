//! Memory of programs that is moved to the disk (swap): how an entry of a page table says where
//! a page is, which places on the disk are free, and which pages go.
//!
//! # An entry of a page that is away
//!
//! It is not "present", so the processor looks at nothing else in it and stops the program that
//! wants the page. The other bits are the kernel's own then: that the page is away and not
//! missing, what the program may do with it, so that it comes back with the same
//! rights, and the number of its place on the disk, which is called a slot.
//!
//! The number stands inverted where the address of a frame would be. Some processors read what is
//! in the cache at that address before they notice that the entry is not present, and a program could
//! find out what it is ("L1TF"). The first slots would be low addresses, where there is memory.
//! Inverted they are far above all that a computer has.
//!
//! # Which pages go
//!
//! The processor notes in an entry that the page was used. A hand goes round over the pages ([`judge`]):
//! where the mark is, it takes the mark away and goes on, and where it still is not when it comes by the
//! next time, nobody has used the page for a whole round. Only what a program can
//! write to and has for itself goes. Its code and its constants are not worth a write, and mostly
//! others have them as well. The last [`STAY`] pages of every program stay.

/// The bits of an entry that count here, as the processor has them.
const PRESENT: u64 = 1 << 0;
const WRITABLE: u64 = 1 << 1;
const USER: u64 = 1 << 2;
/// Set by the processor whenever it uses the entry.
pub const ACCESSED: u64 = 1 << 5;
const NO_EXECUTE: u64 = 1 << 63;
/// What the processor leaves to the kernel in an entry that is present: the frame belongs to
/// others as well.
pub const SHARED: u64 = 1 << 10;

/// The page is on the disk. In an entry that is present the bit means nothing.
const AWAY: u64 = 1 << 9;
/// The page is full of zeros, and nothing was written to its slot.
const EMPTY: u64 = 1 << 11;
/// What a program may do with a page.
const RIGHTS: u64 = WRITABLE | USER | NO_EXECUTE;
/// Where the number of the slot is.
const NUMBER_SHIFT: u32 = 12;
const NUMBER_BITS: u32 = 40;
const NUMBERS: u64 = (1 << NUMBER_BITS) - 1;
/// How many slots there can be.
pub const MOST_SLOTS: u64 = 1 << (NUMBER_BITS - 1);
/// Where a page is that the disk does not give back. It is no slot, so the one that it was in is given
/// to nobody any more: the disk would lose the next page as well.
pub const LOST: u64 = MOST_SLOTS;

/// A page that is on the disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Away {
    pub slot: u64,
    /// It is full of zeros, and its slot was never written.
    pub is_empty: bool,
    /// The bits of the entry that say what the program may do with it.
    pub rights: u64,
}

/// The entry for a page that is moved to `slot`, which is below [`MOST_SLOTS`], or [`LOST`]. `entry` is
/// the one it has had: the program may do the same with it when it comes back.
pub fn encode(slot: u64, is_empty: bool, entry: u64) -> u64 {
    let empty = if is_empty { EMPTY } else { 0 };
    entry & RIGHTS | AWAY | empty | (!slot & NUMBERS) << NUMBER_SHIFT
}

/// What an entry says about a page that is on the disk. `None` if it is there, or if there is none.
pub fn decode(entry: u64) -> Option<Away> {
    (entry & PRESENT == 0 && entry & AWAY != 0).then_some(Away {
        slot: !(entry >> NUMBER_SHIFT) & NUMBERS,
        is_empty: entry & EMPTY != 0,
        rights: entry & RIGHTS,
    })
}

/// What the hand does with a page that it comes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It is none that could go.
    Stays,
    /// It was used since the hand came by the last time. The mark is taken away.
    Spared,
    /// It goes.
    Goes,
}

/// What is to become of the page with this entry.
pub fn judge(entry: u64) -> Verdict {
    if entry & (PRESENT | WRITABLE | USER) != PRESENT | WRITABLE | USER || entry & SHARED != 0 {
        Verdict::Stays
    } else if entry & ACCESSED != 0 {
        Verdict::Spared
    } else {
        Verdict::Goes
    }
}

/// So many pages that could go stay in memory with every program, however little of it there is.
///
/// A program can only go on if all pages that one instruction wants are there at the same time: where
/// it reads, where it writes, and the stack. If the kernel has taken so much memory that there is none for
/// programs, each page that comes back is one too many, and takes others with it. Without these the
/// program would bring one page back for the other, and never get any further.
pub const STAY: usize = 64;
/// So many stay if it is for others that pages go, and not for one of the program itself. A program that has
/// no more than [`STAY`] and brings one back has one more. It would never keep that one if somebody
/// who makes room for others took it at once.
pub const STAY_FOR_OTHERS: usize = 2 * STAY;

/// Whether the page with this entry is one that could go.
pub fn could_go(entry: u64) -> bool {
    judge(entry) != Verdict::Stays
}

/// How many pages go at once of a program that has `in_memory` there that could: `most`, or as many as
/// there are beside the `stay` that stay.
pub fn going_at_once(in_memory: usize, stay: usize, most: usize) -> usize {
    in_memory.saturating_sub(stay).min(most)
}

/// How many pages behind the one that is wanted come back with it, if they were moved together with
/// it: `entry` is that of the page `distance` further on.
pub fn goes_along(wanted: Away, distance: u64, entry: u64) -> bool {
    // Nothing is saved by bringing pages back that are not read.
    decode(entry).is_some_and(|other| !wanted.is_empty && !other.is_empty && other.slot == wanted.slot + distance)
}

/// When memory is moved out although nobody waits for it, in pages: programs are refused memory when
/// less than `refused` is free, and `kept` is what is kept back for the kernel altogether.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marks {
    /// So much programs leave free as long as other pages can go for the ones they want. When the kernel
    /// wants something large, for a window that becomes larger, say, it does not wait until there is
    /// room.
    pub spare: usize,
    /// It begins when less than this is free.
    pub low: usize,
    /// It goes on until so much is.
    pub high: usize,
}

impl Marks {
    pub fn new(refused: usize, kept: usize) -> Self {
        let and = |more: usize| refused.saturating_add(more);
        Self { spare: and(kept / 4), low: and(kept / 2), high: and(kept) }
    }
}

/// How long somebody goes on waiting for memory that is to be moved out for him.
///
/// As long as that gets anywhere he waits. Only what is moved out for others counts for that. A program that
/// exchanges pages of its own moves as many back in as it moves out, and may do so for hours. Whoever
/// took that for progress would wait as long, for something that never comes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Patience {
    /// How many pages had gone, and how often there was none that could, when it looked the last time
    /// that some had gone, or for the first time.
    seen: Option<(u64, u64)>,
    until: u64,
}

impl Patience {
    /// Whether it is worth waiting a moment more. `moved` pages have been moved out for others so far, and
    /// `fruitless` times there was none that could have been. Without a page going out it lasts `longest`
    /// ticks, of which `now` is the present one.
    pub fn lasts(&mut self, now: u64, longest: u64, moved: u64, fruitless: u64) -> bool {
        match self.seen {
            // A round that was under way already may have gone past what can go by now.
            Some((before, vain)) if before == moved => now < self.until && fruitless <= vain + 1,
            _ => {
                self.seen = Some((moved, fruitless));
                self.until = now + longest;
                true
            }
        }
    }
}

/// Which slots are free: one bit for each, over memory of the caller. A bit that is set is a slot
/// that is taken.
pub struct SlotMap<W> {
    words: W,
    slots: u64,
    free: u64,
    /// The word in which the next search begins.
    hint: usize,
}

/// Slots in a word.
const WORD: u64 = u64::BITS as u64;

impl<W: AsRef<[u64]> + AsMut<[u64]>> SlotMap<W> {
    /// How many words a map of so many slots needs.
    pub const fn words_for(slots: u64) -> u64 {
        slots.div_ceil(WORD)
    }

    /// A map of `slots` slots that are all free, or of as many as there is room for in `words`.
    pub fn new(mut words: W, slots: u64) -> Self {
        let room = words.as_ref().len() as u64 * WORD;
        let slots = slots.min(room).min(MOST_SLOTS);
        for (index, word) in words.as_mut().iter_mut().enumerate() {
            // What is behind the last slot is taken for good.
            let below = slots.saturating_sub(index as u64 * WORD);
            *word = if below >= WORD { 0 } else { u64::MAX << below };
        }
        Self { words, slots, free: slots, hint: 0 }
    }

    pub fn slots(&self) -> u64 {
        self.slots
    }

    pub fn free_slots(&self) -> u64 {
        self.free
    }

    /// Takes up to `wanted` slots that follow each other: the number of the first, and how many they are.
    /// Pages that lie next to each other are written and read at once, so a longer run a little further on
    /// is better than a short one here. It goes on where it was the last time. `None` if no slot is free.
    pub fn take_run(&mut self, wanted: usize) -> Option<(u64, usize)> {
        /// How many words are looked at before a run that is too short will do.
        const LOOK: usize = 512;
        let words = self.words.as_ref();
        if self.free == 0 || wanted == 0 {
            return None;
        }
        let wanted = wanted as u64;
        let mut best = (0, 0);
        // The run that goes on in the next word.
        let mut run = (0, 0);
        // Twice, because the search may begin in the middle of a run.
        for step in 0..2 * words.len() {
            let index = (self.hint + step) % words.len();
            if index == 0 {
                // No run goes from the end over to the beginning.
                run = (0, 0);
            }
            let base = index as u64 * WORD;
            let word = words[index];
            let mut bit = 0;
            while bit < WORD {
                let rest = word >> bit;
                if rest & 1 != 0 {
                    run = (0, 0);
                    bit += u64::from(rest.trailing_ones());
                    continue;
                }
                let length = u64::from(rest.trailing_zeros()).min(WORD - bit);
                run = if run.1 == 0 { (base + bit, length) } else { (run.0, run.1 + length) };
                if run.1 > best.1 {
                    best = run;
                }
                if best.1 >= wanted {
                    break;
                }
                bit += length;
            }
            if best.1 >= wanted || best.1 != 0 && step + 1 >= LOOK {
                break;
            }
        }
        let (first, length) = (best.0, best.1.min(wanted));
        let words = self.words.as_mut();
        for slot in first..first + length {
            words[(slot / WORD) as usize] |= 1 << (slot % WORD);
        }
        self.free -= length;
        self.hint = ((first + length) / WORD) as usize % words.len();
        Some((first, length as usize))
    }

    /// Gives a slot back. Returns `false`, and nothing is changed, if it is none or was free already.
    pub fn free(&mut self, slot: u64) -> bool {
        let (index, bit) = ((slot / WORD) as usize, 1 << (slot % WORD));
        if slot >= self.slots || self.words.as_ref()[index] & bit == 0 {
            return false;
        }
        self.words.as_mut()[index] &= !bit;
        self.free += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use std::vec;
    use std::vec::Vec;

    use super::*;

    const DATA: u64 = PRESENT | WRITABLE | USER | NO_EXECUTE;

    #[test]
    fn a_page_comes_back_as_it_went() {
        for slot in [0, 1, 2, 511, 0x1234_5678, MOST_SLOTS - 1, LOST] {
            for is_empty in [false, true] {
                for bits in 0..8 {
                    let given = |bit: u64, right| if bits & bit != 0 { right } else { 0 };
                    let rights = given(1, WRITABLE) | given(2, USER) | given(4, NO_EXECUTE);
                    let frame = 0x000F_ABCD_1234_5000;
                    let entry = encode(slot, is_empty, frame | rights | PRESENT | ACCESSED | 1 << 6);
                    assert_eq!(decode(entry), Some(Away { slot, is_empty, rights }));
                    assert_eq!(entry & PRESENT, 0);
                    // No computer has memory there.
                    assert!(entry & 0x000F_FFFF_FFFF_F000 >= 1 << 50);
                    // Nothing of what was there before is left in it.
                    assert_eq!(entry & (ACCESSED | 1 << 6 | SHARED), 0);
                }
            }
        }
    }

    #[test]
    fn what_is_there_or_missing_is_not_away() {
        assert_eq!(decode(0), None);
        assert_eq!(decode(0x5000 | DATA), None);
        // The bit is free for the processor in an entry that is present.
        assert_eq!(decode(0x5000 | DATA | AWAY), None);
    }

    #[test]
    fn the_address_in_an_entry_is_memory_that_no_computer_has() {
        // As many slots as fit on a disk of 16 TiB.
        for slot in [0, 1, 1 << 20, 1 << 32] {
            let address = encode(slot, false, DATA) & 0x000F_FFFF_FFFF_F000;
            assert!(address >= 1 << 51, "slot {slot} leads to {address:#x}");
        }
    }

    #[test]
    fn only_data_of_the_program_alone_goes_and_only_if_it_was_not_used() {
        assert_eq!(judge(0x5000 | DATA), Verdict::Goes);
        assert_eq!(judge(0x5000 | DATA & !NO_EXECUTE), Verdict::Goes);
        assert_eq!(judge(0x5000 | DATA | ACCESSED), Verdict::Spared);
        // Code and constants, what others have as well, what is not there, and what is away already.
        assert_eq!(judge(0x5000 | DATA & !WRITABLE), Verdict::Stays);
        assert_eq!(judge(0x5000 | DATA | SHARED), Verdict::Stays);
        assert_eq!(judge(0x5000 | DATA & !USER), Verdict::Stays);
        assert_eq!(judge(0), Verdict::Stays);
        assert_eq!(judge(encode(7, false, DATA)), Verdict::Stays);
        assert_eq!(judge(encode(7, true, DATA)), Verdict::Stays);
        assert!(could_go(0x5000 | DATA) && could_go(0x5000 | DATA | ACCESSED));
        assert!(!could_go(0x5000 | DATA | SHARED) && !could_go(encode(7, false, DATA)) && !could_go(0));
    }

    #[test]
    fn a_program_keeps_as_many_pages_as_it_needs_to_go_on() {
        assert_eq!(going_at_once(STAY + 100, STAY, 16), 16);
        assert_eq!(going_at_once(STAY + 16, STAY, 16), 16);
        assert_eq!(going_at_once(STAY + 3, STAY, 16), 3);
        assert_eq!(going_at_once(STAY, STAY, 16), 0);
        assert_eq!(going_at_once(0, STAY, 1), 0);
        // One that comes back is the next to go for another one of the program, and not for others.
        assert_eq!(going_at_once(STAY + 1, STAY, 1), 1);
        assert_eq!(going_at_once(STAY + 1, STAY_FOR_OTHERS, 16), 0);
    }

    #[test]
    fn a_page_that_is_used_between_two_rounds_stays() {
        // Ten pages, of which the third and the last are used all the time.
        let mut entries = [0x5000 | DATA | ACCESSED; 10];
        let mut gone = Vec::new();
        for _ in 0..3 {
            for (index, entry) in entries.iter_mut().enumerate() {
                match judge(*entry) {
                    Verdict::Stays => {}
                    Verdict::Spared => *entry &= !ACCESSED,
                    Verdict::Goes => {
                        gone.push(index);
                        *entry = encode(index as u64, false, *entry);
                    }
                }
            }
            entries[2] |= ACCESSED;
            entries[9] |= ACCESSED;
        }
        assert_eq!(gone, [0, 1, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn what_went_together_comes_back_together() {
        let wanted = Away { slot: 40, is_empty: false, rights: 0 };
        assert!(goes_along(wanted, 1, encode(41, false, DATA)));
        assert!(goes_along(wanted, 7, encode(47, false, DATA)));
        assert!(!goes_along(wanted, 1, encode(42, false, DATA)));
        assert!(!goes_along(wanted, 1, encode(39, false, DATA)));
        assert!(!goes_along(wanted, 1, 0x5000 | DATA));
        assert!(!goes_along(wanted, 1, 0));
        // Nothing is read for a page of zeros.
        assert!(!goes_along(wanted, 1, encode(41, true, DATA)));
        assert!(!goes_along(Away { is_empty: true, ..wanted }, 1, encode(41, true, DATA)));
    }

    #[test]
    fn moving_out_begins_before_programs_are_refused_memory() {
        let marks = Marks::new(1000, 1600);
        assert_eq!(marks, Marks { spare: 1400, low: 1800, high: 2600 });
        // Before it is known how much is kept back nothing is moved.
        let never = usize::MAX;
        assert_eq!(Marks::new(never, 0), Marks { spare: never, low: never, high: never });
    }

    #[test]
    fn whoever_waits_goes_on_as_long_as_pages_go_out_for_others() {
        let mut patience = Patience::default();
        // The first look is always worth it, whatever was before.
        assert!(patience.lasts(1000, 100, 7, 40));
        assert!(patience.lasts(1099, 100, 7, 40));
        // Something has gone: from here on it lasts as long again.
        assert!(patience.lasts(1100, 100, 8, 40));
        assert!(patience.lasts(1199, 100, 8, 40));
        assert!(!patience.lasts(1200, 100, 8, 40));

        // Two rounds without a page that could go, the first of which may have been under way.
        let mut patience = Patience::default();
        assert!(patience.lasts(1000, 100, 7, 40));
        assert!(patience.lasts(1001, 100, 7, 41));
        assert!(!patience.lasts(1002, 100, 7, 42));
        // Unless some have gone in between.
        let mut patience = Patience::default();
        assert!(patience.lasts(1000, 100, 7, 40));
        assert!(patience.lasts(1001, 100, 9, 41));
        assert!(patience.lasts(1002, 100, 9, 42));
        assert!(!patience.lasts(1003, 100, 9, 43));
    }

    fn map(slots: u64) -> SlotMap<Vec<u64>> {
        SlotMap::new(vec![0x5555; SlotMap::<Vec<u64>>::words_for(slots) as usize], slots)
    }

    #[test]
    fn slots_are_handed_out_one_after_the_other() {
        let mut map = map(100);
        assert_eq!((map.slots(), map.free_slots()), (100, 100));
        assert_eq!(map.take_run(16), Some((0, 16)));
        // It looks from the word on in which it was, so nothing is left out.
        assert_eq!(map.take_run(16), Some((16, 16)));
        assert_eq!(map.take_run(60), Some((32, 60)));
        // What is left is shorter than what is wanted.
        assert_eq!(map.take_run(16), Some((92, 8)));
        assert_eq!(map.free_slots(), 0);
        assert_eq!(map.take_run(1), None);
        assert_eq!(map.take_run(0), None);
    }

    #[test]
    fn a_long_run_further_on_is_better_than_a_short_one() {
        let mut map = map(256);
        assert_eq!(map.take_run(128), Some((0, 128)));
        for slot in [3, 4, 5, 70, 72, 73] {
            assert!(map.free(slot));
        }
        assert_eq!(map.take_run(16), Some((128, 16)));
        assert_eq!(map.take_run(112), Some((144, 112)));
        // Now only the short ones are there, the longest first.
        assert_eq!(map.take_run(16), Some((3, 3)));
        assert_eq!(map.take_run(16), Some((72, 2)));
        assert_eq!(map.take_run(16), Some((70, 1)));
        assert_eq!(map.take_run(16), None);
    }

    #[test]
    fn a_slot_comes_back_once() {
        let mut map = map(65);
        assert_eq!(map.take_run(65), Some((0, 65)));
        assert!(map.free(64));
        assert!(!map.free(64));
        // Behind the last one, in the same word and in none.
        assert!(!map.free(65));
        assert!(!map.free(127));
        assert!(!map.free(128));
        assert!(!map.free(u64::MAX));
        assert_eq!(map.free_slots(), 1);
        assert_eq!(map.take_run(2), Some((64, 1)));
    }

    #[test]
    fn a_map_without_room_has_no_slots() {
        let mut empty = SlotMap::new(Vec::new(), 100);
        assert_eq!((empty.slots(), empty.take_run(1), empty.free(0)), (0, None, false));
        let mut short = SlotMap::new(vec![0; 1], 100);
        assert_eq!((short.slots(), short.take_run(100)), (64, Some((0, 64))));
    }

    /// Against a list of what is taken, with numbers that look like chance.
    #[test]
    fn it_does_what_a_simple_list_does() {
        const SLOTS: usize = 700;
        let mut map = map(SLOTS as u64);
        let mut taken = [false; SLOTS];
        let mut number = 0x2545_F491_4F6C_DD1Du64;
        let mut next = |below: usize| {
            number ^= number << 13;
            number ^= number >> 7;
            number ^= number << 17;
            (number % below as u64) as usize
        };
        for _ in 0..20_000 {
            if next(2) == 0 {
                let wanted = 1 + next(40);
                let run = map.take_run(wanted);
                let longest = taken.split(|&is_taken| is_taken).map(<[bool]>::len).max().unwrap_or(0);
                match run {
                    // The map is small enough for all of it to be looked at.
                    Some((first, count)) => {
                        assert_eq!(count, longest.min(wanted));
                        let places = &mut taken[first as usize..first as usize + count];
                        assert!(places.iter().all(|&is_taken| !is_taken));
                        places.fill(true);
                    }
                    None => assert_eq!(longest, 0),
                }
            } else {
                for _ in 0..next(60) {
                    let slot = next(SLOTS);
                    assert_eq!(map.free(slot as u64), taken[slot]);
                    taken[slot] = false;
                }
            }
            assert_eq!(map.free_slots() as usize, taken.iter().filter(|&&is_taken| !is_taken).count());
        }
    }
}
