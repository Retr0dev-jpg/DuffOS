//! How much the moment of an event is worth.

/// How many time stamps that repeat no pattern are worth one bit. A stamp of a
/// counter that makes a step every third of a nanosecond holds more than that
/// after anything that has a clock of its own, such as a port of the board or
/// a key; how much more depends on the computer and cannot be measured by the
/// computer itself. So it is counted low.
const STAMPS_PER_BIT: u32 = 4;

/// Looks at time stamps one after the other and says how much they are worth.
///
/// A stamp is worth nothing if it could have been told from the ones before:
/// if it came after the same time as the one before, if the times grow evenly,
/// or if they come in turns. That finds what repeats itself, and nothing more:
/// a pattern of a longer kind is not seen, which is the other reason to count
/// low.
#[derive(Clone, Debug, Default)]
pub struct Timing {
    /// The last stamp.
    stamp: u64,
    /// The time between the last two.
    apart: u64,
    /// By how much that differed from the time before it.
    change: u64,
    /// Stamps that repeated nothing since the last whole bit.
    counted: u32,
}

impl Timing {
    pub const fn new() -> Self {
        Self {
            stamp: 0,
            apart: 0,
            change: 0,
            counted: 0,
        }
    }

    /// One time stamp more. Answers the bits it completes: one with every
    /// fourth stamp that repeats nothing, and else none.
    pub fn look(&mut self, stamp: u64) -> u32 {
        // Without a sign, so that times that come in turns, one long and one
        // short, change by the same every time.
        let apart = stamp.wrapping_sub(self.stamp);
        let change = apart.abs_diff(self.apart);
        // A zero in what is kept means the same as a zero that is found: the
        // last one repeated something, or there is no last one yet.
        let repeats = self.stamp == 0
            || self.apart == 0
            || self.change == 0
            || apart == 0
            || change == 0
            || change == self.change;
        let known = self.stamp != 0;
        self.change = if known && self.apart != 0 { change } else { 0 };
        self.apart = if known { apart } else { 0 };
        self.stamp = stamp;
        if repeats {
            return 0;
        }
        self.counted += 1;
        if self.counted < STAMPS_PER_BIT {
            return 0;
        }
        self.counted = 0;
        1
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

    /// What stamps with these times between them are worth.
    fn worth(times: impl IntoIterator<Item = u64>) -> u32 {
        let mut timing = Timing::new();
        let mut stamp = 1_000_000;
        let mut bits = timing.look(stamp);
        for time in times {
            stamp += time;
            bits += timing.look(stamp);
        }
        bits
    }

    fn uneven(count: u64) -> impl Iterator<Item = u64> {
        (0..count).map(uneven_time)
    }

    #[test]
    fn a_repeated_time_counts_nothing() {
        assert_eq!(worth([0; 1000]), 0);
        assert_eq!(worth([2_000; 1000]), 0);
    }

    #[test]
    fn a_pattern_counts_nothing() {
        // Each time a little longer than the one before.
        assert_eq!(worth((0..1000).map(|index| 2_000 + 3 * index)), 0);
        // Long and short in turns.
        assert_eq!(worth((0..1000).map(|index| if index % 2 == 0 { 2_000 } else { 2_300 })), 0);
    }

    #[test]
    fn four_stamps_that_repeat_nothing_are_one_bit() {
        // The first three tell nothing yet: there is nothing to compare with.
        assert_eq!(worth(uneven(2)), 0);
        assert_eq!(worth(uneven(5)), 0);
        assert_eq!(worth(uneven(6)), 1);
        assert_eq!(worth(uneven(10)), 2);
        let many = worth(uneven(1023));
        assert!((240..=255).contains(&many), "{many}");
    }

    #[test]
    fn a_pattern_with_a_disturbance_counts_little() {
        // The timer interrupts a loop that always takes the same time.
        let bits = worth((0..1000).map(|index| if index % 100 == 50 { 9_000 + index } else { 2_000 }));
        assert!(bits <= 10, "{bits}");
    }

    #[test]
    fn a_counter_that_starts_again_or_goes_back_does_no_harm() {
        let mut timing = Timing::new();
        for stamp in [u64::MAX - 10, u64::MAX, 0, 5, 3, 0, 0, u64::MAX, 1] {
            assert!(timing.look(stamp) <= 1);
        }
    }
}
