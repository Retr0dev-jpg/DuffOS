//! When a mounted volume is looked after without anybody asking for it.
//!
//! What a program writes is in the cache of the disk at first, and a power
//! cut takes it away from there. A program that cannot afford that asks for a
//! sync ([`FileSystem::sync`](crate::FileSystem::sync)); for all the others
//! [`Upkeep`] says when it is time for one: soon after the last change, and
//! not much later than that if the changes do not end. When nothing was
//! changed for a longer while the volume is settled
//! ([`FileSystem::settle`](crate::FileSystem::settle)), so that a computer
//! that is switched off while nobody uses it needs no check when it starts.
//!
//! [`Room`] knows when the user is to hear that the volume is nearly full.
//!
//! Both only count. The clock, in milliseconds from any beginning, and the
//! volume belong to the caller.

/// A volume is synced this long after the last change.
pub const SYNC_AFTER_MS: u64 = 2_000;
/// It is synced at the latest this long after the first change that is not on
/// the medium.
pub const SYNC_WITHIN_MS: u64 = 10_000;
/// It is settled this long after the last change.
pub const SETTLE_AFTER_MS: u64 = 30_000;
/// One that can be pulled out without a word is not only synced but settled, this long
/// after the last change: nobody waits for a mark to go away before they do it.
pub const SETTLE_REMOVABLE_AFTER_MS: u64 = SYNC_AFTER_MS;
/// After a failure nothing is tried for this long.
pub const RETRY_AFTER_MS: u64 = 60_000;

/// A time that does not come.
const NEVER: u64 = u64::MAX;

/// What there is to do for a volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// Nothing, until something is changed.
    Nothing,
    /// Nothing for this many milliseconds.
    In(u64),
    /// The changes have to go to the medium.
    Sync,
    /// The changes have to go to the medium, and the volume is marked as
    /// clean.
    Settle,
}

/// What is known about the changes to one volume.
#[derive(Debug)]
pub struct Upkeep {
    /// How long after the last change it is settled.
    settle_after: u64,
    /// When the first change was made that is not on the medium.
    unsynced_since: Option<u64>,
    /// When the last change was made, until the volume is settled.
    last_change: Option<u64>,
    /// Until when nothing is tried, after a failure.
    pause_until: Option<u64>,
}

impl Default for Upkeep {
    fn default() -> Self {
        Self::new()
    }
}

impl Upkeep {
    /// A volume that nothing was changed on yet.
    pub const fn new() -> Self {
        Self {
            settle_after: SETTLE_AFTER_MS,
            unsynced_since: None,
            last_change: None,
            pause_until: None,
        }
    }

    /// The same for a volume on a disk that is meant to be taken out.
    pub const fn of_a_removable_disk() -> Self {
        Self {
            settle_after: SETTLE_REMOVABLE_AFTER_MS,
            ..Self::new()
        }
    }

    /// Something was changed. Says whether there is something to do earlier
    /// now than there was before, so that whoever waits has to ask again.
    pub fn changed(&mut self, now: u64) -> bool {
        self.last_change = Some(now);
        self.unsynced_since.replace(self.unsynced_since.unwrap_or(now)).is_none()
    }

    /// What there is to do at the time `now`.
    pub fn due(&self, now: u64) -> Due {
        let Some(last) = self.last_change.filter(|_| self.pause_until != Some(NEVER)) else {
            return Due::Nothing;
        };
        let settling = last.saturating_add(self.settle_after);
        let (what, when) = match self.unsynced_since {
            Some(first) if now < settling => {
                let soon = last.saturating_add(SYNC_AFTER_MS);
                (Due::Sync, soon.min(first.saturating_add(SYNC_WITHIN_MS)))
            }
            _ => (Due::Settle, settling),
        };
        match when.max(self.pause_until.unwrap_or(0)).saturating_sub(now) {
            0 => what,
            wait => Due::In(wait),
        }
    }

    /// Every change is on the medium: the volume was synced, by whomever.
    /// Says whether an attempt before this one had failed.
    pub fn synced(&mut self) -> bool {
        self.unsynced_since = None;
        self.pause_until.take().is_some()
    }

    /// The volume was settled, or as much of it was done as can be done for a
    /// volume that has to keep its mark. Answers as [`Self::synced`] does.
    pub fn settled(&mut self) -> bool {
        self.last_change = None;
        self.synced()
    }

    /// What was due failed. It stays due, but not at once. Says whether this
    /// is news: whether the attempt before it had succeeded.
    pub fn failed(&mut self, now: u64) -> bool {
        self.pause_until.replace(now.saturating_add(RETRY_AFTER_MS)).is_none()
    }

    /// The disk of the volume is gone for good. Nothing is due any more,
    /// whatever anybody tries to change.
    pub fn abandoned(&mut self) {
        self.pause_until = Some(NEVER);
    }
}

/// Watches how full a volume is.
#[derive(Debug, Default)]
pub struct Room {
    told: bool,
}

impl Room {
    /// Less than one part in this many has to be free for a volume to be
    /// nearly full.
    const LOW_PART: u64 = 20;
    /// And less than this many bytes: on a large disk a twentieth is plenty.
    const LOW_BYTES: u64 = 2 * 1024 * 1024 * 1024;
    /// One part in this many has to be free before it is said again.
    const ENOUGH_PART: u64 = 10;

    /// A volume that nothing was said about yet.
    pub const fn new() -> Self {
        Self { told: false }
    }

    /// Takes a look, and says whether the user is to hear that the volume is
    /// nearly full. That is once, until there was enough room again.
    pub fn is_news(&mut self, free_bytes: u64, total_bytes: u64) -> bool {
        if free_bytes >= total_bytes / Self::ENOUGH_PART {
            self.told = false;
        }
        let low = free_bytes < total_bytes / Self::LOW_PART && free_bytes < Self::LOW_BYTES;
        let news = low && !self.told;
        self.told |= low;
        news
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 5_000;

    #[test]
    fn nothing_is_due_until_something_was_changed() {
        let mut upkeep = Upkeep::new();
        assert_eq!(upkeep.due(0), Due::Nothing);
        assert_eq!(upkeep.due(u64::MAX), Due::Nothing);
        // A sync that somebody asked for does not alter that.
        assert!(!upkeep.synced());
        assert_eq!(upkeep.due(u64::MAX), Due::Nothing);
    }

    #[test]
    fn a_change_is_synced_soon_and_the_volume_settled_later() {
        let mut upkeep = Upkeep::new();
        assert!(upkeep.changed(START));
        assert_eq!(upkeep.due(START), Due::In(SYNC_AFTER_MS));
        assert_eq!(upkeep.due(START + SYNC_AFTER_MS - 1), Due::In(1));
        assert_eq!(upkeep.due(START + SYNC_AFTER_MS), Due::Sync);
        assert!(!upkeep.synced());
        assert_eq!(upkeep.due(START + SYNC_AFTER_MS), Due::In(SETTLE_AFTER_MS - SYNC_AFTER_MS));
        assert_eq!(upkeep.due(START + SETTLE_AFTER_MS), Due::Settle);
        assert!(!upkeep.settled());
        assert_eq!(upkeep.due(START + SETTLE_AFTER_MS), Due::Nothing);
    }

    #[test]
    fn a_removable_disk_is_settled_where_others_are_synced() {
        let mut upkeep = Upkeep::of_a_removable_disk();
        assert!(upkeep.changed(START));
        assert_eq!(upkeep.due(START), Due::In(SETTLE_REMOVABLE_AFTER_MS));
        assert_eq!(upkeep.due(START + SETTLE_REMOVABLE_AFTER_MS), Due::Settle);
        assert!(!upkeep.settled());
        assert_eq!(upkeep.due(u64::MAX), Due::Nothing);
        // If the changes do not end, it is synced in between as well.
        let first = START + 60_000;
        for now in (first..first + SYNC_WITHIN_MS).step_by(500) {
            upkeep.changed(now);
            assert!(matches!(upkeep.due(now), Due::In(_)), "{now}");
        }
        upkeep.changed(first + SYNC_WITHIN_MS);
        assert_eq!(upkeep.due(first + SYNC_WITHIN_MS), Due::Sync);
    }

    #[test]
    fn changes_that_do_not_end_are_synced_all_the_same() {
        let mut upkeep = Upkeep::new();
        let mut synced_at = Vec::new();
        for now in (START..START + 60_000).step_by(500) {
            upkeep.changed(now);
            match upkeep.due(now) {
                Due::Sync => {
                    synced_at.push(now);
                    upkeep.synced();
                }
                Due::In(wait) => assert!(wait <= SYNC_AFTER_MS, "{wait}"),
                other => panic!("{other:?} at {now}"),
            }
        }
        // The change after a sync is the first of the next ten seconds.
        let gaps: Vec<u64> = synced_at.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert_eq!(synced_at.first(), Some(&(START + SYNC_WITHIN_MS)));
        assert!(gaps.iter().all(|gap| *gap == SYNC_WITHIN_MS + 500), "{gaps:?}");
    }

    #[test]
    fn a_sync_that_somebody_asked_for_counts() {
        let mut upkeep = Upkeep::new();
        upkeep.changed(START);
        upkeep.synced();
        assert_eq!(upkeep.due(START + SYNC_AFTER_MS), Due::In(SETTLE_AFTER_MS - SYNC_AFTER_MS));
        // The next change is a first one again: whoever waits for the
        // settling has to come earlier for it. The one after it is not.
        assert!(upkeep.changed(START + 20_000));
        assert_eq!(upkeep.due(START + 20_000), Due::In(SYNC_AFTER_MS));
        assert!(!upkeep.changed(START + 21_000));
        assert_eq!(upkeep.due(START + 21_000), Due::In(SYNC_AFTER_MS));
    }

    #[test]
    fn whoever_comes_late_settles_at_once() {
        let mut upkeep = Upkeep::new();
        upkeep.changed(START);
        assert_eq!(upkeep.due(START + SETTLE_AFTER_MS - 1), Due::Sync);
        assert_eq!(upkeep.due(START + SETTLE_AFTER_MS), Due::Settle);
        assert_eq!(upkeep.due(u64::MAX), Due::Settle);
    }

    #[test]
    fn a_failure_is_news_once_and_tried_again_after_a_while() {
        let mut upkeep = Upkeep::new();
        upkeep.changed(START);
        let first = START + SYNC_AFTER_MS;
        assert!(upkeep.failed(first));
        assert_eq!(upkeep.due(first), Due::In(RETRY_AFTER_MS));
        // Not even a new change makes it come earlier.
        upkeep.changed(first + 50_000);
        assert_eq!(upkeep.due(first + 50_000), Due::In(RETRY_AFTER_MS - 50_000));
        let second = first + RETRY_AFTER_MS;
        assert_eq!(upkeep.due(second), Due::Sync);
        assert!(!upkeep.failed(second), "the second failure in a row is no news");
        assert!(upkeep.synced(), "that it works again is news");
        assert!(!upkeep.synced());
        assert!(upkeep.failed(second), "and so is the next failure");
    }

    #[test]
    fn nothing_is_due_for_a_disk_that_is_gone() {
        let mut upkeep = Upkeep::new();
        upkeep.changed(START);
        upkeep.abandoned();
        assert_eq!(upkeep.due(START + SYNC_AFTER_MS), Due::Nothing);
        upkeep.changed(START + 40_000);
        assert_eq!(upkeep.due(START + 1_000_000), Due::Nothing);
    }

    #[test]
    fn a_volume_is_nearly_full_once() {
        const MB: u64 = 1024 * 1024;
        let mut room = Room::new();
        assert!(!room.is_news(50 * MB, 1000 * MB), "a twentieth is enough");
        assert!(room.is_news(50 * MB - 1, 1000 * MB));
        assert!(!room.is_news(10 * MB, 1000 * MB));
        assert!(!room.is_news(99 * MB, 1000 * MB));
        assert!(!room.is_news(10 * MB, 1000 * MB), "there was not enough room in between");
        assert!(!room.is_news(100 * MB, 1000 * MB));
        assert!(room.is_news(0, 1000 * MB));
        // A twentieth of a large disk is much, and of nothing nothing.
        let mut room = Room::new();
        assert!(!room.is_news(2048 * MB, 1_000_000 * MB));
        assert!(room.is_news(2048 * MB - 1, 1_000_000 * MB));
        assert!(!Room::new().is_news(0, 0));
    }
}
