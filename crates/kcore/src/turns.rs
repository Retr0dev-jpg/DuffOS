//! Whose turn it is to show the lines of a log.
//!
//! Many tasks write lines, and one at a time can show them, on a serial port
//! that takes a hundredth of a second for each. Nobody is to wait for that, so
//! whoever finds somebody else at it leaves the line to that one. If this were
//! all, a program that writes faster than lines can be shown could keep
//! somebody else busy with its lines for as long as it likes, and would push
//! lines out of the log before anybody has seen them. So there are two more
//! rules:
//!
//! * Whoever shows lines goes on up to its own, and further only as long as
//!   nobody waits for its turn.
//! * No more than [`MAX_LEFT`] lines are left to others at a time, and none to
//!   somebody who has shown that many in one go. Whoever writes another one waits
//!   for its turn.
//!
//! So a task that writes a line now and then is not kept busy with those of
//! others for long, and one that writes many of them shows them itself.
//!
//! Nothing in here waits for anything or shows anything: [`Turns`] keeps count,
//! and says what is to be done. What must hold is that no line is forgotten:
//! whenever nobody shows lines, either all have been shown, or somebody is on
//! the way to do it.

/// Lines that may be left to whoever shows lines. On a serial port with 115200
/// bits in a second they take less than half a second.
pub const MAX_LEFT: u64 = 32;

/// What somebody does who wants lines to be shown, see [`Turns::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing more: every line has been shown, or somebody who waits for its
    /// turn will do it.
    Nothing,
    /// Takes the right to show lines if it is free. If it is not, whoever has
    /// it will do it.
    TakeIfFree,
    /// Waits for the right to show lines.
    Wait,
}

/// How many lines there are, how many of them have been shown, and how many
/// tasks wait for their turn to show some. Lines are shown in the order in which
/// they were written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turns {
    written: u64,
    shown: u64,
    /// How many had been shown when the one who shows them now began, or the
    /// last one who did.
    began: u64,
    waiting: usize,
}

impl Turns {
    pub const fn new() -> Self {
        Self {
            written: 0,
            shown: 0,
            began: 0,
            waiting: 0,
        }
    }

    /// Lines that were written so far; the number of the last one.
    pub fn written(&self) -> u64 {
        self.written
    }

    /// Lines that have been shown. They are the first ones that were written.
    pub fn shown(&self) -> u64 {
        self.shown
    }

    /// Whether somebody waits for its turn.
    pub fn is_awaited(&self) -> bool {
        self.waiting != 0
    }

    /// Lines that have not been shown yet.
    pub fn left(&self) -> u64 {
        self.written - self.shown
    }

    /// Another line was written. Returns its number.
    pub fn wrote(&mut self) -> u64 {
        self.written += 1;
        self.written
    }

    /// The next `lines` lines have been shown, or are gone and never will be.
    pub fn showed(&mut self, lines: u64) {
        self.shown = self.shown.saturating_add(lines).min(self.written);
    }

    /// Somebody begins to wait for its turn, and will not give up.
    pub fn wait(&mut self) {
        self.waiting += 1;
    }

    /// Somebody who has waited has the right to show lines now.
    pub fn waited(&mut self) {
        self.waiting = self.waiting.saturating_sub(1);
        self.begin();
    }

    /// Somebody has the right to show lines now, without having waited.
    pub fn begin(&mut self) {
        self.began = self.shown;
    }

    /// Those who wait will never run again.
    pub fn nobody_waits(&mut self) {
        self.waiting = 0;
    }

    /// What somebody does next that wants the lines up to `mine` to be shown.
    /// Asked again after it has shown lines and has given the right to do so
    /// back, since others may have found it taken in the meantime.
    pub fn step(&self, mine: u64, can_wait: bool) -> Step {
        let too_many = self.left() > MAX_LEFT || self.shown - self.began >= MAX_LEFT;
        if self.left() == 0 {
            Step::Nothing
        } else if can_wait && too_many && self.shown < mine {
            Step::Wait
        } else if self.is_awaited() {
            Step::Nothing
        } else {
            Step::TakeIfFree
        }
    }

    /// Whether somebody who has the right to show lines, and wants those up to
    /// `mine` to be shown, shows another one.
    pub fn goes_on(&self, mine: u64) -> bool {
        self.left() != 0 && (self.shown < mine || !self.is_awaited())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_shown_by_its_writer_or_left_to_whoever_shows_lines() {
        let mut turns = Turns::new();
        assert_eq!(turns.step(0, true), Step::Nothing);
        let mine = turns.wrote();
        assert_eq!((mine, turns.left()), (1, 1));
        assert_eq!(turns.step(mine, true), Step::TakeIfFree);
        // Another one comes while it is shown, and is shown as well.
        turns.wrote();
        turns.showed(1);
        assert!(turns.goes_on(mine));
        turns.showed(1);
        assert!(!turns.goes_on(mine));
        assert_eq!(turns.step(mine, true), Step::Nothing);
    }

    #[test]
    fn no_more_than_a_few_lines_are_left_to_others() {
        let mut turns = Turns::new();
        for _ in 0..MAX_LEFT {
            let mine = turns.wrote();
            assert_eq!(turns.step(mine, true), Step::TakeIfFree);
        }
        let mine = turns.wrote();
        assert_eq!(turns.step(mine, true), Step::Wait);
        // With interrupts masked nobody can wait.
        assert_eq!(turns.step(mine, false), Step::TakeIfFree);
        // Nobody waits for the sake of lines of others.
        assert_eq!(turns.step(0, true), Step::TakeIfFree);
    }

    #[test]
    fn whoever_has_shown_many_lines_is_relieved_by_the_next_writer() {
        let mut turns = Turns::new();
        turns.begin();
        // Each line is shown before the next one comes, so never are many left.
        for _ in 0..MAX_LEFT {
            let other = turns.wrote();
            assert_eq!(turns.step(other, true), Step::TakeIfFree);
            turns.showed(1);
        }
        let other = turns.wrote();
        assert_eq!(turns.step(other, true), Step::Wait);
        turns.wait();
        assert!(!turns.goes_on(1));
        // That one begins anew.
        turns.waited();
        let next = turns.wrote();
        assert_eq!(turns.step(next, true), Step::TakeIfFree);
    }

    #[test]
    fn whoever_waits_takes_over_after_the_line_of_the_one_who_shows() {
        let mut turns = Turns::new();
        let mine = turns.wrote();
        let other = turns.wrote();
        assert!(!turns.is_awaited());
        turns.wait();
        assert!(turns.is_awaited() && turns.goes_on(mine));
        turns.showed(1);
        assert!(!turns.goes_on(mine));
        // The rest is left to the one who waits, by everybody.
        assert_eq!(turns.step(mine, true), Step::Nothing);
        assert_eq!(turns.step(other, true), Step::Nothing);
        turns.waited();
        assert!(turns.goes_on(0));
        // Unless that one never runs again.
        turns.wait();
        turns.nobody_waits();
        assert_eq!(turns.step(mine, true), Step::TakeIfFree);
    }

    #[test]
    fn lines_that_are_gone_count_as_shown() {
        let mut turns = Turns::new();
        for _ in 0..10 {
            turns.wrote();
        }
        turns.showed(1 + 6);
        assert_eq!(turns.left(), 3);
        turns.showed(100);
        assert_eq!((turns.left(), turns.shown(), turns.written()), (0, 10, 10));
    }

    /// Where a task of the trial below is.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum At {
        Elsewhere,
        Asks,
        Takes,
        Waits,
        Shows,
    }

    struct Writer {
        at: At,
        mine: u64,
        /// Lines it has shown since it wrote its last one.
        shows: u64,
        most: u64,
        can_wait: bool,
    }

    /// Runs tasks that write lines side by side, one step of a random one at a
    /// time, as the kernel does it: what stands between two steps here is done
    /// there with the lock of the log held. Showing a line takes `cost` steps.
    /// The first task writes a line now and then, the others as many as they
    /// can. Returns the first one.
    fn trial(others: usize, cost: u64, can_wait: bool, seed: u64) -> Writer {
        let mut random = seed;
        let mut next = |below: u64| {
            random = random.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
            (random >> 33) % below
        };
        let writer = |can_wait| Writer {
            at: At::Elsewhere,
            mine: 0,
            shows: 0,
            most: 0,
            can_wait,
        };
        let mut writers: Vec<Writer> = (0..=others).map(|index| writer(index != 0 || can_wait)).collect();
        let mut turns = Turns::new();
        let mut holder = None;
        let mut step = 0u64;
        loop {
            step += 1;
            let writing = step < 200_000;
            let count = writers.len() as u64;
            if !writing && writers.iter().all(|writer| writer.at == At::Elsewhere) {
                break;
            }
            assert!(step < 10_000_000, "somebody never comes to an end");
            let index = next(count) as usize;
            let writer = &mut writers[index];
            match writer.at {
                At::Elsewhere if writing && (index != 0 || next(50) == 0) => {
                    writer.mine = turns.wrote();
                    writer.shows = 0;
                    writer.at = At::Asks;
                }
                At::Elsewhere => {}
                At::Asks => {
                    writer.at = match turns.step(writer.mine, writer.can_wait) {
                        Step::Nothing => At::Elsewhere,
                        Step::TakeIfFree => At::Takes,
                        Step::Wait => {
                            turns.wait();
                            At::Waits
                        }
                    };
                }
                At::Takes if holder.is_none() => {
                    holder = Some(index);
                    turns.begin();
                    writer.at = At::Shows;
                }
                At::Takes => writer.at = At::Elsewhere,
                At::Waits if holder.is_none() => {
                    holder = Some(index);
                    turns.waited();
                    writer.at = At::Shows;
                }
                At::Waits => {}
                At::Shows if !turns.goes_on(writer.mine) => {
                    holder = None;
                    writer.at = At::Asks;
                }
                At::Shows if next(cost) == 0 => {
                    turns.showed(1);
                    writer.shows += 1;
                    writer.most = writer.most.max(writer.shows);
                }
                At::Shows => {}
            }
            // Who cannot wait may write one after the other all the same.
            assert!(!can_wait || turns.left() <= MAX_LEFT + count, "more lines are left than may be");
        }
        assert_eq!((turns.left(), holder), (0, None), "a line was forgotten");
        assert!(turns.written() > 100);
        writers.swap_remove(0)
    }

    #[test]
    fn nobody_is_kept_busy_with_the_lines_of_others() {
        for seed in 0..10 {
            for others in [1, 2, 5, 15] {
                for cost in [1, 2, 3, 4, 8, 30] {
                    for can_wait in [true, false] {
                        let first = trial(others, cost, can_wait, seed);
                        // Those before its own, and as many again until
                        // somebody takes over. Now and then it goes on after
                        // that, because one more came just as it gave the
                        // right back.
                        assert!(
                            first.most <= 4 * MAX_LEFT,
                            "{} lines of {others} others were shown for one of its own (cost {cost}, seed {seed})",
                            first.most
                        );
                    }
                }
            }
        }
    }
}
