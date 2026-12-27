//! Doing what the plan says, in an order that never leaves the computer without
//! what it had.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_boot::entry::{self, EntryError, LoadOption, Variables};
use duffos_boot::origin::HardDrive;
use duffos_boot::record::Record;
use duffos_boot::settings::StartSettings;
use duffos_boot::update::{self, NoUpdate, oldest_reader};
use duffos_boot::volume::{self, BOOT_MANAGER};
use duffos_fs::block::{BlockDevice, BlockError, Partition};
use duffos_fs::fat32::Fat32;
use duffos_fs::gpt::{self, GptError, GptPartition, Guid, RestoreError, Table, TableError};
use duffos_fs::{FileSystem, FsError, VolumeKind, WriteMode, path, swap};
use duffos_lang::{Plain, Said, Say, Speaker, said, say};
use duffos_pack::versions;
use duffos_registry::first_start::{self, FirstStart};
use duffos_registry::network::TIME_ZONE;
use duffos_registry::system::{self, BACKUP_ID, KEYBOARD_LAYOUT, LANGUAGE, personal};
use duffos_registry::{Registry, Value, clock, key};

use crate::device::{Guarded, InOrder, MIB, Run, Untouched, clear_ends, zero};
use crate::efi::{self, BootError, BootFiles, NoBootFiles, write_boot_files};
use crate::ids::new_guid;
use crate::lock::{self, Lock};
use crate::look::{ROOT_NAME, look};
use crate::people::{self, People};
use crate::plan::{Mend, Place, Plan, Way};
use crate::repaired::Repaired;
use crate::source::{self, CopyError, NEW_HOME, REGISTRY, Source, USER_REGISTRY, Volume, Which};
use crate::volumes::{NewVolume, Volumes, make_fat32, open_fat32};

/// What an installation needs of the system it runs on.
pub struct Tools<'a> {
    pub volumes: &'a mut dyn Volumes,
    /// Random numbers, which become the GUIDs of the partitions.
    pub random: &'a mut dyn FnMut() -> [u8; 16],
    /// What the volume is encrypted with, if the plan says that it is to be.
    pub lock: Option<&'a Lock>,
    /// The variables of the firmware, if there is a way to them.
    pub firmware: Option<&'a mut dyn Variables>,
    /// Hears how far each step is: how much is done, and how much there is.
    pub say: &'a mut dyn FnMut(Step, u64, u64),
    /// Whether the person wants no more of it. It is asked as long as giving up
    /// costs nothing but what was agreed to: before the first sector is written, a
    /// few times a second while the volume is made and files are copied and
    /// compared, for the last time before the boot files are written, and never
    /// during a repair. While it does not answer nothing is written, but for what
    /// the disk still has in its cache.
    pub stop: &'a mut dyn FnMut() -> bool,
}

/// What is being done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Prepare,
    Copy,
    Compare,
    Table,
    Boot,
    Firmware,
}

impl Say for Step {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Step::Prepare => say!(to, "Preparing the disk"),
            Step::Copy => say!(to, "Copying the files"),
            Step::Compare => say!(to, "Comparing the files"),
            Step::Table => say!(to, "Writing the partition table"),
            Step::Boot => say!(to, "Writing the files that start DuffOS"),
            Step::Firmware => say!(to, "Making the entry in the firmware"),
        }
    }
}

/// An installation that is finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// How many files were copied or, by a repair, replaced.
    pub files: u64,
    /// What has become of the volume, if it was damaged.
    pub repaired: Option<Box<Repaired>>,
    /// The newer version that the next start tries, if the repair has brought one.
    pub brought: Option<String>,
    pub entry: Entry,
}

/// Whether the firmware starts DuffOS by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// Yes: it is this entry, and the first in the order.
    Made(u16),
    /// It did not take the entry. The boot record says that one is wanted, so
    /// the boot manager tries again when it runs.
    Refused(EntryError),
    /// Nobody could ask it. This is for the boot manager as well.
    NotOffered,
}

impl Done {
    /// What the person who installed has to know.
    pub fn in_words(&self) -> Vec<Said> {
        let mut words = Vec::from([said!("DuffOS is on this disk now.")]);
        // How the computer starts comes first: of the rest there can be more than a window has
        // room for.
        match &self.entry {
            Entry::Made(_) => {}
            Entry::Refused(why) => {
                words.push(said!("The firmware did not take the entry that starts DuffOS: {why}.", why = Refusal(why)));
            }
            Entry::NotOffered => words.push(said!("The firmware has no entry for DuffOS yet.")),
        }
        if !matches!(self.entry, Entry::Made(_)) {
            words.push(said!(
                "If the computer does not start DuffOS by itself, choose \"Boot from file\" in the setup of the computer: {path}",
                path = Plain(volume::firmware_path(BOOT_MANAGER))
            ));
        }
        words.extend(self.repaired.iter().flat_map(|repaired| repaired.in_words()));
        words
    }
}

struct Refusal<'a>(&'a EntryError);

impl Say for Refusal<'_> {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self.0 {
            EntryError::Read(name, why) => {
                say!(to, "it does not say what {name} is ({why})", name = Plain(name), why = Plain(why))
            }
            EntryError::Write(name, why) => {
                say!(to, "it refused to change {name} ({why})", name = Plain(name), why = Plain(why))
            }
            EntryError::Full => say!(to, "it has no room for another entry"),
            EntryError::NoPartition => say!(to, "the partition has no identifier"),
            EntryError::NotKept(name) => say!(to, "it did not keep {name}", name = Plain(name)),
        }
    }
}

/// An installation that was given up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub why: Why,
    pub left: Left,
    /// What has become of the volume, if it was damaged. The next repair finds nothing
    /// wrong with it and says nothing of this.
    pub repaired: Option<Box<Repaired>>,
}

/// Why an installation was given up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// The disk is not what the plan was made for.
    Changed,
    /// The disk failed at this sector.
    Disk { sector: u64, error: BlockError },
    /// The partition table has no entry left.
    TableFull,
    /// The disk gives back another table than was written, or the copy that
    /// was to be used is not good enough.
    Table,
    /// A file could not be read from the system that is copied.
    From(String, FsError),
    /// A file could not be written to the disk, or the volume as a whole if the
    /// path is `/`.
    To(String, FsError),
    /// The disk gives back something else than was written to this file.
    Differs(String),
    NoBootFiles(NoBootFiles),
    /// The boot files could not be written.
    Boot(BootError),
    /// The newer version is on the disk, and the next start cannot be told to try it.
    NotEntered(NoUpdate),
    /// There are no random numbers to make identifiers of.
    NoRandom,
    /// The volume is to be encrypted, and nobody has said with what.
    NoLock,
    /// The person has stopped it ([`Tools::stop`]).
    Stopped,
}

/// What an installation that was given up has left on the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    Untouched,
    /// Something is written where no partition is, and files of DuffOS may be on
    /// the EFI partition. One copy of the partition table may have the new
    /// partitions already; all others are in both.
    NothingLost,
    /// The disk has no partitions any more, and those of DuffOS are not there
    /// yet.
    Erased,
    /// The repair is not finished. Files of the system may be missing, but none
    /// of anybody else.
    HalfRepaired,
    /// The system that was there is in order. Only the newer version is not there, or
    /// nobody tries it.
    NothingNewer,
}

impl Say for Why {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Why::Changed => say!(to, "The disk has changed since the plan was made."),
            Why::Disk { sector, error } => {
                say!(to, "The disk failed at sector {sector}: {error}.", sector = Plain(sector), error = error)
            }
            Why::TableFull => say!(to, "The partition table of the disk has no room for another partition."),
            Why::Table => say!(to, "The partition table that the disk gives back is not the one that was written."),
            Why::From(path, error) => say!(to, "{path} cannot be read: {error}.", path = Plain(path), error = error),
            // What was done concerned the volume and none of its files.
            Why::To(path, error) if path == "/" => {
                say!(to, "The volume of DuffOS cannot be written: {error}.", error = error)
            }
            Why::To(path, error) => {
                say!(to, "{path} cannot be written to the disk: {error}.", path = Plain(path), error = error)
            }
            Why::Differs(path) => {
                say!(to, "The disk gives back something else than was written to {path}.", path = Plain(path))
            }
            Why::NoBootFiles(error) => say!(to, "The files that start DuffOS are missing: {error}.", error = error),
            Why::Boot(error) => say!(to, "The files that start DuffOS cannot be written: {error}.", error = error),
            Why::NotEntered(why) => say!(to, "The next start cannot be told to try the newer version: {why}.", why = why),
            Why::NoRandom => say!(to, "The system gave no random numbers, which the new partitions need."),
            Why::NoLock => say!(to, "There is no key that the disk could be encrypted with."),
            Why::Stopped => say!(to, "The installation was stopped."),
        }
    }
}

impl Say for Left {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Left::Untouched => say!(to, "Nothing on the disk was changed."),
            Left::NothingLost => {
                say!(to, "Nothing that was on the disk is lost. You can start the installation again.")
            }
            Left::Erased => {
                say!(to, "What was on the disk is gone, and DuffOS is not on it yet. Start the installation again.")
            }
            Left::HalfRepaired => {
                say!(to, "The repair is not finished. Your files are still there. Start the repair again.")
            }
            Left::NothingNewer => {
                say!(to, "The DuffOS that was on the disk is repaired and starts again. The newer version is not used.")
            }
        }
    }
}

impl Say for Failed {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        say!(to, "{why} {left}", why = self.why, left = self.left)
    }
}

/// For the log.
impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl From<BlockError> for Why {
    fn from(error: BlockError) -> Self {
        // The disk that is watched knows the sector.
        Why::Disk { sector: 0, error }
    }
}

impl From<GptError> for Why {
    fn from(error: GptError) -> Self {
        match error {
            GptError::Disk(error) => error.into(),
            // It was in order a moment ago.
            GptError::NoTable | GptError::Corrupt(_) => Why::Changed,
            GptError::NoMemory => Why::To(String::from("/"), FsError::NoMemory),
        }
    }
}

impl From<TableError> for Why {
    fn from(error: TableError) -> Self {
        match error {
            TableError::Full => Why::TableFull,
            // The plan has seen to all the others.
            _ => Why::Changed,
        }
    }
}

impl From<CopyError> for Why {
    fn from(error: CopyError) -> Self {
        match error {
            CopyError::From(path, error) => Why::From(path, error),
            CopyError::To(path, error) => Why::To(path, error),
            CopyError::Differs(path) => Why::Differs(path),
            CopyError::Stopped => Why::Stopped,
        }
    }
}

impl From<BootError> for Why {
    fn from(error: BootError) -> Self {
        Why::Boot(error)
    }
}

/// Does what the plan says and nothing else.
///
/// If the disk is not what the plan was made for, nothing is written. If
/// something goes wrong later, the error says what is on the disk now; it is
/// never less than what `Left` says, also if the power goes instead.
pub fn install(
    disk: &mut dyn BlockDevice,
    plan: &Plan,
    source: &mut dyn Source,
    tools: &mut Tools<'_>,
) -> Result<Done, Failed> {
    let untouched = |why| Failed { why, left: Left::Untouched, repaired: None };
    match look(disk, tools.volumes) {
        Ok(view) if view == plan.view => {}
        Ok(_) => return Err(untouched(Why::Changed)),
        Err(error) => return Err(untouched(error.into())),
    }
    let mut disk = Guarded::new(disk, plan.writes());
    let mut work = Work { plan, source, tools, left: Left::Untouched, repaired: None };
    let result = work.run(&mut disk);
    let (left, repaired) = if disk.written { (work.left, work.repaired) } else { (Left::Untouched, None) };
    // What the disk said comes before what somebody above made of it.
    let failed = disk.failed.map(|(sector, error)| Why::Disk { sector, error });
    result.map_err(|why| Failed { why: failed.unwrap_or(why), left, repaired })
}

/// An installation that is under way.
struct Work<'a, 'b> {
    plan: &'a Plan,
    source: &'a mut dyn Source,
    tools: &'a mut Tools<'b>,
    /// What is on the disk if it ends here.
    left: Left,
    /// What has become of the volume, if it was damaged.
    repaired: Option<Box<Repaired>>,
}

/// The disk an installation writes to.
type Disk<'a> = Guarded<&'a mut dyn BlockDevice>;

/// The partitions of the disk as they will be, and those of DuffOS among them.
struct Partitions {
    /// The table to be written, if there is something new in it.
    table: Option<Table>,
    efi: GptPartition,
    root: Guid,
    /// The size of the sectors that the table counts in.
    sector_bytes: u32,
}

impl Work<'_, '_> {
    fn run(&mut self, disk: &mut Disk<'_>) -> Result<Done, Why> {
        // Everything that can go wrong without a word on the disk comes first.
        let mut files = self.boot_files(disk)?;
        let newer = match &self.plan.brings {
            Some(version) => Some(BootFiles::read(self.source, version).map_err(Why::NoBootFiles)?),
            None => None,
        };
        let partitions = self.partitions(disk)?;
        let mut record = Record::new(&self.plan.version, partitions.root).ok_or(Why::Changed)?;
        record.set_wait(self.plan.wait());
        // An older version that cannot read the volume is never offered for going back.
        if let Some(oldest) = oldest_reader(self.plan.kind, self.plan.is_encrypted, &self.plan.version) {
            record.root_needs(oldest);
        }

        let copied = match self.plan.mend {
            None => {
                let kept = self.kept_settings()?;
                if self.plan.is_encrypted {
                    files.settings = Some(start_settings(&kept));
                }
                self.go_on()?;
                let files = self.make_root(disk, partitions.root, kept)?;
                self.go_on()?;
                files
            }
            Some(mend) => self.mend(disk, mend)?,
        };
        let is_new = self.plan.renews_efi || self.plan.efi.new_run().is_some();
        if is_new {
            self.make_efi(disk, self.plan.efi.run(), &files, &record)?;
        }
        if let Some(run) = self.plan.swap {
            // What was there before may have the mark of a file system.
            zero(disk, Run { first: run.first, sectors: MIB })?;
            disk.write(run.first, &swap::header(run.sectors))?;
        }
        if !is_new {
            record = self.use_efi(disk, self.plan.efi.run(), &files, partitions.root, record)?;
        }
        // Until here nobody knows of anything that is new. From here on it is
        // all there.
        disk.flush()?;
        self.write_table(disk, &partitions)?;
        // The system that was there starts from here on, whatever becomes of the newer one.
        let brought = newer.map(|newer| self.bring(disk, &newer).map(|()| newer.version().into())).transpose();
        if let Ok(Some(_)) = &brought {
            // The record says now what the next start tries.
            record = self.record(disk)?;
        }
        let entry = self.make_entry(disk, &partitions, record);
        Ok(Done { files: copied, repaired: self.repaired.take(), brought: brought?, entry })
    }

    fn say(&mut self, step: Step, done: u64, all: u64) {
        (self.tools.say)(step, done, all);
    }

    /// Ends the installation here if the person wants that.
    fn go_on(&mut self) -> Result<(), Why> {
        if (self.tools.stop)() { Err(Why::Stopped) } else { Ok(()) }
    }

    /// The settings that every new system gets from the one it is copied from:
    /// all of them if they are wanted, else those that say how to read and type
    /// what comes next, and what time it is.
    fn kept_settings(&mut self) -> Result<Registry, Why> {
        let mut found = Registry::new();
        self.read_branch(REGISTRY, key::SYSTEM, &mut found)?;
        if self.plan.people == People::One {
            self.read_branch(USER_REGISTRY, key::USER, &mut found)?;
            people::settle(&mut found);
        }
        if self.plan.along {
            return Ok(found);
        }
        let mut kept = Registry::new();
        for key in ALWAYS_KEPT {
            if let Ok(Some(entry)) = found.get(key) {
                // It has been in a registry until now.
                let _ = kept.set(key, entry.value.clone());
            }
        }
        Ok(kept)
    }

    /// Reads the text of a branch of the registry, if there is one.
    fn read_branch(&mut self, file: &str, branch: &str, into: &mut Registry) -> Result<(), Why> {
        match efi::whole(self.source, file) {
            Ok(text) => {
                into.load_branch(branch, &String::from_utf8_lossy(&text));
            }
            Err(FsError::NotFound) => {}
            Err(error) => return Err(Why::From(file.into(), error)),
        }
        Ok(())
    }

    /// Reads the files that start the version, from the system that is copied
    /// or from the volume that is repaired.
    fn boot_files(&mut self, disk: &mut Disk<'_>) -> Result<BootFiles, Why> {
        let version = &self.plan.version;
        if self.plan.mend != Some(Mend::BootOnly) {
            return BootFiles::read(self.source, version).map_err(Why::NoBootFiles);
        }
        let run = self.plan.root.run();
        // The plan says that nothing is written to this volume, and opening one can do that.
        let partition = Untouched::new(Partition::new(&mut *disk, run.first, run.sectors)?);
        let mut root = self.open(partition, false)?;
        BootFiles::read(&mut Volume(&mut *root), version).map_err(Why::NoBootFiles)
    }

    /// Opens the volume of the system. With `mend` it is put in order first, and what
    /// came of that is kept for whoever has files on it.
    fn open<'d>(&mut self, disk: impl BlockDevice + 'd, mend: bool) -> Result<Box<dyn FileSystem + 'd>, Why> {
        let to = |error| Why::To("/".into(), error);
        let mut volume = self.tools.volumes.open(Box::new(disk), self.plan.kind).map_err(to)?;
        if mend {
            let findings = self.tools.volumes.mend(&mut *volume).map_err(to)?;
            self.repaired = Repaired::of(findings, &self.plan.version).map(Box::new).or(self.repaired.take());
        }
        Ok(volume)
    }

    /// Works out the partitions. Nothing is written.
    fn partitions(&mut self, disk: &mut Disk<'_>) -> Result<Partitions, Why> {
        let plan = self.plan;
        let new = |run: Run, type_guid, unique_guid, name: &str| GptPartition {
            number: 0,
            type_guid,
            unique_guid,
            first_lba: run.first,
            last_lba: run.end() - 1,
            name: name.into(),
        };
        let gpt = match plan.way {
            Way::Erase => None,
            _ => Some(gpt::read(disk)?),
        };
        let mut taken: Vec<Guid> = plan.view.parts.iter().filter_map(|part| part.id).collect();
        let mut table = match &gpt {
            None => Some(Table::new(disk, self.new_guid(&mut taken)?)?),
            Some(_) if plan.adds_partitions() => Some(Table::read(disk)?),
            Some(_) => None,
        };
        let sector_bytes = gpt.as_ref().map_or(plan.view.sector_bytes, |gpt| gpt.sector_bytes);
        let known = |number: u32| gpt.iter().flat_map(|gpt| &gpt.partitions).find(|part| part.number == number).cloned();
        let mut add = |partition: GptPartition| -> Result<GptPartition, Why> {
            let number = table.as_mut().ok_or(Why::Changed)?.add(&partition)?;
            Ok(GptPartition { number, ..partition })
        };

        let efi = match plan.efi {
            Place::New(run) => add(new(run, Guid::EFI_SYSTEM, self.new_guid(&mut taken)?, "EFI System"))?,
            Place::Part(number, _) => known(number).ok_or(Why::Changed)?,
        };
        let root = match plan.root {
            Place::New(run) => add(new(run, plan.root_type, self.new_guid(&mut taken)?, ROOT_NAME))?,
            Place::Part(number, _) => known(number).ok_or(Why::Changed)?,
        };
        if let Some(run) = plan.swap {
            add(new(run, swap::PARTITION_TYPE, self.new_guid(&mut taken)?, swap::PARTITION_NAME))?;
        }
        Ok(Partitions { table, efi, root: root.unique_guid, sector_bytes })
    }

    /// A GUID that no partition of the disk has, of the kind that is random
    /// (RFC 9562, version 4).
    fn new_guid(&mut self, taken: &mut Vec<Guid>) -> Result<Guid, Why> {
        new_guid(self.tools.random, taken).ok_or(Why::NoRandom)
    }

    /// Makes the volume of the system and fills it. As long as the partition
    /// table does not say so, nobody knows that it is there.
    fn make_root(&mut self, disk: &mut Disk<'_>, id: Guid, settings: Registry) -> Result<u64, Why> {
        let plan = self.plan;
        self.say(Step::Prepare, 0, 0);
        if plan.way == Way::Erase {
            self.left = Left::Erased;
            // First of all the table goes, both copies of it. From here on the
            // disk is an empty one, until the new table says that everything is
            // there.
            zero(disk, Run { first: 0, sectors: MIB })?;
            zero(disk, Run::between(plan.view.sectors - MIB, plan.view.sectors))?;
            disk.flush()?;
        } else {
            self.left = Left::NothingLost;
        }

        let run = plan.root.run();
        clear_ends(disk, run)?;
        let front = if plan.is_encrypted { lock::FRONT } else { 0 };
        let new = NewVolume { kind: plan.kind, id: id.0, first_sector: run.first + front };
        let Tools { volumes, lock, say, stop, .. } = &mut *self.tools;
        let mut partition = Partition::new(&mut *disk, run.first, run.sectors)?;
        let mut partition: Box<dyn BlockDevice + '_> = if plan.is_encrypted {
            let lock = lock.ok_or(Why::NoLock)?;
            lock.write(&mut partition)?;
            Box::new(lock.over(partition)?)
        } else {
            Box::new(partition)
        };
        // Making the volume is not given up half way: on a large disk it takes seconds.
        let mut is_over = false;
        let made = volumes.make(&mut *partition, &new, &mut |done, all| {
            is_over = is_over || stop();
            say(Step::Prepare, done, all);
        });
        made.map_err(|error| Why::To("/".into(), error))?;
        if is_over {
            return Err(Why::Stopped);
        }

        let mut root = self.open(partition, false)?;
        let which = Which::of(&plan.version, plan.along);
        let files = source::copy(self.source, which, &mut *root, self.tools.say, self.tools.stop)?;
        begin(&mut *root, plan, settings)?;
        root.unmount().map_err(|error| Why::To("/".into(), error))?;
        Ok(files)
    }

    /// Puts the files of the system in order on a volume that is there.
    fn mend(&mut self, disk: &mut Disk<'_>, mend: Mend) -> Result<u64, Why> {
        self.left = Left::HalfRepaired;
        if mend == Mend::BootOnly {
            return Ok(0);
        }
        let run = self.plan.root.run();
        let mut root = self.open(InOrder(Partition::new(&mut *disk, run.first, run.sectors)?), true)?;
        let result = self.mend_files(&mut *root, mend);
        // What was changed until now is on the disk in any case.
        let closed = root.unmount().map_err(|error| Why::To("/".into(), error));
        let files = result?;
        closed.map(|()| files)
    }

    fn mend_files(&mut self, root: &mut dyn FileSystem, mend: Mend) -> Result<u64, Why> {
        let version = &self.plan.version;
        if mend == Mend::Replace {
            // Without room for all of them the system would be half of either
            // version, and stay that way.
            if !source::has_room(self.source, version, root)? {
                return Err(Why::To("/".into(), FsError::NoSpace));
            }
            // Until all of them are there, the files are of no version.
            for file in source::version_files() {
                match root.remove(&file) {
                    Ok(()) | Err(FsError::NotFound | FsError::NotAFolder) => {}
                    Err(error) => return Err(Why::To(file, error)),
                }
            }
            root.sync().map_err(|error| Why::To("/".into(), error))?;
        }
        let kept = if mend == Mend::Compare { source::folders_kept(root, version)? } else { Vec::new() };
        let files = source::renew(self.source, version, root, &kept, self.tools.say)?;
        match mend {
            Mend::Replace => write_version(root, version)?,
            _ => name_folders(root, version, &kept)?,
        }
        Ok(files)
    }

    /// Brings the newer version to the volume, as an update does, and has the next start
    /// try it. Until that start was a good one, the version that is there is the one that
    /// is used, and the computer goes back to it by itself.
    fn bring(&mut self, disk: &mut Disk<'_>, newer: &BootFiles) -> Result<(), Why> {
        self.left = Left::NothingNewer;
        let run = self.plan.root.run();
        let mut root = self.open(InOrder(Partition::new(&mut *disk, run.first, run.sectors)?), true)?;
        let result = source::bring(self.source, newer.version(), &mut *root, self.tools.say);
        let closed = root.unmount().map_err(|error| Why::To("/".into(), error));
        drop(root);
        result?;
        closed?;

        self.say(Step::Boot, 0, 0);
        let mut volume = self.open_efi(disk)?;
        let entered = update::enter(&mut volume, &self.plan.version, newer.version(), &newer.kernel);
        let closed = volume.unmount().map_err(|error| Why::Boot(BootError::File(error)));
        entered.map_err(Why::NotEntered)?;
        closed
    }

    /// The EFI partition, which has the files of DuffOS by now.
    fn open_efi<'d, 'b>(&mut self, disk: &'d mut Disk<'b>) -> Result<Fat32<InOrder<Partition<&'d mut Disk<'b>>>>, Why> {
        let run = self.plan.efi.run();
        let partition = InOrder(Partition::new(disk, run.first, run.sectors)?);
        open_fat32(partition, self.tools.volumes.clock(), false).map_err(|error| Why::Boot(BootError::File(error)))
    }

    /// The boot record that is there.
    fn record(&mut self, disk: &mut Disk<'_>) -> Result<Record, Why> {
        let record = volume::read_record(&mut self.open_efi(disk)?);
        record.map_err(|why| Why::NotEntered(NoUpdate::Record(why)))
    }

    /// Makes a new EFI partition and fills it, before the partition table knows
    /// it, or one anew that nobody can use as it is.
    fn make_efi(&mut self, disk: &mut Disk<'_>, run: Run, files: &BootFiles, record: &Record) -> Result<(), Why> {
        self.say(Step::Boot, 0, 0);
        clear_ends(disk, run)?;
        let boot = |error| Why::Boot(BootError::File(error));
        let clock = self.tools.volumes.clock();
        let id = (self.tools.random)();
        let new = NewVolume { kind: VolumeKind::Fat32, id, first_sector: run.first };
        let mut partition = Partition::new(&mut *disk, run.first, run.sectors)?;
        make_fat32(&mut partition, "EFI", &new, clock, &mut |_, _| {}).map_err(boot)?;
        let mut volume = open_fat32(partition, clock, false).map_err(boot)?;
        write_boot_files(&mut volume, files, record)?;
        volume.unmount().map_err(boot)
    }

    /// Puts the boot files on an EFI partition that is there, and returns the
    /// record that is on it now.
    fn use_efi(&mut self, disk: &mut Disk<'_>, run: Run, files: &BootFiles, root: Guid, new: Record) -> Result<Record, Why> {
        self.say(Step::Boot, 0, 0);
        let boot = |error| Why::Boot(BootError::File(error));
        let partition = InOrder(Partition::new(&mut *disk, run.first, run.sectors)?);
        // One that has files of DuffOS is looked after by DuffOS. Where all
        // belongs to others it is in order, or the plan says that it is not.
        let is_own = self.plan.view.efi_parts().any(|(part, efi)| part.run == run && efi.own.is_some());
        let mend = is_own || self.plan.opens_efi;
        let mut volume = open_fat32(partition, self.tools.volumes.clock(), mend).map_err(boot)?;
        let record = volume::read_record(&mut volume).ok().filter(|old| self.plan.keeps(old, root)).unwrap_or(new);
        let result = write_boot_files(&mut volume, files, &record);
        // Whatever happened, the partition is left closed if it can be.
        let closed = volume.unmount().map_err(boot);
        result?;
        closed.map(|()| record)
    }

    /// Makes the new partitions known, all at once.
    fn write_table(&mut self, disk: &mut Disk<'_>, partitions: &Partitions) -> Result<(), Why> {
        let Some(table) = &partitions.table else {
            if self.plan.restores_table() {
                self.say(Step::Table, 0, 0);
                gpt::restore_primary(disk).map_err(|error| match error {
                    RestoreError::Disk(error) => error.into(),
                    RestoreError::SomethingElse | RestoreError::Table(_) => Why::Table,
                })?;
            }
            return Ok(());
        };
        self.say(Step::Table, 0, 0);
        table.write(disk)?;
        if table.is_on(disk)? { Ok(()) } else { Err(Why::Table) }
    }

    /// Asks the firmware to start DuffOS. This is the last step, and one that
    /// may fail: DuffOS can be started without it, and the boot manager asks
    /// again.
    fn make_entry(&mut self, disk: &mut Disk<'_>, partitions: &Partitions, mut record: Record) -> Entry {
        self.say(Step::Firmware, 0, 0);
        let Some(firmware) = &mut self.tools.firmware else {
            return Entry::NotOffered;
        };
        let mut firmware = Firmware(&mut **firmware);
        let drive = HardDrive::of(&partitions.efi, partitions.sector_bytes);
        let option = LoadOption::file(&drive, BOOT_MANAGER, "DuffOS");
        let number = match entry::install_entry(&mut firmware, &option) {
            Ok(number) => number,
            Err(error) => return Entry::Refused(error),
        };
        if self.plan.way == Way::Erase {
            // Entries for a DuffOS that was on this disk lead nowhere now. They
            // are in nobody's way, so it does not matter if one stays.
            for id in self.plan.view.efi_parts().filter_map(|(part, _)| part.id) {
                let _ = entry::remove_entry(&mut firmware, id);
            }
        }
        // If the record goes on asking for an entry, the boot manager finds this
        // one and is content.
        record.entry_made();
        if let Ok(mut volume) = self.open_efi(disk) {
            let _ = volume::write_record(&mut volume, &record);
            let _ = volume.unmount();
        }
        Entry::Made(number)
    }
}

/// So that whoever has the variables behind a pointer can use them.
pub(crate) struct Firmware<'a>(pub &'a mut dyn Variables);

impl Variables for Firmware<'_> {
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        self.0.read(name)
    }

    fn write(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        self.0.write(name, data)
    }
}

/// What a new system has that the one it was copied from does not: its own
/// beginning. The version comes last, when everything else is on the disk.
fn begin(root: &mut dyn FileSystem, plan: &Plan, mut settings: Registry) -> Result<(), Why> {
    let to = |path: &str, error| Why::To(path.into(), error);
    if !plan.along {
        for folder in NEW_HOME {
            root.create_dir(folder).map_err(|error| to(folder, error))?;
        }
    }
    match root.create_dir(source::REGISTRY_FOLDER) {
        Ok(()) | Err(FsError::AlreadyExists) => {}
        Err(error) => return Err(to(source::REGISTRY_FOLDER, error)),
    }
    if plan.along && plan.people == People::One {
        // The file is there already, with what has become a setting of the computer.
        write_text(root, USER_REGISTRY, &branch_of(&settings, key::USER))?;
    }
    if plan.along {
        // The key is one of the registry.
        let _ = settings.remove(BACKUP_ID);
        if plan.people == People::All {
            forget_backups_of_users(root)?;
        }
    }
    add_first_settings(&mut settings, plan);
    write_text(root, REGISTRY, &branch_of(&settings, key::SYSTEM))?;
    write_version(root, &plan.version)
}

/// Takes from the settings of each user by what his backups are known.
///
/// The system that was copied may go on as well, on this computer or on the one that the disk
/// came from. If both knew a disk with backups for their own, each would write into the backups of
/// the other, and take the older ones of the other away. So the new one asks once whether they
/// are its own, as any other computer does; what else is chosen for the backups stays.
fn forget_backups_of_users(root: &mut dyn FileSystem) -> Result<(), Why> {
    let from = |path: &str, error| Why::From(path.into(), error);
    let users = match root.list(source::USERS) {
        Ok(users) => users,
        Err(FsError::NotFound) => return Ok(()),
        Err(error) => return Err(from(source::USERS, error)),
    };
    for user in users.into_iter().filter(|entry| entry.is_dir) {
        let file = path::join(source::USERS, &path::join(&user.name, "Registry/user.txt"));
        let text = match efi::whole(&mut Volume(&mut *root), &file) {
            Ok(text) => text,
            Err(FsError::NotFound) => continue,
            Err(error) => return Err(from(&file, error)),
        };
        let mut settings = Registry::new();
        settings.load_branch(key::USER, &String::from_utf8_lossy(&text));
        let own = personal(BACKUP_ID).unwrap_or_default();
        // A file with nothing of the kind stays as it is.
        if matches!(settings.remove(&own), Ok(Some(_))) {
            write_text(root, &file, &branch_of(&settings, key::USER))?;
        }
    }
    Ok(())
}

/// The text of a branch of the registry.
fn branch_of(registry: &Registry, branch: &str) -> String {
    let mut text = String::new();
    // Writing to a `String` does not fail.
    let _ = registry.write_branch(branch, &mut text);
    text
}

/// What the registry of the new system has besides what it gets from the other one: what the
/// first start has to know.
fn add_first_settings(registry: &mut Registry, plan: &Plan) {
    let set = |registry: &mut Registry, key: &str, value: &str| {
        // Both are written here and are fine; a test sees to that.
        let _ = registry.set(key, Value::Text(value.into()));
    };
    if plan.local_clock {
        set(registry, clock::HARDWARE, clock::LOCAL);
    }
    let put_off = registry.get(first_start::KEY).ok().flatten().and_then(|entry| FirstStart::read(Some(&entry.value)));
    match (first_start_of(plan), put_off) {
        // He has put off everything there, not only this.
        (Some(FirstStart::User), Some(FirstStart::Everything)) | (None, Some(_)) => {}
        (Some(wish), _) => set(registry, first_start::KEY, wish.word()),
        // What an Install DuffOS of before the guide has left there.
        (None, None) => {
            let _ = registry.remove(first_start::KEY);
        }
    }
}

/// What the new system has to ask the person who uses it. Whoever has set up the system that is
/// copied, and takes his settings along, has answered that there; where he has put the answers
/// off, the wish is among the settings and stays.
fn first_start_of(plan: &Plan) -> Option<FirstStart> {
    match plan.people {
        _ if !plan.along => Some(FirstStart::Everything),
        // Nobody has worked with it for long, and nobody was asked.
        People::Nobody => Some(FirstStart::Everything),
        People::One => Some(FirstStart::User),
        People::Everybody | People::All => None,
    }
}

/// What the start has to know before anybody has opened the volume: how to ask for the
/// password, and which keys it is typed with.
fn start_settings(kept: &Registry) -> StartSettings {
    let (settings, _) = system::read(|key| kept.get(key).ok().flatten().map(|entry| entry.value.clone()));
    StartSettings::of(&settings)
}

/// What a new system has from the one it is copied from, also if it is to begin
/// without anybody's settings.
const ALWAYS_KEPT: [&str; 4] = [LANGUAGE, KEYBOARD_LAYOUT, TIME_ZONE, clock::AHEAD];

fn write_version(root: &mut dyn FileSystem, version: &str) -> Result<(), Why> {
    root.sync().map_err(|error| Why::To("/".into(), error))?;
    for file in source::version_files() {
        let folder = path::parent(&file);
        if efi::exists(root, folder).map_err(|error| Why::To(folder.into(), error))? {
            write_text(root, &file, &versions::version_text(version))?;
        }
    }
    Ok(())
}

/// Says of the folders of this version that they are of it, where they do not: one that was
/// lost with a part of the volume is new, and no update would ever replace a folder of which
/// nobody knows whose it is. `kept`: those that are not in their place.
fn name_folders(root: &mut dyn FileSystem, version: &str, kept: &[&str]) -> Result<(), Why> {
    for folder in versions::FOLDERS.iter().rev() {
        let place = if kept.contains(folder) { versions::kept(version, folder) } else { versions::place(folder) };
        if source::whose(root, &place).map_err(|error| Why::To(place.clone(), error))? == Some(None) {
            write_text(root, &path::join(&place, versions::VERSION_FILE), &versions::version_text(version))?;
        }
    }
    Ok(())
}

/// Writes a small file and reads it back.
fn write_text(root: &mut dyn FileSystem, path: &str, text: &str) -> Result<(), Why> {
    let to = |error| Why::To(path.into(), error);
    root.write(path, text.as_bytes(), WriteMode::Replace).map_err(to)?;
    root.sync().map_err(to)?;
    let mut found = vec![0; text.len()];
    let read = root.read_at(path, 0, &mut found).map_err(to)?;
    if found[..read] == *text.as_bytes() { Ok(()) } else { Err(Why::Differs(path.into())) }
}
