//! How much the moment of an event is worth.

/// How many time stamps that repeat no pattern are worth one bit. A stamp of a
/// counter that makes a step every third of a nanosecond holds more than that
/// after anything that has a clock of its own, such as a port of the board or
/// a key; how much more depends on the computer and cannot be measured by the
/// computer itself. So it is counted low.
pub const STAMPS_PER_BIT: u32 = 4;

/// The longest pattern that is recognised, in stamps. Two clocks of a board
/// that go at a fixed rate to each other meet in the same way again after a
/// few steps, so a port that is read over and over can answer in such a
/// pattern without anything about it being uncertain.
const LONGEST: usize = 16;

/// So many stamps tell nothing at the beginning, because a pattern of
/// [`LONGEST`] is only seen once it has come twice.
const FIRST_LOOK: usize = 2 * LONGEST;

/// Looks at the time stamps of one kind of event, one after the other, and
/// says which of them tell something.
///
/// A stamp tells nothing if it could have been told from the ones before: if
/// it came after the same time as the one before, if the times grow evenly, or
/// if they come in the same order again, up to [`LONGEST`] of them. That finds
/// what repeats itself, and nothing more: a pattern of a longer kind is not
/// seen, which is the other reason to count low.
///
/// Each kind of event needs one of its own. Two that are regular by themselves
/// look like something that is not when they are looked at as one.
#[derive(Clone, Debug)]
pub struct Timing {
    /// How many stamps there were, up to [`FIRST_LOOK`].
    seen: usize,
    /// The last stamp.
    stamp: u64,
    /// The times between the last ones, the newest first.
    apart: [u64; LONGEST],
    /// For patterns of one, two, three and so on: how many times one after the
    /// other were what the pattern says.
    fits: [usize; LONGEST],
    /// By how much the last two times differed.
    change: u64,
}

impl Default for Timing {
    fn default() -> Self {
        Self::new()
    }
}

impl Timing {
    pub const fn new() -> Self {
        Self {
            seen: 0,
            stamp: 0,
            apart: [0; LONGEST],
            fits: [0; LONGEST],
            change: 0,
        }
    }

    /// One time stamp more. Answers whether it tells something.
    pub fn look(&mut self, stamp: u64) -> bool {
        // Without a sign, so that times that come in turns, one long and one
        // short, change by the same every time.
        let apart = stamp.wrapping_sub(self.stamp);
        let change = apart.abs_diff(self.apart[0]);
        let mut repeats = apart == 0;
        for (index, (before, fits)) in self.apart.iter().zip(&mut self.fits).enumerate() {
            *fits = if *before == apart { *fits + 1 } else { 0 };
            // Once through the whole pattern.
            repeats |= *fits > index;
        }
        // A change of nothing before this one: the last stamp repeated
        // something, and this is the way back to it or away from it.
        repeats |= self.change == 0 || change == self.change;
        let looked = self.seen == FIRST_LOOK;
        if !looked {
            self.seen += 1;
        }
        self.stamp = stamp;
        self.apart.rotate_right(1);
        self.apart[0] = apart;
        self.change = change;
        looked && !repeats
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A time with nothing regular about it, always the same one for an
    /// index. (The mixing of SplitMix64: a mere product would grow by the same
    /// from one index to the next, which is a pattern.)
    pub(crate) fn uneven_time(index: u64) -> u64 {
        let mixed = index.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        2_000 + (mixed ^ (mixed >> 31)) % 997
    }

    /// How many of the stamps with these times between them tell something.
    fn telling(times: impl IntoIterator<Item = u64>) -> usize {
        let mut timing = Timing::new();
        let mut stamp = 1_000_000;
        let mut count = timing.look(stamp) as usize;
        for time in times {
            stamp += time;
            count += timing.look(stamp) as usize;
        }
        count
    }

    fn uneven(count: u64) -> impl Iterator<Item = u64> {
        (0..count).map(uneven_time)
    }

    #[test]
    fn a_repeated_time_tells_nothing() {
        assert_eq!(telling([0; 1000]), 0);
        assert_eq!(telling([2_000; 1000]), 0);
    }

    #[test]
    fn a_pattern_tells_nothing() {
        // Each time a little longer than the one before.
        assert_eq!(telling((0..1000).map(|index| 2_000 + 3 * index)), 0);
        // Long and short in turns.
        assert_eq!(telling((0..1000).map(|index| if index % 2 == 0 { 2_000 } else { 2_300 })), 0);
        // Uneven times, but always the same ones in the same order.
        for length in 1..=LONGEST as u64 {
            assert_eq!(telling((0..5000).map(|index| uneven_time(index % length))), 0, "a pattern of {length}");
        }
        // This is where it ends.
        assert!(telling((0..5000).map(|index| uneven_time(index % (LONGEST as u64 + 1)))) > 4000);
    }

    #[test]
    fn stamps_that_repeat_nothing_tell_something_after_a_first_look() {
        // As many stamps as times, and one more.
        assert_eq!(telling(uneven(FIRST_LOOK as u64 - 1)), 0);
        assert_eq!(telling(uneven(FIRST_LOOK as u64)), 1);
        let many = telling(uneven(1023));
        assert!((950..=1024 - FIRST_LOOK).contains(&many), "{many}");
    }

    #[test]
    fn a_board_that_answers_nearly_evenly_tells_something_now_and_then() {
        // Two times that differ by the resolution of the clock, in an order
        // with nothing regular about it, and now and then a longer one. It is
        // what a virtual machine on a quiet computer shows.
        let count = telling((0..8192).map(|index| match uneven_time(index) % 32 {
            0 => 268,
            1..=2 => 234,
            3..=16 => 230,
            _ => 232,
        }));
        assert!((500..2500).contains(&count), "{count}");
    }

    #[test]
    fn two_even_clocks_tell_nothing_however_long_they_are_looked_at() {
        // A port that takes the same time at each answer, read with a counter that makes a step
        // every so often: the steps between two answers are one more or one fewer, in an order that
        // may not come again for thousands of answers. It could be told all the same. The
        // system goes on looking until there is enough, so not one of these stamps may count.
        for step in [1, 2, 22, 26, 36] {
            for ratio in 0..200_u64 {
                // The time of an answer, in thousandths of what the counter counts.
                let answer = 400_000 + ratio * 7_919;
                let row = |row: u64| (0..256).map(move |index| (row * 104_729 + index * answer) / 1000 / step * step);
                let telling = |stamps: &mut dyn Iterator<Item = u64>| {
                    let mut timing = Timing::new();
                    stamps.filter(|stamp| timing.look(*stamp)).count()
                };
                let count: usize = (0..20).map(|index| telling(&mut row(index))).sum();
                assert_eq!(count, 0, "an answer takes {answer}, a step is {step}");
            }
        }
    }

    #[test]
    fn a_pattern_with_a_disturbance_tells_little() {
        // The timer interrupts a loop that always takes the same time.
        let disturbed = |length: u64| {
            telling((0..1000).map(move |index| if index % 100 == 50 { 9_000 + index } else { uneven_time(index % length) }))
        };
        assert_eq!(disturbed(1), 0);
        assert!(disturbed(3) <= 100, "{}", disturbed(3));
    }

    #[test]
    fn a_counter_that_starts_again_or_goes_back_does_no_harm() {
        let mut timing = Timing::new();
        for _ in 0..FIRST_LOOK {
            for stamp in [u64::MAX - 10, u64::MAX, 0, 5, 3, 0, 0, u64::MAX, 1] {
                timing.look(stamp);
            }
        }
    }
}
