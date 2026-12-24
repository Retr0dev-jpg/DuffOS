//! When the pictures of a GIF that moves are to be seen.
//!
//! An [`Animation`](crate::Animation) makes one picture after the other and knows
//! nothing of the time. A [`Play`] is told what the clock says, in thousandths of a
//! second since some beginning, and says when the next one has to be there. It leaves
//! half of the time to others, however much work the pictures are.

/// How far a picture that moves is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Play {
    stopped: bool,
    /// The last one was shown, and stays.
    over: bool,
    /// When the next one is to be seen.
    due: u64,
    /// How many were shown, since when, and how much of that time it took to make
    /// them.
    count: u32,
    begun: u64,
    worked: u64,
}

impl Play {
    /// The first picture is seen from now on, for so many thousandths of a second.
    pub fn new(now: u64, ms: u32) -> Self {
        Self { stopped: false, over: false, due: now.saturating_add(ms.into()), count: 1, begun: now, worked: 0 }
    }

    /// When the next picture is to be there; nothing if none is to come.
    pub fn due(&self) -> Option<u64> {
        (!self.stopped && !self.over).then_some(self.due)
    }

    /// Whether the last one was shown.
    pub fn is_over(&self) -> bool {
        self.over
    }

    /// The next picture is seen now, and stays for `ms`. It was begun at `begun`, and
    /// `away` of the time since then somebody else has used. In that time the pictures
    /// may have been stopped, or have begun anew.
    pub fn shown(&mut self, begun: u64, now: u64, away: u64, ms: u32) {
        let took = now.saturating_sub(begun).saturating_sub(away);
        self.count = self.count.saturating_add(1);
        // What was done before they went on is not of that time.
        self.worked = self.worked.saturating_add(took.min(now.saturating_sub(self.begun)));
        // A picture that comes a little late does not make the next one late. One that
        // comes later than the next one should does.
        let ms = u64::from(ms);
        let from = if now.saturating_sub(self.due) < ms { self.due } else { now };
        // Whatever it takes to make one, as much time again is left to others.
        self.due = from.saturating_add(ms).max(now.saturating_add(took));
    }

    /// There was no other picture: the one that is seen stays.
    pub fn end(&mut self) {
        self.over = true;
    }

    /// No other picture is to come, until [`Play::go_on`].
    pub fn stop(&mut self) {
        self.stopped = true;
    }

    /// The next picture is to be there now. After the last one that is the first one:
    /// the animation has to be [rewound](crate::Animation::rewind) for that.
    pub fn go_on(&mut self, now: u64) {
        *self = Self { count: 0, ..Self::new(now, 0) };
    }

    /// How many pictures were shown since the first one, or since they went on, in how
    /// many thousandths of a second, and how many percent of that time went into
    /// making them.
    pub fn tally(&self, now: u64) -> (u32, u64, u64) {
        let passed = now.saturating_sub(self.begun);
        (self.count, passed, self.worked.saturating_mul(100) / passed.max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_come_as_often_as_they_say() {
        let mut play = Play::new(1000, 40);
        // Each takes a few thousandths and is begun a little late, and still the
        // fiftieth is there when it should be.
        for number in 1..=50 {
            let due = play.due().unwrap();
            assert_eq!(due, 1000 + 40 * number);
            play.shown(due + number % 7, due + number % 7 + 5, 0, 40);
        }
        assert_eq!(play.tally(3000), (51, 2000, 12));
    }

    #[test]
    fn half_of_the_time_is_left_to_others() {
        // For each time a picture stays, and each time it takes to make one.
        for ms in [20, 50, 100, 655_350] {
            for took in [0, 1, 9, 10, 11, 19, 20, 21, 49, 50, 99, 100, 101, 5000] {
                let mut play = Play::new(0, ms);
                let mut now = 0;
                for _ in 0..100 {
                    now = play.due().unwrap().max(now);
                    play.shown(now, now + took, 0, ms);
                    now += took;
                    assert!(play.due().unwrap() >= now + took, "{ms}, {took}");
                }
                let end = play.due().unwrap();
                assert!(play.tally(end).2 <= 50, "{ms}, {took}: {:?}", play.tally(end));
                // Nor does one stay longer than it has to for that.
                assert!(end <= 101 * u64::from(ms).max(2 * took), "{ms}, {took}: {end}");
            }
        }
    }

    #[test]
    fn what_is_done_in_between_is_no_work_for_the_pictures() {
        // Somebody has read the properties of the file for a minute while a picture was
        // made. The next one does not wait for another minute.
        let mut play = Play::new(0, 100);
        play.shown(100, 60_130, 60_000, 100);
        assert_eq!(play.due(), Some(60_230));
        assert_eq!(play.tally(60_130), (2, 60_130, 0));
        // The time of others is not known to the last thousandth.
        play.shown(60_230, 60_240, 20, 100);
        assert_eq!(play.due(), Some(60_330));
    }

    #[test]
    fn stopping_and_going_on_can_happen_while_a_picture_is_made() {
        let mut play = Play::new(0, 100);
        play.stop();
        assert_eq!(play.due(), None);
        play.shown(100, 140, 0, 100);
        assert_eq!(play.due(), None);
        // Going on is asked for later than the picture was begun.
        play.go_on(500);
        assert_eq!((play.due(), play.tally(500)), (Some(500), (0, 0, 0)));
        play.stop();
        play.go_on(540);
        play.shown(500, 560, 0, 100);
        assert_eq!((play.due(), play.tally(620)), (Some(640), (1, 80, 25)));
        // After it was there, and before.
        play.go_on(700);
        play.shown(600, 650, 0, 100);
        assert_eq!(play.due(), Some(800));
    }

    #[test]
    fn the_last_one_stays_until_all_are_wanted_again() {
        let mut play = Play::new(0, 100);
        play.end();
        assert!(play.is_over() && play.due().is_none());
        play.go_on(900);
        assert!(!play.is_over());
        assert_eq!((play.due(), play.tally(1000)), (Some(900), (0, 100, 0)));
    }
}
