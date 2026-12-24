//! How many ticks have passed when the timer of the clock interrupts.
//!
//! The clock of the system goes by the interrupts of a timer. One of them is lost
//! whenever the processor cannot take it before the next one comes: a timer has
//! room for one that waits, not for two. A processor of its own takes each of
//! them in time. That of a virtual machine stands still whenever the computer it
//! runs on has something else to do, and a clock that only counts loses a tenth
//! of its time on a busy one. Whoever clicks twice in the space of a second has
//! then clicked twice in half a second, which means something else.
//!
//! So the ticks that no interrupt has come for are made up for, by the
//! time-stamp counter. Some of those interrupts may come after all: a virtual
//! machine can let its timers go faster for a while, until they have caught up.
//! They have been counted by then, and are not counted again.

/// Ticks that are made up for at once, at most. A machine whose counter has gone
/// further than that between two interrupts has not lost them: it stood still as a
/// whole, like a virtual machine on a computer that was asleep, and nobody in it
/// has waited for so long.
const MOST_AT_ONCE: i64 = 1000;

/// What a counter went on by while another clock measured a time, and how far that can be
/// from the truth.
///
/// Whoever measures can be held up, by the firmware or by the computer that a virtual
/// machine runs on. In the middle that does no harm. Between the end of the time and the
/// look at the counter all of it is added: more than twice the speed was once measured.
/// So the counter is asked before and after each of the two moments, and what lies
/// between is the doubt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counted {
    pub steps: u64,
    pub doubt: u64,
}

impl Counted {
    /// The time began while the counter went from `began.0` to `began.1`, and it ended
    /// while that went from `ended.0` to `ended.1`.
    pub fn between(began: (u64, u64), ended: (u64, u64)) -> Self {
        let most = ended.1.wrapping_sub(began.0);
        let doubt = began.1.wrapping_sub(began.0).saturating_add(ended.1.wrapping_sub(ended.0)).min(most);
        Self { steps: most - doubt / 2, doubt }
    }

    /// Whether it is right to a five-hundredth. If not, it is better to measure again.
    pub fn is_sure(&self) -> bool {
        self.doubt <= self.steps / 500
    }
}

/// What the clock knows from one interrupt to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticks {
    /// Steps of the counter in a tick.
    length: u64,
    /// What the counter said at the last interrupt.
    seen: u64,
    /// Steps of the counter that have passed and are in no tick yet. Negative if
    /// more ticks were counted than have passed, which is what an interrupt that
    /// comes too early leaves, and a timer that is a little too fast. No more than
    /// one tick of that is remembered: who gives out many of them would not notice
    /// when as many are lost.
    left: i64,
    /// Ticks that were made up for, less the interrupts that came after all. No
    /// more than [`MOST_AT_ONCE`]: most of them never come.
    ahead: i64,
}

impl Ticks {
    /// Begins now, when the counter, which makes `length` steps in a tick, says
    /// `now`.
    pub fn new(length: u64, now: u64) -> Self {
        Self {
            length: length.clamp(1, (i64::MAX / (2 * MOST_AT_ONCE)) as u64),
            seen: now,
            left: 0,
            ahead: 0,
        }
    }

    /// The timer interrupts while the counter says `now`. Returns how many ticks
    /// the clock goes on: one, and those that no interrupt has come for; or none, if
    /// the tick of this one has been made up for.
    ///
    /// All in all that is never less than one for each interrupt, whatever the
    /// counter says. An old processor may stop it to save energy.
    pub fn interrupt(&mut self, now: u64) -> u64 {
        let length = self.length as i64;
        // A counter that goes back counts as one that has stood still.
        let passed = (now.wrapping_sub(self.seen) as i64).max(0);
        self.seen = now;
        if passed > MOST_AT_ONCE * length {
            self.left = 0;
            return 1;
        }
        self.left += passed;
        let whole = (self.left / length).max(0);
        // One that is due comes a little early now and then.
        let nearly = self.left >= length - length / 4;
        let ticks = if whole == 0 && (nearly || self.ahead == 0) { 1 } else { whole };
        self.ahead = (self.ahead + ticks - 1).min(MOST_AT_ONCE);
        self.left = (self.left - ticks * length).max(-length);
        ticks as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENGTH: u64 = 20_000_000;

    /// The ticks counted at interrupts that come at these moments, which are
    /// hundredths of a tick.
    fn counted(moments: impl IntoIterator<Item = u64>) -> Vec<u64> {
        let mut ticks = Ticks::new(LENGTH, 5_000);
        moments.into_iter().map(|moment| ticks.interrupt(5_000 + moment * (LENGTH / 100))).collect()
    }

    #[test]
    fn how_sure_a_measurement_is() {
        // 50 ms with 2,300 MHz, and a look every microsecond.
        let undisturbed = Counted::between((1_000, 3_300), (115_001_000, 115_003_300));
        assert_eq!(undisturbed, Counted { steps: 115_000_000, doubt: 4_600 });
        assert!(undisturbed.is_sure());
        // Held up for as long again before the counter was looked at, and before the time
        // had begun.
        let late = Counted::between((1_000, 3_300), (115_001_000, 230_000_000));
        assert!(!late.is_sure() && late.steps > 115_000_000);
        assert!(!Counted::between((1_000, 9_000_000), (115_001_000, 115_003_300)).is_sure());
        // The truth is always within the doubt.
        assert!(late.steps - 115_000_000 <= late.doubt);
        // A counter that begins again at nothing in between, and one that stands still.
        let from = u64::MAX - 999;
        assert_eq!(Counted::between((from, from), (114_999_000, 114_999_000)), Counted { steps: 115_000_000, doubt: 0 });
        assert_eq!(Counted::between((5, 5), (5, 5)), Counted { steps: 0, doubt: 0 });
        // One that goes back is no reason to panic.
        assert!(!Counted::between((9, 5), (7, 1)).is_sure());
    }

    #[test]
    fn a_timer_that_is_on_time_counts_one_each() {
        assert_eq!(counted([100, 200, 300, 400]), [1, 1, 1, 1]);
    }

    #[test]
    fn one_that_comes_late_is_no_tick_more() {
        assert_eq!(counted([190, 200, 300, 499, 500]), [1, 1, 1, 1, 1]);
        // The very first one may come soon after the beginning.
        assert_eq!(counted([10, 110, 210, 310]), [1, 1, 1, 1]);
    }

    #[test]
    fn those_that_were_lost_are_made_up_for() {
        assert_eq!(counted([100, 500, 600]), [1, 4, 1]);
        // The third one waited until the fifth was nearly due.
        assert_eq!(counted([100, 200, 490, 500, 600]), [1, 1, 2, 1, 1]);
        assert_eq!(counted([100, 100 + 100 * 1000, 100 + 100 * 1001]), [1, 1000, 1]);
    }

    #[test]
    fn a_timer_that_is_too_fast_does_not_hide_a_loss() {
        // Ten seconds of a timer that is one in a hundred too fast, then half a
        // second without one.
        let moments = (1..=1000).map(|number| number * 99);
        let ticks = counted(moments.chain([99_000 + 5_000]));
        assert!(ticks[..1000].iter().all(|&count| count == 1));
        assert_eq!(ticks[1000], 49);
    }

    #[test]
    fn a_timer_that_is_too_slow_is_put_right() {
        let ticks = counted((1..=1000).map(|number| number * 101));
        assert_eq!(ticks.iter().sum::<u64>(), 1010);
        assert!(ticks.iter().all(|&count| count <= 2));
    }

    #[test]
    fn those_that_come_after_all_are_not_counted_twice() {
        // Ten were made up for, and then five of them come, one right after the other.
        let moments = [100, 1100, 1101, 1102, 1103, 1104, 1105, 1200, 1300];
        assert_eq!(counted(moments), [1, 10, 0, 0, 0, 0, 0, 1, 1]);
        // Or all of them, because the machine lets the timer go faster until it has
        // caught up.
        let caught_up = (1..=45).map(|number| 1100 + number * 80);
        let ticks = counted([100, 1100].into_iter().chain(caught_up).chain([4800, 4900]));
        assert_eq!(ticks.iter().sum::<u64>(), 49);
    }

    #[test]
    fn a_machine_that_stood_still_does_not_make_up_for_it() {
        assert_eq!(counted([100, 100 + 100 * 1001, 200 + 100 * 1001]), [1, 1, 1]);
    }

    #[test]
    fn there_are_never_fewer_ticks_than_interrupts() {
        // Ten ticks are made up for, and then the counter goes at half its speed.
        let ticks = counted([100, 1100].into_iter().chain((1..=100).map(|number| 1100 + number * 50)));
        for (number, _) in ticks.iter().enumerate() {
            assert!(ticks[..=number].iter().sum::<u64>() > number as u64, "after {number} more");
        }
        assert_eq!(ticks.iter().sum::<u64>(), 102);
        // Interrupts at all kinds of moments: the clock is as far as the time.
        let (mut ticks, mut now, mut counted, mut number) = (Ticks::new(LENGTH, 0), 0, 0, 1u64);
        for _ in 0..10_000 {
            number = number.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            now += LENGTH + (number >> 33) % (LENGTH * 3);
            counted += ticks.interrupt(now);
            assert!(counted.abs_diff(now / LENGTH) <= 1);
            // And another one at once.
            now += (number >> 20) % (LENGTH / 4);
            counted += ticks.interrupt(now);
            assert!(counted.abs_diff(now / LENGTH) <= 1);
        }
    }

    #[test]
    fn a_counter_that_goes_back_does_no_harm() {
        let mut ticks = Ticks::new(LENGTH, 10 * LENGTH);
        assert_eq!(ticks.interrupt(11 * LENGTH), 1);
        assert_eq!(ticks.interrupt(3 * LENGTH), 1);
        assert_eq!(ticks.interrupt(4 * LENGTH), 1);
        assert_eq!(ticks.interrupt(7 * LENGTH), 2);
        // One that has not been measured, and one that goes all the way round.
        let mut ticks = Ticks::new(0, u64::MAX);
        assert_eq!(ticks.interrupt(0), 1);
        let mut ticks = Ticks::new(u64::MAX, 0);
        assert_eq!(ticks.interrupt(i64::MAX as u64), 1);
        assert_eq!(ticks.interrupt(u64::MAX), 1);
    }
}
