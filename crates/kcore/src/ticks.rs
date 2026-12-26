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
//!
//! While nobody works the timer need not tick at all. The same counter says then how
//! many ticks it would have been, at any moment ([`begun`]), and at the end they are
//! counted all at once ([`Ticks::go_on`]). When the timer is to come for a tick that
//! somebody waits for is worked out from the counter as well ([`Ticks::begin_of`]). So the
//! ticks begin at the same moments as if it had never stopped.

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

/// How many ticks have begun when the counter says `now`, if the one with the number zero
/// began at `zero` ([`Ticks::begin_of`]) and each takes `length` steps.
pub fn begun(now: u64, zero: u64, length: u64) -> u64 {
    // A counter that has not come so far yet has not begun anything.
    (now.wrapping_sub(zero) as i64).max(0) as u64 / length.max(1)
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

    /// What the counter says when the tick with the number `tick` begins, if `counted` have
    /// been counted so far. The number may be one that has gone by.
    pub fn begin_of(&self, tick: u64, counted: u64) -> u64 {
        let further = tick.wrapping_sub(counted).wrapping_mul(self.length);
        self.seen.wrapping_sub(self.left as u64).wrapping_add(further)
    }

    /// The timer ticks again while the counter says `now`. It had been stopped, with the wish
    /// to be woken after `most` ticks at the latest. Returns how many the clock goes on: those
    /// that have begun meanwhile.
    ///
    /// The interrupt that was wished for, or one that had been waiting when the timer was
    /// stopped, may still come. It is for none but those.
    pub fn go_on(&mut self, now: u64, most: u64) -> u64 {
        let length = self.length as i64;
        let passed = (now.wrapping_sub(self.seen) as i64).max(0);
        self.seen = now;
        self.ahead = self.ahead.max(1);
        if passed > MOST_AT_ONCE * length {
            // The machine as a whole stood still.
            self.left = 0;
            return most;
        }
        self.left += passed;
        let ticks = (self.left / length).max(0);
        self.left -= ticks * length;
        ticks as u64
    }

    /// Steps of the counter up to the beginning of the next tick, as of the last interrupt.
    pub fn to_next(&self) -> u64 {
        (self.length as i64 - self.left).max(1) as u64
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

    /// A clock whose timer is stopped now and then.
    struct Clock {
        ticks: Ticks,
        counted: u64,
        now: u64,
    }

    impl Clock {
        fn new(now: u64) -> Self {
            Self { ticks: Ticks::new(LENGTH, now), counted: 0, now }
        }

        /// The timer interrupts after so many hundredths of a tick.
        fn interrupt(&mut self, after: u64) {
            self.now += after * (LENGTH / 100);
            self.counted += self.ticks.interrupt(self.now);
        }

        /// Nobody works for so many hundredths of a tick.
        fn rest(&mut self, hundredths: u64) {
            let zero = self.ticks.begin_of(0, self.counted);
            self.now += hundredths * (LENGTH / 100);
            let shown = begun(self.now, zero, LENGTH).max(self.counted);
            self.counted += self.ticks.go_on(self.now, 100);
            // What the clock has shown meanwhile is what it says now.
            assert_eq!(self.counted, shown);
        }
    }

    #[test]
    fn a_rest_loses_no_tick_and_gives_none_away() {
        let mut clock = Clock::new(5_000);
        clock.interrupt(100);
        clock.interrupt(100);
        // Woken by a device after two ticks and a half. The timer comes at the next one.
        clock.rest(250);
        assert_eq!((clock.counted, clock.ticks.to_next()), (4, LENGTH / 2));
        clock.interrupt(50);
        assert_eq!((clock.counted, clock.ticks.to_next()), (5, LENGTH));
        // Woken by the timer, which had been told to: its interrupt is for a tick that is counted.
        clock.rest(700);
        assert_eq!(clock.counted, 12);
        clock.interrupt(0);
        assert_eq!(clock.counted, 12);
        clock.interrupt(100);
        assert_eq!(clock.counted, 13);
        // The timer was a little early. The tick is counted with its interrupt, and once.
        clock.rest(498);
        assert_eq!(clock.counted, 17);
        clock.interrupt(0);
        assert_eq!(clock.counted, 18);
        clock.interrupt(2);
        clock.interrupt(100);
        assert_eq!(clock.counted, 19);
        // A tick had been waiting when the timer was stopped.
        clock.now += LENGTH;
        clock.rest(0);
        assert_eq!(clock.counted, 20);
        clock.interrupt(0);
        clock.interrupt(100);
        assert_eq!(clock.counted, 21);
    }

    #[test]
    fn the_moment_of_a_tick() {
        let mut clock = Clock::new(1_000);
        clock.interrupt(130);
        assert_eq!(clock.counted, 1);
        // It is where it would be if the timer had been on time.
        assert_eq!(clock.ticks.begin_of(1, 1), 1_000 + LENGTH);
        assert_eq!(clock.ticks.begin_of(11, 1), 1_000 + 11 * LENGTH);
        assert_eq!(clock.ticks.to_next(), LENGTH / 100 * 70);
        // One that is counted a little early begins when it is due.
        let mut early = Clock::new(1_000);
        early.interrupt(90);
        assert_eq!((early.counted, early.ticks.begin_of(1, 1)), (1, 1_000 + LENGTH));
        assert_eq!(begun(early.now, early.ticks.begin_of(0, 1), LENGTH), 0);
        assert_eq!(begun(early.now + LENGTH / 10, early.ticks.begin_of(0, 1), LENGTH), 1);
        // The counter goes round, and began before the clock did.
        let round = Clock::new(u64::MAX - 5);
        let zero = round.ticks.begin_of(0, 0);
        assert_eq!(begun(round.now.wrapping_add(3 * LENGTH), zero, LENGTH), 3);
    }

    #[test]
    fn a_machine_that_stood_still_while_it_rested_goes_on_where_it_wanted_to() {
        let mut ticks = Ticks::new(LENGTH, 0);
        assert_eq!(ticks.go_on(LENGTH * 5_000, 40), 40);
        assert_eq!(ticks.interrupt(LENGTH * 5_000), 0);
        assert_eq!(ticks.interrupt(LENGTH * 5_001), 1);
        // A counter that goes back has stood still.
        assert_eq!(ticks.go_on(7, 40), 0);
        assert_eq!(ticks.interrupt(7 + LENGTH), 1);
    }

    #[test]
    fn rests_of_all_lengths_leave_the_clock_as_far_as_the_time() {
        let (mut clock, mut number) = (Clock::new(0), 1u64);
        for _ in 0..20_000 {
            number = number.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let next = clock.ticks.to_next().div_ceil(LENGTH / 100);
            let some = number >> 33;
            match number >> 62 {
                0 => clock.interrupt(next),
                // It is late, and some are lost.
                1 => clock.interrupt(next + some % 300),
                // Woken by something else.
                2 => clock.rest(some % 10_000),
                // The timer comes when it was told to, or a little beside that.
                _ => {
                    clock.rest((next + some % 100 * 100 + some % 7).saturating_sub(3));
                    clock.interrupt((number >> 20) % 3);
                }
            }
            let time = clock.now / LENGTH;
            assert!(clock.counted.abs_diff(time) <= 1, "{} at {time}", clock.counted);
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
