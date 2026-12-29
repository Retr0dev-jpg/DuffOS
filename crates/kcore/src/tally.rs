//! How often something of one kind is told of that somebody can bring about as often as he likes.
//!
//! The log is a ring: what comes last pushes out what came first. A program that opens and closes
//! windows without a pause had a line for each of them, and after a minute there was nothing else in
//! the log any more. So the first lines of a kind are written as they are, and what comes after them is only
//! counted. The count is told now and then, each time at twice as many as the last time, and at the
//! end. However long somebody goes on, that is no more than a few lines ([`Measure::most_lines`]).

/// How much is told of one kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measure {
    /// So many times each on its own.
    pub whole: u32,
    /// The first count that is told while it goes on; the next one is twice as many. Not less than
    /// `whole`, and not zero.
    pub first_count: u32,
}

/// What is to be told when it has happened once more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Telling {
    /// This one, on its own.
    Whole,
    /// That it has happened so often by now.
    Count(u32),
    Nothing,
}

impl Measure {
    /// How many lines there are at the most, the one at the end counted in.
    pub const fn most_lines(self) -> u32 {
        self.whole + (u32::BITS - self.first_count.ilog2()) + 1
    }

    /// It has happened once more, and this was time number `count`.
    pub const fn at(self, count: u32) -> Telling {
        let doubled = count / self.first_count;
        if count <= self.whole {
            Telling::Whole
        } else if doubled.is_power_of_two() && count == doubled * self.first_count {
            Telling::Count(count)
        } else {
            Telling::Nothing
        }
    }

    /// It is over after `count` times: whether that is more than was told one by one.
    pub const fn is_more(self, count: u32) -> bool {
        count > self.whole
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USUAL: Measure = Measure { whole: 4, first_count: 8 };

    fn told(times: u32, measure: Measure) -> Vec<Telling> {
        (1..=times).map(|count| measure.at(count)).filter(|telling| *telling != Telling::Nothing).collect()
    }

    #[test]
    fn a_few_are_told_one_by_one_and_nothing_is_added_at_the_end() {
        assert_eq!(told(0, USUAL), []);
        assert_eq!(told(4, USUAL), [Telling::Whole; 4]);
        assert!(!USUAL.is_more(4));
    }

    #[test]
    fn after_them_only_the_count_is_told_each_time_at_twice_as_many() {
        let lines = told(100, USUAL);
        assert_eq!(lines[..4], [Telling::Whole; 4]);
        assert_eq!(lines[4..], [8, 16, 32, 64].map(Telling::Count));
        // One that was not told on its own is in the count at the end.
        assert_eq!(told(5, USUAL), [Telling::Whole; 4]);
        assert!(USUAL.is_more(5));
    }

    #[test]
    fn a_refusal_is_seen_once_and_then_with_its_count() {
        let refusals = Measure { whole: 1, first_count: 64 };
        assert_eq!(told(1, refusals), [Telling::Whole]);
        assert_eq!(told(63, refusals), [Telling::Whole]);
        assert_eq!(told(128, refusals), [Telling::Whole, Telling::Count(64), Telling::Count(128)]);
        assert!(!refusals.is_more(1) && refusals.is_more(2));
    }

    #[test]
    fn it_never_comes_to_more_lines_than_the_measure_says() {
        for measure in [USUAL, Measure { whole: 1, first_count: 64 }, Measure { whole: 32, first_count: 64 }, Measure { whole: 1, first_count: 1 }] {
            // Every number at which something can be told, and the ones beside it.
            let near = (0..u32::BITS).flat_map(|bit| {
                let number = measure.first_count.checked_shl(bit).filter(|number| number >> bit == measure.first_count);
                number.into_iter().flat_map(|number| [number.saturating_sub(1), number, number.saturating_add(1)])
            });
            let mut numbers: Vec<u32> = (1..=measure.whole + 1).chain(near).filter(|number| *number != 0).collect();
            numbers.sort_unstable();
            numbers.dedup();
            let lines = numbers.iter().filter(|number| measure.at(**number) != Telling::Nothing).count();
            assert!(lines < measure.most_lines() as usize, "{measure:?}: {lines}");
        }
        assert!(Measure { whole: 32, first_count: 64 }.most_lines() < 64);
    }

    #[test]
    fn whoever_has_been_counted_as_far_as_that_goes_is_not_told_of_any_more() {
        assert_eq!(USUAL.at(u32::MAX), Telling::Nothing);
        assert_eq!(USUAL.at(1 << 31), Telling::Count(1 << 31));
    }
}
