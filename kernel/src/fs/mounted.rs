//! A volume that is open, with what has to be known to look after it: the one of the
//! system and all others alike.

use alloc::boxed::Box;
use alloc::string::String;

use duffos_fs::FsError;
use duffos_fs::block::BlockError;
use duffos_fs::path;
use duffos_fs::upkeep::{self, Due, Room, Upkeep};

use super::{AnyVolume, open};
use crate::drivers::disk::InUse;
use crate::klog::{log_info, log_warn, test_line};
use crate::time;

/// An open volume and what goes with it.
pub struct Mounted {
    pub volume: Box<AnyVolume>,
    /// Keeps the sectors of the volume from being used by anybody else.
    _in_use: InUse,
    /// Where its files are.
    path: String,
    upkeep: Upkeep,
    room: Room,
    /// How often the volume was synced without anybody asking for it.
    pub syncs: u32,
    /// How often [`Self::look_after`] has marked it as clean as well.
    pub settles: u32,
    /// Whether it is known that nothing can be changed on it. That can also
    /// come later, when damage is found.
    told_of_damage: bool,
}

/// What [`Mounted::look_after`] has done.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Done {
    /// Nothing was due. There is something to come in so many milliseconds, or not
    /// before something is changed.
    Nothing(Option<u64>),
    /// The changes are on the medium, and the volume may be marked as clean as well.
    Written { is_clean: bool },
    /// They are not, and it will be tried again.
    Failed,
}

impl Mounted {
    /// `volume`, whose sectors are `in_use`, with its files at `path`.
    pub fn new(volume: Box<AnyVolume>, in_use: InUse, path: &str, mut upkeep: Upkeep) -> Self {
        // What a check at the start has put right goes to the medium like any
        // change, and the volume is clean from then on.
        let health = volume.health();
        if health.marked || health.unsynced {
            upkeep.changed(time::uptime_ms());
        }
        Self {
            volume,
            _in_use: in_use,
            path: path.into(),
            upkeep,
            room: Room::new(),
            syncs: 0,
            settles: 0,
            // Whoever has opened the volume has said so.
            told_of_damage: health.read_only.is_some(),
        }
    }

    /// What the log calls it at the beginning of a line.
    fn name(&self) -> &str {
        if self.path == path::ROOT { open::ROOT.first } else { &self.path }
    }

    /// Whether damage was found on the volume that nobody was told of yet.
    fn has_bad_news(&self) -> bool {
        !self.told_of_damage && self.volume.health().read_only.is_some()
    }

    /// What was found to be damaged on it, once.
    pub fn take_bad_news(&mut self) -> Option<&'static str> {
        if !self.has_bad_news() {
            return None;
        }
        self.told_of_damage = true;
        self.volume.health().read_only
    }

    /// Whoever has just had a look at the volume tells what is wrong with it. What is found
    /// later is news again: a repair may have put everything in order.
    pub fn damage_is_told(&mut self) {
        self.told_of_damage = self.volume.health().read_only.is_some();
    }

    /// Lets `f` read something. Also says whether whoever looks after the volume has
    /// to be woken for it.
    pub fn read<R>(&mut self, f: impl FnOnce(&mut AnyVolume) -> R) -> (R, bool) {
        (f(&mut *self.volume), self.has_bad_news())
    }

    /// Lets `f` change something. Also says whether whoever looks after the volume has
    /// to be woken for it.
    pub fn change<R>(&mut self, f: impl FnOnce(&mut AnyVolume) -> R) -> (R, bool) {
        let was_marked = self.volume.health().marked;
        let result = f(&mut *self.volume);
        let health = self.volume.health();
        let mut wake = self.has_bad_news();
        // One that failed may have got no further than the mark, which
        // is on the medium at once and has to go again.
        if health.unsynced || health.marked != was_marked {
            let now = time::uptime_ms();
            wake |= self.upkeep.changed(now);
            // Between changes that follow one another closely `look_after` may
            // never find the volume free. The one that has waited for
            // too long is synced along with this one then.
            if self.upkeep.due(now) == Due::Sync {
                self.syncs += u32::from(self.write_out(false).is_ok());
            }
        }
        (result, wake)
    }

    /// Something was changed that nobody is told of.
    pub fn was_changed(&mut self) {
        self.upkeep.changed(time::uptime_ms());
    }

    /// Syncs the volume, with `settle` also marks it as clean, and keeps the
    /// books about it. The first failure in a row is logged, and that there are
    /// no more of them.
    pub fn write_out(&mut self, settle: bool) -> Result<(), FsError> {
        let result = if settle { self.volume.settle() } else { self.volume.sync() };
        match result {
            Ok(()) => {
                let had_failed = if settle { self.upkeep.settled() } else { self.upkeep.synced() };
                if had_failed {
                    log_info!("{} — its disk has all changes now", self.name());
                }
            }
            // That the disk was removed, and what it means, the log says already.
            Err(FsError::Disk(BlockError::Removed)) => self.upkeep.abandoned(),
            Err(error) => {
                if self.upkeep.failed(time::uptime_ms()) {
                    log_warn!(
                        "{} — {error}: the last changes may not be on its disk for good; trying again every {} s",
                        self.name(),
                        upkeep::RETRY_AFTER_MS / 1000
                    );
                }
            }
        }
        result
    }

    /// Does what is due for the volume.
    pub fn look_after(&mut self) -> Done {
        let settle = match self.upkeep.due(time::uptime_ms()) {
            Due::Nothing => return Done::Nothing(None),
            Due::In(wait) => return Done::Nothing(Some(wait)),
            Due::Sync => false,
            Due::Settle => true,
        };
        if self.write_out(settle).is_err() {
            return Done::Failed;
        }
        self.syncs += 1;
        let is_clean = settle && !self.volume.health().marked;
        if is_clean {
            self.settles += 1;
            test_line!("fs", "{} is marked as clean", self.path);
        }
        Done::Written { is_clean }
    }

    /// How many bytes are free, if that is so few that the user is to hear of it.
    pub fn is_nearly_full(&mut self) -> Option<u64> {
        let info = self.volume.info().ok()?;
        self.room.is_news(info.free_bytes, info.total_bytes).then_some(info.free_bytes)
    }
}
