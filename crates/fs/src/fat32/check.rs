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
//! wrong, and then removes the leftovers. It deliberately repairs nothing
//! else: if the structure itself is damaged, the volume is left exactly as
//! it is, still marked dirty, for a real repair tool.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use super::dir::{self, SLOT_SIZE};
use super::table::Link;
use super::Fat32;
use crate::FsError;
use crate::block::BlockDevice;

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
    /// Sectors of the FAT copies that had to be made equal to the first one.
    pub mirrored_sectors: u64,
    /// The first structural problem found, if any. Nothing was changed then.
    pub damage: Option<&'static str>,
}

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

/// A set of cluster numbers, one bit each.
struct ClusterSet(Vec<u8>);

impl ClusterSet {
    fn new(cluster_limit: u32) -> Self {
        Self(vec![0; cluster_limit as usize / 8 + 1])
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
        let mut report = CheckReport::default();
        let mut owned = ClusterSet::new(self.geometry.cluster_limit());
        let mut leftovers = Leftovers::default();
        match self.claim_tree(&mut owned, &mut leftovers, &mut report) {
            Ok(()) => {}
            Err(FsError::Corrupt(what)) => {
                report.damage = Some(what);
                return Ok(report);
            }
            Err(error) => return Err(error),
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
        let mut free = 0;
        for cluster in 2..self.geometry.cluster_limit() {
            match self.fat.get(&mut self.device, cluster)? {
                Link::Free => free += 1,
                Link::Next(_) | Link::End if !owned.contains(cluster) => {
                    self.mark_dirty()?;
                    self.fat.mark_free(&mut self.device, cluster)?;
                    report.reclaimed_clusters += 1;
                    free += 1;
                }
                // In use, or marked as defective.
                _ => {}
            }
        }
        report.mirrored_sectors = self.fat.mirror(&mut self.device)?;

        self.chain_cache = None;
        self.in_doubt.clear();
        self.free_clusters = Some(free);
        self.next_free = 2;
        self.info_stale = true;
        self.trusted = true;
        // Whatever an earlier failure of the disk left behind has been
        // found and dealt with.
        self.device.failed = false;
        Ok(report)
    }

    /// Walks every folder and records the clusters of everything it finds,
    /// noting what there is to clean up.
    fn claim_tree(
        &mut self,
        owned: &mut ClusterSet,
        leftovers: &mut Leftovers,
        report: &mut CheckReport,
    ) -> Result<(), FsError> {
        let cluster_bytes = self.geometry.cluster_bytes() as u64;
        let root = self.geometry.root_cluster;
        self.claim_chain(root, owned)?;
        // Each folder is entered once: its chain can only be claimed once.
        let mut pending = vec![root];
        // What has been found so far, by its first cluster.
        let mut seen: BTreeMap<u32, Seen> = BTreeMap::new();
        while let Some(folder) = pending.pop() {
            let directory = self.load_dir(folder)?;
            if !directory.orphans.is_empty() {
                leftovers.folders_with_orphans.push(folder);
            }
            for entry in directory.entries.iter().filter(|entry| !entry.is_dot()) {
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
                        leftovers.second_names.push(extra);
                        continue;
                    }
                    seen.insert(entry.first_cluster, here);
                }
                if entry.is_dir() {
                    let cluster = self.folder_cluster(entry)?;
                    self.claim_chain(cluster, owned)?;
                    report.folders += 1;
                    pending.push(cluster);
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
                    let chain = self.chain(entry.first_cluster)?;
                    leftovers.overlong_chains.push((chain[needed as usize - 1], chain[needed as usize]));
                }
            }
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
                Link::Invalid => return Err(FsError::Corrupt("invalid cluster chain")),
            }
        }
    }
}
