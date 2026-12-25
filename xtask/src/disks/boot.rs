//! What a scenario does to the boot files of a disk that starts with the boot
//! manager, before the machine starts (`option boot-files`): an update that waits,
//! and what can go wrong with such files.
//!
//! It is done with the code of the system itself, `duffos_boot::volume` and
//! `duffos_boot::update`, as an update does it.

use std::ops::Range;
use std::path::Path;

use duffos_boot::{update, volume};
use duffos_fs::block::MemoryDisk;
use duffos_fs::duff::Duff;
use duffos_fs::fat32::Fat32;
use duffos_fs::probe::{self, Content};
use duffos_fs::{FileSystem, FsError, Timestamp, WriteMode};
use duffos_pack::versions;

use crate::Result;

use super::{ImageFile, SYSTEM_PARTITION, change_efi_partition, change_partition, efi_partition, partition_named};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BootChange {
    /// The version whose kernel has these features waits for the next start, as an
    /// update leaves it.
    Update(String),
    /// The same, but its programs were not brought.
    UpdateWithoutPrograms(String),
    /// All that belongs to that version is on the volume of the system, and nothing else
    /// has been done.
    Version(String),
    /// A byte of the record is another one.
    DamagedRecord,
    NoRecord,
    /// The kernel of the version that is used is gone.
    NoKernel,
}

/// What an update brings.
pub struct Update {
    pub version: String,
    pub kernel: Vec<u8>,
    /// The files that belong to the version, by their paths on the volume of the system.
    pub files: Vec<(String, Vec<u8>)>,
}

impl Update {
    /// Puts the files on the volume of the system in a disk.
    fn store(&self, image: &Path) -> Result<Vec<Range<u64>>> {
        let root = partition_named(image, SYSTEM_PARTITION)?;
        change_partition(image, &root, |bytes| {
            with_volume(bytes, |volume| {
                for (path, contents) in &self.files {
                    let failed = |e: FsError| format!("{path}: {e}");
                    let folders = path.match_indices('/').skip(1).map(|(end, _)| &path[..end]);
                    for folder in folders {
                        match volume.create_dir(folder) {
                            Ok(()) | Err(FsError::AlreadyExists) => {}
                            Err(error) => return Err(failed(error).into()),
                        }
                    }
                    volume.write(path, contents, WriteMode::Replace).map_err(failed)?;
                }
                Ok(())
            })
        })
    }

    /// Has the next start try it.
    fn enter(&self, volume: &mut dyn FileSystem) -> Result<()> {
        let record = volume::read_record(volume).map_err(|e| e.to_string())?;
        let running = record.current().ok_or("the boot record names no version")?;
        update::enter(volume, running, &self.version, &self.kernel).map_err(|e| format!("version {}: {e}", self.version))?;
        Ok(())
    }
}

fn clock() -> Timestamp {
    Timestamp { year: 2026, ..Timestamp::EPOCH }
}

/// Shows `take` a partition as the volume it is, in memory. Returns what is there
/// afterwards.
fn with_volume(bytes: Vec<u8>, take: impl FnOnce(&mut dyn FileSystem) -> Result<()>) -> Result<Vec<u8>> {
    let mut disk = MemoryDisk::from_vec(bytes);
    if probe::look(&mut disk).map_err(|e| e.to_string())? == Content::Duff {
        let mut volume = Duff::mount(disk, clock).map_err(|e| e.to_string())?;
        take(&mut volume)?;
        volume.unmount().map_err(|e| e.to_string())?;
        return Ok(volume.into_device().into_vec());
    }
    let mut volume = Fat32::mount(disk, clock).map_err(|e| e.to_string())?;
    take(&mut volume)?;
    volume.unmount().map_err(|e| e.to_string())?;
    Ok(volume.into_device().into_vec())
}

impl BootChange {
    /// The features of the kernel of the version it brings, if it does.
    pub fn features(&self) -> Option<&str> {
        match self {
            BootChange::Update(features) | BootChange::UpdateWithoutPrograms(features) | BootChange::Version(features) => {
                Some(features)
            }
            BootChange::DamagedRecord | BootChange::NoRecord | BootChange::NoKernel => None,
        }
    }

    /// Does it to the disk in the file `image`. `built` gives out an update. Returns
    /// which bytes of the disk are others now.
    pub fn apply(&self, image: &Path, built: impl FnOnce(&str) -> Result<Update>) -> Result<Vec<Range<u64>>> {
        let mut changed = Vec::new();
        if let Some(features) = self.features() {
            let mut update = built(features)?;
            if matches!(self, BootChange::UpdateWithoutPrograms(_)) {
                let programs = format!("{}/", versions::kept(&update.version, versions::PROGRAMS));
                update.files.retain(|(path, _)| !path.starts_with(&programs));
            }
            changed = update.store(image)?;
            if !matches!(self, BootChange::Version(_)) {
                changed.extend(change_efi_partition(image, |bytes| with_volume(bytes, |volume| update.enter(volume)))?);
            }
        }
        changed.extend(change_efi_partition(image, |bytes| {
            with_volume(bytes, |volume| match self {
                BootChange::Update(_) | BootChange::UpdateWithoutPrograms(_) | BootChange::Version(_) => Ok(()),
                BootChange::DamagedRecord => {
                    // It is in the version that is used.
                    Ok(volume.overwrite(volume::RECORD, 40, b"?").map_err(|e| e.to_string())?)
                }
                BootChange::NoRecord => Ok(volume.remove(volume::RECORD).map_err(|e| e.to_string())?),
                BootChange::NoKernel => {
                    let record = volume::read_record(volume).map_err(|e| e.to_string())?;
                    let version = record.current().ok_or("the boot record names no version")?;
                    Ok(volume.remove(&volume::kernel_path(version)).map_err(|e| e.to_string())?)
                }
            })
        })?);
        Ok(changed)
    }
}

/// The first sector of a disk that a file on its EFI partition is in: the boot record, or
/// the settings for the start.
pub fn sector_of(image: &Path, file: &str) -> Result<u64> {
    let efi = efi_partition(image)?;
    let bytes = ImageFile::open(image)?.contents(&efi)?;
    let mut first = None;
    with_volume(bytes, |volume| {
        first = volume.runs(file).map_err(|e| format!("{file}: {e}"))?.first().map(|(sector, _)| *sector);
        Ok(())
    })?;
    Ok(efi.first_lba + first.ok_or_else(|| format!("{file} has no place on the disk"))?)
}

#[cfg(test)]
mod tests {
    use duffos_boot::record::RecordError;
    use duffos_boot::volume::NoRecord;
    use duffos_fs::VolumeKind;
    use duffos_fs::block::{BlockDevice, SECTOR_SIZE};

    use crate::image::MadeFor;

    use super::super::tests::{Small, Temporary};
    use super::super::{Contents, describe, make, read_guest_file, windows};
    use super::*;

    fn boot_files(image: &Path) -> (std::result::Result<duffos_boot::record::Record, NoRecord>, Vec<String>) {
        let efi = efi_partition(image).unwrap();
        let bytes = ImageFile::open(image).unwrap().contents(&efi).unwrap();
        let mut found = None;
        with_volume(bytes, |volume| {
            found = Some((volume::read_record(volume), volume::kernels(volume).unwrap()));
            Ok(())
        })
        .unwrap();
        found.unwrap()
    }

    #[test]
    fn a_disk_is_set_up_and_its_boot_files_are_changed() {
        let nothing = |_: &str| -> Result<Update> { panic!("no kernel is needed") };
        let update = |features: &str| {
            let version = format!("0.0.2-{}", features.len());
            let files = ["Apps/version.txt", "Languages/it/common.txt", "kernel.efi"];
            let files = files.map(|name| (format!("/System/Versions/{version}/{name}"), name.as_bytes().to_vec()));
            Ok(Update { version, kernel: b"MZ new".into(), files: files.into() })
        };
        for (mib, sector_bytes, file_system, contents, partition) in [
            (520, 512, VolumeKind::Fat32, Contents::Setup, "EFI System"),
            (580, 4096, VolumeKind::Fat32, Contents::Setup, "EFI System"),
            (520, 512, VolumeKind::Duff, Contents::Setup, "EFI System"),
            (700, 512, VolumeKind::Fat32, Contents::WindowsAndSetup, windows::EFI_NAME),
        ] {
            let disk = Temporary::new("setup");
            let image = &disk.0;
            make(image, 0, mib, &contents, MadeFor { sector_bytes, file_system }, &Small).unwrap();
            let table = describe(image).unwrap();
            let kind = if file_system == VolumeKind::Duff { "DuffOS data" } else { "basic data" };
            assert!(table.contains(&format!("\"DuffOS\" ({kind} partition")), "{table}");
            let (record, kernels) = boot_files(image);
            let record = record.unwrap();
            assert_eq!((record.current(), record.is_entry_wanted()), (Some("0.0.1"), true));
            assert_eq!((kernels, record.wait() > 0), (vec!["0.0.1".into()], contents.has_other_system()));
            // What the firmware starts without an entry is still that of the other system.
            let without_entry = read_guest_file(image, partition, "/EFI/BOOT/BOOTX64.EFI").unwrap();
            assert_eq!(without_entry == b"plays another system", contents.has_other_system());
            // The record is where it says.
            let mut sector = [0; SECTOR_SIZE];
            let mut file = ImageFile::open(image).unwrap();
            file.read(sector_of(image, volume::RECORD).unwrap(), &mut sector).unwrap();
            assert_eq!(sector, record.bytes());

            BootChange::Version("next".into()).apply(image, update).unwrap();
            assert_eq!(boot_files(image).0.unwrap().trying(), None);
            for (change, version, has_programs) in [
                (BootChange::Update("next-version".into()), "0.0.2-12", true),
                (BootChange::UpdateWithoutPrograms("next-version,".into()), "0.0.2-13", false),
                (BootChange::Update("next-version".into()), "0.0.2-12", true),
            ] {
                change.apply(image, update).unwrap();
                let (record, kernels) = boot_files(image);
                assert_eq!(record.unwrap().trying(), Some(version));
                assert_eq!(kernels.len(), 2);
                let kept = |name: &str| read_guest_file(image, SYSTEM_PARTITION, &format!("/System/Versions/{version}/{name}"));
                assert_eq!(kept("Languages/it/common.txt").unwrap(), b"Languages/it/common.txt");
                assert_eq!(kept("Apps/version.txt").is_ok(), has_programs);
            }
            BootChange::NoKernel.apply(image, nothing).unwrap();
            assert_eq!(boot_files(image).1, ["0.0.2-12"]);
            BootChange::DamagedRecord.apply(image, nothing).unwrap();
            assert_eq!(boot_files(image).0, Err(NoRecord::Contents(RecordError::Checksum)));
            BootChange::NoRecord.apply(image, nothing).unwrap();
            assert_eq!(boot_files(image).0, Err(NoRecord::File(FsError::NotFound)));
        }
    }
}
