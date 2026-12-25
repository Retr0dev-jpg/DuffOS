//! The file systems an installation can make and open.

use alloc::boxed::Box;
use alloc::string::String;

use duffos_fs::block::BlockDevice;
use duffos_fs::duff::{self, Duff};
use duffos_fs::fat32::{self, Clock, Fat32, Repair};
use duffos_fs::findings::Findings;
use duffos_fs::gpt::Guid;
use duffos_fs::{FileSystem, FsError, VolumeKind};

/// What the volume of a system is called.
const LABEL: &str = "DUFFOS";
/// The user that the first folder of a new volume belongs to: the first one there is.
/// Nothing asks for it yet; what is whose goes by the path.
const FIRST_USER: u32 = 1;

/// What a new volume of the system is to be like.
#[derive(Debug, Clone, Copy)]
pub struct NewVolume {
    pub kind: VolumeKind,
    /// Random, to tell the volume from every other.
    pub id: [u8; 16],
    /// Where the volume begins on its disk, in units of 512 bytes.
    pub first_sector: u64,
}

/// The file systems that whoever installs has for the volume of the system.
///
/// The EFI partition always has FAT32, because the firmware reads nothing else.
/// For the volume of the system the plan says which kind it is to be, and
/// everything after the making and the opening goes through [`FileSystem`]. An
/// implementation may put another device between, one that encrypts for example.
pub trait Volumes {
    /// The time that files and volumes are made with.
    fn clock(&self) -> Clock;

    /// The type that a partition with such a volume has in the partition
    /// table; `None` if a volume of this kind cannot be made here.
    fn partition_type(&self, kind: VolumeKind) -> Option<Guid>;

    /// Makes an empty volume that takes the whole of `disk`. `say` is told how
    /// much is written, and how much there is to write.
    fn make(&mut self, disk: &mut dyn BlockDevice, new: &NewVolume, say: &mut dyn FnMut(u64, u64)) -> Result<(), FsError>;

    /// Opens a volume. With `mend` it is checked, whether or not it says that it
    /// needs that: what a power cut has left in disorder is put right first, and
    /// so is what is damaged, as at a start of the system. Where that cannot be
    /// done the volume is refused. Without `mend` it is opened as it is.
    fn open<'a>(
        &mut self,
        disk: Box<dyn BlockDevice + 'a>,
        kind: VolumeKind,
        mend: bool,
    ) -> Result<Box<dyn FileSystem + 'a>, FsError>;
}

/// The file systems that this version of the system has for its volume.
pub struct SystemVolumes {
    pub clock: Clock,
    /// Makes the text of the report that a repair of a FAT32 volume leaves there for
    /// whoever has lost something ([`fat32::report_text`]).
    pub report: fn(&Repair) -> String,
}

impl Volumes for SystemVolumes {
    fn clock(&self) -> Clock {
        self.clock
    }

    fn partition_type(&self, kind: VolumeKind) -> Option<Guid> {
        Some(match kind {
            VolumeKind::Fat32 => Guid::BASIC_DATA,
            // No other system knows it, so none offers to format the partition.
            VolumeKind::Duff => Guid::DUFFOS_DATA,
        })
    }

    fn make(&mut self, disk: &mut dyn BlockDevice, new: &NewVolume, say: &mut dyn FnMut(u64, u64)) -> Result<(), FsError> {
        match new.kind {
            VolumeKind::Fat32 => make_fat32(disk, LABEL, new, self.clock, say),
            VolumeKind::Duff => make_duff(disk, new, self.clock, say),
        }
    }

    fn open<'a>(
        &mut self,
        disk: Box<dyn BlockDevice + 'a>,
        kind: VolumeKind,
        mend: bool,
    ) -> Result<Box<dyn FileSystem + 'a>, FsError> {
        let mut volume: Box<dyn FileSystem + 'a> = match kind {
            VolumeKind::Fat32 => Box::new(Fat32::open(disk, self.clock)?.0),
            VolumeKind::Duff => Box::new(Duff::mount(disk, self.clock)?),
        };
        if mend {
            match volume.inspect(Some(&self.report), &mut |_| {})? {
                Findings::DamagedFat32 { repair: Err(error), .. } => return Err(error),
                found if found.is_damaged() => return Err(FsError::Corrupt("the volume needs a check")),
                _ => {}
            }
        }
        Ok(volume)
    }
}

fn make_duff(
    mut disk: &mut dyn BlockDevice,
    new: &NewVolume,
    clock: Clock,
    say: &mut dyn FnMut(u64, u64),
) -> Result<(), FsError> {
    let format = duff::Format { label: LABEL, id: new.id, made: clock(), owner: FIRST_USER };
    duff::format(&mut disk, &format, say).map_err(|error| match error {
        duff::FormatError::Disk(error) => FsError::Disk(error),
        duff::FormatError::TooSmall => FsError::NoSpace,
        _ => NOT_DONE,
    })
}

/// A volume that cannot be as somebody wishes.
const NOT_DONE: FsError = FsError::Unsupported("its file system does not do this");

pub(crate) fn make_fat32(
    mut disk: &mut dyn BlockDevice,
    label: &str,
    new: &NewVolume,
    clock: Clock,
    say: &mut dyn FnMut(u64, u64),
) -> Result<(), FsError> {
    let [a, b, c, d, ..] = new.id;
    let format = fat32::Format {
        label,
        serial: u32::from_le_bytes([a, b, c, d]),
        hidden_sectors: new.first_sector,
        cluster_bytes: None,
        made: clock(),
    };
    fat32::format(&mut disk, &format, say).map_err(|error| match error {
        fat32::FormatError::Disk(error) => FsError::Disk(error),
        fat32::FormatError::TooSmall => FsError::NoSpace,
        fat32::FormatError::TooLarge | fat32::FormatError::BadLabel | fat32::FormatError::BadClusterSize => NOT_DONE,
    })
}

/// Opens an EFI partition. With `mend` it is checked first, and one that is damaged is
/// refused: it may belong to another system as well, and one of its own is made then.
pub(crate) fn open_fat32<D: BlockDevice>(disk: D, clock: Clock, mend: bool) -> Result<Fat32<D>, FsError> {
    let (mut volume, _) = Fat32::open(disk, clock)?;
    // A volume that was closed can have a damaged table as well. The check goes
    // on with the second copy then; a write before it would spoil that one too.
    if mend && let Some(what) = volume.check()?.damage {
        return Err(FsError::Corrupt(what));
    }
    Ok(volume)
}
