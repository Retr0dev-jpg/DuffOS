//! Where the stacks of the threads lie in the memory of a program.
//!
//! The one that a program is started with has its stack at the top, wherever the kernel has
//! chosen that to be. Those of the others hang below it, each at the top of a place that is
//! larger than any stack may be. What a stack does not use of its place stays empty, so one
//! that is full runs into nothing, and not into the stack of its neighbour; and from the
//! address at which that happens it follows whose stack it was.

use core::ops::Range;

use crate::speculation;

/// The largest stack there can be.
pub const MOST_STACK_BYTES: u64 = 3 << 20;
/// How far the places are apart.
const PLACE_BYTES: u64 = 4 << 20;
/// How many there are.
const PLACES: usize = 63;

/// The places for the stacks of one program.
pub struct StackPlaces {
    /// Where the stack ends that is above all of them.
    below: u64,
    /// The thread that has each, and how large its stack is.
    taken: [Option<(u32, u64)>; PLACES],
}

impl StackPlaces {
    /// How much room there has to be below the first stack for all of them.
    pub const ALL_BYTES: u64 = (PLACES as u64 + 1) * PLACE_BYTES;

    /// The places below a stack that ends at `below`.
    pub const fn new(below: u64) -> Self {
        Self { below, taken: [None; PLACES] }
    }

    /// The end of the place `place`. The first one does not begin right below the first
    /// stack, which has to run into nothing as well.
    fn top(&self, place: usize) -> u64 {
        self.below - (place as u64 + 1) * PLACE_BYTES
    }

    /// A place for a stack of `bytes` for the thread `thread`. `None` if it is too large, or
    /// if there is no place left.
    pub fn take(&mut self, thread: u32, bytes: u64) -> Option<Range<u64>> {
        if bytes > MOST_STACK_BYTES {
            return None;
        }
        let place = self.taken.iter().position(Option::is_none)?;
        self.taken[place] = Some((thread, bytes));
        let top = self.top(place);
        Some(top - bytes..top)
    }

    /// The thread `thread` needs its place no more. Returns where its stack was, if it had
    /// one.
    pub fn give_back(&mut self, thread: u32) -> Option<Range<u64>> {
        let place = self.taken.iter().position(|taken| taken.is_some_and(|(owner, _)| owner == thread))?;
        let (_, bytes) = self.taken[place].take()?;
        let top = self.top(place);
        Some(top - bytes..top)
    }

    /// Whose stack is full if somebody has run into nothing at `address`.
    pub fn who_is_full(&self, address: u64) -> Option<u32> {
        let below = self.below.checked_sub(PLACE_BYTES)?.checked_sub(address.checked_add(1)?)?;
        let taken = self.taken.get((below / PLACE_BYTES) as usize)?;
        // The program has chosen the address, and with it the place.
        speculation::barrier();
        let (thread, bytes) = (*taken)?;
        (below % PLACE_BYTES >= bytes).then_some(thread)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BELOW: u64 = 0x7000_0000_0000 - 256 * 1024;
    const MIB: u64 = 1 << 20;

    #[test]
    fn no_two_stacks_come_near_each_other() {
        let mut places = StackPlaces::new(BELOW);
        let stacks: Vec<_> = (0..PLACES as u32).map(|thread| places.take(thread, MOST_STACK_BYTES).unwrap()).collect();
        let mut above = BELOW;
        for stack in &stacks {
            assert_eq!(stack.end - stack.start, MOST_STACK_BYTES);
            assert!(above - stack.end >= MIB, "a stack ends {:#x} below another one", above - stack.end);
            above = stack.start;
        }
        assert!(above - MIB >= BELOW - StackPlaces::ALL_BYTES);
        assert_eq!(places.take(99, 4096), None);
        assert_eq!(places.give_back(5), Some(stacks[5].clone()));
        assert_eq!(places.give_back(5), None);
        assert_eq!(places.take(99, 4096), Some(stacks[5].end - 4096..stacks[5].end));
    }

    #[test]
    fn a_stack_that_is_too_large_has_no_place() {
        let mut places = StackPlaces::new(BELOW);
        assert_eq!(places.take(1, MOST_STACK_BYTES + 1), None);
        assert!(places.take(1, MOST_STACK_BYTES).is_some());
    }

    #[test]
    fn it_is_known_whose_stack_is_full() {
        let mut places = StackPlaces::new(BELOW);
        let second = places.take(2, 65536).unwrap();
        let third = places.take(3, 16384).unwrap();
        for (stack, thread) in [(&second, 2), (&third, 3)] {
            assert_eq!(places.who_is_full(stack.start - 1), Some(thread));
            assert_eq!(places.who_is_full(stack.start - MIB), Some(thread));
            // Its own memory, and what is above it.
            assert_eq!(places.who_is_full(stack.start), None);
            assert_eq!(places.who_is_full(stack.end - 1), None);
            assert_ne!(places.who_is_full(stack.end), Some(thread));
        }
        assert_eq!(places.who_is_full(BELOW), None);
        assert_eq!(places.who_is_full(0), None);
        assert_eq!(places.who_is_full(u64::MAX), None);
        assert_eq!(places.who_is_full(BELOW - StackPlaces::ALL_BYTES), None);
        places.give_back(2);
        assert_eq!(places.who_is_full(second.start - 1), None);
    }
}
