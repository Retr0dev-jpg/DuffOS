//! When a start counts as good, and when that of a new version is over.
//!
//! The boot manager counts the starts that do not get to the desktop, and it
//! leaves a new version again whose first start did not. So the kernel has to
//! say that it got there. It says so neither too early, because the desktop
//! can fail right after it was painted, nor only when somebody has signed in,
//! because a computer may stand at that question for a week.
//!
//! # What moves on
//!
//! A new version that hangs has to come to an end by itself. How long a start
//! takes says nothing about that: one computer reads a hundred megabytes from a
//! slow stick, another one repairs its volume for half an hour, and at a third
//! one somebody looks for the password of the disk. So it is not asked how long
//! it takes, but whether anything has happened of late. Two have to move on:
//!
//! * the task that starts the system ([`Proof::start_moves`]), from the moment
//!   on at which there is a clock;
//! * the desktop ([`Proof::desktop_moves`]), once it has been waited for
//!   ([`Proof::desktop_is_due`]). It looks around some times in a second also if
//!   nobody does anything.
//!
//! If one of them does not for [`TRIAL_MS`], the first start of a new version
//! has failed. In any other start nobody is waited for: nothing is ended in a
//! version that has proved itself.

/// How long the desktop has to have been there, and to have moved on.
pub const DESKTOP_MS: u64 = 10_000;
/// How long the first start of a new version may stand still. It covers a
/// kernel that does so but still has a timer. A disk that does not answer takes
/// less, with all the attempts there are.
pub const TRIAL_MS: u64 = 3 * 60 * 1000;

/// What is known about the start that is going on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing can be said yet.
    Open,
    /// It got to the desktop: `Record::started_well` is due.
    Good,
    /// It is the first start of a new version, and that will not get there
    /// any more: the computer goes back to the version before.
    Failed(Failure),
}

/// Why the first start of a new version is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// It has no volume to run from.
    NoVolume,
    /// The start has not moved on.
    StartStands,
    /// Everything else is started, and the desktop has not come.
    NoDesktop,
    /// The desktop has come, and has not moved on.
    DesktopStands,
}

/// Watches how far a start gets. All times are milliseconds since some moment,
/// the same for all of them.
#[derive(Debug, Clone, Copy)]
pub struct Proof {
    is_trial: bool,
    volume: Volume,
    /// When the task that starts the system has moved on last.
    start_moved: u64,
    desktop: Desktop,
}

#[derive(Debug, Clone, Copy)]
enum Volume {
    /// It is being looked for, or somebody has to type the password of the
    /// disk first. That may take any time.
    Awaited,
    Mounted,
    Missing,
}

#[derive(Debug, Clone, Copy)]
enum Desktop {
    /// It is not its turn yet.
    Later,
    /// It has been waited for since then.
    DueSince(u64),
    /// Since when it is there, and when it has moved on last.
    There { since: u64, moved: u64 },
}

impl Proof {
    /// `is_trial`: whether it is the first start of a new version.
    pub const fn new(is_trial: bool, now_ms: u64) -> Self {
        Self {
            is_trial,
            volume: Volume::Awaited,
            start_moved: now_ms,
            desktop: Desktop::Later,
        }
    }

    /// The root is mounted.
    pub fn root_mounted(&mut self) {
        self.volume = Volume::Mounted;
    }

    /// There is no root, and there will be none. The desktop comes even so,
    /// with little on it, but that is no good start: the next one asks for
    /// what is to be done, or takes the version that could read the volume.
    pub fn root_missing(&mut self) {
        self.volume = Volume::Missing;
    }

    /// The task that starts the system, and looks after it later on, has got a
    /// step further.
    pub fn start_moves(&mut self, now_ms: u64) {
        self.start_moved = now_ms;
    }

    /// Everything else is started: now the desktop has to come.
    pub fn desktop_is_due(&mut self, now_ms: u64) {
        if matches!(self.desktop, Desktop::Later) {
            self.desktop = Desktop::DueSince(now_ms);
        }
    }

    /// The desktop is there, or the panel for signing in, whichever comes
    /// first, and has just looked around again. The panel stands for the
    /// desktop: everything the system is made of runs by then, and nobody may
    /// be there to sign in.
    pub fn desktop_moves(&mut self, now_ms: u64) {
        self.desktop = match self.desktop {
            Desktop::There { since, .. } => Desktop::There { since, moved: now_ms },
            Desktop::Later | Desktop::DueSince(_) => Desktop::There { since: now_ms, moved: now_ms },
        };
    }

    /// What can be said now.
    pub fn verdict(&self, now_ms: u64) -> Verdict {
        let stands = |since: u64| now_ms.saturating_sub(since) >= TRIAL_MS;
        if self.is_trial {
            let failure = match (self.volume, self.desktop) {
                (Volume::Missing, _) => Some(Failure::NoVolume),
                // Nobody but this task can say that the start was a good one.
                _ if stands(self.start_moved) => Some(Failure::StartStands),
                (_, Desktop::DueSince(since)) if stands(since) => Some(Failure::NoDesktop),
                (_, Desktop::There { moved, .. }) if stands(moved) => Some(Failure::DesktopStands),
                _ => None,
            };
            if let Some(failure) = failure {
                return Verdict::Failed(failure);
            }
        }
        match (self.volume, self.desktop) {
            (Volume::Mounted, Desktop::There { since, moved }) if moved.saturating_sub(since) >= DESKTOP_MS => Verdict::Good,
            _ => Verdict::Open,
        }
    }

    /// Whether the start counts as good if the computer is now shut down in
    /// an orderly way, at which nobody waits for the ten seconds to pass.
    /// `has_ended`: whether the desktop has done so when it was told to. One
    /// that has not stands still, and that may be why somebody has pressed the
    /// power button. Then it has to have shown before that it goes on.
    pub fn is_good_at_shutdown(&self, has_ended: bool) -> bool {
        match (self.volume, self.desktop) {
            (Volume::Mounted, Desktop::There { since, moved }) => has_ended || moved.saturating_sub(since) >= DESKTOP_MS,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAILED: Verdict = Verdict::Failed(Failure::StartStands);

    #[test]
    fn ten_seconds_of_desktop_are_a_good_start() {
        for is_trial in [false, true] {
            let mut proof = Proof::new(is_trial, 500);
            assert_eq!(proof.verdict(500), Verdict::Open);
            proof.root_mounted();
            assert_eq!(proof.verdict(50_000), Verdict::Open);
            assert!(!proof.is_good_at_shutdown(true));
            proof.desktop_moves(60_000);
            proof.start_moves(60_000);
            assert!(proof.is_good_at_shutdown(true));
            // The panel for signing in came first; the desktop after it does
            // not begin anew.
            proof.desktop_moves(69_999);
            assert_eq!(proof.verdict(70_100), Verdict::Open);
            proof.desktop_moves(70_000);
            assert_eq!(proof.verdict(70_100), Verdict::Good);
        }
    }

    #[test]
    fn a_desktop_that_stands_still_is_no_good_start() {
        for is_trial in [false, true] {
            let mut proof = Proof::new(is_trial, 0);
            proof.root_mounted();
            proof.desktop_moves(20_000);
            proof.desktop_moves(29_000);
            // The task that looks after the system goes on.
            proof.start_moves(208_000);
            assert_eq!(proof.verdict(208_999), Verdict::Open);
            let stands = Verdict::Failed(Failure::DesktopStands);
            assert_eq!(proof.verdict(209_000), if is_trial { stands } else { Verdict::Open });
            // It was only slow.
            proof.desktop_moves(209_001);
            assert_eq!(proof.verdict(209_001), Verdict::Good);
        }
    }

    #[test]
    fn a_new_version_must_not_stand_still_for_three_minutes() {
        let mut proof = Proof::new(true, 1_000);
        // Before there is a volume as well.
        assert_eq!(proof.verdict(180_999), Verdict::Open);
        assert_eq!(proof.verdict(181_000), FAILED);
        // Somebody looks for the password of the disk for an hour, and the panel for it
        // moves on.
        for minute in 1..=60 {
            proof.start_moves(minute * 60_000);
            assert_eq!(proof.verdict(minute * 60_000 + 59_999), Verdict::Open);
        }
        proof.root_mounted();
        assert_eq!(proof.verdict(3_779_999), Verdict::Open);
        assert_eq!(proof.verdict(3_780_000), FAILED);
        // At the last moment: then it gets its ten seconds.
        proof.start_moves(3_779_999);
        proof.desktop_moves(3_779_999);
        assert_eq!(proof.verdict(3_780_000), Verdict::Open);
        proof.desktop_moves(3_789_999);
        assert_eq!(proof.verdict(3_789_999), Verdict::Good);
    }

    #[test]
    fn the_desktop_is_waited_for_when_everything_else_is_started() {
        let mut proof = Proof::new(true, 0);
        proof.root_mounted();
        proof.start_moves(500_000);
        assert_eq!(proof.verdict(500_000), Verdict::Open);
        proof.desktop_is_due(500_000);
        // It is said time and again, and counts from the first time on.
        proof.desktop_is_due(600_000);
        proof.start_moves(680_000);
        assert_eq!(proof.verdict(679_999), Verdict::Open);
        assert_eq!(proof.verdict(680_000), Verdict::Failed(Failure::NoDesktop));
        // Once it is there it is not waited for any more.
        proof.desktop_moves(680_000);
        proof.desktop_is_due(690_000);
        assert_eq!(proof.verdict(680_001), Verdict::Open);
        proof.desktop_moves(690_000);
        assert_eq!(proof.verdict(690_000), Verdict::Good);
    }

    #[test]
    fn the_task_of_the_system_has_to_go_on_as_well() {
        let mut proof = Proof::new(true, 0);
        proof.root_mounted();
        proof.desktop_moves(1_000);
        proof.desktop_moves(179_000);
        assert_eq!(proof.verdict(179_999), Verdict::Good);
        // Nobody has written down that this start was good, and nobody will.
        assert_eq!(proof.verdict(180_000), FAILED);
    }

    #[test]
    fn any_other_version_has_all_the_time_there_is() {
        let mut proof = Proof::new(false, 0);
        assert_eq!(proof.verdict(u64::MAX), Verdict::Open);
        proof.root_mounted();
        assert_eq!(proof.verdict(u64::MAX), Verdict::Open);
        proof.desktop_is_due(1_000);
        assert_eq!(proof.verdict(u64::MAX), Verdict::Open);
    }

    #[test]
    fn a_desktop_without_a_volume_is_not_good() {
        for is_trial in [false, true] {
            let mut proof = Proof::new(is_trial, 0);
            proof.desktop_moves(1_000);
            proof.desktop_moves(100_000);
            // It is not known yet that there will be none.
            assert_eq!(proof.verdict(100_000), Verdict::Open);
            proof.root_missing();
            let failed = Verdict::Failed(Failure::NoVolume);
            assert_eq!(proof.verdict(100_000), if is_trial { failed } else { Verdict::Open });
            assert!(!proof.is_good_at_shutdown(true));
        }
    }

    #[test]
    fn whoever_switches_off_a_desktop_that_stands_still_has_seen_no_good_start() {
        for is_trial in [false, true] {
            let mut proof = Proof::new(is_trial, 0);
            proof.root_mounted();
            proof.desktop_moves(20_000);
            proof.desktop_moves(29_999);
            assert!(!proof.is_good_at_shutdown(false) && proof.is_good_at_shutdown(true));
            // It went on for long enough, and something else holds it up at its end.
            proof.desktop_moves(30_000);
            assert!(proof.is_good_at_shutdown(false));
        }
    }

    #[test]
    fn a_clock_that_goes_back_breaks_nothing() {
        let mut proof = Proof::new(true, 500_000);
        proof.root_mounted();
        assert_eq!(proof.verdict(0), Verdict::Open);
        proof.desktop_moves(500_000);
        proof.desktop_moves(400_000);
        assert_eq!(proof.verdict(0), Verdict::Open);
    }
}
