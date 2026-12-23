//! How far the time-stamp counters of two processors are apart.
//!
//! Every processor has a counter of its own. On nearly every machine they all
//! say the same; on some the firmware has written to one of them, or one began
//! later than the others. The kernel measures with them how long something takes
//! that may begin on one processor and end on another, so it has to know.
//!
//! Two processors cannot look at their counters in the same moment. But one can
//! look at its own, ask the other what that one's says, and look at its own again
//! once it has the answer. The other one has looked somewhere in between. If its
//! counter lies between the two looks nothing says that they are apart; if it does
//! not, they are, by at least the rest. Each round narrows it down, the quickest
//! ones most, and every one is right.

/// What is known about how far another counter is ahead of the own one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comparison {
    /// It is ahead by this much at least; negative if it may be behind.
    least: i64,
    /// And by this much at most.
    most: i64,
}

impl Comparison {
    /// Nothing is known.
    pub const fn new() -> Self {
        Self {
            least: i64::MIN,
            most: i64::MAX,
        }
    }

    /// The own counter said `before`, then the other one `there`, then the own
    /// one `after`.
    pub fn saw(&mut self, before: u64, there: u64, after: u64) {
        self.least = self.least.max(there.wrapping_sub(after) as i64);
        self.most = self.most.min(there.wrapping_sub(before) as i64);
    }

    /// How far the other counter is ahead of the own one, or behind it if the
    /// answer is negative. Zero if they may well say the same.
    pub fn difference(&self) -> i64 {
        if self.least <= 0 && self.most >= 0 {
            return 0;
        }
        // Somewhere in between, and the middle is wrong by the least.
        self.least.midpoint(self.most)
    }
}

impl Default for Comparison {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rounds in which the way there and the way back take as long as said, with
    /// a counter that is ahead by `ahead`. A round begins when the own counter
    /// says a multiple of a thousand.
    fn compared(ahead: i64, ways: &[(u64, u64)]) -> Comparison {
        let mut comparison = Comparison::new();
        for (round, &(there, back)) in ways.iter().enumerate() {
            let before = 1_000 * (round as u64 + 1);
            let at = (before + there).wrapping_add_signed(ahead);
            comparison.saw(before, at, before + there + back);
        }
        comparison
    }

    #[test]
    fn counters_that_say_the_same() {
        assert_eq!(compared(0, &[(100, 100), (30, 70), (90, 5)]).difference(), 0);
        // One that is apart by less than a round takes cannot be told from it.
        assert_eq!(compared(20, &[(100, 100), (30, 70)]).difference(), 0);
        assert_eq!(compared(-20, &[(100, 100), (70, 30)]).difference(), 0);
    }

    #[test]
    fn a_counter_that_is_ahead_or_behind() {
        for apart in [500, 82_000, 1 << 50] {
            for ahead in [apart, -apart] {
                let found = compared(ahead, &[(300, 100), (40, 60), (100, 300)]).difference();
                assert!((found - ahead).abs() <= 50, "{ahead}: {found}");
            }
        }
    }

    #[test]
    fn a_round_that_took_long_makes_nothing_worse() {
        let quick = compared(-9_000, &[(40, 40)]);
        let mixed = compared(-9_000, &[(700, 9_000), (40, 40), (5_000, 600)]);
        assert_eq!(quick.difference(), -9_000);
        assert_eq!(mixed, quick);
        // One that was quick only on the way back tells that end of it better.
        let narrower = compared(-9_000, &[(40, 40), (5_000, 1)]);
        assert_eq!(narrower.difference(), -8_980);
    }

    #[test]
    fn a_counter_that_has_just_begun_again() {
        let mut comparison = Comparison::new();
        comparison.saw(100, 60u64.wrapping_sub(100), 140);
        assert_eq!(comparison.difference(), -160);
        let mut comparison = Comparison::new();
        comparison.saw(u64::MAX - 10, 5_020, 29);
        assert_eq!(comparison.difference(), 5_011);
    }

    #[test]
    fn nothing_was_compared() {
        assert_eq!(Comparison::new().difference(), 0);
    }
}
