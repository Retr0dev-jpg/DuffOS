//! Folders of which a part is damaged, for whoever only reads them.
//!
//! Whoever changes a folder needs all of it ([`Fat32::load_whole`]). Somebody who saves his
//! files needs what is left of it, and he needs to know that it is not all. A folder on a
//! FAT32 volume can lose a part in four ways:
//!
//! | Damage | What is read | How it is known |
//! |---|---|---|
//! | its chain leads to nowhere | what is in front of that | the FAT says nonsense |
//! | the disk cannot read a sector | all the other sectors | the disk says so |
//! | a sector has become zeros, which looks like the end of the folder | what is behind it too | there are entries behind the end that lead to whole files or folders |
//! | its chain ends too early | what is in front of that | it is full to the last place, and another copy of the FAT goes on, or a name begins there and does not end |
//!
//! Two things cannot be known here: that a chain ends too early in all copies of the FAT, just
//! between two entries, and that the last entries of a folder have become zeros, with nothing
//! behind them. That is how the folder would look if they had never been there.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use super::dir::{self, SLOT_DELETED, SLOT_SIZE};
use super::table::Link;
use super::{Directory, Fat32};
use crate::FsError;
use crate::block::{BlockDevice, SECTOR_SIZE};
use crate::memory::zeros;
use crate::progress::Progress;

/// What is asked for at once where the disk could not read more.
const PIECE_BYTES: usize = 4096;
/// How many clusters are looked at for the entries behind the end of one folder.
const MOST_STEPS: u64 = 1 << 16;

/// A folder with damage, as it was last read. Its files are asked for one after the other,
/// and a disk that cannot read a place takes seconds to say so.
pub(super) struct Damaged {
    first_cluster: u32,
    directory: Directory,
    missing: FsError,
}

/// Why something could not be read, if that says nothing about what is elsewhere on the
/// disk. With any other error there is no use in going on.
fn passed_over(result: Result<(), FsError>) -> Result<Option<FsError>, FsError> {
    match result {
        Ok(()) => Ok(None),
        Err(why) if why.is_of_one_place() => Ok(Some(why)),
        Err(why) => Err(why),
    }
}

impl<D: BlockDevice> Fat32<D> {
    /// The folder that begins with this cluster as far as it can be read, and why there may
    /// be more in it. Only to be read, for what is written back would be only a part.
    pub(super) fn load_readable(&mut self, first_cluster: u32) -> Result<(Directory, Option<FsError>), FsError> {
        // The chain first: what is left of it can be read in any case.
        let most = self.most_folder_clusters();
        let mut clusters = Vec::new();
        let chain = self.follow_chain(first_cluster, most + 1, &mut clusters);
        let mut missing = passed_over(chain)?;
        if clusters.len() > most {
            clusters.truncate(most);
            missing = Some(FsError::Corrupt("folder is too large"));
        }
        // A chain in a circle has been followed a few times before that was seen.
        let mut passed = BTreeSet::new();
        clusters.retain(|&cluster| missing.is_none() || passed.insert(cluster));
        if let Some(why) = missing.filter(|_| clusters.is_empty()) {
            return self.noted(Err(why));
        }

        let mut raw = zeros(clusters.len() * self.geometry.cluster_bytes())?;
        let mut done = 0;
        for (disk, length) in self.extents(&clusters, 0, raw.len())? {
            let unread = self.read_what_can_be(disk, &mut raw[done..done + length])?;
            missing = missing.or(unread);
            done += length;
        }
        self.look_behind(first_cluster, Directory::new(clusters, raw)?, missing)
    }

    /// All of the folder that begins with this cluster, or an error. This is for whoever puts
    /// something into it, or goes by it that a name is not there: what is behind a hole would not
    /// be found, and the end of what is new could come to be where the next name begins.
    pub(super) fn load_whole(&mut self, first_cluster: u32) -> Result<Directory, FsError> {
        let directory = self.load_dir(first_cluster)?;
        let (directory, missing) = self.look_behind(first_cluster, directory, None)?;
        missing.map_or(Ok(directory), Err)
    }

    /// Looks for signs that a folder is not all there, and for the entries behind a hole.
    /// `missing`: what is known already.
    fn look_behind(
        &mut self,
        first_cluster: u32,
        mut directory: Directory,
        mut missing: Option<FsError>,
    ) -> Result<(Directory, Option<FsError>), FsError> {
        // A folder has an entry for itself at its beginning. Without it that whole part is
        // zeros. Some systems give even this one a long name, which stands in front of it.
        let mut dots = directory.entries.iter().filter(|entry| entry.short_name == dir::DOT);
        if first_cluster != self.geometry.root_cluster && dots.all(|dot| dot.first_cluster != first_cluster) {
            missing.get_or_insert(FsError::Corrupt("folder without an entry for its parent"));
        }
        if let Some(found) = self.entries_behind(first_cluster, &directory)? {
            dir::close_hole(&mut directory.raw, directory.end_slot, |slot| found.contains(&slot));
            directory = directory.read_again()?;
            missing.get_or_insert(FsError::Corrupt("a part of a folder is gone"));
        } else if missing.is_none() && self.goes_on(&directory) {
            missing = Some(FsError::Corrupt("a folder does not end where its chain does"));
        }
        if let Some(damage @ FsError::Corrupt(_)) = missing {
            let _ = self.noted::<()>(Err(damage));
        }
        Ok((directory, missing))
    }

    /// Looks a name up for somebody who only reads what it leads to.
    pub(super) fn find_readable(&mut self, folder: u32, name: &str) -> Result<dir::DirEntry, FsError> {
        if let Some(damaged) = self.damaged.as_ref().filter(|damaged| damaged.first_cluster == folder) {
            return damaged.directory.find(name).cloned().ok_or(damaged.missing);
        }
        let (directory, missing) = self.load_readable(folder)?;
        // Where a part is missing nobody can say that there is no such thing.
        let found = directory.find(name).cloned().ok_or(missing.unwrap_or(FsError::NotFound));
        if let Some(missing) = missing {
            self.damaged = Some(Damaged { first_cluster: folder, directory, missing });
        }
        found
    }

    /// Reads what the disk can read. In the place of the rest is what stands for deleted
    /// entries.
    fn read_what_can_be(&mut self, disk: u64, buffer: &mut [u8]) -> Result<Option<FsError>, FsError> {
        let Some(why) = passed_over(self.read_bytes(disk, buffer))? else {
            return Ok(None);
        };
        if buffer.len() <= SECTOR_SIZE {
            buffer.fill(0);
            buffer.chunks_mut(SLOT_SIZE).for_each(|slot| slot[0] = SLOT_DELETED);
            return Ok(Some(why));
        }
        // In smaller and smaller pieces, down to the sector.
        let smaller = if buffer.len() > PIECE_BYTES { PIECE_BYTES } else { SECTOR_SIZE };
        let mut unread = None;
        for (index, piece) in buffer.chunks_mut(smaller).enumerate() {
            unread = unread.or(self.read_what_can_be(disk + (index * smaller) as u64, piece)?);
        }
        Ok(unread)
    }

    /// The slots of the entries behind the end of a folder, if they show that the end is a
    /// hole: whole ones that lead to files of the size they have, or to folders in this one.
    fn entries_behind(&mut self, folder: u32, directory: &Directory) -> Result<Option<BTreeSet<usize>>, FsError> {
        if !dir::is_used_behind(&directory.raw, directory.end_slot) || self.ended.contains(&folder) {
            return Ok(None);
        }
        let mut steps = MOST_STEPS;
        let (mut found, mut is_hole) = (BTreeSet::new(), false);
        for (entry, is_whole) in dir::behind(&directory.raw, directory.end_slot)? {
            let is_known = |cluster| directory.entries.iter().any(|entry| entry.first_cluster == cluster);
            match self.leads_to_something_lost(is_known, &mut steps, folder, &entry) {
                Ok(true) => {
                    found.insert(entry.short_slot);
                    // The first one alone can be what a power cut has left.
                    is_hole |= is_whole;
                }
                // What cannot be found out about it is no reason to say anything of it.
                Err(why) if !why.is_of_one_place() => return Err(why),
                _ => {}
            }
        }
        self.fat.forget_ahead();
        Ok((is_hole && !self.is_elsewhere()?).then_some(found))
    }

    /// Whether everything that the entries behind the ends of folders lead to is somewhere else.
    /// Another system can end a folder in front of names that were used before, and what was
    /// moved away then is still whole. Only whoever goes through all folders can tell, as the
    /// check does, and nobody could put a volume in order that a check finds to be so: so this
    /// goes by the same, and what has come of it is kept.
    fn is_elsewhere(&mut self) -> Result<bool, FsError> {
        if self.has_seen_damage || self.read_only.is_some() {
            // Of a volume with damage this is known, and nobody waits for it once more.
            return Ok(false);
        }
        match self.walk(&mut Progress::new(&mut |_| {})) {
            Ok(walk) if walk.report.damage.is_none() => {
                self.ended = walk.ended();
                Ok(true)
            }
            Err(why) if !why.is_of_one_place() => Err(why),
            _ => Ok(false),
        }
    }

    /// Whether a folder that is full to its last place had more clusters than its chain has.
    fn goes_on(&mut self, directory: &Directory) -> bool {
        let last = directory.slot_count().checked_sub(1);
        if directory.end_slot != directory.slot_count() || last.is_none() {
            return false;
        }
        if directory.orphans.last() == last.as_ref() {
            return true;
        }
        let Some(&end) = directory.clusters.last() else { return false };
        if self.geometry.active_fat.is_some() || self.fat.is_changed(end) {
            // The other copies are older than what is known.
            return false;
        }
        let mut sector = [0; SECTOR_SIZE];
        (1..self.geometry.fat_count).any(|copy| {
            // One that cannot be read says nothing.
            let Ok(Link::Next(next)) = self.fat.get_from_copy(&mut self.device, copy, end) else { return false };
            let place = self.geometry.cluster_offset(next);
            self.read_bytes(place, &mut sector).is_ok() && dir::is_later_part(&sector)
        })
    }
}
