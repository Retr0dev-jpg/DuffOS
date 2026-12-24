//! A disk that DuffOS was installed on, by the code that does it on a computer
//! (`crates/setup`): with the boot manager, the boot record and the kernel under
//! its own name. What it is installed from is the disk image of the scenario.
//!
//! Nothing here can ask the firmware of a machine that does not run yet. So the
//! record says that the entry in the firmware is still to be made, as where the
//! firmware has refused it.

use std::fs;
use std::path::Path;

use duffos_boot::secure::SecureBoot;
use duffos_fs::block::{BlockDevice, Partition};
use duffos_fs::duff::{self, Duff};
use duffos_fs::fat32::{Clock, Fat32};
use duffos_fs::gpt::Guid;
use duffos_fs::{FileSystem, FsError, Timestamp, VolumeKind};
use duffos_lang::{Say, shown};
use duffos_setup::{FatVolumes, NewVolume, Tools, Volumes, Way, Wish, install, look, plan, survey};

use crate::Result;
use crate::image::MadeFor;

use super::{ImageFile, SYSTEM_PARTITION, Sources, files, new_file, partition_named, windows};

/// When everything on the disk was made.
fn clock() -> Timestamp {
    Timestamp { year: 2026, ..Timestamp::EPOCH }
}

/// What an error of the installation says, in English.
fn english(what: &dyn Say) -> String {
    shown(what).to_string()
}

/// The file systems that this computer can make a volume of the system with.
struct BothVolumes(FatVolumes);

impl Volumes for BothVolumes {
    fn clock(&self) -> Clock {
        self.0.clock()
    }

    fn partition_type(&self, kind: VolumeKind) -> Option<Guid> {
        match kind {
            VolumeKind::Fat32 => self.0.partition_type(kind),
            VolumeKind::Duff => Some(Guid::DUFFOS_DATA),
        }
    }

    fn make(
        &mut self,
        mut disk: &mut dyn BlockDevice,
        new: &NewVolume,
        say: &mut dyn FnMut(u64, u64),
    ) -> std::result::Result<(), FsError> {
        match new.kind {
            VolumeKind::Fat32 => self.0.make(disk, new, say),
            VolumeKind::Duff => {
                let format = duff::Format { label: "DUFFOS", id: new.id, made: clock(), owner: files::FIRST_USER };
                duff::format(&mut disk, &format, say).map_err(|_| FsError::Unsupported("no DuffFS volume can be made there"))
            }
        }
    }

    fn open<'a>(
        &mut self,
        disk: Box<dyn BlockDevice + 'a>,
        kind: VolumeKind,
        mend: bool,
    ) -> std::result::Result<Box<dyn FileSystem + 'a>, FsError> {
        match kind {
            VolumeKind::Fat32 => self.0.open(disk, kind, mend),
            VolumeKind::Duff => Ok(Box::new(Duff::mount(disk, clock)?)),
        }
    }
}

/// Makes the file of such a disk, the further disk with this index, with the volume of
/// the system in the file system that `made_for` names. With
/// `beside_windows` another system is on it already (see `windows.rs`), which
/// keeps everything it has; otherwise DuffOS has the disk for itself.
pub fn make(
    file: &Path,
    index: usize,
    mib: u32,
    made_for: MadeFor,
    beside_windows: bool,
    sources: &impl Sources,
) -> Result<()> {
    if beside_windows {
        windows::make(file, index, mib, &sources.stand_in()?)?;
    } else {
        new_file(file, mib)?;
    }
    let medium = file.with_extension("medium");
    sources.system(&medium, MadeFor::USUAL)?;
    let installed = install_from(&medium, file, index, made_for, beside_windows);
    fs::remove_file(&medium)?;
    installed
}

fn install_from(medium: &Path, file: &Path, index: usize, made_for: MadeFor, beside_windows: bool) -> Result<()> {
    let from = partition_named(medium, SYSTEM_PARTITION)?;
    let volume = Partition::new(ImageFile::open(medium)?, from.first_lba, from.sectors()).map_err(|e| e.to_string())?;
    let mut source = Fat32::mount(volume, clock).map_err(|e| e.to_string())?;
    let versions = FileSystem::list(&mut source, "/System/Versions").map_err(|e| e.to_string())?;
    let version = versions.first().ok_or("the disk image has no version that can be installed")?.name.clone();

    let mut disk = ImageFile::open_to_change(file)?;
    disk.sector_bytes = made_for.sector_bytes;
    let mut volumes = BothVolumes(FatVolumes { clock });
    let view = look(&mut disk, &mut volumes).map_err(|e| e.to_string())?;
    // With everything a scenario has put there.
    let load = survey(&mut source, &version, true).map_err(|why| english(&why))?;
    let way = match view.free.iter().max_by_key(|run| run.sectors) {
        Some(&run) if beside_windows => Way::Beside(run),
        _ => Way::Erase,
    };
    let wish = Wish { way, kind: made_for.file_system, swap: None, others: &[], in_use: &[], secure_boot: SecureBoot::NotOffered };
    let plan = plan(&view, &wish, Some(&load), &volumes).map_err(|why| english(&why))?;

    // No two disks have the same identifiers, and every run makes the same ones.
    let mut made = 0;
    let mut random = || {
        made += 1;
        [0xD0 + index as u8, made, 0x1F, 0x4D, 0x05, 0xFF, 0x1F, 0x4D, 0x80, 0x01, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]
    };
    let mut tools = Tools { volumes: &mut volumes, random: &mut random, firmware: None, say: &mut |_, _, _| {}, stop: &mut || false };
    install(&mut disk, &plan, &mut source, &mut tools).map(drop).map_err(|failed| english(&failed).into())
}
