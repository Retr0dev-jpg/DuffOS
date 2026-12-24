//! Addresses that are free, for pieces of any size.
//!
//! There is a region of addresses, and somebody takes pieces out of it and gives them
//! back in any order. The list says which parts are free. It needs no memory but its own
//! places, because it is asked in the very moment in which somebody wants memory.
//!
//! Neighbours that are both free are always one. So there can be no more free parts than
//! pieces that are out, and one: between two parts that are free lies at least one that is
//! not. That is why a list with `N` places lets no more than `N - 1` pieces out. What comes
//! back then always finds its place, and that is the moment that must not fail.
//!
//! There is one exception. A piece can be made shorter, and be back before its end is. Until
//! that comes too, there can be a free part more. If there is no place for it, its numbers are
//! never given out again. It is a region with far more of them than anybody needs.

/// A part of the region: its first number, and how many there are.
#[derive(Clone, Copy)]
struct Range {
    start: u64,
    length: u64,
}

impl Range {
    fn end(&self) -> u64 {
        self.start + self.length
    }
}

/// Which parts of a region are free, in whatever is counted: pages, for instance.
pub struct RangeList<const N: usize> {
    /// The free parts by their places in the region. Only the first `count` mean anything.
    free: [Range; N],
    count: usize,
    /// How many pieces are out.
    out: usize,
}

impl<const N: usize> RangeList<N> {
    /// All of `[start, start + length)` is free.
    pub const fn new(start: u64, length: u64) -> Self {
        let mut free = [Range { start: 0, length: 0 }; N];
        free[0] = Range { start, length };
        Self { free, count: 1, out: 0 }
    }

    /// Takes a piece of `length` out, as near to the beginning as there is one. `None` if
    /// none is large enough, or if as many are out as there can be.
    pub fn take(&mut self, length: u64) -> Option<u64> {
        if length == 0 || self.out + 1 >= N {
            return None;
        }
        let place = self.free[..self.count].iter().position(|range| range.length >= length)?;
        let range = &mut self.free[place];
        let start = range.start;
        range.start += length;
        range.length -= length;
        if range.length == 0 {
            self.remove(place);
        }
        self.out += 1;
        Some(start)
    }

    /// The piece of `length` at `start`, which [`Self::take`] has given out, is free again.
    pub fn give_back(&mut self, start: u64, length: u64) {
        self.out -= 1;
        self.put_back(start, length);
    }

    /// The last `length` of a piece are free again, from `start` on. The rest of it, which is at
    /// least one, stays out, or has come back already.
    pub fn give_back_end(&mut self, start: u64, length: u64) {
        self.put_back(start, length);
    }

    fn put_back(&mut self, start: u64, length: u64) {
        let place = self.free[..self.count].partition_point(|range| range.start < start);
        let joins_before = place > 0 && self.free[place - 1].end() == start;
        let joins_behind = place < self.count && self.free[place].start == start + length;
        match (joins_before, joins_behind) {
            (true, true) => {
                self.free[place - 1].length += length + self.free[place].length;
                self.remove(place);
            }
            (true, false) => self.free[place - 1].length += length,
            (false, true) => {
                self.free[place].start = start;
                self.free[place].length += length;
            }
            (false, false) if self.count < N => {
                self.free.copy_within(place..self.count, place + 1);
                self.free[place] = Range { start, length };
                self.count += 1;
            }
            // There is no place for it, which is only possible while the end of another piece is
            // missing.
            (false, false) => {}
        }
    }

    /// How many pieces are out.
    pub fn out(&self) -> usize {
        self.out
    }

    fn remove(&mut self, place: usize) {
        self.free.copy_within(place + 1..self.count, place);
        self.count -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl<const N: usize> RangeList<N> {
        fn parts(&self) -> Vec<(u64, u64)> {
            self.free[..self.count].iter().map(|range| (range.start, range.length)).collect()
        }
    }

    #[test]
    fn neighbours_become_one() {
        let mut list = RangeList::<8>::new(100, 50);
        let pieces: Vec<u64> = (0..5).map(|_| list.take(10).unwrap()).collect();
        assert_eq!(pieces, [100, 110, 120, 130, 140]);
        assert_eq!(list.parts(), []);
        assert_eq!(list.take(1), None);
        list.give_back(110, 10);
        list.give_back(130, 10);
        assert_eq!(list.parts(), [(110, 10), (130, 10)]);
        // Between the two, before the first, and behind the last.
        list.give_back(120, 10);
        assert_eq!(list.parts(), [(110, 30)]);
        list.give_back(100, 10);
        list.give_back(140, 10);
        assert_eq!(list.parts(), [(100, 50)]);
        assert_eq!(list.out(), 0);
    }

    #[test]
    fn the_first_place_that_is_large_enough_is_taken() {
        let mut list = RangeList::<8>::new(0, 1000);
        for _ in 0..4 {
            list.take(10);
        }
        list.give_back(0, 10);
        list.give_back(20, 10);
        assert_eq!(list.take(11), Some(40));
        assert_eq!(list.take(4), Some(0));
        assert_eq!(list.take(6), Some(4));
        assert_eq!(list.take(6), Some(20));
        assert_eq!(list.parts(), [(26, 4), (51, 949)]);
        assert_eq!(list.take(0), None);
        assert_eq!(list.take(u64::MAX), None);
    }

    #[test]
    fn everything_that_is_out_finds_its_place_again() {
        // Every other piece comes back, so that nothing can be joined: that is the most parts
        // there can be.
        let mut list = RangeList::<8>::new(0, 1000);
        let pieces: Vec<u64> = core::iter::from_fn(|| list.take(1)).collect();
        assert_eq!(pieces.len(), 7);
        for piece in pieces.iter().step_by(2) {
            list.give_back(*piece, 1);
        }
        // The last one has joined what was never taken.
        assert_eq!(list.parts(), [(0, 1), (2, 1), (4, 1), (6, 994)]);
        for piece in pieces.iter().skip(1).step_by(2) {
            list.give_back(*piece, 1);
        }
        assert_eq!(list.parts(), [(0, 1000)]);
    }

    #[test]
    fn a_piece_that_became_shorter_is_still_one_piece() {
        let mut list = RangeList::<4>::new(0, 1000);
        assert_eq!((list.take(10), list.take(10), list.take(10)), (Some(0), Some(10), Some(20)));
        // The most there can be, each with something free behind it.
        for start in [0, 10, 20] {
            list.give_back_end(start + 4, 6);
        }
        assert_eq!((list.out(), list.parts()), (3, vec![(4, 6), (14, 6), (24, 976)]));
        assert_eq!(list.take(1), None);
        // The first one comes back, between nothing and what was its end.
        list.give_back(0, 4);
        assert_eq!((list.out(), list.parts()), (2, vec![(0, 10), (14, 6), (24, 976)]));
        list.give_back(20, 4);
        list.give_back(10, 4);
        assert_eq!((list.out(), list.parts()), (0, vec![(0, 1000)]));
    }

    #[test]
    fn a_piece_that_is_back_before_its_end_and_finds_no_place_is_lost() {
        let mut list = RangeList::<3>::new(0, 100);
        assert_eq!((list.take(30), list.take(30)), (Some(0), Some(30)));
        // [10, 30) and [50, 60) are missing.
        list.give_back(0, 10);
        assert_eq!(list.take(5), Some(0));
        list.give_back(30, 20);
        assert_eq!(list.take(6), Some(30));
        assert_eq!((list.out(), list.parts()), (2, vec![(5, 5), (36, 14), (60, 40)]));
        // Now [33, 36) is missing as well, and what is in front of it stands alone.
        list.give_back(30, 3);
        assert_eq!((list.out(), list.parts()), (1, vec![(5, 5), (36, 14), (60, 40)]));
        // All the rest is one again on both sides of what was lost.
        list.give_back_end(33, 3);
        list.give_back_end(10, 20);
        list.give_back_end(50, 10);
        list.give_back(0, 5);
        assert_eq!((list.out(), list.parts()), (0, vec![(0, 30), (33, 67)]));
        assert_eq!(list.take(50), Some(33));
    }

    #[test]
    fn at_random_against_a_model() {
        const LENGTH: usize = 400;
        let mut list = RangeList::<32>::new(7, LENGTH as u64);
        // Which numbers are taken, and the pieces that are out.
        let mut taken = [false; LENGTH];
        let mut out: Vec<(u64, u64)> = Vec::new();
        let mut seed = 0x2545_F491_4F6C_DD1D_u64;
        let mut below = |limit: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % limit
        };
        let mut refused = 0;
        for _ in 0..100_000 {
            if below(100) < 55 {
                let length = 1 + below(40);
                let fits = taken.windows(length as usize).position(|window| window.iter().all(|taken| !taken));
                let expected = fits.filter(|_| out.len() < 31).map(|place| place as u64 + 7);
                assert_eq!(list.take(length), expected);
                if let Some(start) = expected {
                    let at = (start - 7) as usize;
                    taken[at..at + length as usize].fill(true);
                    out.push((start, length));
                } else {
                    refused += 1;
                }
            } else if !out.is_empty() {
                let which = below(out.len() as u64) as usize;
                let (start, length) = out[which];
                // Every third time only the end of it, if there is something in front of that.
                let kept = if below(3) == 0 { below(length) } else { 0 };
                let at = (start - 7) as usize;
                taken[at + kept as usize..at + length as usize].fill(false);
                if kept == 0 {
                    out.swap_remove(which);
                    list.give_back(start, length);
                } else {
                    out[which].1 = kept;
                    list.give_back_end(start + kept, length - kept);
                }
            }
            assert_eq!(list.out(), out.len());
            // The parts are what the model has free, each as long as it can be.
            let mut parts = Vec::new();
            for (at, _) in taken.iter().enumerate().filter(|(_, taken)| !**taken) {
                match parts.last_mut() {
                    Some((start, length)) if *start + *length == at as u64 + 7 => *length += 1,
                    _ => parts.push((at as u64 + 7, 1)),
                }
            }
            assert_eq!(list.parts(), parts);
        }
        assert!(refused > 1000, "only {refused} requests were refused");
    }
}
