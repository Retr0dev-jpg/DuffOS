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
//! **Room.** A folder that is made again takes a block, `/Recovered` another one, and what goes
//! there may take more. All that belongs to nobody is there for that, and so are the few
//! blocks that nobody else gets ([`BLOCKS_ASIDE`](super::maps::BLOCKS_ASIDE)). On a volume that
//! was full before there were any, or if much has to be made again, that can be too little.
//! Then what was removed and waits in the attic goes first; and if somebody has agreed to
//! it, files that are damaged anyway, as few as can be ([`Duff::find_room`]).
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
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use super::layout::{ATTIC, BLOCK_BYTES, Block, FIRST_FREE_NODE, ROOT, SUPERBLOCK, Superblock, empty_block};
use super::store::{Change, Memory, REQUEST_BYTES};
use super::{Duff, journal};
use crate::FsError;
use crate::block::{BlockDevice, BlockError};
use crate::memory;
use crate::path::{self, SEPARATOR};
use crate::progress::Progress;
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
    /// Files that are damaged, and not there any more after the repair: it needs their room.
    /// They are not among the others here. A repair only does that if somebody has agreed to it
    /// ([`FileSystem::may_leave_out`](crate::FileSystem::may_leave_out)), and says
    /// [`FsError::NoSpace`] otherwise.
    pub left_out: Paths,
    /// There is no room for a repair, whatever is left out.
    pub has_no_room: bool,
    /// The folder with what was recovered, if there is anything.
    pub folder: Option<String>,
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
    pub(crate) fn push(&mut self, path: Option<String>) {
        self.count += 1;
        self.first.extend(path.filter(|_| self.first.len() < MOST_PATHS));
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
    /// something, there is no room for what has to be made again and nobody has said that
    /// something may go for it, or no memory for finding out what that is. Only if the
    /// disk stops taking writes in the middle is a part of it done, or if somebody else
    /// takes the memory that was there before the first of them. The volume says so then,
    /// and the next repair does the rest.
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
        // It is said for one repair.
        let may_leave_out = core::mem::take(&mut self.may_leave_out) || !repair;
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

        let mut progress = Progress::new(say);
        let end = if repair { 800 } else { 1000 };
        let all = known.is_some() || self.needs_check();
        // If something is wrong all of it is gone through once more, and that is
        // what takes long.
        let first = if all { end } else { end / 2 };
        let nothing = BTreeSet::new;
        let mut survey = self.examine(all, known, nothing(), first, &mut progress)?;
        if survey.damage.is_some() && !all {
            survey = self.examine(true, known, nothing(), end, &mut progress)?;
        }
        let mut left_out = Paths::default();
        if survey.has_no_room() {
            (survey, left_out) = self.find_room(survey, may_leave_out, end, &mut progress)?;
        }
        let report = DuffReport { left_out, ..self.report(&survey)? };
        if !repair {
            if let Some(what) = report.damage.filter(|_| !self.frozen) {
                self.read_only.get_or_insert(FsError::Corrupt(what));
                self.journal.mark_damaged();
            }
            progress.end();
            return Ok(report);
        }
        if report.has_no_room {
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
            match self.restore_superblock() {
                // One of the two is enough. That the place of the other one is lost keeps nobody
                // from the volume, and the next one who opens it tries once more.
                Ok(()) | Err(FsError::Disk(BlockError::DeviceError)) => {}
                Err(error) => return Err(error),
            }
            survey.give_back();
            progress.part(1000);
            self.mend(&mut survey, true, &mut progress)?;
        }
        self.end_repair()?;
        progress.end();
        Ok(report)
    }

    /// Finds out whether one of the two superblocks has to be written anew. One
    /// of them has been damaged since the volume was mounted, or the disk cannot
    /// read the copy: that does not keep anybody from using the volume.
    fn compare_superblocks(&mut self) -> Result<(), FsError> {
        let last = self.store.layout.blocks - 1;
        let mut lost = FsError::Corrupt("superblock");
        let mut read = |number: u32| -> Result<Option<Box<Block>>, FsError> {
            let mut block = empty_block()?;
            match self.store.read_blocks(number, &mut block[..]) {
                Ok(()) => {}
                Err(error @ BlockError::DeviceError) => {
                    lost = error.into();
                    return Ok(None);
                }
                Err(error) => return Err(error.into()),
            }
            let is_right = Superblock::parse(&block, number, self.store.layout.blocks as u64).is_ok();
            Ok(is_right.then_some(block))
        };
        let (first, copy) = (read(SUPERBLOCK)?, read(last)?);
        // Apart from the sums they are the same, also where nothing is said yet.
        let (number, mut block) = match (first, copy) {
            (None, None) => return Err(lost),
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
        given_up: BTreeSet<u32>,
        end: u32,
        progress: &mut Progress<'_>,
    ) -> Result<Survey, FsError> {
        let mut survey = Survey { damage: known, given_up, ..Survey::default() };
        progress.part(progress.said() + (end - progress.said()) * 7 / 10);
        self.take_stock(&mut survey, all, progress)?;
        self.divide(&mut survey)?;
        let result = self.settle_parents(&mut survey).and_then(|()| {
            self.settle_names(&mut survey)?;
            progress.part(end);
            self.mend(&mut survey, false, progress)
        });
        match result {
            Err(FsError::TooManyFiles) => survey.has_no_node = true,
            result => result?,
        }
        Ok(survey)
    }

    /// Makes room for the repair of a full volume: `survey` has found that there is too little.
    /// First with what was removed and still waits for that, and then, if `may_leave_out`,
    /// with files that have lost something anyway. After each of them everything is found
    /// out anew, for a file that is not there says of no block that it is its own.
    ///
    /// The result is what will be on the volume, and which files will not. If there is still
    /// too little room the survey says so, and no file was given up.
    fn find_room(
        &mut self,
        survey: Survey,
        may_leave_out: bool,
        end: u32,
        progress: &mut Progress<'_>,
    ) -> Result<(Survey, Paths), FsError> {
        let mut given_up = self.removed(&survey)?;
        // A file that is given up may be all that was wrong.
        let known = survey.damage;
        let mut survey = match given_up.is_empty() {
            true => survey,
            false => self.examine(true, known, given_up.clone(), end, progress)?,
        };
        let mut names = Vec::new();
        while survey.has_no_room() {
            let next = if may_leave_out { self.least_of_the_damaged(&survey)? } else { None };
            let Some(number) = next else {
                return Ok((survey, Paths::default()));
            };
            let node = self.known_node(&Change::default(), number)?;
            memory::push(&mut names, (node.parent, node.name))?;
            given_up.insert(number);
            survey = self.examine(true, known, given_up.clone(), end, progress)?;
        }
        let mut left_out = Paths::default();
        for (folder, name) in names {
            let folder = match survey.thing(folder) {
                Some(_) => self.path_of(&survey, folder, left_out.first.len())?,
                None => None,
            };
            left_out.push(Some(folder.map_or(name.clone(), |folder| path::join(&folder, &name))));
        }
        Ok((survey, left_out))
    }

    // --- The report ---------------------------------------------------------

    fn report(&mut self, survey: &Survey) -> Result<DuffReport, FsError> {
        let mut report = DuffReport { damage: survey.damage, has_no_room: survey.has_no_room(), ..DuffReport::default() };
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
        if report.recovered.count > 0
            && let Some(recovered) = survey.recovered
        {
            report.folder = self.path_of(survey, recovered, 0)?;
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
    /// has none yet because there was no node for its folder has none here either.
    fn path_of(&mut self, survey: &Survey, number: u32, there: usize) -> Result<Option<String>, FsError> {
        if there >= MOST_PATHS || survey.has_no_node {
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
