//! Putting a damaged volume in order again.
//!
//! [`Fat32::check`] removes what a power cut leaves, and takes the second copy of the
//! boot sector and of the FAT where the first is damaged. What is left after that has no
//! second source: chains that lead into nothing, in a circle or into another file, sizes
//! that do not fit, folders that are no folders. FAT32 has no sums and no journal, so
//! what was there cannot be found out again. But nothing has to be thrown away either:
//!
//! | Found | Done |
//! |---|---|
//! | a chain that leads to a cluster that is free, defective or not on the volume, or in a circle | it ends before that, and the size of the file is made to fit |
//! | a file whose size and chain do not fit each other | its size is made to fit if clusters are missing; if there are too many, those behind its end are lost clusters |
//! | two files with the same clusters | they stay with the file whose size they fit; the other one ends in front of them. If both fit, the second one gets a copy |
//! | an entry for a file that leads to a folder which says that it is in this one, or an entry for a folder that leads to what is a file by its size | it becomes one of the other kind |
//! | an entry for a folder that leads to no folder | it gets an empty folder; what it led to are lost clusters |
//! | a folder without its first two entries, or with wrong ones | they are written again |
//! | zeros in a folder in front of entries that lead to something nobody else has | they are skipped, and those entries count again |
//! | anything else behind the end of a folder | it is cleared: this system does not read it, and others do |
//! | an entry that cannot be one, a long name without its short one | it is removed |
//! | a name that cannot be one, or that is there twice | the file gets another name |
//! | a folder that no entry leads to | `/Recovered/folder-0001`, with everything that is in it |
//! | other clusters that are in use and belong to nothing | `/Recovered/part-0001.bin`, a file for each chain |
//! | the number of free clusters, a FAT that is not like the other | written anew by the check that ends the repair |
//!
//! Where a volume has two FATs that differ, both are tried. The one is taken by which more
//! still belongs to something, and with which less is cut off or lost if both have the same.
//!
//! # A power cut in the middle
//!
//! Nothing is written before everything is decided, the disk has read all that it needs,
//! and it is known that there is room. Then the boot sector says that a repair is under
//! way ([`Fat32::is_in_repair`]), and:
//!
//! 1. Clusters that are lost become chains of their own. Nothing leads to them yet.
//! 2. The folder `/Recovered` is written, with all of them and with the report of what is
//!    going to be done, into clusters that were free, and the folders that were lost say
//!    that they are in it. One entry in the root folder makes it a part of the volume, all
//!    at once.
//! 3. Folders and files are put in order one by one, by the same rules as before
//!    ([`survey`](super::survey)): now nothing can be lost any more.
//! 4. [`Fat32::check`] has to find nothing wrong. Only then the marks go.
//!
//! Whenever the power goes, the next repair begins with step 1 and comes to the same.
//! Free clusters that a repair has taken have a mark of their own in the FAT until
//! something leads to them, so what was not finished is not taken for something that was
//! lost.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::ControlFlow;

use super::check::{CheckReport, NOT_FINISHED, TABLES_DISAGREE};
use super::dir::{self, SLOT_SIZE};
use super::survey::{ITSELF, MOST_NAMED, RECOVERED, Spot, Spots, Survey, Ways};
use super::table::{ClusterSet, Link};
use super::{Directory, Fat32, name};
use crate::block::{BlockDevice, SECTOR_SIZE};
use crate::duff::Paths;
use crate::memory::{self, copy, push, zeros};
use crate::progress::Progress;
use crate::{FileSystem, FsError, path};

/// The report in it.
const REPORT_NAME: &str = "report.txt";
/// So many lost chains get a file of their own. What is left then goes into as few
/// files as possible, one chain behind the other.
const MOST_PIECES: usize = 9_000;
/// Their names have a number of four digits: with one more they would not fit into the two
/// slots that each thing in the folder gets.
const MOST_NUMBERED: usize = 9_999;
/// Things in one folder. It has room for one more pair of slots.
const MOST_RECOVERED: usize = dir::MAX_SLOTS / 2 - 2;
/// What is kept of each of them while the folder is made: its name, its entry in the folder,
/// and what that is made of.
const MOST_RECOVERED_BYTES: usize = 256;
/// The report without the paths in it.
const MOST_REPORT_BYTES: usize = 8 * 1024;
/// Slots that the entry for the folder takes in the root folder: two, and as many again
/// that stay free because both have to be in one sector.
const SLOTS_IN_ROOT: usize = 4;
/// What is lost, in chains. A volume with more is not one to repair without asking
/// somebody.
const MOST_CHAINS: usize = 262_144;
/// Why nothing can be changed on a volume with damage that nobody has repaired.
const NEEDS_A_CHECK: &str = "the volume needs a check";
/// Beginnings of lost chains that are looked up in the FAT at once.
const BEGINNINGS_AT_ONCE: usize = 1024;

/// What a repair has done, or would do.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Repair {
    /// How many files and folders there are in the end, without the root folder.
    pub files: u32,
    pub folders: u32,
    /// The first thing that was wrong. `None` if the volume is in order, but for what
    /// any power cut may leave.
    pub damage: Option<&'static str>,
    /// An earlier repair was begun and not finished. What that one has found is not named
    /// here, but in the report it has left, if it came so far.
    pub was_cut_off: bool,
    /// Files that have lost their end, or everything that was in them.
    pub shortened: Paths,
    /// Folders that something is missing from.
    pub lost: Paths,
    /// Files that had the same clusters as another one and have a copy of them now: one
    /// of the two has something in it that does not belong there.
    pub copied: Paths,
    /// What has no place of its own any more, where it is now.
    pub recovered: Paths,
    /// What has another name now, by that name.
    pub renamed: Paths,
    /// The folder with what was recovered and the report. `None` if there is nothing to
    /// report, or no room for it.
    pub folder: Option<String>,
}

/// Makes the text of the report that is left on a volume ([`report_text`](super::report_text)).
pub type WriteReport<'a> = &'a dyn Fn(&Repair) -> String;

/// What a lost folder is called.
pub(super) fn stray_name(index: usize) -> String {
    format!("folder-{:04}", index + 1)
}

fn piece_name(index: usize) -> String {
    format!("part-{:04}.bin", index + 1)
}

/// Lost clusters that become a file.
struct Piece {
    first: u32,
    last: u32,
    clusters: u32,
}

/// What is in use and belongs to nothing.
#[derive(Default)]
struct Lost {
    pieces: Vec<Piece>,
    /// Clusters that a chain has to end with.
    ends: Vec<u32>,
    /// Chains that go on with another one: the last cluster and the first of that.
    joints: Vec<(u32, u32)>,
    /// First clusters of what an earlier repair had taken and not used.
    drafts: Vec<u32>,
}

/// Everything that is decided before the first write.
struct Plan {
    survey: Survey,
    lost: Lost,
    may_copy: bool,
    /// The FAT it was made with, if it is not the first.
    table: Option<u32>,
    /// Free clusters that are not needed.
    spare: u64,
    /// Whether there is a place in the root folder for one more, which only has the
    /// report.
    can_report: bool,
}

/// What somebody finds who goes through a volume.
enum Found {
    Sound(CheckReport),
    /// Something is damaged, and with another FAT nothing is. What there is with that one.
    InOneTable(&'static str, CheckReport),
    Damaged(&'static str),
}

impl<D: BlockDevice> Fat32<D> {
    /// Whether a repair of the volume was begun and not finished. What that one has
    /// found is in the report it has left, if it came so far.
    pub fn is_in_repair(&self) -> bool {
        self.in_repair
    }

    /// For somebody who does not repair the damage that a check has found. Until it is
    /// repaired nothing can be changed on the volume: every change could make it worse, for
    /// two files may think that the same place is theirs. With the mark whoever opens it
    /// next looks as well.
    pub fn leave_damaged(&mut self) {
        self.trusted = false;
        self.read_only = None;
        // A disk that does not take the mark changes nothing about the news.
        let _ = self.mark_dirty();
        self.read_only = Some(NEEDS_A_CHECK);
    }

    /// Looks whether something is wrong with the volume, and what [`Self::repair`] would
    /// do about it. Nothing is written. `say` is told how far it is, in thousandths.
    pub fn look(&mut self, say: &mut dyn FnMut(u32)) -> Result<Repair, FsError> {
        let before = self.geometry.active_fat;
        let result = self.look_through(say);
        self.read_table(before);
        say(1000);
        result
    }

    /// What is wrong with the volume, if anything is, for somebody who only wants to know that.
    /// Nothing is written. Other than [`Self::look`] this answers as well if a repair is not
    /// possible, because there is no room for it on the volume or too much is damaged.
    pub fn find_damage(&mut self) -> Result<Option<&'static str>, FsError> {
        let before = self.geometry.active_fat;
        let found = self.go_through();
        self.read_table(before);
        match found {
            Ok(Found::Sound(_)) => Ok(None),
            Ok(Found::InOneTable(damage, _) | Found::Damaged(damage)) | Err(FsError::Corrupt(damage)) => Ok(Some(damage)),
            Err(error) => Err(error),
        }
    }

    fn look_through(&mut self, say: &mut dyn FnMut(u32)) -> Result<Repair, FsError> {
        let damage = match self.go_through()? {
            Found::Sound(report) => return Ok(Repair::of_a_sound_volume(&report)),
            // The check takes the other one, and nothing is lost.
            Found::InOneTable(damage, report) => {
                return Ok(Repair { damage: Some(damage), ..Repair::of_a_sound_volume(&report) });
            }
            Found::Damaged(damage) => damage,
        };
        say(300);
        let mut plan = self.plan()?;
        say(900);
        self.describe(&mut plan, damage)
    }

    /// Goes through the folders and the FATs. Another FAT may be the one that is read afterwards.
    fn go_through(&mut self) -> Result<Found, FsError> {
        self.fat.flush(&mut self.device)?;
        let mut walk = self.walk(&mut Progress::new(&mut |_| {}))?;
        let before = self.geometry.active_fat;
        match walk.wants().map(|entries| self.find_other_table(entries)) {
            Some(Ok(other)) if !self.in_repair => {
                return Ok(Found::InOneTable(walk.report.damage.unwrap_or(TABLES_DISAGREE), other.report));
            }
            Some(Ok(_)) => self.read_table(before),
            Some(Err(entries)) => walk.judge(entries),
            None => {}
        }
        Ok(match walk.report.damage.or(self.in_repair.then_some(NOT_FINISHED)) {
            Some(damage) => Found::Damaged(damage),
            None => Found::Sound(walk.report),
        })
    }

    /// Puts a volume in order in which [`Self::check`] has found `damage`, as far as that
    /// can be done. `write_report` makes the text of the report that is left on the volume.
    /// `say` is told how far it is, in thousandths.
    ///
    /// After an error nothing can be changed on the volume any more, but for the mark that it
    /// needs a check. The error says why nothing was repaired: the disk could not read
    /// something, there is no room for what has to be made anew, or not enough memory, or
    /// too much is damaged. Only if the disk stops taking writes in the middle is a part of
    /// it done; then the volume says that a repair is under way.
    pub fn repair(
        &mut self,
        damage: &'static str,
        write_report: WriteReport<'_>,
        say: &mut dyn FnMut(u32),
    ) -> Result<Repair, FsError> {
        self.damaged = None;
        self.read_only = None;
        let result = self.put_in_order(damage, write_report, say);
        self.fat.forget_ahead();
        if result.is_err() {
            self.read_only = Some(NEEDS_A_CHECK);
            self.has_seen_damage = true;
        }
        result
    }

    fn put_in_order(
        &mut self,
        damage: &'static str,
        write_report: WriteReport<'_>,
        say: &mut dyn FnMut(u32),
    ) -> Result<Repair, FsError> {
        let before = self.geometry.active_fat;
        let mut plan = self.plan()?;
        let is_nothing = plan.survey.damage.is_none() && plan.lost.pieces.is_empty() && plan.table == before;
        if is_nothing && !self.in_repair {
            // What the check has found is nothing that is put right here.
            return Err(FsError::Corrupt(damage));
        }
        let mut repair = self.describe(&mut plan, damage)?;
        // What else is needed for the folder with what was lost. Later it would be too late
        // to leave the volume as it is.
        let lost = plan.survey.strays.len() + plan.lost.pieces.len();
        memory::check_room(lost * MOST_RECOVERED_BYTES + 4 * repair.path_bytes() + MOST_REPORT_BYTES)?;
        say(500);

        // From here on the volume is written to.
        self.in_repair = true;
        self.lost_fat |= self.geometry.active_fat != plan.table;
        self.read_table(plan.table);
        self.write_state()?;
        self.device.flush()?;
        let may_copy = plan.may_copy;
        let recovered_at = self.recover(plan, &mut repair, write_report)?;
        say(600);
        self.put_in_place(may_copy, recovered_at)?;
        self.settle_step()?;
        say(900);

        let report = self.check_after_repair(true, &mut |_| {})?;
        if let Some(damage) = report.damage {
            return Err(FsError::Corrupt(damage));
        }
        (repair.files, repair.folders) = (report.files, report.folders);
        self.settle()?;
        say(1000);
        Ok(repair)
    }

    // --- What there is to do --------------------------------------------------

    /// Decides what is to be done, with the FAT that leads to more. The FAT that is read
    /// afterwards is the one of the plan.
    fn plan(&mut self) -> Result<Plan, FsError> {
        let active = self.geometry.active_fat;
        let mut best = self.plan_with_table(active);
        let others = if active.is_none() { 1..self.geometry.fat_count } else { 0..0 };
        for table in others {
            let is_good = best.as_ref().is_ok_and(|best| best.survey.harm() == 0);
            if is_good || matches!(best, Err(FsError::Disk(_))) || !self.fat.differs(&mut self.device, table)? {
                continue;
            }
            let plan = self.plan_with_table(Some(table));
            self.read_table(active);
            best = match (best, plan) {
                (_, Err(error @ FsError::Disk(_))) => return Err(error),
                (Ok(best), Ok(plan)) if best.survey.is_as_good_as(&plan.survey) => Ok(best),
                (_, Ok(plan)) => Ok(plan),
                // That something else is wrong with another one says nothing.
                (best, Err(_)) => best,
            };
        }
        let best = best?;
        self.read_table(best.table);
        Ok(best)
    }

    fn plan_with_table(&mut self, table: Option<u32>) -> Result<Plan, FsError> {
        self.read_table(table);
        for may_copy in [true, false] {
            let mut survey = self.survey(may_copy)?;
            let lost = self.lost_chains(&mut survey)?;
            let count = survey.strays.len() + lost.pieces.len();
            if count > MOST_RECOVERED || lost.pieces.len() > MOST_NUMBERED {
                return Err(FsError::Corrupt("too much of it is damaged"));
            }
            let mut free = 0;
            self.fat.scan(&mut self.device, 2, |cluster, link| {
                free += u64::from(link == Link::Free && !survey.led_to.contains(cluster));
                ControlFlow::Continue(())
            })?;
            if count > 0 {
                survey.needs += self.clusters_of(folder_bytes(count));
                *survey.wanted.entry(self.geometry.root_cluster).or_default() += SLOTS_IN_ROOT;
            }
            for (folder, slots) in survey.wanted.clone() {
                survey.needs += self.clusters_for_slots(&survey, folder, slots)?.ok_or(FsError::NoSpace)?;
            }
            let Some(spare) = free.checked_sub(survey.needs) else {
                continue;
            };
            let root = self.geometry.root_cluster;
            let slots = survey.wanted.get(&root).copied().unwrap_or(0) + SLOTS_IN_ROOT;
            let can_report = self.clusters_for_slots(&survey, root, slots)?.is_some();
            return Ok(Plan { survey, lost, may_copy, table, spare, can_report });
        }
        Err(FsError::NoSpace)
    }

    /// How many clusters a folder needs for so many new slots. All that is entered into it
    /// finds place one behind the other there, or behind what the folder has now. `None`
    /// if a folder cannot be as large as that.
    fn clusters_for_slots(&mut self, survey: &Survey, folder: u32, slots: usize) -> Result<Option<u64>, FsError> {
        let directory = self.view(survey, folder)?;
        if directory.find_free_run(slots, 2).is_some() {
            return Ok(Some(0));
        }
        let more = self.clusters_of(slots * SLOT_SIZE);
        let bytes = directory.raw.len() as u64 + more * self.geometry.cluster_bytes() as u64;
        Ok((bytes <= (dir::MAX_SLOTS * SLOT_SIZE) as u64).then_some(more))
    }

    fn clusters_of(&self, bytes: usize) -> u64 {
        bytes.div_ceil(self.geometry.cluster_bytes()) as u64
    }

    /// Finds everything that is in use and that the survey has given to nothing.
    fn lost_chains(&mut self, survey: &mut Survey) -> Result<Lost, FsError> {
        let mut lost = Lost::default();
        let mut follows = ClusterSet::new(self.geometry.cluster_limit())?;
        self.fat.scan(&mut self.device, 2, |cluster, link| {
            if let Link::Next(next) = link
                && !survey.owned.contains(cluster)
            {
                follows.insert(next);
            }
            ControlFlow::Continue(())
        })?;
        // What is left after those with a beginning goes round in circles.
        for has_beginning in [true, false] {
            let mut from = 2;
            while from < self.geometry.cluster_limit() {
                let mut beginnings = Vec::with_capacity(BEGINNINGS_AT_ONCE);
                let mut end = self.geometry.cluster_limit();
                self.fat.scan(&mut self.device, from, |cluster, link| {
                    if link.is_in_use() && !survey.owned.contains(cluster) && !(has_beginning && follows.contains(cluster)) {
                        beginnings.push(cluster);
                    }
                    if beginnings.len() < BEGINNINGS_AT_ONCE {
                        return ControlFlow::Continue(());
                    }
                    end = cluster + 1;
                    ControlFlow::Break(())
                })?;
                for first in beginnings {
                    if !survey.owned.contains(first) {
                        self.take_lost_chain(&mut survey.owned, first, &mut lost)?;
                    }
                }
                from = end;
            }
        }
        Ok(lost)
    }

    /// Follows a lost chain as far as nothing else has its clusters, and makes a file
    /// of it, or more than one if it is longer than a file can be.
    fn take_lost_chain(&mut self, owned: &mut ClusterSet, first: u32, lost: &mut Lost) -> Result<(), FsError> {
        let most = u32::MAX / self.geometry.cluster_bytes() as u32;
        let mut piece = Piece { first, last: first, clusters: 0 };
        loop {
            owned.insert(piece.last);
            piece.clusters += 1;
            let link = self.fat.follow(&mut self.device, piece.last)?;
            let goes_on = match link {
                Link::Next(next) if !owned.contains(next) => {
                    self.fat.follow(&mut self.device, next)?.is_in_use().then_some(next)
                }
                _ => None,
            };
            if let Some(next) = goes_on
                && piece.clusters < most
            {
                piece.last = next;
                continue;
            }
            if link == Link::End && self.fat.is_draft(&mut self.device, piece.last)? {
                push(&mut lost.drafts, first)?;
                return Ok(());
            }
            if link != Link::End {
                push(&mut lost.ends, piece.last)?;
            }
            let is_one_more = lost.pieces.len() < MOST_PIECES;
            match lost.pieces.last_mut() {
                Some(rest) if !is_one_more && piece.clusters <= most - rest.clusters => {
                    push(&mut lost.joints, (rest.last, piece.first))?;
                    (rest.last, rest.clusters) = (piece.last, rest.clusters + piece.clusters);
                }
                _ => push(&mut lost.pieces, piece)?,
            }
            if lost.ends.len() + lost.joints.len() + lost.drafts.len() > MOST_CHAINS {
                return Err(FsError::Corrupt("too much of it is damaged"));
            }
            let Some(next) = goes_on else {
                return Ok(());
            };
            piece = Piece { first: next, last: next, clusters: 0 };
        }
    }

    /// Says what a plan does to what, by the paths as they are afterwards.
    fn describe(&mut self, plan: &mut Plan, damage: &'static str) -> Result<Repair, FsError> {
        let survey = &mut plan.survey;
        let root = self.view(survey, self.geometry.root_cluster)?;
        let is_taken = |name: &str| root.find(name).is_some() || survey.new_in_root.contains(&name::folded(name));
        survey.recovered = name::with_number(path::RECOVERED, is_taken).ok_or(FsError::NoSpace)?;
        let survey = &plan.survey;
        let folder = path::join(path::ROOT, &survey.recovered);

        let strays = (0..survey.strays.len()).map(stray_name);
        let mut recovered = Paths::default();
        for name in strays.chain((0..plan.lost.pieces.len()).map(piece_name)) {
            recovered.push(Some(path::join(&folder, &name)));
        }
        let mut ways = Ways::default();
        let mut renamed = Paths::default();
        for &spot in survey.renamed.keys().take(MOST_NAMED) {
            renamed.push(self.path_of(survey, &mut ways, spot)?);
        }
        renamed.count = survey.renamed.len() as u32;
        Ok(Repair {
            files: survey.files + plan.lost.pieces.len() as u32,
            folders: survey.folder_count + u32::from(recovered.count > 0),
            damage: Some(damage),
            was_cut_off: self.in_repair,
            shortened: self.paths_of(survey, &mut ways, &survey.shortened)?,
            lost: self.paths_of(survey, &mut ways, &survey.lost)?,
            copied: self.paths_of(survey, &mut ways, &survey.copied)?,
            folder: (recovered.count > 0).then_some(folder),
            recovered,
            renamed,
        })
    }

    fn paths_of(&mut self, survey: &Survey, ways: &mut Ways, spots: &Spots) -> Result<Paths, FsError> {
        let mut paths = Paths::default();
        for &spot in &spots.first {
            paths.push(match spot {
                Spot { folder, slot: ITSELF } => self.path_in(survey, ways, folder, None)?,
                spot => self.path_of(survey, ways, spot)?,
            });
        }
        paths.count = spots.count;
        Ok(paths)
    }

    // --- What was lost ----------------------------------------------------------

    /// Gives everything that is lost a place in a new folder, with the report. Returns the
    /// first cluster of that, or [`RECOVERED`] if there is nothing to go into it.
    fn recover(
        &mut self,
        plan: Plan,
        repair: &mut Repair,
        write_report: WriteReport<'_>,
    ) -> Result<u32, FsError> {
        let Plan { mut survey, lost, spare, can_report, .. } = plan;
        for first in lost.drafts {
            self.free_chain(first)?;
        }
        for last in lost.ends {
            self.fat.mark_end(&mut self.device, last)?;
        }
        for (last, next) in lost.joints {
            self.fat.link(&mut self.device, last, next)?;
        }
        self.settle_step()?;

        // The report says where it is itself, and is left out if there is no room.
        let count = repair.recovered.count as usize;
        let folder = repair.folder.replace(path::join(path::ROOT, &survey.recovered));
        let report = write_report(repair);
        let mut room = self.clusters_of(report.len());
        if count == 0 {
            room += self.clusters_of(folder_bytes(0)) + self.clusters_of(SLOTS_IN_ROOT * SLOT_SIZE);
        }
        let has_room = room <= spare && (count > 0 || can_report);
        let has_room = has_room && !report.is_empty() && repair.has_changed_something();
        if !has_room {
            repair.folder = folder;
            if count == 0 {
                return Ok(RECOVERED);
            }
        }

        let now = (self.clock)();
        let first = self.take_free(&mut survey)?;
        let mut slots = zeros(folder_bytes(count))?;
        dir::set_links(&mut slots, first, 0, now);
        let mut ends = Vec::new();
        let mut entries = Vec::new();
        if has_room {
            let begins = self.take_free(&mut survey)?;
            ends.push(self.write_draft(&mut survey, begins, report.as_bytes())?);
            entries.push((String::from(REPORT_NAME), dir::ATTR_ARCHIVE, begins, report.len() as u32));
        }
        let strays = survey.strays.iter().enumerate();
        entries.extend(strays.map(|(index, &first)| (stray_name(index), dir::ATTR_DIRECTORY, first, 0)));
        entries.extend(lost.pieces.iter().enumerate().map(|(index, piece)| {
            let size = piece.clusters * self.geometry.cluster_bytes() as u32;
            (piece_name(index), dir::ATTR_ARCHIVE, piece.first, size)
        }));
        let mut short_names = BTreeSet::new();
        for (index, (name, attributes, first, size)) in entries.iter().enumerate() {
            // Two slots each, behind the two of the folder. What is one of them only
            // leaves the other one deleted.
            let short = name::as_short_name(name).map(|(short, flags)| (short, flags, false));
            let (short, flags, is_long) = match short {
                Some(short) => short,
                None => {
                    let short = name::generate_short_name(name, |short| short_names.contains(short));
                    (short.ok_or(FsError::NoSpace)?, 0, true)
                }
            };
            short_names.insert(short);
            let pair = &mut slots[(2 + 2 * index) * SLOT_SIZE..][..2 * SLOT_SIZE];
            pair[0] = dir::SLOT_DELETED;
            for (slot, place) in dir::encode(name, &short, flags, is_long, *attributes, *first, *size, now)
                .iter()
                .rev()
                .zip(pair.rchunks_mut(SLOT_SIZE))
            {
                place.copy_from_slice(slot);
            }
        }
        slots.truncate((2 + 2 * entries.len()) * SLOT_SIZE);
        ends.push(self.write_draft(&mut survey, first, &slots)?);
        for &stray in &survey.strays {
            // Whatever happens from here on, it says where it is.
            let mut sector = [0; SECTOR_SIZE];
            self.read_bytes(self.geometry.cluster_offset(stray), &mut sector)?;
            if let (Some(_), Some(_)) = dir::links(&sector) {
                dir::set_links(&mut sector, stray, first, now);
                self.write_bytes(self.geometry.cluster_offset(stray), &sector)?;
            }
        }
        self.settle_step()?;
        self.enter_recovered(&mut survey, first)?;
        self.settle_step()?;
        for last in ends {
            self.fat.mark_end(&mut self.device, last)?;
        }
        Ok(first)
    }

    /// Writes something into free clusters, the first of which has been taken. Nothing
    /// leads there yet. Returns the last of them.
    fn write_draft(&mut self, survey: &mut Survey, first: u32, contents: &[u8]) -> Result<u32, FsError> {
        let cluster_bytes = self.geometry.cluster_bytes();
        let mut buffer = zeros(cluster_bytes)?;
        let mut clusters = vec![first];
        while clusters.len() < contents.len().div_ceil(cluster_bytes) {
            push(&mut clusters, self.take_free(survey)?)?;
        }
        for (part, &cluster) in contents.chunks(cluster_bytes).zip(&clusters) {
            buffer.fill(0);
            buffer[..part.len()].copy_from_slice(part);
            self.write_bytes(self.geometry.cluster_offset(cluster), &buffer)?;
        }
        self.settle_step()?;
        for pair in clusters.windows(2) {
            self.fat.link(&mut self.device, pair[0], pair[1])?;
        }
        Ok(clusters.last().copied().unwrap_or(first))
    }

    /// Makes the root folder lead to the new one, all at once: the last write that it takes
    /// is one of one sector.
    fn enter_recovered(&mut self, survey: &mut Survey, first: u32) -> Result<(), FsError> {
        let mut root = self.view(survey, self.geometry.root_cluster)?;
        // What is left behind the end of the folder leads to nothing that is lost. It goes
        // first: with the new entry the end moves.
        let before = copy(&root.raw)?;
        root.clear_behind();
        self.store_changes(&root, &before)?;
        self.settle_step()?;
        let taken: BTreeSet<[u8; 11]> = root.entries.iter().map(|entry| entry.short_name).collect();
        let is_taken = |short: &[u8; 11]| taken.contains(short);
        let short = name::generate_short_name(&survey.recovered, is_taken).ok_or(FsError::NoSpace)?;
        let now = (self.clock)();
        let slots = dir::encode(&survey.recovered, &short, 0, true, dir::ATTR_DIRECTORY, first, 0, now);
        let place = loop {
            match root.find_free_run_in_a_sector(slots.len()) {
                Some(place) => break place,
                None => self.grow_folder(survey, &mut root)?,
            }
        };
        let gap = root.end_slot..place;
        self.put_slots(&mut root, &slots, place)?;
        if !gap.is_empty() {
            // There was no room for all of it up to the end of a sector. The folder ends
            // where that begins, until this says that something follows.
            self.settle_step()?;
            for slot in gap.clone() {
                root.raw[slot * SLOT_SIZE] = dir::SLOT_DELETED;
            }
            self.store_dir(&root, gap)?;
        }
        Ok(())
    }
}

/// How many bytes the folder with so many things in it and a report has.
fn folder_bytes(count: usize) -> usize {
    (2 + 2 * (count + 1)) * SLOT_SIZE
}

impl Directory {
    /// Finds free slots that are in one sector: they are written all at once, or not at
    /// all.
    fn find_free_run_in_a_sector(&self, count: usize) -> Option<usize> {
        let in_a_sector = SECTOR_SIZE / SLOT_SIZE;
        (0..self.slot_count()).find(|&first| {
            first % in_a_sector + count <= in_a_sector && (first..first + count).all(|slot| self.slot_is_free(slot))
        })
    }
}

impl Repair {
    fn of_a_sound_volume(report: &CheckReport) -> Self {
        Self { files: report.files, folders: report.folders, ..Self::default() }
    }

    /// Whether something is not as it was. A folder may only have got back what it says
    /// of itself.
    fn has_changed_something(&self) -> bool {
        self.all_paths().iter().any(|paths| paths.count > 0)
    }

    /// How long all paths in the report are together.
    fn path_bytes(&self) -> usize {
        self.all_paths().iter().flat_map(|paths| &paths.first).map(String::len).sum()
    }

    fn all_paths(&self) -> [&Paths; 5] {
        [&self.shortened, &self.lost, &self.copied, &self.recovered, &self.renamed]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_recovered_has_a_name_that_fits() {
        let names = [stray_name(0), stray_name(MOST_RECOVERED - 1), piece_name(0), piece_name(MOST_NUMBERED - 1)];
        assert_eq!(names, ["folder-0001", "folder-32766", "part-0001.bin", "part-9999.bin"]);
        assert!(names.iter().all(|name| dir::slots_for(name) == 2 && name::validate(name).is_ok()));
        assert!(name::as_short_name(REPORT_NAME).is_some());
    }
}
