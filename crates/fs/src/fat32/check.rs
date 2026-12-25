//! Volume check after an unclean shutdown.
//!
//! The driver orders its writes so that an interrupted operation can only
//! leave harmless leftovers:
//!
//! * clusters that are allocated but belong to no file or folder,
//! * clusters beyond the end of a file whose size was not updated any more,
//! * the long-name part of a folder entry whose main part was never written,
//! * a second name for a file or a folder, where it was being renamed or
//!   moved, or put in the place of another file: the new name leads to it
//!   before the old one is taken away. A file without contents has no cluster
//!   by which two names of it could be told from two empty files: both stay.
//!
//! The check walks every folder, verifies that this is indeed all that is
//! wrong, and then removes the leftovers. If the structure itself is damaged,
//! it looks whether the damage is in the first FAT and the second one is good
//! (see [`rescue`](super::rescue)). It deliberately repairs nothing else: then
//! the volume is left exactly as it is, still marked dirty, for a real repair
//! tool.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::ControlFlow;

use super::dir::{self, SLOT_SIZE};
use super::rescue::Rescue;
use super::table::Link;
use super::Fat32;
use crate::FsError;
use crate::progress::Progress;
use crate::block::{BlockDevice, SECTOR_SIZE};
use crate::memory::{self, push, zeros};

/// What [`Fat32::check`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CheckReport {
    pub files: u32,
    pub folders: u32,
    /// Clusters that were allocated without holding anything (see the module
    /// documentation). They have been freed, unless `damage` is set.
    pub reclaimed_clusters: u32,
    /// Long-name slots without an entry. They have been cleared, unless
    /// `damage` is set.
    pub orphaned_slots: u32,
    /// Names that led to the same contents as another name: what a
    /// renaming leaves that was cut short. They have been removed, unless
    /// `damage` is set.
    pub second_names: u32,
    /// Sectors of the FAT copies that had to be made equal to the one that
    /// counts.
    pub mirrored_sectors: u64,
    /// The first FAT was damaged and another one was used. Everything else here
    /// is what the check found with that one.
    pub rescue: Option<Rescue>,
    /// The first structural problem found, if any. Nothing was changed then.
    pub damage: Option<&'static str>,
}

impl CheckReport {
    /// How many files and folders there are.
    pub(super) fn entries(&self) -> u32 {
        self.files + self.folders
    }
}

/// How many chains that belong to nothing are looked at, one request to the
/// disk for each. A session that was cut short leaves a few, and a FAT that is
/// damaged can have as many as there are clusters.
const MOST_LOST_CHAINS: usize = 4096;

/// What the walk through the folders found to clean up.
#[derive(Default)]
struct Leftovers {
    /// Files with more clusters than their size needs: (last cluster that is
    /// needed, first cluster that is not).
    overlong_chains: Vec<(u32, u32)>,
    /// First clusters of the folders that contain orphaned long-name slots.
    folders_with_orphans: Vec<u32>,
    /// Entries that are the second name of something.
    second_names: Vec<Place>,
    /// The last clusters of the folders that do not say where they end: every
    /// slot is used. A folder that has just become full looks like that, and so
    /// does one that has lost the end of its chain, with all that is in it.
    open_ends: Vec<u32>,
}

/// What a walk through all folders has found, by the FAT that was read.
pub(super) struct Walk {
    /// Files, folders and damage. The rest is for the check to fill in.
    pub report: CheckReport,
    /// The clusters that belong to something.
    owned: ClusterSet,
    leftovers: Leftovers,
    /// What the FAT says about the clusters that belong to nothing: how many
    /// are free, how many are lost, and of how many it says nonsense. Zero if
    /// there is damage; nobody has looked then.
    free: u32,
    lost: u32,
    nonsense: u32,
    /// Whether there may be more on the volume than the walk has come across.
    lacks_something: bool,
}

impl Walk {
    /// How many files and folders another FAT has to lead to, if there is one,
    /// to be the better one. `None` if this one is good enough.
    fn wants(&self) -> Option<u32> {
        if self.report.damage.is_some() {
            Some(0)
        } else if self.lacks_something {
            Some(self.report.entries() + 1)
        } else {
            (self.nonsense > 0).then_some(self.report.entries())
        }
    }

    /// Whether nothing at all speaks against the FAT that was read. That a
    /// chain is longer than its file does: it may be from a time when the file
    /// was longer, and so may be the others.
    pub(super) fn is_beyond_doubt(&self) -> bool {
        self.wants().is_none() && self.leftovers.overlong_chains.is_empty()
    }
}

/// Where a folder entry is.
#[derive(Clone, Copy)]
struct Place {
    /// First cluster of the folder that holds the entry.
    folder: u32,
    first_slot: usize,
    short_slot: usize,
}

/// An entry the walk has come across, by the contents it leads to.
struct Seen {
    place: Place,
    size: u32,
    is_dir: bool,
    /// When the entry was made ([`dir::made`]).
    made: u64,
}

/// What is kept of one entry at the most, in the map of all of them, which may be half
/// empty, and in the lists of what is to be done.
const MOST_KEPT_BYTES: usize = 2 * (size_of::<u32>() + size_of::<Seen>() + size_of::<Place>());

/// A set of cluster numbers, one bit each.
struct ClusterSet(Vec<u8>);

impl ClusterSet {
    fn new(cluster_limit: u32) -> Result<Self, FsError> {
        Ok(Self(zeros(cluster_limit as usize / 8 + 1)?))
    }

    fn contains(&self, cluster: u32) -> bool {
        self.0[cluster as usize / 8] & (1 << (cluster % 8)) != 0
    }

    /// Adds a cluster. Returns `false` if it was already in the set.
    fn insert(&mut self, cluster: u32) -> bool {
        let new = !self.contains(cluster);
        self.0[cluster as usize / 8] |= 1 << (cluster % 8);
        new
    }
}

impl<D: BlockDevice> Fat32<D> {
    /// Checks the structure of the whole volume and frees lost clusters.
    ///
    /// Meant for a volume that [`Self::was_dirty`]. If the check finds no
    /// damage, the volume counts as sound again and
    /// [`unmount`](crate::FileSystem::unmount) will mark it clean. Disk
    /// errors are returned as errors; damage is reported in the result.
    pub fn check(&mut self) -> Result<CheckReport, FsError> {
        self.check_and_say(&mut |_| {})
    }

    /// Does what [`Self::check`] does, and tells `say` how far it is, in
    /// thousandths. The folders are most of it, or the FAT is: which of them
    /// nobody knows before it is over.
    pub(super) fn check_and_say(&mut self, say: &mut dyn FnMut(u32)) -> Result<CheckReport, FsError> {
        let mut progress = Progress::new(say);
        let report = self.check_all(&mut progress)?;
        progress.end();
        Ok(report)
    }

    fn check_all(&mut self, progress: &mut Progress<'_>) -> Result<CheckReport, FsError> {
        progress.part(500);
        let mut walk = self.walk(progress)?;
        match walk.wants().map(|entries| self.use_other_table(entries)) {
            Some(Ok((other, rescue))) => {
                walk = other;
                walk.report.rescue = Some(rescue);
            }
            // What only the other one knows of would be freed here, and then it
            // would be written over.
            Some(Err(entries)) if walk.report.damage.is_none() && entries > walk.report.entries() => {
                walk.report.damage = Some("the file allocation tables do not agree on what a folder holds");
            }
            _ => {}
        }
        let Walk { mut report, owned, leftovers, free, lost, .. } = walk;
        if report.damage.is_some() {
            return Ok(report);
        }

        // Long-name slots that belong to no entry become free slots.
        for folder in leftovers.folders_with_orphans {
            let mut directory = self.load_dir(folder)?;
            let (Some(&first), Some(&last)) = (directory.orphans.first(), directory.orphans.last()) else {
                continue;
            };
            self.mark_dirty()?;
            for &slot in &directory.orphans {
                directory.raw[slot * SLOT_SIZE] = dir::SLOT_DELETED;
            }
            self.store_dir(&directory, first..last + 1)?;
            report.orphaned_slots += directory.orphans.len() as u32;
        }

        // Of two names for the same contents, one goes. The contents stay.
        for place in leftovers.second_names {
            let mut directory = self.load_dir(place.folder)?;
            self.mark_dirty()?;
            for slot in place.first_slot..=place.short_slot {
                directory.raw[slot * SLOT_SIZE] = dir::SLOT_DELETED;
            }
            self.store_dir(&directory, place.first_slot..place.short_slot + 1)?;
            report.second_names += 1;
        }

        // Files whose chain is longer than their size: end the chain where
        // the file ends, and only then free what followed.
        for (last, excess) in leftovers.overlong_chains {
            self.mark_dirty()?;
            self.fat.mark_end(&mut self.device, last)?;
            self.fat.flush(&mut self.device)?;
            report.reclaimed_clusters += self.free_chain(excess)?;
        }

        // Everything that can be reached is accounted for. Whatever else is
        // allocated belongs to nothing.
        if lost > 0 {
            self.mark_dirty()?;
            for cluster in 2..self.geometry.cluster_limit() {
                let link = self.fat.get(&mut self.device, cluster)?;
                if matches!(link, Link::Next(_) | Link::End) && !owned.contains(cluster) {
                    self.fat.mark_free(&mut self.device, cluster)?;
                    report.reclaimed_clusters += 1;
                }
            }
        }
        // Where one FAT counts and the others cannot be written, it stays that
        // way: that is what such a volume is for. Only if it is news that the
        // others are damaged, the mark stays too, and the next check tries once
        // more.
        progress.part(1000);
        report.mirrored_sectors = match self.mirror_tables(progress) {
            Err(_) if self.geometry.active_fat.is_some() => 0,
            result => result?,
        };
        if !self.lost_fat && let Some(rescue) = &mut report.rescue {
            rescue.not_put_back = None;
        }

        self.chains.clear();
        self.in_doubt.clear();
        self.free_clusters = Some(free + report.reclaimed_clusters);
        self.next_free = 2;
        self.info_stale = true;
        self.trusted = !self.lost_fat;
        // Whatever an earlier failure of the disk left behind has been
        // found and dealt with.
        self.device.failed = false;
        Ok(report)
    }

    /// Walks through all folders, and then through the FAT. Damage is a part of
    /// the result.
    pub(super) fn walk(&mut self, progress: &mut Progress<'_>) -> Result<Walk, FsError> {
        let mut walk = Walk {
            report: CheckReport::default(),
            owned: ClusterSet::new(self.geometry.cluster_limit())?,
            leftovers: Leftovers::default(),
            free: 0,
            lost: 0,
            nonsense: 0,
            lacks_something: false,
        };
        match self.claim_tree(&mut walk.owned, &mut walk.leftovers, &mut walk.report, progress) {
            Ok(()) => {}
            Err(FsError::Corrupt(what)) => {
                walk.report.damage = Some(what);
                return Ok(walk);
            }
            Err(error) => return Err(error),
        }
        progress.part(750);
        let limit = u64::from(self.geometry.cluster_limit());
        self.fat.scan(&mut self.device, |cluster, link| {
            if cluster % 1024 == 0 {
                progress.at(cluster.into(), limit);
            }
            match link {
                Link::Free => walk.free += 1,
                Link::Next(_) | Link::End => walk.lost += u32::from(!walk.owned.contains(cluster)),
                Link::Bad => {}
                // Those in use have been looked at.
                Link::Invalid => walk.nonsense += 1,
            }
            ControlFlow::Continue(())
        })?;
        // Any place on the disk can be taken for a root folder, and most look
        // like one without an entry. A FAT that says nonsense is not the one to
        // look for lost folders with: it can name any number of places.
        walk.lacks_something = walk.nonsense == 0
            && (walk.lost > 0 && walk.report.entries() == 0 || self.is_folder_cut_off(&walk)?);
        Ok(walk)
    }

    /// Whether some folder has more clusters than its chain, by what they hold
    /// and what the other FATs say. If that would take too long to find out, it
    /// may have.
    fn is_folder_cut_off(&mut self, walk: &Walk) -> Result<bool, FsError> {
        let mut candidates = Vec::new();
        for &end in &walk.leftovers.open_ends {
            for copy in 0..self.geometry.fat_count {
                // One that cannot be read says nothing.
                if let Ok(Link::Next(next)) = self.fat.get_from_copy(&mut self.device, copy, end) {
                    push(&mut candidates, next)?;
                }
            }
        }
        if !walk.leftovers.open_ends.is_empty() && walk.lost > 0 {
            // The rest of a folder is a chain that belongs to nothing, and only
            // its first cluster is of interest: a copy that was cut short can
            // leave millions behind it.
            let mut followed = ClusterSet::new(self.geometry.cluster_limit())?;
            let mut chains = 0;
            candidates.try_reserve(MOST_LOST_CHAINS + 1)?;
            self.fat.scan(&mut self.device, |_, link| {
                if let Link::Next(next) = link {
                    followed.insert(next);
                }
                ControlFlow::Continue(())
            })?;
            self.fat.scan(&mut self.device, |cluster, link| {
                let in_use = matches!(link, Link::Next(_) | Link::End);
                if in_use && !walk.owned.contains(cluster) && !followed.contains(cluster) {
                    candidates.push(cluster);
                    chains += 1;
                }
                if chains <= MOST_LOST_CHAINS { ControlFlow::Continue(()) } else { ControlFlow::Break(()) }
            })?;
            if chains > MOST_LOST_CHAINS {
                return Ok(true);
            }
        }
        let mut sector = [0u8; SECTOR_SIZE];
        for cluster in candidates.into_iter().filter(|&cluster| !walk.owned.contains(cluster)) {
            self.read_bytes(self.geometry.cluster_offset(cluster), &mut sector)?;
            if dir::is_later_part(&sector) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Walks every folder and records the clusters of everything it finds,
    /// noting what there is to clean up.
    fn claim_tree(
        &mut self,
        owned: &mut ClusterSet,
        leftovers: &mut Leftovers,
        report: &mut CheckReport,
        progress: &mut Progress<'_>,
    ) -> Result<(), FsError> {
        let cluster_bytes = self.geometry.cluster_bytes() as u64;
        let root = self.geometry.root_cluster;
        self.claim_chain(root, owned)?;
        // Each folder is entered once: its chain can only be claimed once.
        let mut pending = vec![root];
        // What has been found so far, by its first cluster.
        let mut seen: BTreeMap<u32, Seen> = BTreeMap::new();
        let mut done = 0;
        while let Some(folder) = pending.pop() {
            let directory = self.load_dir(folder)?;
            memory::check_room(directory.entries.len() * MOST_KEPT_BYTES)?;
            if !directory.orphans.is_empty() {
                push(&mut leftovers.folders_with_orphans, folder)?;
            }
            if directory.end_slot == directory.slot_count() {
                leftovers.open_ends.try_reserve(1)?;
                leftovers.open_ends.extend(directory.clusters.last());
            }
            let entries = directory.entries.len() as u64;
            for (number, entry) in directory.entries.iter().enumerate().filter(|(_, entry)| !entry.is_dot()) {
                // By the folders that are known, each of them for as much as
                // the others. There may be more in those to come.
                progress.at(done * entries + number as u64, (done + 1 + pending.len() as u64) * entries);
                let place = Place {
                    folder,
                    first_slot: entry.first_slot,
                    short_slot: entry.short_slot,
                };
                if entry.is_dir() {
                    self.folder_cluster(entry)?;
                }
                let here = Seen {
                    place,
                    size: entry.size,
                    is_dir: entry.is_dir(),
                    made: dir::made(&directory.raw[entry.short_slot * SLOT_SIZE..][..SLOT_SIZE]),
                };
                if entry.first_cluster != 0 {
                    if let Some(first) = seen.get(&entry.first_cluster) {
                        // A second name for the same contents is what an
                        // interrupted renaming leaves. Anything else that
                        // shares clusters is damage.
                        if first.is_dir != entry.is_dir() || first.size != entry.size {
                            return Err(FsError::Corrupt("two chains share a cluster"));
                        }
                        let mut extra = place;
                        if entry.is_dir() && first.place.folder != folder {
                            // A folder says itself which folder it is in,
                            // and that settles which name is the valid one.
                            let parent = self.parent_of(entry.first_cluster)?;
                            if parent == folder {
                                extra = first.place;
                                seen.insert(entry.first_cluster, here);
                            } else if parent != first.place.folder {
                                return Err(FsError::Corrupt("folder is in two folders, neither its parent"));
                            }
                        } else if !entry.is_dir() && here.made < first.made {
                            // The name to stay is the one the contents were to
                            // have. What is put in the place of another file
                            // was made after that, or the entry says so. After
                            // a renaming both are as old, and either will do.
                            extra = first.place;
                            seen.insert(entry.first_cluster, here);
                        }
                        push(&mut leftovers.second_names, extra)?;
                        continue;
                    }
                    seen.insert(entry.first_cluster, here);
                }
                if entry.is_dir() {
                    let cluster = self.folder_cluster(entry)?;
                    self.claim_chain(cluster, owned)?;
                    report.folders += 1;
                    push(&mut pending, cluster)?;
                    continue;
                }
                report.files += 1;
                if entry.first_cluster == 0 {
                    if entry.size != 0 {
                        return Err(FsError::Corrupt("file has a size but no clusters"));
                    }
                    continue;
                }
                let clusters = self.claim_chain(entry.first_cluster, owned)? as u64;
                let needed = (entry.size as u64).div_ceil(cluster_bytes);
                if clusters < needed {
                    return Err(FsError::Corrupt("file is shorter than its size"));
                }
                // An empty file that owns clusters is left alone: ending its
                // chain would mean rewriting its folder entry.
                if clusters > needed && needed > 0 {
                    let chain = self.chain_up_to(entry.first_cluster, needed as usize + 1)?;
                    push(&mut leftovers.overlong_chains, (chain[needed as usize - 1], chain[needed as usize]))?;
                }
            }
            done += 1;
        }
        Ok(())
    }

    /// The first cluster of the folder that the folder at `cluster` says it
    /// is in.
    fn parent_of(&mut self, cluster: u32) -> Result<u32, FsError> {
        let directory = self.load_dir(cluster)?;
        let link = directory
            .entries
            .iter()
            .find(|entry| entry.short_name == dir::DOT_DOT)
            .map(|entry| entry.first_cluster)
            .ok_or(FsError::Corrupt("folder without an entry for its parent"))?;
        // In a `..` entry, cluster 0 stands for the root folder.
        Ok(if link == 0 { self.geometry.root_cluster } else { link })
    }

    /// Adds the chain that starts at `first` to `owned`; returns its length.
    fn claim_chain(&mut self, first: u32, owned: &mut ClusterSet) -> Result<u32, FsError> {
        let mut cluster = first;
        let mut length = 0;
        loop {
            let link = self.fat.get(&mut self.device, cluster)?;
            // This also stops at chains that run in a circle.
            if !owned.insert(cluster) {
                return Err(FsError::Corrupt("two chains share a cluster"));
            }
            length += 1;
            match link {
                Link::Next(next) => cluster = next,
                Link::End => return Ok(length),
                Link::Free => return Err(FsError::Corrupt("cluster chain runs into free space")),
                Link::Bad | Link::Invalid => return Err(FsError::Corrupt("invalid cluster chain")),
            }
        }
    }
}
