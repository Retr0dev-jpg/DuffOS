//! Where a program goes in its part of the address space.
//!
//! Who has found a mistake in a program and wants to make use of it has to know
//! where things are in its memory. So a program that can run at any address gets
//! other places at each start: one for its image, one for the memory it asks for
//! while it runs, and one for its stack, each chosen apart from the others.
//!
//! A page table reaches 2 MiB, and what fits into one is not laid across the border
//! of two, so that a program does not need another one only because of its place. That
//! holds for its image, for the first MiB of the memory it asks for, and for its
//! stack. With more than that a page table more or less is a matter of luck, and so are
//! 4 KiB in what the Task Manager says of a program: to have the memory begin where a
//! table does would cost eight of the twenty-seven bits nobody can guess.

use core::ops::Range;

use duffos_abi::layout::{HEAP_BASE, IMAGE_BASE, PAGE_SIZE, STACK_BYTES, STACK_TOP};
use duffos_abi::thread::USUAL_STACK_BYTES;

use crate::MAX_IMAGE_BYTES;

/// The first address above the images of programs that can run anywhere. What is
/// between here and [`HEAP_BASE`] is kept for libraries that programs share.
pub const IMAGE_END: u64 = 0x0000_4700_0000_0000;
/// Where that begins.
const LIBRARY_BASE: u64 = 0x0000_4800_0000_0000;
/// How far above [`HEAP_BASE`] the memory can begin that a program asks for.
const HEAP_SPREAD: u64 = 1 << 40;
/// How far below [`STACK_TOP`] the stack can end.
const STACK_SPREAD: u64 = 64 << 30;

/// What one page table reaches.
const TABLE_BYTES: u64 = PAGE_SIZE * 512;
/// What is to lie in the reach of one table with the stack: the stacks of further
/// threads hang below it at distances of whole tables, so what is good for this one is
/// good for them.
const STACK_ROOM: u64 = STACK_BYTES + USUAL_STACK_BYTES;
/// So much of the memory that a program asks for is in the reach of one table, wherever it
/// begins. What a program has of it beyond that may need one table more than it would have
/// needed from [`HEAP_BASE`] on.
const HEAP_ROOM: u64 = 1 << 20;

/// Chooses how far something that takes `room` begins behind the start of a region of `spread` bytes,
/// so that all of it is in there and in the reach of as few tables as can be. `below` gives a
/// random number below the one it is told.
fn offset(spread: u64, room: u64, below: &mut impl FnMut(u64) -> u64) -> u64 {
    // Whole tables that the room takes, the one of them it begins in, and how many pages
    // it can be moved in there without needing another one.
    let tables = room.div_ceil(TABLE_BYTES).max(1);
    let table = below(spread / TABLE_BYTES - tables + 1);
    let page = below((tables * TABLE_BYTES - room) / PAGE_SIZE + 1);
    table * TABLE_BYTES + page * PAGE_SIZE
}

/// The places of one run of a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Places {
    /// Where its image begins: what [`crate::relocate`] is told.
    pub image: u64,
    /// Where the memory begins that it asks for while it runs.
    pub heap: u64,
    /// The first address above its stack.
    pub stack_top: u64,
}

impl Places {
    /// The places of a program that is linked to its address. It may rely on the other two
    /// as well: they were the same for every program up to DuffOS 0.6.
    pub const FIXED: Self = Self {
        image: IMAGE_BASE,
        heap: HEAP_BASE,
        stack_top: STACK_TOP,
    };

    /// Chooses places for a program whose image takes `image_bytes`, [`MAX_IMAGE_BYTES`] at the
    /// most. `below` gives a random number below the one it is told.
    pub fn random(image_bytes: u64, mut below: impl FnMut(u64) -> u64) -> Self {
        let mut offset = |spread, room| offset(spread, room, &mut below);
        Self {
            image: IMAGE_BASE + offset(IMAGE_END - IMAGE_BASE, image_bytes.min(MAX_IMAGE_BYTES)),
            heap: HEAP_BASE + offset(HEAP_SPREAD, HEAP_ROOM),
            stack_top: STACK_TOP - offset(STACK_SPREAD, STACK_ROOM),
        }
    }
}

/// Chooses a place for a library that takes `bytes`, [`MAX_IMAGE_BYTES`] at the most, in a program
/// that has some already. `is_free` says whether there is none in a range, and `below` gives a random number
/// below the one it is told.
pub fn library_place(bytes: u64, is_free: impl Fn(&Range<u64>) -> bool, mut below: impl FnMut(u64) -> u64) -> Range<u64> {
    const SPREAD: u64 = HEAP_BASE - LIBRARY_BASE;
    let bytes = bytes.min(MAX_IMAGE_BYTES);
    let mut from = offset(SPREAD, bytes, &mut below);
    // There is room for thirty thousand of the largest ones, so one of the next places is free.
    while !is_free(&(LIBRARY_BASE + from..LIBRARY_BASE + from + bytes)) {
        from += MAX_IMAGE_BYTES;
        if from + bytes > SPREAD {
            from = 0;
        }
    }
    LIBRARY_BASE + from..LIBRARY_BASE + from + bytes
}

const _: () = {
    // The place of an image begins where a table does.
    assert!(IMAGE_BASE.is_multiple_of(TABLE_BYTES) && (IMAGE_END - IMAGE_BASE).is_multiple_of(TABLE_BYTES));
    // An address in one region is never one of another.
    assert!(IMAGE_BASE < IMAGE_END && IMAGE_END <= LIBRARY_BASE && LIBRARY_BASE < HEAP_BASE);
    assert!(HEAP_BASE + HEAP_SPREAD < STACK_TOP - STACK_SPREAD);
};

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    /// How many tables a piece of memory needs.
    fn tables(start: u64, bytes: u64) -> u64 {
        (start + bytes).div_ceil(TABLE_BYTES) - start / TABLE_BYTES
    }

    /// Looks at what must hold for every choice.
    fn check(places: Places, image_bytes: u64) {
        assert!((IMAGE_BASE..IMAGE_END).contains(&places.image) && places.image + image_bytes <= IMAGE_END);
        assert!((HEAP_BASE..HEAP_BASE + HEAP_SPREAD).contains(&places.heap));
        assert!((STACK_TOP - STACK_SPREAD..=STACK_TOP).contains(&(places.stack_top - STACK_ROOM)));
        assert!(places.stack_top <= STACK_TOP);
        for place in [places.image, places.heap, places.stack_top] {
            assert!(place.is_multiple_of(PAGE_SIZE), "{place:#x}");
        }
        // As many tables as where every program used to be.
        assert_eq!(tables(places.image, image_bytes), tables(IMAGE_BASE, image_bytes), "{places:x?}");
        for bytes in [PAGE_SIZE, 256 * 1024, HEAP_ROOM] {
            assert_eq!(tables(places.heap, bytes), 1, "{places:x?}");
        }
        // More memory takes one table more at the most.
        for bytes in [HEAP_ROOM + PAGE_SIZE, 2 * MIB, 3 * MIB, 16 * MIB] {
            let more = tables(places.heap, bytes) - tables(HEAP_BASE, bytes);
            assert!(more <= 1, "{more} for {bytes} bytes: {places:x?}");
        }
        let stack = places.stack_top - STACK_BYTES;
        assert_eq!(tables(stack, STACK_BYTES), 1, "{places:x?}");
        assert_eq!(tables(stack - (4 * MIB) - USUAL_STACK_BYTES, USUAL_STACK_BYTES), 1, "{places:x?}");
    }

    const SIZES: [u64; 8] =
        [PAGE_SIZE, 72 * PAGE_SIZE, 2 * MIB - PAGE_SIZE, 2 * MIB, 2 * MIB + PAGE_SIZE, 5 * MIB, 100 * MIB, MAX_IMAGE_BYTES];

    #[test]
    fn the_first_and_the_last_choice_are_good_ones() {
        for bytes in SIZES {
            check(Places::random(bytes, |_| 0), bytes);
            check(Places::random(bytes, |limit| limit - 1), bytes);
        }
        // Without luck everything is where it always was.
        assert_eq!(Places::random(PAGE_SIZE, |_| 0), Places::FIXED);
    }

    #[test]
    fn every_choice_is_a_good_one_and_hardly_two_are_the_same() {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut below = |limit: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            ((u128::from(state) * u128::from(limit)) >> 64) as u64
        };
        for bytes in SIZES {
            let all: Vec<Places> = (0..2_000).map(|_| Places::random(bytes, &mut below)).collect();
            for &places in &all {
                check(places, bytes);
            }
            for place in [|places: &Places| places.image, |places: &Places| places.heap, |places: &Places| places.stack_top] {
                let mut found: Vec<u64> = all.iter().map(place).collect();
                found.sort_unstable();
                found.dedup();
                assert!(found.len() > 1_950, "{} of 2000 places for {bytes} bytes", found.len());
            }
        }
    }

    #[test]
    fn libraries_get_places_of_their_own() {
        let region = LIBRARY_BASE..HEAP_BASE;
        for bytes in SIZES {
            // Whatever is asked for first, and with everything taken but the last place that can be tried.
            for choice in [|_| 0, |limit| limit - 1, |limit| limit / 2] {
                let first = library_place(bytes, |_| true, choice);
                assert!(first.start >= region.start && first.end <= region.end, "{first:x?}");
                assert_eq!(first.end - first.start, bytes);
                assert!(first.start.is_multiple_of(PAGE_SIZE));
                assert_eq!(tables(first.start, bytes), tables(IMAGE_BASE, bytes));
                let second = library_place(bytes, |place| place.end <= first.start || first.end <= place.start, choice);
                assert!(second.start >= region.start && second.end <= region.end, "{second:x?}");
                assert!(second.end <= first.start || first.end <= second.start, "{first:x?} {second:x?}");
            }
        }
    }

    #[test]
    fn there_are_many_ways() {
        // How many choices there are for each place, by the numbers that are asked for.
        let mut limits = Vec::new();
        Places::random(300 * 1024, |limit| {
            limits.push(limit);
            0
        });
        let ways: Vec<u32> = limits.chunks(2).map(|pair| (pair[0] * pair[1]).ilog2()).collect();
        assert_eq!(ways, [30, 27, 23]);
    }
}
