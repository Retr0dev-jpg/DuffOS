//! When a start counts as good.
//!
//! The boot manager counts the starts that do not get to the desktop, and it
//! leaves a new version again whose first start did not. So the kernel has to
//! say that it got there. It says so neither too early, because the desktop
//! can fail right after it was painted, nor only when somebody has signed in,
//! because a computer may stand at that question for a week.

/// How long the desktop has to have been there.
pub const DESKTOP_MS: u64 = 10_000;
/// How long the first start of a new version may take from the volume to the
/// desktop. It covers a kernel that stands still but still has a timer.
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
    Failed,
}

/// Watches how far a start gets. All times are milliseconds since some moment,
/// the same for all of them.
#[derive(Debug, Clone, Copy)]
pub struct Proof {
    is_trial: bool,
    root: Volume,
    desktop_at: Option<u64>,
}

#[derive(Debug, Clone, Copy)]
enum Volume {
    /// It is being looked for, or somebody has to type the password of the
    /// disk first. That may take any time.
    Awaited,
    MountedAt(u64),
    Missing,
}

impl Proof {
    /// `is_trial`: whether it is the first start of a new version.
    pub const fn new(is_trial: bool) -> Self {
        Self {
            is_trial,
            root: Volume::Awaited,
            desktop_at: None,
        }
    }

    /// The root is mounted. The time of a new version begins here and not
    /// earlier, or it would run out while the computer waits for the password
    /// of the disk.
    pub fn root_mounted(&mut self, now_ms: u64) {
        self.root = Volume::MountedAt(now_ms);
    }

    /// There is no root, and there will be none. The desktop comes even so,
    /// with little on it, but that is no good start: the next one asks for
    /// what is to be done, or takes the version that could read the volume.
    pub fn root_missing(&mut self) {
        self.root = Volume::Missing;
    }

    /// The desktop is there, or the panel for signing in, whichever comes
    /// first. The panel stands for the desktop: everything the system is made
    /// of runs by then, and nobody may be there to sign in.
    pub fn desktop_shown(&mut self, now_ms: u64) {
        self.desktop_at.get_or_insert(now_ms);
    }

    /// What can be said now.
    pub fn verdict(&self, now_ms: u64) -> Verdict {
        match (self.root, self.desktop_at) {
            (Volume::Missing, _) if self.is_trial => Verdict::Failed,
            (Volume::MountedAt(_), Some(shown)) if now_ms.saturating_sub(shown) >= DESKTOP_MS => Verdict::Good,
            (Volume::MountedAt(mounted), None) if self.is_trial && now_ms.saturating_sub(mounted) >= TRIAL_MS => {
                Verdict::Failed
            }
            _ => Verdict::Open,
        }
    }

    /// Whether the start counts as good if the computer is now shut down in
    /// an orderly way, at which nobody waits for the ten seconds to pass.
    pub fn is_good_at_shutdown(&self) -> bool {
        matches!(self.root, Volume::MountedAt(_)) && self.desktop_at.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_seconds_of_desktop_are_a_good_start() {
        for is_trial in [false, true] {
            let mut proof = Proof::new(is_trial);
            assert_eq!(proof.verdict(500), Verdict::Open);
            proof.root_mounted(1_000);
            assert_eq!(proof.verdict(50_000), Verdict::Open);
            assert!(!proof.is_good_at_shutdown());
            proof.desktop_shown(60_000);
            assert_eq!(proof.verdict(69_999), Verdict::Open);
            assert!(proof.is_good_at_shutdown());
            // The panel for signing in came first; the desktop after it does
            // not begin anew.
            proof.desktop_shown(69_000);
            assert_eq!(proof.verdict(70_000), Verdict::Good);
            assert_eq!(proof.verdict(u64::MAX), Verdict::Good);
        }
    }

    #[test]
    fn a_new_version_has_three_minutes_from_the_volume_on() {
        let mut proof = Proof::new(true);
        // Somebody looks for the password of the disk for an hour.
        assert_eq!(proof.verdict(3_600_000), Verdict::Open);
        proof.root_mounted(3_600_000);
        assert_eq!(proof.verdict(3_779_999), Verdict::Open);
        assert_eq!(proof.verdict(3_780_000), Verdict::Failed);
        // At the last moment: then it gets its ten seconds.
        proof.desktop_shown(3_779_999);
        assert_eq!(proof.verdict(3_780_000), Verdict::Open);
        assert_eq!(proof.verdict(3_789_999), Verdict::Good);
    }

    #[test]
    fn any_other_version_has_all_the_time_there_is() {
        let mut proof = Proof::new(false);
        proof.root_mounted(0);
        assert_eq!(proof.verdict(u64::MAX), Verdict::Open);
    }

    #[test]
    fn a_desktop_without_a_volume_is_not_good() {
        for is_trial in [false, true] {
            let mut proof = Proof::new(is_trial);
            proof.desktop_shown(1_000);
            // It is not known yet that there will be none.
            assert_eq!(proof.verdict(100_000), Verdict::Open);
            proof.root_missing();
            assert_eq!(proof.verdict(100_000), if is_trial { Verdict::Failed } else { Verdict::Open });
            assert!(!proof.is_good_at_shutdown());
        }
    }

    #[test]
    fn a_clock_that_goes_back_breaks_nothing() {
        let mut proof = Proof::new(true);
        proof.root_mounted(500_000);
        assert_eq!(proof.verdict(0), Verdict::Open);
        proof.desktop_shown(500_000);
        assert_eq!(proof.verdict(0), Verdict::Open);
    }
}
