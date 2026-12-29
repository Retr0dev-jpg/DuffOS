//! Doing what was agreed to, in an order that a power cut survives.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::block::{BlockDevice, Partition};
use duffos_fs::duff::{self, Duff};
use duffos_fs::fat32::{self, Clock, Fat32};
use duffos_fs::gpt::{self, GptPartition, Guid, Table};
use duffos_fs::{FileSystem, FsError, VolumeKind, probe};
use duffos_lang::{Say, Speaker, say};
use duffos_setup::{DiskView, Guarded, MIB, Run, Volumes, clear_ends, look, new_guid};

use crate::change::{Change, NewVolume, Plan, content_of, partition_name, partition_type};
use crate::failed::{Failed, Left, Why};

/// What it takes besides the disk.
pub struct Tools<'a> {
    /// The file systems that the systems on a disk are looked at with.
    pub volumes: &'a mut dyn Volumes,
    /// Random numbers, which become the GUIDs of the partitions.
    pub random: &'a mut dyn FnMut() -> [u8; 16],
    /// Hears how far each step is: how much is done, and how much there is.
    pub say: &'a mut dyn FnMut(Step, u64, u64),
    /// Whether the person wants no more of it. It is asked as long as giving up leaves
    /// nothing behind that was not agreed to.
    pub stop: &'a mut dyn FnMut() -> bool,
}

/// What is being done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The disk is looked at once more, and what was on it is taken away.
    Prepare,
    Volume,
    Table,
    Write,
    Compare,
    /// The last part of an image, with which the disk becomes what the image is.
    Finish,
    Read,
    /// What could not be read is read once more, in smaller pieces.
    Again,
}

impl Say for Step {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Step::Prepare => say!(to, "Preparing the disk"),
            Step::Volume => say!(to, "Making the volume"),
            Step::Table => say!(to, "Writing the partition table"),
            Step::Write => say!(to, "Writing the image"),
            Step::Compare => say!(to, "Comparing the disk with the image"),
            Step::Finish => say!(to, "Finishing the disk"),
            Step::Read => say!(to, "Reading the disk"),
            Step::Again => say!(to, "Reading once more what could not be read"),
        }
    }
}

/// Does what the plan says and nothing else. If the disk is not what the plan was made
/// for, nothing is written.
pub fn carry_out(disk: &mut dyn BlockDevice, plan: &Plan, tools: &mut Tools<'_>) -> Result<(), Failed> {
    guarded(disk, &plan.view, plan.writes(), tools, |disk, tools, left| Work { plan, tools, left }.run(disk))
}

/// The disk as whoever changes it has it.
pub(crate) type Disk<'a> = Guarded<&'a mut dyn BlockDevice>;

/// Lets `work` write to these parts of a disk, if it still is as it was found, and says
/// what came of it. `work` keeps up to date what is left on the disk if it ends.
pub(crate) fn guarded(
    disk: &mut dyn BlockDevice,
    view: &DiskView,
    writes: Vec<Run>,
    tools: &mut Tools<'_>,
    work: impl FnOnce(&mut Disk<'_>, &mut Tools<'_>, &mut Left) -> Result<(), Why>,
) -> Result<(), Failed> {
    let untouched = |why| Failed { why, left: Left::Untouched };
    (tools.say)(Step::Prepare, 0, 0);
    match look(disk, tools.volumes) {
        Ok(found) if found == *view => {}
        Ok(_) => return Err(untouched(Why::Changed)),
        Err(error) => return Err(untouched(error.into())),
    }
    if (tools.stop)() {
        return Err(untouched(Why::Stopped));
    }
    let mut disk = Guarded::new(disk, writes);
    let mut left = Left::Untouched;
    let result = work(&mut disk, tools, &mut left);
    let left = if disk.written { left } else { Left::Untouched };
    // What the disk said comes before what somebody above made of it.
    let failed = disk.failed.map(|(sector, error)| Why::Disk { sector, error });
    result.map_err(|why| Failed { why: failed.unwrap_or(why), left })
}

struct Work<'a, 'b, 'c> {
    plan: &'a Plan,
    tools: &'a mut Tools<'b>,
    left: &'c mut Left,
}

impl Work<'_, '_, '_> {
    fn run(&mut self, disk: &mut Disk<'_>) -> Result<(), Why> {
        // What can go wrong without a word on the disk comes first.
        let table = self.table(disk)?;
        let run = self.plan.run();
        match &self.plan.change {
            Change::Format { volume, .. } => {
                *self.left = Left::Emptied;
                self.make(disk, run, volume)?;
                *self.left = Left::NotNamed;
            }
            Change::Delete { .. } => *self.left = Left::EitherTable,
            Change::New { volume, .. } => {
                *self.left = Left::NotMade;
                self.make(disk, run, volume)?;
                *self.left = Left::EitherTable;
            }
            Change::Table { volume } => {
                *self.left = Left::Erased;
                // Both copies of the old table are there, and what is in front of the first
                // partition.
                clear_ends(disk, Run::between(0, self.plan.view.sectors))?;
                if let Some(volume) = volume {
                    self.make(disk, run, volume)?;
                }
            }
            Change::Mend => *self.left = Left::NotMended,
        }
        (self.tools.say)(Step::Table, 0, 0);
        table.write(disk)?;
        if table.is_on(disk)? { Ok(()) } else { Err(Why::Table) }
    }

    /// The table that the disk is to have.
    fn table(&mut self, disk: &mut Disk<'_>) -> Result<Table, Why> {
        let table = match &self.plan.change {
            Change::Table { .. } => None,
            _ => Some(Table::read(disk)?),
        };
        let mut taken: Vec<Guid> =
            table.iter().flat_map(Table::partitions).map(|partition| partition.unique_guid).collect();
        let mut table = match table {
            Some(table) => table,
            // The plan has seen to it that there is room for one.
            None => Table::new(disk, self.new_guid(&mut taken)?).map_err(|_| Why::Changed)?,
        };
        match &self.plan.change {
            Change::Format { number, volume } => {
                let guid = self.new_guid(&mut taken)?;
                let (kind, name) = (partition_type(volume.kind), partition_name(volume));
                table.renew(*number, kind, guid, &name).map_err(|_| Why::Changed)?;
            }
            Change::Delete { number } => table.remove(*number).map_err(|_| Why::Changed)?,
            Change::New { volume, .. } | Change::Table { volume: Some(volume) } => {
                let run = self.plan.run();
                let partition = GptPartition {
                    number: 0,
                    type_guid: partition_type(volume.kind),
                    unique_guid: self.new_guid(&mut taken)?,
                    first_lba: run.first,
                    last_lba: run.end() - 1,
                    name: partition_name(volume),
                };
                table.add(&partition).map_err(|error| match error {
                    gpt::TableError::Full => Why::TableFull,
                    _ => Why::Changed,
                })?;
            }
            // One that was read from its second copy is written with both.
            Change::Table { volume: None } | Change::Mend => {}
        }
        Ok(table)
    }

    fn new_guid(&mut self, taken: &mut Vec<Guid>) -> Result<Guid, Why> {
        new_guid(self.tools.random, taken).ok_or(Why::NoRandom)
    }

    /// Makes a volume in a part of the disk and looks whether it can be used. Nobody knows of
    /// it yet, or it takes the place of one that is lost.
    fn make(&mut self, disk: &mut Disk<'_>, run: Run, volume: &NewVolume) -> Result<(), Why> {
        clear_ends(disk, run)?;
        let id = (self.tools.random)();
        let clock = self.tools.volumes.clock();
        let mut place = Partition::new(&mut *disk, run.first, run.sectors)?;
        let say = &mut |done, all| (self.tools.say)(Step::Volume, done, all);
        match volume.kind {
            VolumeKind::Fat32 => {
                let [a, b, c, d, ..] = id;
                let format = fat32::Format {
                    label: &volume.name,
                    serial: u32::from_le_bytes([a, b, c, d]),
                    hidden_sectors: run.first,
                    cluster_bytes: None,
                    made: clock(),
                };
                fat32::format(&mut place, &format, say).map_err(|error| match error {
                    fat32::FormatError::Disk(error) => error.into(),
                    // The plan has seen to all the others.
                    _ => Why::Changed,
                })?;
            }
            VolumeKind::Duff => {
                // On any volume but that of the system everybody may do everything, whoever
                // the number of its owner belongs to: another computer has other users.
                let format = duff::Format { label: &volume.name, id, made: clock(), owner: 0 };
                duff::format(&mut place, &format, say).map_err(|error| match error {
                    duff::FormatError::Disk(error) => error.into(),
                    duff::FormatError::NoMemory => Why::NoMemory,
                    _ => Why::Changed,
                })?;
            }
        }
        disk.flush()?;
        match is_as_made(disk, run, volume.kind, clock) {
            Ok(true) => Ok(()),
            Ok(false) => Err(Why::Differs { sector: run.first }),
            Err(FsError::Disk(error)) => Err(error.into()),
            Err(error) => Err(Why::Volume(error)),
        }
    }
}

/// Whether there is a volume of this kind, and nothing in it. A stick that has less room
/// than it says takes everything and gives back something else.
fn is_as_made(disk: &mut Disk<'_>, run: Run, kind: VolumeKind, clock: Clock) -> Result<bool, FsError> {
    let mut place = Partition::new(disk, run.first, run.sectors)?;
    if probe::look(&mut place)? != content_of(kind) {
        return Ok(false);
    }
    let mut volume: Box<dyn FileSystem + '_> = match kind {
        VolumeKind::Fat32 => Box::new(Fat32::mount(place, clock)?),
        VolumeKind::Duff => Box::new(Duff::mount(place, clock)?),
    };
    Ok(volume.list("/")?.is_empty())
}

/// How much is brought to a disk or from it in one go. In between somebody can say that it
/// is to stop.
pub(crate) const PIECE: u64 = MIB;
