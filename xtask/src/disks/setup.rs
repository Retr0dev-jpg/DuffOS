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
use duffos_fs::block::Partition;
use duffos_fs::duff::Duff;
use duffos_fs::fat32::{Fat32, report_text};
use duffos_fs::{FsError, Timestamp, VolumeKind};
use duffos_lang::{Say, shown};
use duffos_setup::{Source, SystemVolumes, Tools, Way, Wish, install, look, plan, survey};

use crate::Result;
use crate::image::MadeFor;

use super::{Encryption, ImageFile, SYSTEM_PARTITION, Sources, encrypted, new_file, partition_named, windows};

/// When everything on the disk was made.
fn clock() -> Timestamp {
    Timestamp { year: 2026, ..Timestamp::EPOCH }
}

/// The file systems of the installation.
pub fn volumes() -> SystemVolumes {
    SystemVolumes { clock, report: |repair| report_text(repair, "", &|text| text) }
}

/// What an error of the installation says, in English.
fn english(what: &dyn Say) -> String {
    shown(what).to_string()
}

/// Makes the file of such a disk, the further disk with this index. With
/// `beside_windows` another system is on it already (see `windows.rs`), which
/// keeps everything it has; otherwise DuffOS has the disk for itself.
/// With an `encryption` the volume is encrypted.
pub fn make(
    file: &Path,
    index: usize,
    mib: u32,
    made_for: MadeFor,
    beside_windows: bool,
    encryption: Encryption<'_>,
    sources: &impl Sources,
) -> Result<()> {
    if beside_windows {
        windows::make(file, index, mib, &sources.stand_in()?)?;
    } else {
        new_file(file, mib)?;
    }
    let medium = file.with_extension("medium");
    sources.system(&medium, MadeFor { file_system: made_for.file_system, ..MadeFor::USUAL })?;
    let installed = install_from(&medium, file, index, made_for, beside_windows, encryption);
    fs::remove_file(&medium)?;
    installed
}

fn install_from(
    medium: &Path,
    file: &Path,
    index: usize,
    made_for: MadeFor,
    beside_windows: bool,
    encryption: Encryption<'_>,
) -> Result<()> {
    let from = partition_named(medium, SYSTEM_PARTITION)?;
    let volume = Partition::new(ImageFile::open(medium)?, from.first_lba, from.sectors()).map_err(|e| e.to_string())?;
    let error = |error: FsError| error.to_string();
    match made_for.file_system {
        VolumeKind::Fat32 => install_volume(&mut Fat32::mount(volume, clock).map_err(error)?, file, index, made_for, beside_windows, encryption),
        VolumeKind::Duff => install_volume(&mut Duff::mount(volume, clock).map_err(error)?, file, index, made_for, beside_windows, encryption),
    }
}

/// Installs the system on the volume `source`.
fn install_volume(
    source: &mut dyn Source,
    file: &Path,
    index: usize,
    made_for: MadeFor,
    beside_windows: bool,
    encryption: Encryption<'_>,
) -> Result<()> {
    let mut volumes = volumes();
    let versions = source.list("/System/Versions").map_err(|e| e.to_string())?;
    let version = versions.first().ok_or("the disk image has no version that can be installed")?.name.clone();

    let mut disk = ImageFile::open_to_change(file)?;
    disk.sector_bytes = made_for.sector_bytes;
    let view = look(&mut disk, &mut volumes).map_err(|e| e.to_string())?;
    // With everything a scenario has put there.
    let load = survey(source, &version, true).map_err(|why| english(&why))?;
    let way = match view.free.iter().max_by_key(|run| run.sectors) {
        Some(&run) if beside_windows => Way::Beside(run),
        _ => Way::Erase,
    };
    let wish = Wish {
        way,
        kind: made_for.file_system,
        swap: None,
        others: &[],
        in_use: &[],
        secure_boot: SecureBoot::NotOffered,
        is_encrypted: encryption.is_some(),
    };
    let plan = plan(&view, &wish, Some(&load), &volumes).map_err(|why| english(&why))?;

    // No two disks have the same identifiers, and every run makes the same ones.
    let mut made = 0;
    let mut random = || {
        made += 1;
        [0xD0 + index as u8, made, 0x1F, 0x4D, 0x05, 0xFF, 0x1F, 0x4D, 0x80, 0x01, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]
    };
    let lock = match (encryption, plan.encrypted_bytes()) {
        (Some((secrets, whose)), Some(bytes)) => Some(encrypted::lock(bytes, SYSTEM_PARTITION, secrets, whose)?),
        _ => None,
    };
    let lock = lock.as_ref();
    let mut tools = Tools { volumes: &mut volumes, random: &mut random, lock, firmware: None, say: &mut |_, _, _| {}, stop: &mut || false };
    install(&mut disk, &plan, source, &mut tools).map(drop).map_err(|failed| english(&failed).into())
}
