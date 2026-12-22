//! A stretch of time on a counter that never stops: when it is over.
//!
//! The kernel times its waits with the time-stamp counter of the CPU. Every
//! processor of a machine has one of its own, and one may be a little behind
//! the other. A wait that begins on one of them and is looked at on another
//! can therefore seem to end before it began. That is a wait that is not
//! over yet, not one that has lasted for half an eternity.

/// The longest stretch: half of what the counter can count, which is 58 years
/// at 5 GHz. The other half is what "before the start" looks like.
const LONGEST: u64 = i64::MAX as u64;

/// A stretch of time on the counter, from its start on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// What the counter said at the start.
    start: u64,
    /// Steps of the counter; at most [`LONGEST`].
    length: u64,
}

impl Span {
    /// The `microseconds` that begin when the counter, which makes `hz` steps
    /// in a second, says `now`.
    pub fn new(now: u64, microseconds: u64, hz: u64) -> Self {
        let length = microseconds as u128 * hz as u128 / 1_000_000;
        Self {
            start: now,
            length: length.min(LONGEST as u128) as u64,
        }
    }

    /// Whether the stretch is over when the counter says `now`.
    pub fn is_over(&self, now: u64) -> bool {
        // Signed: a counter that is behind the start gives a negative number.
        now.wrapping_sub(self.start) as i64 >= self.length as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HZ: u64 = 2_000_000_000;

    #[test]
    fn it_is_over_when_its_time_has_passed_and_not_before() {
        let span = Span::new(1_000, 10, HZ);
        assert!(!span.is_over(1_000));
        assert!(!span.is_over(1_000 + 19_999));
        assert!(span.is_over(1_000 + 20_000));
        assert!(span.is_over(1_000 + 20_001));
        assert!(span.is_over(1_000 + LONGEST));
    }

    #[test]
    fn a_counter_that_is_behind_does_not_end_it() {
        let span = Span::new(1_000_000, 10, HZ);
        assert!(!span.is_over(999_999));
        assert!(!span.is_over(0));
        // Not even a stretch of no length, until the counter has caught up.
        let nothing = Span::new(1_000_000, 0, HZ);
        assert!(!nothing.is_over(999_999));
        assert!(nothing.is_over(1_000_000));
    }

    #[test]
    fn a_counter_that_starts_again_from_zero_is_followed() {
        let span = Span::new(u64::MAX - 5_000, 10, HZ);
        assert!(!span.is_over(u64::MAX));
        assert!(!span.is_over(14_998));
        assert!(span.is_over(14_999));
        assert!(!span.is_over(u64::MAX - 5_001));
    }

    #[test]
    fn a_wait_without_measure_lasts_as_long_as_can_be_counted() {
        for microseconds in [u64::MAX, u64::MAX / 2, u64::MAX / HZ * 1_000_000] {
            let span = Span::new(7, microseconds, HZ);
            assert!(!span.is_over(7), "{microseconds}");
            assert!(!span.is_over(7 + LONGEST - 1), "{microseconds}");
            assert!(span.is_over(7 + LONGEST), "{microseconds}");
        }
    }
}
