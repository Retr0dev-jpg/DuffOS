//! Checking a volume, and repairing it.
//!
//! **The nodes are believed.** A node has its name, its folder and the places
//! of its contents, and a sum over all of that. Folders and the two maps say
//! nothing that the nodes do not say as well, so they are made to agree with
//! them, however they look. What a node says is only changed where it cannot be
//! so:
//!
//! | Found | Done |
//! |---|---|
//! | a node whose sum is wrong | it is lost, with its name and its contents; that there was something is known from the map or from its folder |
//! | a node that says it is free, but its folder and the map know of it | the same: the disk has lost a write |
//! | a list of extents that is damaged, or leads out of the data | the file ends in front of the damage |
//! | a block that belongs to two | it goes to the one that has more to say for it ([`Duff::divide`]), the other file ends in front of it |
//! | a folder that is gone, with things in it | it is made again under its old number, as `/Recovered/folder 17`, and has everything that was in it |
//! | folders in a circle, something in a file, or in the attic without the attic knowing of it | it is moved to `/Recovered` |
//! | two things with one name, a name that cannot be | one of them gets another name |
//!
//! **Nothing is written before everything is decided.** A check goes through
//! all that a repair does and drops the blocks it would write. A repair does the
//! same first. So an error of the disk, or a volume without room for what has to
//! be made again, ends it while the volume is as it was. A disk that cannot read
//! something needs a copy of what it has, and not one write.
//!
//! **What is written goes through the journal.** If the log has room for all of
//! it, and it has room for a good deal, the repair is one change, which happens
//! or does not. Otherwise it is several, and the header of the journal says that
//! a repair is under way. After any of them the rest of the repair is what a
//! repair of such a volume would do: nothing is decided differently because a
//! part of it is done already. So a power cut only means that it begins again.
//! The order of the changes sees to that ([`Duff::mend`]).

mod mend;
mod survey;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use super::layout::{ATTIC, BLOCK_BYTES, Block, FIRST_FREE_NODE, ROOT, SUPERBLOCK, Superblock, empty_block};
use super::store::{Memory, REQUEST_BYTES};
use super::{Duff, journal};
use crate::FsError;
use crate::block::BlockDevice;
use crate::memory;
use crate::path::{self, SEPARATOR};
use survey::Survey;

/// How many paths of one kind a report has.
const MOST_PATHS: usize = 100;
/// A path in a report is cut off at its beginning when it has more bytes.
const MOST_PATH_BYTES: usize = 1024;

/// What a check has found, and what a repair has made of it or would make.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DuffReport {
    /// How many files and folders there are in the end, without the root folder.
    pub files: u32,
    pub folders: u32,
    /// The first thing that is wrong. `None` if the volume is in order.
    pub damage: Option<&'static str>,
    /// Files that have lost their end, or everything that was in them.
    pub shortened: Paths,
    /// What is gone, with its name. The paths are those of the folders it was
    /// in, where that is known.
    pub lost: Paths,
    /// What is in `/Recovered` because its own folder is gone. The names of
    /// folders that were made again are gone as well.
    pub recovered: Paths,
    /// What has another name in the folder it was in.
    pub renamed: Paths,
}

/// Where something was found that somebody should know of.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Paths {
    /// The first hundred of them.
    pub first: Vec<String>,
    /// How many there are, with those that have no path.
    pub count: u32,
}

impl Paths {
    fn push(&mut self, path: Option<String>) {
        self.count += 1;
        self.first.extend(path.filter(|_| self.first.len() < MOST_PATHS));
    }
}

/// Says how far it is.
struct Progress<'a> {
    say: &'a mut dyn FnMut(u32),
    /// What was said last.
    said: u32,
    /// What the part that is under way begins and ends with.
    from: u32,
    to: u32,
}

impl Progress<'_> {
    /// Another part begins, which ends at `to` per mille of the whole.
    fn part(&mut self, to: u32) {
        (self.from, self.to) = (self.said, to);
    }

    fn at(&mut self, done: u32, of: u32) {
        let now = self.from + ((self.to - self.from) as u64 * done as u64 / of.max(1) as u64) as u32;
        if now > self.said {
            self.said = now;
            (self.say)(now);
        }
    }

    fn end(&mut self) {
        self.to = 1000;
        self.at(1, 1);
    }
}

impl<D: BlockDevice> Duff<D> {
    /// Looks whether everything on the volume is in order, and with `repair`
    /// puts it in order. `say` is told how far it is, in thousandths.
    ///
    /// Without `repair` nothing is written, but the volume says from then on
    /// that it is damaged if it is, as after any other damage that is come
    /// across. With it the volume can be changed again afterwards. What could
    /// not be saved is in the report.
    ///
    /// An error means that nothing was repaired: the disk could not read
    /// something, there is no room for what has to be made again, or no memory for
    /// finding out what that is. Only if the disk stops taking writes in the middle
    /// is a part of it done, or if somebody else takes the memory that was there
    /// before the first of them. The volume says so then, and the next repair does the
    /// rest.
    pub fn check(&mut self, repair: bool, say: &mut dyn FnMut(u32)) -> Result<DuffReport, FsError> {
        let result = self.do_check(repair, say);
        if result == Err(FsError::NoMemory) {
            // It reads all of the volume, and what is kept of that is no use without it. What
            // is not at home yet stays, for a check writes nothing.
            self.last_file = None;
            self.store.make_room(0);
        }
        result
    }

    fn do_check(&mut self, repair: bool, say: &mut dyn FnMut(u32)) -> Result<DuffReport, FsError> {
        if let Some(refusal @ FsError::Unsupported(_)) = self.read_only.filter(|_| repair) {
            return Err(refusal);
        }
        let was_frozen = self.frozen;
        let mut known = match self.read_only.filter(|_| was_frozen) {
            // The journal is read once more, and what could never be read of it
            // is given up.
            Some(_) if repair => self.read_journal_again()?,
            Some(FsError::Corrupt(what)) => Some(what),
            _ => None,
        };
        self.compare_superblocks()?;
        if self.superblock_waits.is_some() {
            known.get_or_insert("superblock");
        }

        let mut progress = Progress { say, said: 0, from: 0, to: 0 };
        let end = if repair { 800 } else { 1000 };
        let all = known.is_some() || self.needs_check();
        // If something is wrong all of it is gone through once more, and that is
        // what takes long.
        let first = if all { end } else { end / 2 };
        let mut survey = self.examine(all, known, first, &mut progress)?;
        if survey.damage.is_some() && !all {
            survey = self.examine(true, known, end, &mut progress)?;
        }
        let report = self.report(&survey)?;
        if !repair {
            if let Some(what) = report.damage.filter(|_| !self.frozen) {
                self.read_only.get_or_insert(FsError::Corrupt(what));
                self.journal.mark_damaged();
            }
            progress.end();
            return Ok(report);
        }
        if survey.has_no_room {
            return Err(FsError::NoSpace);
        }

        if report.damage.is_some() || was_frozen {
            // As much as the longest record takes, and a request beside it.
            memory::check_room(survey.most_images * (BLOCK_BYTES + size_of::<(u32, Box<Block>)>()) + REQUEST_BYTES)?;
            // From here on the volume is written to, by nobody else.
            self.read_only = Some(FsError::Corrupt("the volume needs a check"));
            self.frozen = false;
            self.last_file = None;
            self.journal.mark_damaged();
            // What the journal has goes to its place.
            self.empty_log()?;
            if was_frozen {
                self.heal_log()?;
            }
            self.restore_superblock()?;
            survey.give_back();
            progress.part(1000);
            self.mend(&mut survey, true, &mut progress)?;
        }
        self.end_repair()?;
        progress.end();
        Ok(report)
    }

    /// Finds out whether one of the two superblocks has to be written anew. One
    /// of them has been damaged since the volume was mounted, or the disk could
    /// not read the copy then: that does not keep anybody from using the volume.
    fn compare_superblocks(&mut self) -> Result<(), FsError> {
        let last = self.store.layout.blocks - 1;
        let mut read = |number: u32| -> Result<Option<Box<Block>>, FsError> {
            let mut block = empty_block()?;
            self.store.read_blocks(number, &mut block[..])?;
            let is_right = Superblock::parse(&block, number, self.store.layout.blocks as u64).is_ok();
            Ok(is_right.then_some(block))
        };
        let (first, copy) = (read(SUPERBLOCK)?, read(last)?);
        // Apart from the sums they are the same, also where nothing is said yet.
        let (number, mut block) = match (first, copy) {
            (None, None) => return Err(FsError::Corrupt("superblock")),
            (Some(first), Some(copy)) if first[4..] == copy[4..] => {
                self.superblock_waits = None;
                return Ok(());
            }
            (Some(first), _) => (last, first),
            (None, Some(copy)) => (SUPERBLOCK, copy),
        };
        self.store.id.seal(number, &mut block[..]);
        self.superblock_waits = Some((number, block));
        Ok(())
    }

    /// Reads the journal once more: the disk may be able to by now. Returns why it
    /// is not certain what is in it, if that is so.
    ///
    /// Nothing has been written since the volume was mounted, so what was found
    /// then is right as far as it goes. A disk that gets worse may not get as far
    /// once more. Then the volume stays as it is in memory.
    fn read_journal_again(&mut self) -> Result<Option<&'static str>, FsError> {
        let before = self.store.exchange(Memory::default());
        let opened = match journal::open(&mut self.store) {
            Ok(opened) if opened.journal.reach() >= self.journal.reach() => opened,
            result => {
                self.store.exchange(before);
                return result.map(|_| Some("a part of the journal cannot be read"));
            }
        };
        self.last_file = None;
        (self.journal, self.replayed) = (opened.journal, opened.replayed);
        Ok(match opened.unsure {
            Some(FsError::Corrupt(what)) => Some(what),
            _ => None,
        })
    }

    /// Everything is in order: the volume says so and can be changed again.
    fn end_repair(&mut self) -> Result<(), FsError> {
        // Without the memory for this nobody may change anything: a place would be given
        // out that is not free.
        self.count_free()?;
        let before = (self.journal.flags, self.journal.last_check);
        (self.journal.flags, self.journal.last_check) = (0, self.now());
        if let Err(error) = self.empty_log() {
            (self.journal.flags, self.journal.last_check) = before;
            return Err(error);
        }
        self.read_only = None;
        self.last_file = None;
        self.attic_waits = true;
        self.finish_removal();
        Ok(())
    }

    /// Finds out what is on the volume and what would have to be done with it.
    /// With `all` every node is looked at. Otherwise those are left out that lie
    /// among others of which the map says that none is in use: as long as
    /// nothing else is wrong there is no reason to doubt that, and nearly all of
    /// the nodes of a large volume are such.
    fn examine(
        &mut self,
        all: bool,
        known: Option<&'static str>,
        end: u32,
        progress: &mut Progress<'_>,
    ) -> Result<Survey, FsError> {
        let mut survey = Survey { damage: known, ..Survey::default() };
        progress.part(progress.said + (end - progress.said) * 7 / 10);
        self.take_stock(&mut survey, all, progress)?;
        self.divide(&mut survey)?;
        let result = self.settle_parents(&mut survey).and_then(|()| {
            self.settle_names(&mut survey)?;
            progress.part(end);
            self.mend(&mut survey, false, progress)
        });
        match result {
            Err(FsError::NoSpace) => survey.has_no_room = true,
            result => result?,
        }
        Ok(survey)
    }

    // --- The report ---------------------------------------------------------

    fn report(&mut self, survey: &Survey) -> Result<DuffReport, FsError> {
        let mut report = DuffReport { damage: survey.damage, ..DuffReport::default() };
        for thing in survey.things.iter().filter(|thing| thing.number >= FIRST_FREE_NODE && thing.parent != ATTIC) {
            *if thing.is_folder { &mut report.folders } else { &mut report.files } += 1;
            let is_made_again = thing.is_new && survey.recovered != Some(thing.number);
            if survey.shortened.contains(&thing.number) {
                let path = self.path_of(survey, thing.number, report.shortened.first.len())?;
                report.shortened.push(path);
            }
            if thing.is_moved || is_made_again {
                let path = self.path_of(survey, thing.number, report.recovered.first.len())?;
                report.recovered.push(path);
            } else if !thing.is_new && survey.names.contains_key(&thing.number) {
                let path = self.path_of(survey, thing.number, report.renamed.first.len())?;
                report.renamed.push(path);
            }
        }
        for folder in survey.lost.iter().filter(|(number, _)| survey.position(**number).is_none()).map(|(_, to)| to) {
            let path = match folder {
                Some(folder) => self.path_of(survey, *folder, report.lost.first.len())?,
                None => None,
            };
            report.lost.push(path);
        }
        Ok(report)
    }

    /// The path something has in the end, unless there are enough already. What
    /// has none yet because there was no room has none here either.
    fn path_of(&mut self, survey: &Survey, number: u32, there: usize) -> Result<Option<String>, FsError> {
        if there >= MOST_PATHS || survey.has_no_room {
            return Ok(None);
        }
        let mut names: Vec<String> = Vec::new();
        let (mut at, mut bytes) = (number, 0);
        while at != ROOT {
            let Some(thing) = survey.thing(at).filter(|thing| thing.parent != ATTIC) else {
                return Ok(None);
            };
            if bytes > MOST_PATH_BYTES {
                memory::push(&mut names, "...".into())?;
                break;
            }
            let name = self.name_of(survey, at)?;
            bytes += name.len();
            memory::push(&mut names, name)?;
            at = thing.parent;
        }
        let mut path = String::new();
        for name in names.iter().rev() {
            path.push(SEPARATOR);
            path.push_str(name);
        }
        Ok(Some(if path.is_empty() { path::ROOT.into() } else { path }))
    }
}
