//! What a scenario does to the boot files of a disk that starts with the boot
//! manager, before the machine starts (`option boot-files`): an update that waits,
//! and what can go wrong with such files.
//!
//! It is done with the code of the system itself, `duffos_boot::volume`, as an
//! update does it.

use std::ops::Range;
use std::path::Path;

use duffos_boot::volume;
use duffos_fs::block::MemoryDisk;
use duffos_fs::fat32::Fat32;
use duffos_fs::{FileSystem, Timestamp};

use crate::Result;

use super::{ImageFile, change_efi_partition, efi_partition};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BootChange {
    /// The kernel with these features is there as an update that waits for the next
    /// start.
    Update(String),
    /// A byte of the record is another one.
    DamagedRecord,
    NoRecord,
    /// The kernel of the version that is used is gone.
    NoKernel,
}

fn clock() -> Timestamp {
    Timestamp { year: 2026, ..Timestamp::EPOCH }
}

/// Shows `take` the EFI partition as a volume, in memory. Returns what is there
/// afterwards.
fn with_volume(bytes: Vec<u8>, take: impl FnOnce(&mut dyn FileSystem) -> Result<()>) -> Result<Vec<u8>> {
    let mut volume = Fat32::mount(MemoryDisk::from_vec(bytes), clock).map_err(|e| e.to_string())?;
    take(&mut volume)?;
    volume.unmount().map_err(|e| e.to_string())?;
    Ok(volume.into_device().into_vec())
}

impl BootChange {
    /// Does it to the disk in the file `image`. `built` gives out the kernel of an
    /// update with its version. Returns which bytes of the disk are others now.
    pub fn apply(
        &self,
        image: &Path,
        built: impl FnOnce(&str) -> Result<(String, Vec<u8>)>,
    ) -> Result<Vec<Range<u64>>> {
        change_efi_partition(image, |bytes| {
            with_volume(bytes, |volume| match self {
                BootChange::Update(features) => {
                    let (version, kernel) = built(features)?;
                    let mut record = volume::read_record(volume).map_err(|e| e.to_string())?;
                    volume::write_kernel(volume, &version, &kernel).map_err(|e| e.to_string())?;
                    if !record.try_version(&version) {
                        return Err(format!("version {version} is no update of the one on {}", image.display()).into());
                    }
                    Ok(volume::write_record(volume, &record).map_err(|e| e.to_string())?)
                }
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
        })
    }
}

/// The sector of a disk that the boot record is in.
pub fn sector_of_record(image: &Path) -> Result<u64> {
    let efi = efi_partition(image)?;
    let bytes = ImageFile::open(image)?.contents(&efi)?;
    let mut first = None;
    with_volume(bytes, |volume| {
        first = volume.runs(volume::RECORD).map_err(|e| e.to_string())?.first().map(|(sector, _)| *sector);
        Ok(())
    })?;
    Ok(efi.first_lba + first.ok_or("the boot record has no place on the disk")?)
}

#[cfg(test)]
mod tests {
    use duffos_boot::record::RecordError;
    use duffos_boot::volume::NoRecord;
    use duffos_fs::block::{BlockDevice, SECTOR_SIZE};
    use duffos_fs::FsError;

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
        let nothing = |_: &str| -> Result<(String, Vec<u8>)> { panic!("no kernel is needed") };
        for (mib, sector_bytes, contents, partition) in [
            (520, 512, Contents::Setup, "EFI System"),
            (580, 4096, Contents::Setup, "EFI System"),
            (700, 512, Contents::WindowsAndSetup, windows::EFI_NAME),
        ] {
            let disk = Temporary::new("setup");
            let image = &disk.0;
            make(image, 0, mib, contents, MadeFor { sector_bytes, ..MadeFor::USUAL }, &Small).unwrap();
            let table = describe(image).unwrap();
            assert!(table.contains("\"DuffOS\" (basic data partition"), "{table}");
            let (record, kernels) = boot_files(image);
            let record = record.unwrap();
            assert_eq!((record.current(), record.is_entry_wanted()), (Some("0.0.1"), true));
            assert_eq!((kernels, record.wait() > 0), (vec!["0.0.1".into()], contents.has_windows()));
            // What the firmware starts without an entry is still that of the other system.
            let without_entry = read_guest_file(image, partition, "/EFI/BOOT/BOOTX64.EFI").unwrap();
            assert_eq!(without_entry == b"plays another system", contents.has_windows());
            // The record is where it says.
            let mut sector = [0; SECTOR_SIZE];
            let mut file = ImageFile::open(image).unwrap();
            file.read(sector_of_record(image).unwrap(), &mut sector).unwrap();
            assert_eq!(sector, record.bytes());

            BootChange::Update("next-version".into())
                .apply(image, |features| Ok((format!("0.0.2-{}", features.len()), b"MZ new".into())))
                .unwrap();
            let (record, kernels) = boot_files(image);
            assert_eq!(record.unwrap().trying(), Some("0.0.2-12"));
            assert_eq!(kernels.len(), 2);
            BootChange::NoKernel.apply(image, nothing).unwrap();
            assert_eq!(boot_files(image).1, ["0.0.2-12"]);
            BootChange::DamagedRecord.apply(image, nothing).unwrap();
            assert_eq!(boot_files(image).0, Err(NoRecord::Contents(RecordError::Checksum)));
            BootChange::NoRecord.apply(image, nothing).unwrap();
            assert_eq!(boot_files(image).0, Err(NoRecord::File(FsError::NotFound)));
        }
    }
}
