//! The file systems an installation can make and open.

use alloc::boxed::Box;

use duffos_fs::block::BlockDevice;
use duffos_fs::fat32::{self, Clock, Fat32, FormatError};
use duffos_fs::gpt::Guid;
use duffos_fs::{FileSystem, FsError, VolumeKind};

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
    /// a volume that is damaged is refused. Without it nothing is written.
    fn open<'a>(
        &mut self,
        disk: Box<dyn BlockDevice + 'a>,
        kind: VolumeKind,
        mend: bool,
    ) -> Result<Box<dyn FileSystem + 'a>, FsError>;
}

/// FAT32 and nothing else.
pub struct FatVolumes {
    pub clock: Clock,
}

impl Volumes for FatVolumes {
    fn clock(&self) -> Clock {
        self.clock
    }

    fn partition_type(&self, kind: VolumeKind) -> Option<Guid> {
        (kind == VolumeKind::Fat32).then_some(Guid::BASIC_DATA)
    }

    fn make(&mut self, disk: &mut dyn BlockDevice, new: &NewVolume, say: &mut dyn FnMut(u64, u64)) -> Result<(), FsError> {
        only_fat32(new.kind)?;
        make_fat32(disk, "DUFFOS", new, self.clock, say)
    }

    fn open<'a>(
        &mut self,
        disk: Box<dyn BlockDevice + 'a>,
        kind: VolumeKind,
        mend: bool,
    ) -> Result<Box<dyn FileSystem + 'a>, FsError> {
        only_fat32(kind)?;
        Ok(Box::new(open_fat32(disk, self.clock, mend)?))
    }
}

fn only_fat32(kind: VolumeKind) -> Result<(), FsError> {
    if kind == VolumeKind::Fat32 { Ok(()) } else { Err(FsError::Unsupported("not a FAT32 volume")) }
}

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
        FormatError::Disk(error) => FsError::Disk(error),
        FormatError::TooSmall => FsError::NoSpace,
        FormatError::TooLarge | FormatError::BadLabel | FormatError::BadClusterSize => {
            FsError::Unsupported("its file system does not do this")
        }
    })
}

/// Opens a volume with FAT32; see [`Volumes::open`].
pub(crate) fn open_fat32<D: BlockDevice>(disk: D, clock: Clock, mend: bool) -> Result<Fat32<D>, FsError> {
    let (mut volume, _) = Fat32::open(disk, clock)?;
    // A volume that was closed can have a damaged table as well. The check goes
    // on with the second copy then; a write before it would spoil that one too.
    if mend && let Some(what) = volume.check()?.damage {
        return Err(FsError::Corrupt(what));
    }
    Ok(volume)
}
