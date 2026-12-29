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
//!   by which two names of it could be told from two empty files: both stay,
//!   unless they are two spellings of the same one.
//!   A folder that was being moved may say already that it is in the new one.
//!   Other systems leave files that have clusters and no size yet.
//!
//! The check walks every folder, verifies that this is indeed all that is
//! wrong, and then removes the leftovers. If the structure itself is damaged,
//! it looks whether the damage is in the first FAT and the second one is good
//! (see [`rescue`](super::rescue)). It repairs nothing else: then the volume is
//! left exactly as it is, still marked dirty, for [`Fat32::repair`].
//!
//! Lost clusters are not always a leftover. A power cut does not leave a folder
//! that something is in without an entry, nor zeros in the middle of a folder in
//! front of entries that lead to something, nor noise in the place of an entry.
//! Whoever frees clusters there throws away what could be found again. So this
//! is damage as well.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;
use alloc::vec::Vec;
use core::mem;
use core::ops::ControlFlow;

use super::dir::{self, SLOT_SIZE};
use super::rescue::Rescue;
use super::survey::MOST_NAME_BYTES;
use super::table::{ClusterSet, Link};
use super::{Fat32, name};
use crate::FsError;
use crate::progress::Progress;
use crate::block::{BlockDevice, SECTOR_SIZE};
use crate::memory::{self, copy, list, push, zeros};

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

/// How many chains that belong to nothing are looked at. A session that was cut short leaves a few, and a FAT that is
/// damaged can have as many as there are clusters.
const MOST_LOST_CHAINS: usize = 4096;

/// What is wrong with a volume where a repair was cut off.
pub(super) const NOT_FINISHED: &str = "a repair of it was not finished";
/// What is wrong where another FAT leads to more than the first, or is in order.
pub(super) const TABLES_DISAGREE: &str = "the file allocation tables do not agree on what a folder holds";
/// Sectors that are no further apart than this are read with one request.
const READ_TOGETHER: usize = 64 * 1024;

/// What the walk through the folders found to clean up.
#[derive(Default)]
struct Leftovers {
    /// Files with more clusters than their size needs: (last cluster that is
    /// needed, first cluster that is not).
    overlong_chains: Vec<(u32, u32)>,
    /// First clusters of the folders that contain orphaned long-name slots, or entries of
    /// folders with a size.
    untidy_folders: Vec<u32>,
    /// Entries that are the second name of something.
    second_names: Vec<Place>,
    /// The last clusters of the folders that do not say where they end: every
    /// slot is used. A folder that has just become full looks like that, and so
    /// does one that has lost the end of its chain, with all that is in it.
    open_ends: Vec<u32>,
    /// The first clusters of the folders where something is behind the end.
    used_behind: Vec<u32>,
    /// Files without contents that have clusters.
    empty_files: Vec<Place>,
    /// The first clusters of the folders with names that cannot be, or that are there
    /// twice.
    wrong_names: Vec<u32>,
    /// Folders that say they are in another folder than the one they are in, with
    /// the one they are in.
    wrong_parents: Vec<(u32, u32)>,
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
    /// Whether some of what is lost looks like the rest of a folder, and there is one
    /// that does not say where it ends.
    has_rest_of_folder: bool,
}

impl Walk {
    /// How many files and folders another FAT has to lead to, if there is one,
    /// to be the better one. `None` if this one is good enough.
    pub(super) fn wants(&self) -> Option<u32> {
        if self.report.damage.is_some() {
            Some(0)
        } else if self.lacks_something {
            Some(self.report.entries() + 1)
        } else {
            (self.nonsense > 0).then_some(self.report.entries())
        }
    }

    /// Says what is damaged if there is no better FAT. `entries` is how many files and
    /// folders another one leads to.
    pub(super) fn judge(&mut self, entries: u32) {
        let damage = if entries > self.report.entries() {
            // What only the other one knows of would be freed by a check, and then it
            // would be written over.
            Some(TABLES_DISAGREE)
        } else if self.has_rest_of_folder {
            Some("a folder does not end where its chain does")
        } else {
            // Clusters that can neither be used nor given to anything.
            (self.nonsense > 0).then_some("invalid cluster chain")
        };
        self.report.damage = self.report.damage.or(damage);
    }

    /// Whether nothing at all speaks against the FAT that was read. That a
    /// chain is longer than its file does: it may be from a time when the file
    /// was longer, and so may be the others.
    pub(super) fn is_beyond_doubt(&self) -> bool {
        self.wants().is_none() && self.leftovers.overlong_chains.is_empty()
    }

    /// The first clusters of the folders where something is behind the end. If there is no
    /// damage nothing is missing in them.
    pub(super) fn ended(self) -> Vec<u32> {
        self.leftovers.used_behind
    }
}

/// Where a folder entry is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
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
    /// When the entry was made ([`dir::made`]), and whether it lacks its long name. The
    /// lower one of two is the one to stay.
    age: (u64, bool),
}

/// What is kept of one entry at the most, in the map of all of them, which may be half
/// empty, and in the lists of what is to be done.
const MOST_KEPT_BYTES: usize = 2 * (size_of::<u32>() + size_of::<Seen>() + size_of::<Place>());

impl<D: BlockDevice> Fat32<D> {
    /// Checks the structure of the whole volume and frees lost clusters.
    ///
    /// Meant for a volume that [`Self::was_dirty`]. If the check finds no
    /// damage, the volume counts as sound again and
    /// [`unmount`](crate::FileSystem::unmount) will mark it clean. Disk
    /// errors are returned as errors; damage is reported in the result. A
    /// volume with a repair that was not finished is damaged whatever is found:
    /// not everything that is put right in one can be seen here.
    ///
    /// If the disk does not do what it is asked for, nothing can be changed on the volume
    /// from then on, until a check gets through: nobody knows what is on it, and what such
    /// a disk needs is a copy and not more writes.
    pub fn check(&mut self) -> Result<CheckReport, FsError> {
        self.check_and_say(&mut |_| {})
    }

    /// Does what [`Self::check`] does, and tells `say` how far it is, in
    /// thousandths. The folders are most of it, or the FAT is: which of them
    /// nobody knows before it is over. If it finds damage it is not at the end:
    /// what is done about that is still to come.
    pub fn check_and_say(&mut self, say: &mut dyn FnMut(u32)) -> Result<CheckReport, FsError> {
        let before = self.read_only.take();
        let result = self.check_after_repair(!self.in_repair, say);
        self.fat.forget_ahead();
        match &result {
            Ok(report) if report.damage.is_none() => {}
            Err(FsError::Disk(_)) => {
                self.read_only = Some("a part of the volume cannot be read");
                self.has_seen_damage = true;
            }
            _ => self.read_only = before,
        }
        result
    }

    /// The same for somebody who knows whether there is no repair that has to go on.
    pub(super) fn check_after_repair(
        &mut self,
        is_over: bool,
        say: &mut dyn FnMut(u32),
    ) -> Result<CheckReport, FsError> {
        let mut progress = Progress::new(say);
        let report = self.check_all(is_over, &mut progress)?;
        if report.damage.is_none() {
            progress.end();
        }
        Ok(report)
    }

    fn check_all(&mut self, is_over: bool, progress: &mut Progress<'_>) -> Result<CheckReport, FsError> {
        progress.part(500);
        let mut walk = self.walk(progress)?;
        match walk.wants().map(|entries| self.use_other_table(entries)) {
            Some(Ok((other, rescue))) => {
                walk = other;
                walk.report.rescue = Some(rescue);
            }
            Some(Err(entries)) => walk.judge(entries),
            None => {}
        }
        if !is_over {
            walk.report.damage.get_or_insert(NOT_FINISHED);
        }
        let Walk { mut report, owned, leftovers, free, lost, .. } = walk;
        if report.damage.is_some() {
            return Ok(report);
        }

        // Long-name slots that belong to no entry become free slots.
        for folder in leftovers.untidy_folders {
            let mut directory = self.load_dir(folder)?;
            let changed = dir::clear_leftovers(&mut directory.raw, &directory.entries, &directory.orphans);
            if let Some(changed) = changed {
                self.mark_dirty()?;
                self.store_dir(&directory, changed)?;
                report.orphaned_slots += directory.orphans.len() as u32;
            }
        }

        // Of two names for the same contents, one goes. The contents stay.
        for places in leftovers.second_names.chunk_by(|one, other| one.folder == other.folder) {
            let mut directory = self.load_dir(places[0].folder)?;
            let before = copy(&directory.raw)?;
            for slot in places.iter().flat_map(|place| place.first_slot..=place.short_slot) {
                directory.raw[slot * SLOT_SIZE] = dir::SLOT_DELETED;
            }
            self.mark_dirty()?;
            self.store_changes(&directory, &before)?;
            report.second_names += places.len() as u32;
        }

        for (folder, parent) in leftovers.wrong_parents {
            let mut directory = self.load_dir(folder)?;
            self.mark_dirty()?;
            dir::set_links(&mut directory.raw, folder, self.parent_link(parent), (self.clock)());
            self.store_dir(&directory, 1..2)?;
        }

        // What was written to an empty file never got a size, so nobody can read it.
        for places in leftovers.empty_files.chunk_by(|one, other| one.folder == other.folder) {
            let mut directory = self.load_dir(places[0].folder)?;
            let before = copy(&directory.raw)?;
            let chains =
                list(places.iter().map(|place| directory.entry_in(place.short_slot).map_or(0, |entry| entry.first_cluster)))?;
            for place in places {
                dir::set_contents(directory.slot_mut(place.short_slot), 0, 0);
            }
            self.mark_dirty()?;
            self.store_changes(&directory, &before)?;
            self.device.flush()?;
            for first in chains.into_iter().filter(|&first| first != 0) {
                report.reclaimed_clusters += self.free_chain(first)?;
            }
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
            let mut left = lost;
            for cluster in 2..self.geometry.cluster_limit() {
                let link = self.fat.follow(&mut self.device, cluster)?;
                if matches!(link, Link::Next(_) | Link::End) && !owned.contains(cluster) {
                    self.fat.mark_free(&mut self.device, cluster)?;
                    report.reclaimed_clusters += 1;
                    left -= 1;
                }
                if left == 0 {
                    break;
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
        self.ended = leftovers.used_behind;
        self.free_clusters = Some(free + report.reclaimed_clusters);
        self.next_free = 2;
        self.info_stale = true;
        self.trusted = !self.lost_fat;
        self.has_seen_damage = false;
        // Whatever an earlier failure of the disk left behind has been
        // found and dealt with.
        self.device.failed = false;
        Ok(report)
    }

    /// Walks through all folders, and then through the FAT. Damage is a part of
    /// the result.
    pub(super) fn walk(&mut self, progress: &mut Progress<'_>) -> Result<Walk, FsError> {
        // The disk may be able to read more of it by now, and a repair follows.
        self.damaged = None;
        let mut walk = Walk {
            report: CheckReport::default(),
            owned: ClusterSet::new(self.geometry.cluster_limit())?,
            leftovers: Leftovers::default(),
            free: 0,
            lost: 0,
            nonsense: 0,
            lacks_something: false,
            has_rest_of_folder: false,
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
        self.fat.scan(&mut self.device, 2, |cluster, link| {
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
        if walk.nonsense == 0 {
            walk.lacks_something = walk.lost > 0 && walk.report.entries() == 0;
            self.look_at_lost_chains(&mut walk)?;
        }
        if walk.lost > 0 && walk.report.damage.is_none() && self.is_there_a_hole(&walk)? {
            walk.report.damage = Some("a part of a folder is gone");
        }
        Ok(walk)
    }

    /// Whether what looks like the end of a folder is a hole in it: entries follow that
    /// lead to what belongs to nothing.
    fn is_there_a_hole(&mut self, walk: &Walk) -> Result<bool, FsError> {
        // Nobody else has these clusters, so none of them is passed twice in a chain
        // that fits the size of its file.
        let mut steps = walk.lost as u64 * 2;
        for &folder in &walk.leftovers.used_behind {
            let directory = self.load_dir(folder)?;
            for (entry, is_whole) in dir::behind(&directory.raw, directory.end_slot)? {
                if is_whole && self.leads_to_something_lost(|cluster| walk.owned.contains(cluster), &mut steps, folder, &entry)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Looks at what could be the rest of a folder, or a whole one: at what the other FATs
    /// say of the folders that are full, and at the beginnings of the chains that belong to
    /// nothing.
    fn look_at_lost_chains(&mut self, walk: &mut Walk) -> Result<(), FsError> {
        let mut sector = [0u8; SECTOR_SIZE];
        for &end in &walk.leftovers.open_ends {
            for copy in 0..self.geometry.fat_count {
                // One that cannot be read says nothing.
                if let Ok(Link::Next(next)) = self.fat.get_from_copy(&mut self.device, copy, end)
                    && !walk.owned.contains(next)
                {
                    self.read_bytes(self.geometry.cluster_offset(next), &mut sector)?;
                    walk.lacks_something |= dir::is_later_part(&sector);
                }
            }
        }
        if walk.lost == 0 {
            return Ok(());
        }
        // The rest of a folder is a chain that belongs to nothing, and only its first
        // cluster is of interest: a copy that was cut short can leave millions behind it.
        let mut followed = ClusterSet::new(self.geometry.cluster_limit())?;
        self.fat.scan(&mut self.device, 2, |_, link| {
            if let Link::Next(next) = link {
                followed.insert(next);
            }
            ControlFlow::Continue(())
        })?;
        let mut beginnings = Vec::new();
        self.fat.scan(&mut self.device, 2, |cluster, link| {
            if link.is_in_use() && !walk.owned.contains(cluster) && !followed.contains(cluster) {
                beginnings.push(cluster);
            }
            if beginnings.len() < MOST_LOST_CHAINS { ControlFlow::Continue(()) } else { ControlFlow::Break(()) }
        })?;
        beginnings.truncate(MOST_LOST_CHAINS);
        let has_open_end = !walk.leftovers.open_ends.is_empty();
        // There may be the rest of a folder among those that nobody looks at. That is a
        // reason to try the other FAT, and none to say that something is damaged.
        walk.lacks_something |= has_open_end && beginnings.len() == MOST_LOST_CHAINS;
        self.read_beginnings(&beginnings, |cluster, sector| {
            walk.has_rest_of_folder |= has_open_end && dir::is_later_part(sector);
            if dir::links(sector).0 == Some(cluster) && dir::parse(sector)?.entries.iter().any(|entry| !entry.is_dot()) {
                walk.report.damage.get_or_insert("a folder that is gone");
            }
            Ok(())
        })?;
        walk.lacks_something |= walk.has_rest_of_folder;
        Ok(())
    }

    /// Reads the first sectors of these clusters, which are in the order of their numbers.
    /// Those that are near to each other are read together.
    pub(super) fn read_beginnings(
        &mut self,
        clusters: &[u32],
        mut see: impl FnMut(u32, &[u8]) -> Result<(), FsError>,
    ) -> Result<(), FsError> {
        let mut buffer = zeros(READ_TOGETHER)?;
        let mut rest = clusters;
        while let Some(&first) = rest.first() {
            let begin = self.geometry.cluster_offset(first);
            let place = |cluster: u32| (self.geometry.cluster_offset(cluster) - begin) as usize;
            let count = rest.iter().take_while(|&&cluster| place(cluster) + SECTOR_SIZE <= READ_TOGETHER).count();
            let (near, further) = rest.split_at(count);
            let places: Vec<(u32, usize)> = near.iter().map(|&cluster| (cluster, place(cluster))).collect();
            let length = places.last().map_or(0, |(_, place)| place + SECTOR_SIZE);
            self.read_bytes(begin, &mut buffer[..length])?;
            for (cluster, place) in places {
                see(cluster, &buffer[place..place + SECTOR_SIZE])?;
            }
            rest = further;
        }
        Ok(())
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
        // What each folder says about where it is.
        let mut links = Vec::new();
        while let Some(folder) = pending.pop() {
            let directory = self.load_dir(folder)?;
            memory::check_room(directory.entries.len() * MOST_KEPT_BYTES)?;
            if !directory.orphans.is_empty() || directory.entries.iter().any(dir::has_wrong_size) {
                push(&mut leftovers.untidy_folders, folder)?;
            }
            if !dir::nonsense(&directory.raw, folder == root)?.is_empty() {
                return Err(FsError::Corrupt("an entry that cannot be one"));
            }
            if !directory.wrong_names()?.is_empty() {
                push(&mut leftovers.wrong_names, folder)?;
            }
            if directory.end_slot == directory.slot_count() {
                leftovers.open_ends.try_reserve(1)?;
                leftovers.open_ends.extend(directory.clusters.last());
            } else if dir::is_used_behind(&directory.raw, directory.end_slot) {
                push(&mut leftovers.used_behind, folder)?;
            }
            if folder != root {
                match dir::links(&directory.raw) {
                    (Some(own), Some(parent)) if own == folder => push(&mut links, (folder, parent))?,
                    _ => return Err(FsError::Corrupt("folder without an entry for its parent")),
                }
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
                    age: (dir::made(directory.slot(entry.short_slot)), entry.has_lost_its_name()),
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
                        } else if here.age < first.age {
                            // The name to stay is the one the contents were to
                            // have. What is put in the place of another file
                            // was made after that, or the entry says so. After
                            // a renaming both are as old, and either will do
                            // that is whole.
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
                if needed == 0 {
                    if self.is_folder_in(entry.first_cluster, folder)? {
                        return Err(FsError::Corrupt("an entry does not say what it leads to"));
                    }
                    push(&mut leftovers.empty_files, place)?;
                } else if clusters > needed {
                    let chain = self.chain_up_to(entry.first_cluster, needed as usize + 1)?;
                    push(&mut leftovers.overlong_chains, (chain[needed as usize - 1], chain[needed as usize]))?;
                }
            }
            done += 1;
        }
        for (folder, link) in links {
            let parent = seen.get(&folder).map_or(root, |seen| seen.place.folder);
            if link != parent && link != self.parent_link(parent) {
                push(&mut leftovers.wrong_parents, (folder, parent))?;
            }
        }
        leftovers.second_names.sort_unstable();
        let mut empty = Vec::new();
        for folder in mem::take(&mut leftovers.wrong_names) {
            self.check_names(folder, &leftovers.second_names, &mut empty)?;
        }
        leftovers.second_names.try_reserve(empty.len())?;
        leftovers.second_names.append(&mut empty);
        leftovers.second_names.sort_unstable();
        Ok(())
    }

    /// Looks whether a folder with names that cannot stay has them because something was
    /// getting the same name in another spelling when the power went. Of a file without
    /// contents the two cannot be told from two files, but one of these is enough. The
    /// entries that go for that are added to `empty`; `second_names` are those that go
    /// anyway, in order.
    fn check_names(&mut self, folder: u32, second_names: &[Place], empty: &mut Vec<Place>) -> Result<(), FsError> {
        let directory = self.load_dir(folder)?;
        memory::check_room(directory.raw.len() * MOST_NAME_BYTES)?;
        let (mut names, mut short_names) = (BTreeSet::new(), BTreeSet::new());
        for entry in directory.entries.iter().filter(|entry| !entry.is_dot()) {
            let place = Place { folder, first_slot: entry.first_slot, short_slot: entry.short_slot };
            if second_names.binary_search(&place).is_ok() {
                continue;
            }
            if !entry.has_usable_name() {
                return Err(FsError::Corrupt("a name that cannot be one"));
            }
            let is_new = names.insert(name::folded(&entry.name));
            if short_names.insert(entry.short_name) && is_new {
                continue;
            }
            // Two files that only have the same short name are two files.
            if is_new || entry.is_dir() || entry.first_cluster != 0 {
                return Err(FsError::Corrupt("a name that is there twice"));
            }
            push(empty, place)?;
        }
        Ok(())
    }

    /// Whether a folder begins at `cluster` that says it is in the one at `parent`.
    pub(super) fn is_folder_in(&mut self, cluster: u32, parent: u32) -> Result<bool, FsError> {
        let mut sector = [0; SECTOR_SIZE];
        self.read_bytes(self.geometry.cluster_offset(cluster), &mut sector)?;
        let (own, link) = dir::links(&sector);
        Ok(own == Some(cluster) && link.is_some_and(|link| link == parent || link == self.parent_link(parent)))
    }

    /// The first cluster of the folder that the folder at `cluster` says it
    /// is in.
    fn parent_of(&mut self, cluster: u32) -> Result<u32, FsError> {
        let mut sector = [0; SECTOR_SIZE];
        self.read_bytes(self.geometry.cluster_offset(cluster), &mut sector)?;
        let link = dir::links(&sector).1.ok_or(FsError::Corrupt("folder without an entry for its parent"))?;
        // In a `..` entry, cluster 0 stands for the root folder.
        Ok(if link == 0 { self.geometry.root_cluster } else { link })
    }

    /// Adds the chain that starts at `first` to `owned`; returns its length.
    fn claim_chain(&mut self, first: u32, owned: &mut ClusterSet) -> Result<u32, FsError> {
        let mut cluster = first;
        let mut length = 0;
        loop {
            let link = self.fat.follow(&mut self.device, cluster)?;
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
