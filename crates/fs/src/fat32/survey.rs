//! What is on a damaged volume, and what becomes of it.
//!
//! A repair goes through the whole volume twice with what is here. The first time
//! nothing is written: that shows what there is to do, whether the disk can read all that
//! is needed for it, and whether there is room for it. The second time the same is done.
//! What is decided about a folder or a file does not depend on what was put right before
//! it, so both come to the same, and so does a repair that begins again after a power cut.
//!
//! **Folders come first.** They are looked for from the root folder on. What a folder
//! says of itself, in its first two entries, tells which of two places it belongs to, and
//! which cluster it begins with. Then come the entries that stand behind a hole in their
//! folder, and then the folders that no entry leads to. If there are any, it all begins
//! once more with them in the folder that is made for them, as it is the second time:
//! something can belong into one of them and not where it was found first.
//!
//! **Then the files**, those first whose chain is as long as their size says and touches
//! nothing that something else has. Of a file whose chain is not, at least one of the two
//! is wrong, so it does not take a cluster from one that is in order. It ends where its
//! chain ends, or where the clusters of another one begin. Only if two files both fit
//! their size and share clusters all the same, nobody can say whose they are: each gets
//! them, the second one as a copy.
//!
//! # Memory
//!
//! Three bits for each cluster of the volume: 24 MiB for 2 TiB in clusters of 32 KiB, and
//! 96 MiB for the most clusters there can be. If the two FATs differ and the first one
//! leads to damage there are two more, for what is known by that one while the other is
//! gone by. One folder at a time, which has 2 MiB at the most, and up to twelve times as
//! much with its entries and their names. Besides, a few words for each damaged file. For
//! both it is asked first whether there is room ([`memory`](crate::memory)). All lists have
//! an end, and so has the time: a chain is followed until it reaches a cluster that has been
//! given to something, those that are only measured share a number of steps, and what is read
//! of folders without being theirs has a limit.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::mem;
use core::ops::ControlFlow;

use super::dir::{self, DirEntry, SLOT_SIZE};
use super::repair::stray_name;
use super::table::{ClusterSet, Link};
use super::{Directory, Fat32, name};
use crate::block::{BlockDevice, SECTOR_SIZE};
use crate::memory::{copy, list, push, zeros};
use crate::{FsError, memory, path};

/// The folder that is made for what has lost its own is no folder yet while everything is
/// decided. This stands for it: there is no such cluster.
pub(super) const RECOVERED: u32 = 0;

/// Folders that wait to be looked at. If there are more, the rest is found in another
/// walk.
const MOST_WAITING: usize = 65_536;
/// Folders of which it is not sure yet that they are where they were found.
const MOST_DOUBTFUL: usize = 4_096;
/// Beginnings of lost chains that are looked at.
const MOST_BEGINNINGS: usize = 65_536;
/// So many of them are looked up in the FAT at once.
const BEGINNINGS_AT_ONCE: usize = 256;
/// Folders whose chain ends early or that are somewhere else than they say, and entries
/// that stand behind a hole.
const MOST_NOTES: usize = 65_536;
/// Files and names that something has to be done about. A volume with more of them is not
/// one to repair without asking somebody.
const MOST_DAMAGED: usize = 262_144;
/// More than this is not copied where two files share clusters: nobody waits for that at
/// a start.
const MOST_COPIED_BYTES: u64 = 64 * 1024 * 1024;
/// What all names in a folder take for each of its bytes, in sets that tell which are there
/// twice.
pub(super) const MOST_NAME_BYTES: usize = 6;
/// A cluster is copied in pieces of this size.
const COPY_BYTES: usize = 64 * 1024;
/// So much is read of what the chains of folders lead to and what is not theirs. Many can
/// lead to the same clusters, and nobody waits for all of them to be read each time.
const MOST_FOREIGN_BYTES: u64 = 1024 * 1024 * 1024;
/// Where an entry can be found again is kept for so many of each kind.
pub(super) const MOST_NAMED: usize = 100;
/// Of so many folders it is looked up where they are, for the paths in the report.
const MOST_WAYS: usize = 4_096;
/// A longer path is not one that somebody reads.
const MOST_PATH_BYTES: usize = 1024;

/// What a folder takes for each of its bytes at the most, while it is put in order: with
/// its entries, as it was before, and with all names in it.
const MOST_FOLDER_BYTES: usize = 12;
/// What is kept of each damaged file at the most, in all lists of them, which may be half
/// empty.
const MOST_KEPT_BYTES: usize = 4 * size_of::<Name>();

const TOO_DAMAGED: FsError = FsError::Corrupt("too much of it is damaged");

/// Where the short entry of something is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Spot {
    /// The first cluster of the folder.
    pub folder: u32,
    pub slot: usize,
}

/// In the place of a slot this stands for the folder itself.
pub(super) const ITSELF: usize = usize::MAX;

/// Things that the report names, as long as there are not too many.
#[derive(Default)]
pub(super) struct Spots {
    pub first: Vec<Spot>,
    pub count: u32,
}

impl Spots {
    fn push(&mut self, spot: Spot) {
        self.count += 1;
        if self.first.len() < MOST_NAMED {
            self.first.push(spot);
        }
    }
}

/// A name of a file, and what tells whether another one is of the same file.
#[derive(Clone, Copy)]
struct Name {
    spot: Spot,
    cluster: u32,
    size: u32,
    /// When the entry was made ([`dir::made`]), and whether it lacks its long name.
    age: (u64, bool),
}

/// An entry that is said to lead to a folder.
struct Visit {
    cluster: u32,
    from: Spot,
    /// Whether something else leads to that cluster as well.
    is_shared: bool,
    /// Whether nothing speaks for another place any more.
    is_sure: bool,
}

impl Visit {
    /// A visit to a folder that no entry leads to.
    fn to_stray(cluster: u32, index: usize) -> Self {
        Self { cluster, from: Spot { folder: RECOVERED, slot: index }, is_shared: false, is_sure: true }
    }
}

/// What is known about the volume so far.
pub(super) struct Survey {
    /// Whether what is decided is done at once.
    write: bool,
    /// Whether there is room to give two files the same clusters.
    may_copy: bool,
    /// The folder with what was lost, once there is one ([`RECOVERED`] before that). What
    /// is in it comes last.
    recovered_at: u32,
    /// The clusters that belong to something.
    pub owned: ClusterSet,
    /// How many of them belong to folders and files that are not lost.
    kept: u32,
    /// The first clusters of the folders, as long as they are gone through.
    folders: ClusterSet,
    /// The clusters that a chain or an entry leads to. A free one of these is given to
    /// nothing new: until what leads there is put right, that would be in two places.
    pub led_to: ClusterSet,
    /// The first thing that was found to be wrong.
    pub damage: Option<&'static str>,
    pub files: u32,
    pub folder_count: u32,
    pub shortened: Spots,
    /// Folders that lack something that was in them: their entry if they have become empty
    /// ones, or [`ITSELF`].
    pub lost: Spots,
    /// Files that have got a copy of what they shared with another one.
    pub copied: Spots,
    /// What has another name, and which.
    pub renamed: BTreeMap<Spot, String>,
    /// The folders that no entry leads to, in the order in which they get one.
    pub strays: Vec<u32>,
    /// The name of the folder that they get.
    pub recovered: String,
    /// The folder something is in, where it says another one.
    parents: BTreeMap<u32, u32>,
    /// How many clusters a folder has whose chain does not end behind them.
    lengths: BTreeMap<u32, usize>,
    /// Entries for a file that lead to a folder, and the other way round.
    changed_kinds: BTreeSet<Spot>,
    /// Entries behind a hole that lead to what nothing else leads to.
    revived: BTreeSet<Spot>,
    /// Second entries of something, which are taken away. As long as nothing is written
    /// they are left out wherever their folder is looked at.
    gone: BTreeSet<Spot>,
    /// Entries for folders that are gone. They get an empty one.
    renewed: BTreeSet<Spot>,
    /// The new names of what is in the root folder. None of them is for the folder with
    /// what was lost.
    pub new_in_root: BTreeSet<String>,
    doubtful: Vec<Visit>,
    with_holes: Vec<u32>,
    /// Whether some folders did not get a place among those that wait.
    left_out: bool,
    /// How many clusters are needed for what is made anew.
    pub needs: u64,
    /// How many slots are needed for new entries in which folder.
    pub wanted: BTreeMap<u32, usize>,
    copied_bytes: u64,
    /// What was read of folders and did not belong to them.
    foreign_bytes: u64,
    /// How many more steps the measuring of chains may take.
    steps: u64,
    /// Where the next free cluster is looked for.
    next_free: u32,
}

impl Survey {
    fn new(cluster_limit: u32, write: bool, may_copy: bool) -> Result<Self, FsError> {
        Ok(Self {
            write,
            may_copy,
            recovered_at: RECOVERED,
            owned: ClusterSet::new(cluster_limit)?,
            kept: 0,
            folders: ClusterSet::new(cluster_limit)?,
            led_to: ClusterSet::new(cluster_limit)?,
            damage: None,
            files: 0,
            folder_count: 0,
            shortened: Spots::default(),
            lost: Spots::default(),
            copied: Spots::default(),
            renamed: BTreeMap::new(),
            strays: Vec::new(),
            recovered: String::new(),
            parents: BTreeMap::new(),
            lengths: BTreeMap::new(),
            changed_kinds: BTreeSet::new(),
            revived: BTreeSet::new(),
            gone: BTreeSet::new(),
            renewed: BTreeSet::new(),
            new_in_root: BTreeSet::new(),
            doubtful: Vec::new(),
            with_holes: Vec::new(),
            left_out: false,
            needs: 0,
            wanted: BTreeMap::new(),
            copied_bytes: 0,
            foreign_bytes: 0,
            // On a volume that is in order each cluster is passed once.
            steps: cluster_limit as u64 * 8,
            next_free: 2,
        })
    }

    fn note(&mut self, damage: &'static str) {
        self.damage.get_or_insert(damage);
    }

    /// An entry is the second one of something.
    fn erase(&mut self, spot: Spot) -> Result<(), FsError> {
        self.gone.insert(spot);
        if self.gone.len() > MOST_DAMAGED { Err(TOO_DAMAGED) } else { Ok(()) }
    }

    /// The folder of an entry is gone. Whatever is where it led to is lost, or belongs to
    /// something else.
    fn renew(&mut self, spot: Spot) -> Result<(), FsError> {
        self.note("folder has no valid first cluster");
        self.lost.push(spot);
        self.folder_count += 1;
        self.needs += 1;
        self.renewed.insert(spot);
        if self.renewed.len() > MOST_DAMAGED { Err(TOO_DAMAGED) } else { Ok(()) }
    }

    /// Something is missing from a folder.
    fn lose_in(&mut self, folder: u32) {
        let spot = Spot { folder, slot: ITSELF };
        // More than one thing can be missing from it.
        if !self.lost.first.contains(&spot) {
            self.lost.push(spot);
        }
    }

    /// What an entry in a folder is called after the repair.
    fn new_name(&self, folder: u32, entry: &DirEntry) -> String {
        self.renamed.get(&Spot { folder, slot: entry.short_slot }).unwrap_or(&entry.name).clone()
    }

    /// Whether the FAT that was read for this survey is not worse than the one for another:
    /// more clusters belong to something by it. A FAT that has lost a part of itself says
    /// little of what is lost, so that comes second.
    pub fn is_as_good_as(&self, other: &Self) -> bool {
        (self.kept, other.harm()) >= (other.kept, self.harm())
    }

    /// How much the repair takes away from its place.
    pub fn harm(&self) -> u32 {
        [self.shortened.count, self.lost.count, self.copied.count, self.strays.len() as u32]
            .into_iter()
            .fold(0, u32::saturating_add)
    }
}

/// How far a chain can be followed for a file.
enum Stop {
    /// It ends where it has to.
    Right,
    /// The file has all its clusters, and more follow.
    Longer,
    /// It ends early.
    Shorter,
    /// It leads to a cluster that is not in use, or to none.
    Broken,
    /// It leads to this cluster, which belongs to something.
    Taken(u32),
}

impl<D: BlockDevice> Fat32<D> {
    /// Goes through the volume and decides what is to be done with it.
    pub(super) fn survey(&mut self, may_copy: bool) -> Result<Survey, FsError> {
        let mut survey = self.new_survey(false, may_copy)?;
        self.visit_from(&mut survey, &[])?;
        let strays = self.find_strays(&mut survey)?;
        if !strays.is_empty() {
            drop(survey);
            survey = self.new_survey(false, may_copy)?;
            survey.note("a folder that is gone");
            self.visit_from(&mut survey, &strays)?;
            survey.strays = strays;
        }
        self.survey_contents(survey)
    }

    /// Goes through the volume again and does what was decided. There must not be anything
    /// any more that nothing leads to: that is in the folder that begins at `recovered_at`,
    /// if there was anything.
    pub(super) fn put_in_place(&mut self, may_copy: bool, recovered_at: u32) -> Result<(), FsError> {
        let mut survey = self.new_survey(true, may_copy)?;
        survey.recovered_at = recovered_at;
        self.visit_from(&mut survey, &[])?;
        self.erase_gone(&mut survey)?;
        self.renew_folders(&mut survey)?;
        self.survey_contents(survey).map(drop)
    }

    fn new_survey(&mut self, write: bool, may_copy: bool) -> Result<Survey, FsError> {
        let mut survey = Survey::new(self.geometry.cluster_limit(), write, may_copy)?;
        self.fat.scan(&mut self.device, 2, |_, link| {
            if let Link::Next(next) = link {
                survey.led_to.insert(next);
            }
            ControlFlow::Continue(())
        })?;
        Ok(survey)
    }

    /// The rest, when all folders have their place.
    fn survey_contents(&mut self, mut survey: Survey) -> Result<Survey, FsError> {
        let clashes = self.survey_files(&mut survey)?;
        survey.kept = survey.owned.count();
        self.survey_names(&mut survey, &clashes)?;
        // Nobody goes through the folders any more. There is room for another set now.
        survey.folders = ClusterSet::new(0)?;
        Ok(survey)
    }

    /// Makes sure that what was written is on the medium before something that relies on
    /// it.
    pub(super) fn settle_step(&mut self) -> Result<(), FsError> {
        self.fat.flush(&mut self.device)?;
        Ok(self.device.flush()?)
    }

    fn is_cluster(&self, number: u32) -> bool {
        (2..self.geometry.cluster_limit()).contains(&number)
    }

    /// What a folder in the folder that begins at `parent` says of that in its second
    /// entry.
    pub(super) fn parent_link(&self, parent: u32) -> u32 {
        if parent == self.geometry.root_cluster { 0 } else { parent }
    }

    // --- Folders ------------------------------------------------------------

    /// The folders that no entry leads to. If one of them has an entry for another one, that
    /// one has a name and a place, and what is above both comes first.
    fn find_strays(&mut self, survey: &mut Survey) -> Result<Vec<u32>, FsError> {
        let mut strays = Vec::new();
        let lost = self.lost_folders(survey)?;
        for only_the_highest in [true, false] {
            for &(cluster, parent) in &lost {
                let is_below = parent != cluster && lost.binary_search_by_key(&parent, |(lost, _)| *lost).is_ok();
                if survey.owned.contains(cluster) || only_the_highest && is_below {
                    continue;
                }
                push(&mut strays, cluster)?;
                self.visit_waiting(survey, vec![Visit::to_stray(cluster, 0)])?;
            }
        }
        Ok(strays)
    }

    /// Looks at the root folder and at everything that is in it, and then at these folders,
    /// which are to have a place in the one for what is lost.
    fn visit_from(&mut self, survey: &mut Survey, strays: &[u32]) -> Result<(), FsError> {
        let root = self.geometry.root_cluster;
        let from = Spot { folder: root, slot: 0 };
        // The last one is the first to be looked at.
        let strays = strays.iter().enumerate().map(|(index, &cluster)| Visit::to_stray(cluster, index)).rev();
        let mut waiting = list(strays)?;
        push(&mut waiting, Visit { cluster: root, from, is_shared: false, is_sure: true })?;
        self.visit_waiting(survey, waiting)
    }

    fn visit_waiting(&mut self, survey: &mut Survey, mut waiting: Vec<Visit>) -> Result<(), FsError> {
        // What waits can lead to more that is doubtful, and the other way round.
        while !(waiting.is_empty() && survey.doubtful.is_empty() && survey.with_holes.is_empty()) {
            self.visit_all(survey, &mut waiting)?;
            // By now every folder that is where it says it is has been found there. What
            // is left is somewhere else.
            for visit in mem::take(&mut survey.doubtful) {
                push(&mut waiting, Visit { is_sure: true, ..visit })?;
                self.visit_all(survey, &mut waiting)?;
            }
            for folder in mem::take(&mut survey.with_holes) {
                self.close_hole(survey, folder, &mut waiting)?;
            }
            if waiting.is_empty() && survey.doubtful.is_empty() && mem::take(&mut survey.left_out) {
                let mut at = 0;
                while let Some(folder) = survey.folders.next(at).filter(|_| !survey.left_out) {
                    let directory = self.view(survey, folder)?;
                    self.list_folders(survey, folder, &directory.entries, true, &mut waiting)?;
                    at = folder + 1;
                }
            }
        }
        Ok(())
    }

    fn visit_all(&mut self, survey: &mut Survey, waiting: &mut Vec<Visit>) -> Result<(), FsError> {
        while let Some(visit) = waiting.pop() {
            self.visit(survey, visit, waiting)?;
        }
        Ok(())
    }

    /// Puts the folders that a folder has entries for among those that wait. Of all
    /// entries it is noted where they lead. `again` leaves out those that something was
    /// decided about.
    fn list_folders(
        &mut self,
        survey: &mut Survey,
        folder: u32,
        entries: &[DirEntry],
        again: bool,
        waiting: &mut Vec<Visit>,
    ) -> Result<(), FsError> {
        for entry in entries.iter().filter(|entry| !entry.is_dot()) {
            let cluster = entry.first_cluster;
            let is_shared = self.is_cluster(cluster) && !survey.led_to.insert(cluster);
            let from = Spot { folder, slot: entry.short_slot };
            let is_settled = || {
                self.is_cluster(cluster) && survey.folders.contains(cluster) || survey.renewed.contains(&from)
            };
            if !entry.is_dir() || again && is_settled() {
                continue;
            }
            let is_recovered = |cluster| survey.write && cluster == survey.recovered_at;
            if is_recovered(cluster) {
                waiting.try_reserve(1)?;
                waiting.insert(0, Visit { cluster, from, is_shared, is_sure: true });
            } else if waiting.len() < MOST_WAITING {
                push(waiting, Visit { cluster, from, is_shared, is_sure: is_recovered(folder) })?;
            } else {
                survey.left_out = true;
            }
        }
        Ok(())
    }

    fn visit(&mut self, survey: &mut Survey, visit: Visit, waiting: &mut Vec<Visit>) -> Result<(), FsError> {
        let Visit { cluster, from, is_shared, is_sure } = visit;
        let is_root = cluster == self.geometry.root_cluster;
        if self.is_cluster(cluster) && survey.folders.contains(cluster) {
            // It has an entry already, in the folder that it says it is in, or in the
            // one it was found in first.
            return survey.erase(from);
        }
        let in_use = self.is_cluster(cluster)
            && !survey.owned.contains(cluster)
            && self.fat.follow(&mut self.device, cluster)?.is_in_use();
        if !in_use && is_root {
            return Err(FsError::Corrupt("folder has no valid first cluster"));
        }
        if !in_use {
            return survey.renew(from);
        }
        // What is in the first cluster decides, and the rest is only read if it is one:
        // any number of entries can lead to the same long chain.
        let beginning = self.read_folder(vec![cluster])?;
        let (own, parent) = dir::links(&beginning.raw);
        // If something else leads to the cluster, it may be a later one of that.
        if !is_root && own != Some(cluster) && (is_shared || !dir::looks_like_folder(&beginning.raw)) {
            return survey.renew(from);
        }
        let is_there = is_root || parent.is_some_and(|parent| self.is_link_to(parent, from.folder));
        if !is_there && parent.is_some() && !is_sure && survey.doubtful.len() < MOST_DOUBTFUL {
            return push(&mut survey.doubtful, visit);
        }

        let (mut directory, is_cut) = self.load_folder(survey, beginning)?;
        survey.folders.insert(cluster);
        survey.folder_count += u32::from(!is_root);
        for &part in &directory.clusters {
            survey.owned.insert(part);
        }
        if !is_there {
            survey.parents.insert(cluster, from.folder);
        }
        if is_cut {
            survey.note("a folder does not end where its chain does");
            survey.lose_in(cluster);
            match directory.clusters.last() {
                Some(&last) if survey.write => self.fat.mark_end(&mut self.device, last)?,
                _ => drop(survey.lengths.insert(cluster, directory.clusters.len())),
            }
        }
        if survey.parents.len() + survey.lengths.len() + survey.wanted.len() + survey.changed_kinds.len() > MOST_NOTES {
            return Err(TOO_DAMAGED);
        }
        self.tidy_folder(survey, &mut directory, cluster, from.folder)?;
        self.list_folders(survey, cluster, &directory.entries, false, waiting)
    }

    /// Whether a folder that says it is in `link` is in the folder that begins at
    /// `parent`. The root folder has two numbers, and the folder that is still to be
    /// made has none.
    fn is_link_to(&self, link: u32, parent: u32) -> bool {
        parent != RECOVERED && (link == parent || link == self.parent_link(parent))
    }

    /// Loads the rest of a folder of which the first cluster was read, as far as its chain
    /// is its own. Also returns whether the chain has to be cut off behind that.
    fn load_folder(&mut self, survey: &mut Survey, beginning: Directory) -> Result<(Directory, bool), FsError> {
        let cluster_bytes = self.geometry.cluster_bytes();
        let most = (dir::MAX_SLOTS * SLOT_SIZE / cluster_bytes).max(1);
        let mut clusters = copy(&beginning.clusters)?;
        let mut link = self.fat.follow(&mut self.device, clusters[0])?;
        while let Link::Next(next) = link {
            let is_taken = survey.owned.contains(next) || survey.folders.contains(next) || clusters.contains(&next);
            if is_taken || clusters.len() == most {
                break;
            }
            let behind = self.fat.follow(&mut self.device, next)?;
            if !behind.is_in_use() {
                break;
            }
            push(&mut clusters, next)?;
            link = behind;
        }
        memory::check_room(clusters.len() * cluster_bytes * MOST_FOLDER_BYTES)?;
        if clusters.len() == 1 {
            return Ok((beginning, link != Link::End));
        }
        let mut directory = self.read_folder(clusters)?;
        // The chain can lead into another folder, or into a file. A part that is
        // damaged itself is still a part of the folder if more of it follows.
        let part = |index: usize| &directory.raw[index * cluster_bytes..][..cluster_bytes];
        let count = directory.clusters.len();
        let mut length =
            (1..count).find(|&index| dir::links(part(index)).0 == Some(directory.clusters[index])).unwrap_or(count);
        while length > 1 && !dir::can_be_part(part(length - 1)) {
            length -= 1;
        }
        if length < count {
            directory = directory.cut_off(length, cluster_bytes)?;
            survey.foreign_bytes += ((count - length) * cluster_bytes) as u64;
            if survey.foreign_bytes > MOST_FOREIGN_BYTES {
                return Err(TOO_DAMAGED);
            }
        }
        Ok((directory, length < count || link != Link::End))
    }

    /// Loads a folder that was found, as it will be when it is in order.
    pub(super) fn view(&mut self, survey: &Survey, folder: u32) -> Result<Directory, FsError> {
        let mut clusters = Vec::new();
        let most = survey.lengths.get(&folder).copied().unwrap_or(usize::MAX);
        let mut link = Link::Next(folder);
        while let Link::Next(next) = link
            && clusters.len() < most.min(dir::MAX_SLOTS)
        {
            push(&mut clusters, next)?;
            link = self.fat.follow(&mut self.device, next)?;
        }
        memory::check_room(clusters.len() * self.geometry.cluster_bytes() * MOST_FOLDER_BYTES)?;
        let mut directory = self.read_folder(clusters)?;
        let all = Spot { folder, slot: 0 }..=Spot { folder, slot: usize::MAX };
        for spot in survey.changed_kinds.range(all.clone()) {
            dir::change_kind(directory.slot_mut(spot.slot));
        }
        if survey.revived.range(all.clone()).next().is_some() {
            let is_kept = |slot| survey.revived.contains(&Spot { folder, slot });
            dir::close_hole(&mut directory.raw, directory.end_slot, is_kept);
        }
        dir::remove_nonsense(&mut directory.raw, folder == self.geometry.root_cluster)?;
        let mut directory = directory.read_again()?;
        if survey.gone.range(all).next().is_some() {
            directory.clear(|entry| survey.gone.contains(&Spot { folder, slot: entry.short_slot }));
            directory = directory.read_again()?;
        }
        Ok(directory)
    }

    /// Puts in order what is in a folder, apart from where it leads.
    fn tidy_folder(
        &mut self,
        survey: &mut Survey,
        directory: &mut Directory,
        folder: u32,
        parent: u32,
    ) -> Result<(), FsError> {
        let before = copy(&directory.raw)?;
        let is_root = folder == self.geometry.root_cluster;
        for entry in directory.entries.clone() {
            if self.is_other_kind(survey, folder, &entry)? {
                survey.note("an entry does not say what it leads to");
                dir::change_kind(directory.slot_mut(entry.short_slot));
                if !survey.write {
                    survey.changed_kinds.insert(Spot { folder, slot: entry.short_slot });
                }
            }
        }
        let nonsense = dir::nonsense(&directory.raw, is_root)?;
        if !nonsense.is_empty() {
            survey.note("an entry that cannot be one");
            // Nobody misses one for the folder itself or for the one it is in, which only
            // stands in the wrong place. Some programs that make volumes begin every folder so.
            if nonsense.iter().any(|&slot| !dir::is_link(directory.slot(slot))) {
                survey.lose_in(folder);
            }
        }
        dir::remove_nonsense(&mut directory.raw, is_root)?;
        *directory = Directory::new(mem::take(&mut directory.clusters), mem::take(&mut directory.raw))?;
        // Only used slots are of interest, wherever the end is.
        if dir::is_used_behind(&directory.raw, directory.end_slot) && survey.with_holes.len() < MOST_DOUBTFUL {
            push(&mut survey.with_holes, folder)?;
        }
        if survey.write {
            self.store_changes(directory, &before)?;
        }
        if is_root {
            return Ok(());
        }

        let (own, link) = dir::links(&directory.raw);
        let link_is_right = link.is_some_and(|link| parent == RECOVERED || self.is_link_to(link, parent));
        if own == Some(folder) && link_is_right {
            return Ok(());
        }
        if parent != RECOVERED {
            survey.note("a folder does not say where it is");
        }
        // The first two slots are for these two. What is there instead goes somewhere
        // else in the folder first.
        let displaced: Vec<DirEntry> =
            directory.entries.iter().filter(|entry| !entry.is_dot() && entry.first_slot < 2).cloned().collect();
        for entry in &displaced {
            let slots = directory.raw.as_chunks().0[entry.first_slot..=entry.short_slot].to_vec();
            if let Some(place) = self.make_room(survey, directory, slots.len())? {
                self.put_slots(directory, &slots, place)?;
                self.settle_step()?;
            }
        }
        if survey.write {
            let before = copy(&directory.raw)?;
            for entry in &displaced {
                for slot in entry.first_slot..=entry.short_slot {
                    directory.raw[slot * SLOT_SIZE] = dir::SLOT_DELETED;
                }
            }
            dir::set_links(&mut directory.raw, folder, self.parent_link(parent), (self.clock)());
            self.store_changes(directory, &before)?;
            *directory = Directory::new(mem::take(&mut directory.clusters), mem::take(&mut directory.raw))?;
        }
        Ok(())
    }

    /// Whether an entry for a file leads to a folder that says it is in this one, or an
    /// entry for a folder to what is a file by its size. One bit makes the difference.
    fn is_other_kind(&mut self, survey: &mut Survey, folder: u32, entry: &DirEntry) -> Result<bool, FsError> {
        let cluster = entry.first_cluster;
        // Files that have clusters have a size, and folders have none.
        if entry.is_dot() || !self.is_cluster(cluster) || entry.is_dir() == (entry.size == 0) {
            return Ok(false);
        }
        if !entry.is_dir() {
            return self.is_folder_in(cluster, folder);
        }
        let mut sector = [0; SECTOR_SIZE];
        self.read_bytes(self.geometry.cluster_offset(cluster), &mut sector)?;
        let is_folder = dir::links(&sector).0 == Some(cluster) || dir::looks_like_folder(&sector);
        Ok(!is_folder && self.fits(&mut survey.steps, cluster, entry.size)?)
    }

    /// Writes the sectors of a folder that are not as they were.
    pub(super) fn store_changes(&mut self, directory: &Directory, before: &[u8]) -> Result<(), FsError> {
        let sectors = directory.raw.chunks(SECTOR_SIZE).zip(before.chunks(SECTOR_SIZE));
        let slots = SECTOR_SIZE / SLOT_SIZE;
        for (index, _) in sectors.enumerate().filter(|(_, (now, before))| now != before) {
            self.store_dir(directory, index * slots..(index + 1) * slots)?;
        }
        Ok(())
    }

    /// Finds free slots behind the first two of a folder, one after the other, and makes
    /// it longer if there are none. `None` as long as nothing is written.
    fn make_room(
        &mut self,
        survey: &mut Survey,
        directory: &mut Directory,
        slots: usize,
    ) -> Result<Option<usize>, FsError> {
        if !survey.write {
            *survey.wanted.entry(directory.clusters[0]).or_default() += slots;
            return Ok(None);
        }
        while directory.find_free_run(slots, 2).is_none() {
            self.grow_folder(survey, directory)?;
        }
        Ok(directory.find_free_run(slots, 2))
    }

    /// Adds a cluster to a folder.
    pub(super) fn grow_folder(&mut self, survey: &mut Survey, directory: &mut Directory) -> Result<(), FsError> {
        let cluster_bytes = self.geometry.cluster_bytes();
        let last = directory.clusters.last().copied().filter(|_| directory.raw.len() < dir::MAX_SLOTS * SLOT_SIZE);
        let last = last.ok_or(FsError::NoSpace)?;
        let zeros = zeros(cluster_bytes)?;
        // Before anything is written: what is on the disk is to be what is known here.
        directory.clusters.try_reserve(1)?;
        directory.raw.try_reserve_exact(cluster_bytes)?;
        let new = self.take_free(survey)?;
        self.write_bytes(self.geometry.cluster_offset(new), &zeros)?;
        self.settle_step()?;
        self.fat.link(&mut self.device, last, new)?;
        self.settle_step()?;
        self.fat.mark_end(&mut self.device, new)?;
        directory.clusters.push(new);
        directory.raw.extend_from_slice(&zeros);
        Ok(())
    }

    /// Takes a free cluster that nothing leads to. It is marked as one that a repair has
    /// taken, until something leads to it.
    pub(super) fn take_free(&mut self, survey: &mut Survey) -> Result<u32, FsError> {
        let limit = self.geometry.cluster_limit();
        // The first of them can be far away on a volume that is nearly full.
        for cluster in (survey.next_free..limit).chain(2..survey.next_free) {
            if !survey.led_to.contains(cluster) && self.fat.follow(&mut self.device, cluster)? == Link::Free {
                self.fat.mark_draft(&mut self.device, cluster)?;
                survey.next_free = if cluster + 1 < limit { cluster + 1 } else { 2 };
                survey.owned.insert(cluster);
                return Ok(cluster);
            }
        }
        Err(FsError::NoSpace)
    }

    /// Takes away the second entries of whatever has two.
    fn erase_gone(&mut self, survey: &mut Survey) -> Result<(), FsError> {
        let gone = list(mem::take(&mut survey.gone).into_iter())?;
        for spots in gone.chunk_by(|one, other| one.folder == other.folder) {
            let mut directory = self.view(survey, spots[0].folder)?;
            let before = copy(&directory.raw)?;
            directory.clear(|entry| spots.binary_search_by_key(&entry.short_slot, |spot| spot.slot).is_ok());
            self.store_changes(&directory, &before)?;
        }
        Ok(())
    }

    /// Gives the entries whose folders are gone empty ones.
    fn renew_folders(&mut self, survey: &mut Survey) -> Result<(), FsError> {
        let renewed = list(mem::take(&mut survey.renewed).into_iter())?;
        for spots in renewed.chunk_by(|one, other| one.folder == other.folder) {
            let folder = spots[0].folder;
            let mut directory = self.view(survey, folder)?;
            for spot in spots {
                let mut contents = zeros(self.geometry.cluster_bytes())?;
                let new = self.take_free(survey)?;
                dir::set_links(&mut contents, new, self.parent_link(folder), (self.clock)());
                self.write_bytes(self.geometry.cluster_offset(new), &contents)?;
                self.settle_step()?;
                dir::set_first_cluster(directory.slot_mut(spot.slot), new);
                self.store_dir(&directory, spot.slot..spot.slot + 1)?;
                self.settle_step()?;
                self.fat.mark_end(&mut self.device, new)?;
                survey.folders.insert(new);
            }
        }
        Ok(())
    }

    /// Looks whether the end of a folder is one. Where a disk has lost a sector there are
    /// zeros, and those mean that nothing follows. If entries follow that lead to what
    /// nothing else leads to, it is a hole.
    fn close_hole(&mut self, survey: &mut Survey, folder: u32, waiting: &mut Vec<Visit>) -> Result<(), FsError> {
        let mut directory = self.view(survey, folder)?;
        let mut found = Vec::new();
        let mut is_hole = false;
        for (entry, is_whole) in dir::behind(&directory.raw, directory.end_slot)? {
            let is_known = |cluster| survey.led_to.contains(cluster) || survey.owned.contains(cluster);
            if self.leads_to_something_lost(is_known, &mut survey.steps, folder, &entry)? {
                is_hole |= is_whole;
                push(&mut found, entry)?;
            }
        }
        if !is_hole {
            // Nothing there counts, but not every system stops reading at the end.
            if survey.write {
                let before = copy(&directory.raw)?;
                directory.clear_behind();
                self.store_changes(&directory, &before)?;
            }
            return Ok(());
        }
        if survey.revived.len() + found.len() > MOST_NOTES {
            return Err(TOO_DAMAGED);
        }
        survey.note("a part of a folder is gone");
        survey.lose_in(folder);
        if survey.write {
            let before = copy(&directory.raw)?;
            let is_kept = |slot| found.iter().any(|entry| entry.short_slot == slot);
            dir::close_hole(&mut directory.raw, directory.end_slot, is_kept);
            dir::remove_nonsense(&mut directory.raw, folder == self.geometry.root_cluster)?;
            self.store_changes(&directory, &before)?;
        } else {
            survey.revived.extend(found.iter().map(|entry| Spot { folder, slot: entry.short_slot }));
        }
        self.list_folders(survey, folder, &found, false, waiting)
    }

    /// Whether an entry leads to a folder or to a whole file that is in use and that
    /// is not known to belong to something. `steps` is how far chains may be followed.
    pub(super) fn leads_to_something_lost(
        &mut self,
        is_known: impl Fn(u32) -> bool,
        steps: &mut u64,
        folder: u32,
        entry: &DirEntry,
    ) -> Result<bool, FsError> {
        let cluster = entry.first_cluster;
        if !self.is_cluster(cluster) || is_known(cluster) {
            return Ok(false);
        }
        if !entry.is_dir() {
            return Ok(entry.size > 0 && self.fits(steps, cluster, entry.size)?);
        }
        self.is_folder_in(cluster, folder)
    }

    /// The folders that are in use and that nothing leads to, in the order of their
    /// numbers, with the folder that each of them says it is in.
    fn lost_folders(&mut self, survey: &Survey) -> Result<Vec<(u32, u32)>, FsError> {
        let mut lost = Vec::new();
        let (mut from, mut looked_at) = (2, 0);
        while from < self.geometry.cluster_limit() && looked_at < MOST_BEGINNINGS {
            let mut beginnings = Vec::with_capacity(BEGINNINGS_AT_ONCE);
            let mut end = self.geometry.cluster_limit();
            self.fat.scan(&mut self.device, from, |cluster, link| {
                if link.is_in_use() && !survey.owned.contains(cluster) && !survey.led_to.contains(cluster) {
                    beginnings.push(cluster);
                }
                if beginnings.len() < BEGINNINGS_AT_ONCE {
                    return ControlFlow::Continue(());
                }
                end = cluster + 1;
                ControlFlow::Break(())
            })?;
            self.read_beginnings(&beginnings, |cluster, sector| match dir::links(sector) {
                (Some(own), parent) if own == cluster => push(&mut lost, (cluster, parent.unwrap_or(cluster))),
                // The rest of a folder that has lost its end.
                (None, _) if sector[0] != dir::SLOT_END && dir::looks_like_folder(sector) => {
                    push(&mut lost, (cluster, cluster))
                }
                _ => Ok(()),
            })?;
            looked_at += beginnings.len();
            from = end;
        }
        let mut found = Vec::new();
        for (cluster, parent) in lost {
            if !self.is_unfinished(cluster)? {
                push(&mut found, (cluster, parent))?;
            }
        }
        Ok(found)
    }

    /// Whether a folder that nothing leads to is one that an earlier repair was about to
    /// enter somewhere: nobody has lost that.
    fn is_unfinished(&mut self, folder: u32) -> Result<bool, FsError> {
        let mut last = folder;
        for _ in 0..dir::MAX_SLOTS {
            match self.fat.follow(&mut self.device, last)? {
                Link::Next(next) => last = next,
                Link::End => return self.fat.is_draft(&mut self.device, last),
                _ => break,
            }
        }
        Ok(false)
    }

    // --- Files --------------------------------------------------------------

    /// Looks at all files, folder by folder in the order of their numbers, which is the
    /// same however a folder was found. Returns the entries whose name has to change.
    fn survey_files(&mut self, survey: &mut Survey) -> Result<Vec<Spot>, FsError> {
        let (mut damaged, mut clashes) = (Vec::new(), Vec::new());
        let mut at = 0;
        while let Some(folder) = survey.folders.next(at) {
            at = folder + 1;
            let directory = self.view(survey, folder)?;
            memory::check_room((damaged.len() + directory.entries.len()) * MOST_KEPT_BYTES)?;
            for entry in directory.entries.iter().filter(|entry| !entry.is_dir()) {
                survey.files += 1;
                let is_empty = entry.size == 0 && entry.first_cluster == 0;
                if !is_empty && !self.claim_if_right(survey, entry)? {
                    push(&mut damaged, directory.name_of(folder, entry))?;
                }
            }
            for slot in directory.wrong_names()? {
                push(&mut clashes, Spot { folder, slot })?;
            }
            if damaged.len() > MOST_DAMAGED || clashes.len() > MOST_DOUBTFUL {
                return Err(TOO_DAMAGED);
            }
        }
        // Those that nothing has been given to yet, in the same order.
        let settled = self.settle_second_names(survey, &damaged)?;
        let mut open = Open::default();
        for name in damaged.iter().filter(|name| !settled.contains(&name.spot)) {
            let directory = self.open_folder(survey, &mut open, name.spot.folder)?;
            if let Some(entry) = directory.entry_in(name.spot.slot).cloned() {
                self.mend_file(survey, directory, &entry)?;
            }
        }
        Ok(clashes)
    }

    /// Two files that begin with the same cluster and have the same size are one, which
    /// was getting another name when the power went: one of the two goes, as after any
    /// power cut ([`check`](super::check)). Returns the names that nothing is left to do
    /// about.
    fn settle_second_names(&mut self, survey: &mut Survey, damaged: &[Name]) -> Result<BTreeSet<Spot>, FsError> {
        let mut settled = BTreeSet::new();
        // Each contents by where they begin and how long they are, with the name that is
        // to stay, and whether they have been given to it.
        let mut contents: BTreeMap<(u32, u32), (Name, bool)> = BTreeMap::new();
        let mut taken = Vec::new();
        for name in damaged {
            if name.size > 0 && self.is_cluster(name.cluster) && survey.owned.contains(name.cluster) {
                push(&mut taken, (name.cluster, name.size))?;
            }
        }
        taken.sort_unstable();
        let mut at = if taken.is_empty() { None } else { survey.folders.next(0) };
        while let Some(folder) = at {
            at = survey.folders.next(folder + 1);
            let directory = self.view(survey, folder)?;
            for entry in directory.entries.iter().filter(|entry| !entry.is_dir()) {
                let key = (entry.first_cluster, entry.size);
                let name = directory.name_of(folder, entry);
                if taken.binary_search(&key).is_ok() && damaged.binary_search_by_key(&name.spot, |name| name.spot).is_err() {
                    contents.insert(key, (name, true));
                }
            }
        }
        for name in damaged {
            if name.size == 0 || !self.is_cluster(name.cluster) {
                continue;
            }
            let Some((stays, is_given)) = contents.get_mut(&(name.cluster, name.size)) else {
                contents.insert((name.cluster, name.size), (*name, false));
                continue;
            };
            let mut goes = *name;
            if name.age < stays.age {
                goes = mem::replace(stays, *name);
            }
            settled.insert(goes.spot);
            if *is_given {
                settled.insert(name.spot);
            }
            survey.files -= 1;
            survey.erase(goes.spot)?;
        }
        if survey.write {
            self.erase_gone(survey)?;
        }
        Ok(settled)
    }

    fn clusters_for(&self, size: u32) -> u32 {
        size.div_ceil(self.geometry.cluster_bytes() as u32)
    }

    /// Whether the chain from `first` on has just as many clusters as a file of this
    /// size needs, whatever else they belong to.
    fn fits(&mut self, steps: &mut u64, first: u32, size: u32) -> Result<bool, FsError> {
        let mut link = Link::Next(first);
        for _ in 0..self.clusters_for(size) {
            let Link::Next(next) = link else {
                return Ok(false);
            };
            if *steps == 0 {
                return Ok(false);
            }
            *steps -= 1;
            link = self.fat.follow(&mut self.device, next)?;
        }
        Ok(link == Link::End)
    }

    /// Gives a file its clusters if its chain fits its size and nothing else has any of
    /// them. Otherwise nothing changes.
    fn claim_if_right(&mut self, survey: &mut Survey, entry: &DirEntry) -> Result<bool, FsError> {
        let needed = self.clusters_for(entry.size);
        if needed == 0 || !self.is_cluster(entry.first_cluster) {
            return Ok(false);
        }
        let mut link = Link::Next(entry.first_cluster);
        let mut claimed = 0;
        while claimed < needed
            && survey.steps > 0
            && let Link::Next(next) = link
            && survey.owned.insert(next)
        {
            survey.steps -= 1;
            claimed += 1;
            link = self.fat.follow(&mut self.device, next)?;
        }
        if claimed == needed && link == Link::End {
            return Ok(true);
        }
        let mut link = Link::Next(entry.first_cluster);
        for _ in 0..claimed {
            if let Link::Next(next) = link {
                survey.owned.remove(next);
                link = self.fat.follow(&mut self.device, next)?;
            }
        }
        Ok(false)
    }

    /// Gives a file those of its clusters that nothing else has, and makes its chain
    /// and its size fit them.
    fn mend_file(&mut self, survey: &mut Survey, directory: &mut Directory, entry: &DirEntry) -> Result<(), FsError> {
        let spot = Spot { folder: directory.clusters[0], slot: entry.short_slot };
        let needed = self.clusters_for(entry.size);
        let (mut kept, mut last) = (0, None);
        let mut next = entry.first_cluster;
        let stop = loop {
            if kept == needed {
                break match last {
                    Some(last) if self.fat.follow(&mut self.device, last)? == Link::End => Stop::Right,
                    _ => Stop::Longer,
                };
            }
            if !self.is_cluster(next) {
                break Stop::Broken;
            }
            let link = self.fat.follow(&mut self.device, next)?;
            if !link.is_in_use() {
                break Stop::Broken;
            }
            if !survey.owned.insert(next) {
                break Stop::Taken(next);
            }
            kept += 1;
            last = Some(next);
            match link {
                Link::Next(following) => next = following,
                Link::End if kept < needed => break Stop::Shorter,
                Link::End => {}
                _ => break Stop::Broken,
            }
        };
        let damage = match stop {
            Stop::Right => return Ok(()),
            Stop::Longer => "a file has more clusters than its size needs",
            Stop::Shorter => "file is shorter than its size",
            Stop::Broken if entry.first_cluster == 0 => "file has a size but no clusters",
            Stop::Broken => "cluster chain runs into free space",
            Stop::Taken(_) => "two chains share a cluster",
        };
        survey.note(damage);
        if let Stop::Taken(shared) = stop
            && self.may_be_copied(survey, entry, needed - kept)?
            && !self.is_in_chain(entry.first_cluster, kept, shared)?
        {
            survey.copied.push(spot);
            return self.copy_rest(survey, directory, entry, last, (shared, needed - kept));
        }

        if kept < needed {
            survey.shortened.push(spot);
        }
        if !survey.write {
            return Ok(());
        }
        if let Some(last) = last {
            self.fat.mark_end(&mut self.device, last)?;
        }
        if kept < needed || kept == 0 {
            // As many clusters as it has, it fits into the size it had.
            let size = kept * self.geometry.cluster_bytes() as u32;
            let first = if kept == 0 { 0 } else { entry.first_cluster };
            dir::set_contents(directory.slot_mut(spot.slot), first, size);
            self.store_dir(directory, spot.slot..spot.slot + 1)?;
        }
        Ok(())
    }

    /// Whether a cluster is among the first `length` of a chain.
    fn is_in_chain(&mut self, first: u32, length: u32, cluster: u32) -> Result<bool, FsError> {
        let mut link = Link::Next(first);
        for _ in 0..length {
            let Link::Next(next) = link else {
                break;
            };
            if next == cluster {
                return Ok(true);
            }
            link = self.fat.follow(&mut self.device, next)?;
        }
        Ok(false)
    }

    /// Whether a file gets `count` clusters that something else has as well: its chain
    /// has to fit its size, and there have to be room and time for it.
    fn may_be_copied(&mut self, survey: &mut Survey, entry: &DirEntry, count: u32) -> Result<bool, FsError> {
        let bytes = survey.copied_bytes + count as u64 * self.geometry.cluster_bytes() as u64;
        Ok(survey.may_copy && bytes <= MOST_COPIED_BYTES && self.fits(&mut survey.steps, entry.first_cluster, entry.size)?)
    }

    /// Copies the clusters from `shared` on, and makes the file go on with the copy
    /// behind `last`, or begin with it. As long as nothing is written they are only read:
    /// whether the disk can do that has to be known before.
    fn copy_rest(
        &mut self,
        survey: &mut Survey,
        directory: &mut Directory,
        entry: &DirEntry,
        last: Option<u32>,
        (shared, count): (u32, u32),
    ) -> Result<(), FsError> {
        let cluster_bytes = self.geometry.cluster_bytes();
        survey.needs += count as u64;
        survey.copied_bytes += count as u64 * cluster_bytes as u64;
        let mut buffer = zeros(cluster_bytes.min(COPY_BYTES))?;
        let mut copied = Vec::new();
        let mut from = shared;
        for _ in 0..count {
            let to = if survey.write { Some(self.take_free(survey)?) } else { None };
            for offset in (0..cluster_bytes as u64).step_by(buffer.len()) {
                self.read_bytes(self.geometry.cluster_offset(from) + offset, &mut buffer)?;
                if let Some(to) = to {
                    self.write_bytes(self.geometry.cluster_offset(to) + offset, &buffer)?;
                }
            }
            if let Some(to) = to {
                push(&mut copied, to)?;
            }
            if let Link::Next(next) = self.fat.follow(&mut self.device, from)? {
                from = next;
            }
        }
        let (Some(&first), Some(&end)) = (copied.first(), copied.last()) else {
            return Ok(());
        };
        // Nothing of this is anything but free clusters that were taken, until the last
        // step makes the file lead to it.
        self.settle_step()?;
        for pair in copied.windows(2) {
            self.fat.link(&mut self.device, pair[0], pair[1])?;
        }
        self.settle_step()?;
        match last {
            Some(last) => self.fat.link(&mut self.device, last, first)?,
            None => {
                dir::set_first_cluster(directory.slot_mut(entry.short_slot), first);
                self.store_dir(directory, entry.short_slot..entry.short_slot + 1)?;
            }
        }
        self.settle_step()?;
        self.fat.mark_end(&mut self.device, end)
    }

    // --- Names --------------------------------------------------------------

    /// Gives those another name that have one that cannot be, or one that something
    /// else in their folder has. The new names do not depend on whether anything is written,
    /// because the report has them.
    fn survey_names(&mut self, survey: &mut Survey, clashes: &[Spot]) -> Result<(), FsError> {
        for spots in clashes.chunk_by(|one, other| one.folder == other.folder) {
            let folder = spots[0].folder;
            let mut directory = self.view(survey, folder)?;
            let mut names = Names::of(&directory);
            for spot in spots {
                // Of two names of one file, this may be the one that is gone, or the other.
                let Some(entry) = directory.entry_in(spot.slot).filter(|entry| names.is_wrong(entry)).cloned() else {
                    continue;
                };
                if entry.has_usable_name() {
                    survey.note("a name that is there twice");
                } else {
                    survey.note("a name that cannot be one");
                }
                names.remove(&entry);
                let new_name = name::another(&entry.name, |candidate| names.has(candidate)).ok_or(TOO_DAMAGED)?;
                names.add(&new_name);
                if folder == self.geometry.root_cluster {
                    survey.new_in_root.insert(name::folded(&new_name));
                }
                let slots = dir::slots_for(&new_name);
                // If only its short name was that of something else, nobody sees a change.
                if new_name != entry.name {
                    survey.renamed.insert(*spot, new_name.clone());
                }
                if self.make_room(survey, &mut directory, slots)?.is_none() {
                    continue;
                }
                // Both names lead to it until the old one is gone, as in any renaming.
                let mut carried = [0; SLOT_SIZE];
                carried.copy_from_slice(directory.slot(spot.slot));
                let (attributes, cluster) = (entry.attributes, entry.first_cluster);
                self.add_entry(&mut directory, &new_name, attributes, cluster, Some(&carried))?;
                self.settle_step()?;
                self.erase_entry(&mut directory, &entry)?;
                directory = directory.read_again()?;
            }
        }
        Ok(())
    }

    // --- Where something is ---------------------------------------------------

    /// The folder that begins at `folder`, which is loaded if it is not the one that is
    /// open. What comes one after the other is mostly in one folder.
    fn open_folder<'o>(
        &mut self,
        survey: &Survey,
        open: &'o mut Open,
        folder: u32,
    ) -> Result<&'o mut Directory, FsError> {
        if open.0.as_ref().is_none_or(|directory| directory.clusters[0] != folder) {
            open.0 = None;
        }
        Ok(match &mut open.0 {
            Some(directory) => directory,
            closed => closed.insert(self.view(survey, folder)?),
        })
    }

    /// The path of an entry, as it is after the repair, if there is one that is of use.
    pub(super) fn path_of(&mut self, survey: &Survey, ways: &mut Ways, spot: Spot) -> Result<Option<String>, FsError> {
        let directory = self.open_folder(survey, &mut ways.open, spot.folder)?;
        let name = directory.entry_in(spot.slot).map(|entry| survey.new_name(spot.folder, entry));
        match name {
            Some(name) => self.path_in(survey, ways, spot.folder, Some(&name)),
            None => Ok(None),
        }
    }

    /// The path of a folder, or of what has this name in it. `None` if nobody can say, or if
    /// it is too long to be of use.
    pub(super) fn path_in(
        &mut self,
        survey: &Survey,
        ways: &mut Ways,
        folder: u32,
        name: Option<&str>,
    ) -> Result<Option<String>, FsError> {
        let mut names: Vec<String> = name.map(String::from).into_iter().collect();
        let mut at = folder;
        while at != self.geometry.root_cluster {
            if !ways.known.contains_key(&at) {
                if ways.known.len() == MOST_WAYS {
                    return Ok(None);
                }
                let way = self.way_to(survey, at)?;
                ways.known.insert(at, way);
            }
            let Some(Some((parent, name))) = ways.known.get(&at).filter(|_| names.len() < MOST_NAMED) else {
                return Ok(None);
            };
            names.push(name.clone());
            at = *parent;
        }
        let path = names.iter().rev().fold(String::from(path::ROOT), |path, name| path::join(&path, name));
        Ok(Some(path).filter(|path| path.len() <= MOST_PATH_BYTES))
    }

    /// The folder a folder is in, and what it is called there.
    fn way_to(&mut self, survey: &Survey, folder: u32) -> Result<Option<(u32, String)>, FsError> {
        let root = self.geometry.root_cluster;
        if folder == RECOVERED {
            return Ok(Some((root, survey.recovered.clone())));
        }
        let parent = match survey.parents.get(&folder) {
            Some(&parent) => parent,
            None => {
                let mut sector = [0; SECTOR_SIZE];
                self.read_bytes(self.geometry.cluster_offset(folder), &mut sector)?;
                dir::links(&sector).1.filter(|&parent| parent != 0).unwrap_or(root)
            }
        };
        if parent == RECOVERED {
            let number = survey.strays.iter().position(|&stray| stray == folder).unwrap_or(0);
            return Ok(Some((RECOVERED, stray_name(number))));
        }
        let directory = self.view(survey, parent)?;
        // What the folder above says of its own place can still be wrong.
        let is_it = |entry: &&DirEntry| entry.is_dir() && !entry.is_dot() && entry.first_cluster == folder;
        let entry = directory.entries.iter().find(is_it);
        Ok(entry.map(|entry| (parent, survey.new_name(parent, entry))))
    }
}

/// The names in a folder, each with how many entries have it: two are the same if one
/// path leads to both.
struct Names {
    /// The names that are shown.
    names: BTreeMap<String, u32>,
    /// The short ones, as they are on the disk, and as a path can have them.
    short: BTreeMap<[u8; 11], u32>,
    aliases: BTreeMap<String, u32>,
}

impl Names {
    fn of(directory: &Directory) -> Self {
        let mut all = Self { names: BTreeMap::new(), short: BTreeMap::new(), aliases: BTreeMap::new() };
        for entry in directory.entries.iter().filter(|entry| !entry.is_dot()) {
            *all.names.entry(name::folded(&entry.name)).or_default() += 1;
            *all.short.entry(entry.short_name).or_default() += 1;
            *all.aliases.entry(Self::alias(entry)).or_default() += 1;
        }
        all
    }

    fn alias(entry: &DirEntry) -> String {
        name::folded(&name::short_name_to_string(&entry.short_name, 0))
    }

    /// Whether the entry cannot keep its name, provided that another one with the same
    /// comes first.
    fn is_wrong(&self, entry: &DirEntry) -> bool {
        let is_double = self.names.get(&name::folded(&entry.name)).is_some_and(|&count| count > 1)
            || self.short.get(&entry.short_name).is_some_and(|&count| count > 1);
        is_double || !entry.has_usable_name()
    }

    fn has(&self, name: &str) -> bool {
        let name = name::folded(name);
        [&self.names, &self.aliases].iter().any(|names| names.get(&name).is_some_and(|&count| count > 0))
    }

    fn add(&mut self, name: &str) {
        *self.names.entry(name::folded(name)).or_default() += 1;
    }

    fn remove(&mut self, entry: &DirEntry) {
        let counts = [
            self.names.get_mut(&name::folded(&entry.name)),
            self.short.get_mut(&entry.short_name),
            self.aliases.get_mut(&Self::alias(entry)),
        ];
        for count in counts.into_iter().flatten() {
            *count -= 1;
        }
    }
}

/// A folder that is kept for the next one who wants to see it.
#[derive(Default)]
pub(super) struct Open(Option<Directory>);

/// What was found out for the paths of the report.
#[derive(Default)]
pub(super) struct Ways {
    open: Open,
    /// Of each folder which one it is in, by their first clusters, and its name there.
    known: BTreeMap<u32, Option<(u32, String)>>,
}

impl Directory {
    /// The entry whose short slot this is.
    pub(super) fn entry_in(&self, slot: usize) -> Option<&DirEntry> {
        let place = self.entries.binary_search_by_key(&slot, |entry| entry.short_slot).ok()?;
        Some(&self.entries[place])
    }

    /// Clears everything behind the last entry.
    pub(super) fn clear_behind(&mut self) {
        self.raw[self.end_slot * SLOT_SIZE..].fill(0);
    }

    /// Clears the slots of some entries, with their long names.
    fn clear(&mut self, is_gone: impl Fn(&DirEntry) -> bool) {
        for entry in self.entries.iter().filter(|entry| is_gone(entry)) {
            for slot in entry.first_slot..=entry.short_slot {
                self.raw[slot * SLOT_SIZE] = dir::SLOT_DELETED;
            }
        }
    }

    fn name_of(&self, folder: u32, entry: &DirEntry) -> Name {
        let age = (dir::made(self.slot(entry.short_slot)), entry.has_lost_its_name());
        Name { spot: Spot { folder, slot: entry.short_slot }, cluster: entry.first_cluster, size: entry.size, age }
    }

    /// The short slots of the entries whose name cannot be one, or is there already.
    pub(super) fn wrong_names(&self) -> Result<Vec<usize>, FsError> {
        memory::check_room(self.raw.len() * MOST_NAME_BYTES)?;
        let (mut names, mut short_names) = (BTreeSet::new(), BTreeSet::new());
        let mut wrong = Vec::new();
        for entry in self.entries.iter().filter(|entry| !entry.is_dot()) {
            let is_new = names.insert(name::folded(&entry.name)) & short_names.insert(entry.short_name);
            if !is_new || !entry.has_usable_name() {
                push(&mut wrong, entry.short_slot)?;
            }
        }
        Ok(wrong)
    }
}
