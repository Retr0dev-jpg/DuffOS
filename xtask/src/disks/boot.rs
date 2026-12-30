//! What a scenario does to the boot files of a disk that starts with the boot
//! manager, before the machine starts (`option boot-files`): an update that waits,
//! and what can go wrong with such files.
//!
//! It is done with the code of the system itself, `duffos_boot::volume` and
//! `duffos_boot::update`, as an update does it.

use std::ops::Range;
use std::path::Path;

use duffos_boot::record::{Choice, Record};
use duffos_boot::{update, volume};
use duffos_fs::block::{MemoryDisk, SECTOR_SIZE};
use duffos_fs::duff::Duff;
use duffos_fs::fat32::Fat32;
use duffos_fs::probe::{self, Content};
use duffos_fs::{FileSystem, FsError, Timestamp, WriteMode};
use duffos_pack::versions;

use crate::Result;

use super::{ImageFile, SYSTEM_PARTITION, change_efi_partition, change_partition, damage, efi_partition, partition_named};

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
    /// There is a version that was used before, as after an update: the kernel that is there
    /// once more, under the number [`OLDER`], and of its programs the file that says whose
    /// they are. It is there to be gone back to and to make room, not to be started.
    Before,
    /// The same, and the table of the EFI partition says that nothing is where the kernel of that
    /// version begins: it is damaged, and everything the next start needs is there all the same.
    DamagedBefore,
    /// The version that is used has taken the place of one from before DuffFS, whose kernel
    /// is still there to go back to.
    OlderBefore,
    /// So many bytes are free on the EFI partition: the rest is a file of somebody else.
    LittleRoom(u64),
    /// So many bytes are free on the volume of the system: the rest is a file of the user.
    NearlyFull(u64),
}

/// The version that [`BootChange::Before`] and those after it put there. It
/// knows nothing of DuffFS.
const OLDER: &str = "0.5.0";
/// The files that take the room on the EFI partition and on the volume of the system.
const OF_SOMEBODY_ELSE: &str = "/EFI/OTHER/BACKUP.BIN";
const OF_THE_USER: &str = "/Home/full.bin";

/// What an update brings.
pub struct Update {
    pub version: String,
    pub kernel: Vec<u8>,
    /// The files that belong to the version, by their paths on the volume of the system.
    pub files: Vec<(String, Vec<u8>)>,
}

impl Update {
    /// Has the next start try it.
    fn enter(&self, volume: &mut dyn FileSystem) -> Result<()> {
        let record = volume::read_record(volume).map_err(|e| e.to_string())?;
        let running = record.current().ok_or("the boot record names no version")?;
        update::enter(volume, running, &self.version, &self.kernel).map_err(|e| format!("version {}: {e}", self.version))?;
        Ok(())
    }
}

/// Changes the volume of the system in a disk.
fn change_root(image: &Path, change: impl FnOnce(&mut dyn FileSystem) -> Result<()>) -> Result<Vec<Range<u64>>> {
    let root = partition_named(image, SYSTEM_PARTITION)?;
    change_partition(image, &root, |bytes| with_volume(bytes, change))
}

/// Puts files on the volume of the system in a disk.
fn store(image: &Path, files: &[(String, Vec<u8>)]) -> Result<Vec<Range<u64>>> {
    change_root(image, |volume| {
        for (path, contents) in files {
            create_folders(volume, path)?;
            volume.write(path, contents, WriteMode::Replace).map_err(|e| format!("{path}: {e}"))?;
        }
        Ok(())
    })
}

/// Writes zeros to the file `path` until only `left` bytes are free.
fn fill(volume: &mut dyn FileSystem, path: &str, left: u64) -> Result<()> {
    let failed = |e: FsError| format!("{path}: {e}");
    create_folders(volume, path)?;
    let free = volume.info().map_err(failed)?.free_bytes;
    let mut missing = free.checked_sub(left).ok_or_else(|| format!("there are only {free} bytes free"))?;
    let zeros = vec![0; 1024 * 1024];
    while missing > 0 {
        let piece = missing.min(zeros.len() as u64);
        volume.write(path, &zeros[..piece as usize], WriteMode::Append).map_err(failed)?;
        missing -= piece;
    }
    Ok(())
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

/// Makes the folders that the file at `path` lies in.
fn create_folders(volume: &mut dyn FileSystem, path: &str) -> Result<()> {
    for (end, _) in path.match_indices('/').skip(1) {
        match volume.create_dir(&path[..end]) {
            Ok(()) | Err(FsError::AlreadyExists) => {}
            Err(error) => return Err(format!("{path}: {error}").into()),
        }
    }
    Ok(())
}

/// Has the boot record name a version before the one that is used, with a kernel. The record
/// says so as it does after an update from the one that is used to that one, and back again.
fn add_version_before(volume: &mut dyn FileSystem) -> Result<()> {
    let mut record = volume::read_record(volume).map_err(|e| e.to_string())?;
    let used = volume::kernel_path(record.current().ok_or("the boot record names no version")?);
    let size = volume.metadata(&used).map_err(|e| e.to_string())?.size;
    let mut kernel = vec![0; size as usize];
    volume.read_at(&used, 0, &mut kernel).map_err(|e| e.to_string())?;
    volume::write_kernel(volume, OLDER, &kernel).map_err(|e| format!("{e:?}"))?;
    let kernels = volume::kernels(volume).map_err(|e| e.to_string())?;
    let is_used = record.try_version(OLDER) && {
        record.choose(&Choice::Normal, &kernels);
        record.started_well(OLDER, false, None)
    };
    if !is_used || !record.go_back(&kernels) {
        return Err(format!("the boot record does not take the version {OLDER}").into());
    }
    Ok(volume::write_record(volume, &record).map_err(|e| e.to_string())?)
}

impl BootChange {
    /// The features of the kernel of the version it brings, if it does.
    pub fn features(&self) -> Option<&str> {
        match self {
            BootChange::Update(features) | BootChange::UpdateWithoutPrograms(features) | BootChange::Version(features) => {
                Some(features)
            }
            BootChange::DamagedRecord
            | BootChange::NoRecord
            | BootChange::NoKernel
            | BootChange::Before
            | BootChange::DamagedBefore
            | BootChange::OlderBefore
            | BootChange::LittleRoom(_)
            | BootChange::NearlyFull(_) => None,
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
            changed = store(image, &update.files)?;
            if !matches!(self, BootChange::Version(_)) {
                changed.extend(change_efi_partition(image, |bytes| with_volume(bytes, |volume| update.enter(volume)))?);
            }
        }
        match self {
            BootChange::Before | BootChange::DamagedBefore => {
                let whose = format!("{}/{}", versions::kept(OLDER, versions::PROGRAMS), versions::VERSION_FILE);
                changed = store(image, &[(whose, versions::version_text(OLDER).into())])?;
            }
            BootChange::NearlyFull(left) => return change_root(image, |volume| fill(volume, OF_THE_USER, *left)),
            _ => {}
        }
        changed.extend(change_efi_partition(image, |bytes| {
            with_volume(bytes, |volume| match self {
                BootChange::Update(_)
                | BootChange::UpdateWithoutPrograms(_)
                | BootChange::Version(_)
                | BootChange::NearlyFull(_) => Ok(()),
                BootChange::DamagedRecord => {
                    // It is in the version that is used.
                    Ok(volume.overwrite(volume::RECORD, 40, b"?").map_err(|e| e.to_string())?)
                }
                BootChange::NoRecord => Ok(volume.remove(volume::RECORD).map_err(|e| e.to_string())?),
                BootChange::NoKernel => {
                    let kernel = used_kernel(volume)?;
                    Ok(volume.remove(&kernel).map_err(|e| e.to_string())?)
                }
                BootChange::Before | BootChange::DamagedBefore => add_version_before(volume),
                BootChange::OlderBefore => put_older_before(volume),
                BootChange::LittleRoom(left) => fill(volume, OF_SOMEBODY_ELSE, *left),
            })
        })?);
        if *self == BootChange::DamagedBefore {
            changed.extend(change_efi_partition(image, |bytes| {
                let mut first = 0;
                let bytes = with_volume(bytes, |volume| {
                    let runs = volume.runs(&volume::kernel_path(OLDER)).map_err(|e| e.to_string())?;
                    first = runs.first().ok_or("the kernel has no place on the disk")?.0;
                    Ok(())
                })?;
                damage::give_up_a_file(bytes, first)
            })?);
        }
        Ok(changed)
    }
}

/// Makes the record one that an update from [`OLDER`] has left. What the installation has
/// said there of the volume of the system stays. Nobody starts that kernel, so it is a copy
/// of the one there is.
fn put_older_before(volume: &mut dyn FileSystem) -> Result<()> {
    let installed = volume::read_record(volume).map_err(|e| e.to_string())?;
    let (Some(version), Some(root)) = (installed.current(), installed.root()) else {
        return Err("the boot record names no version or no volume".into());
    };
    let mut kernel = vec![0; volume.metadata(&volume::kernel_path(version)).map_err(|e| e.to_string())?.size as usize];
    volume.read_at(&volume::kernel_path(version), 0, &mut kernel).map_err(|e| e.to_string())?;
    volume::write_kernel(volume, OLDER, &kernel).map_err(|e| e.to_string())?;

    let mut record = Record::new(OLDER, root).ok_or("that is no version")?;
    record.try_version(version);
    record.next(false, &volume::kernels(volume).map_err(|e| e.to_string())?);
    record.started_well(version, false, Some(OLDER));
    let text = installed.bytes();
    if let Some(oldest) = String::from_utf8_lossy(&text).lines().find_map(|line| line.strip_prefix("oldest = ")) {
        record.root_needs(oldest);
    }
    Ok(volume::write_record(volume, &record).map_err(|e| e.to_string())?)
}

/// The kernel of the version that is used, on the EFI partition.
fn used_kernel(volume: &mut dyn FileSystem) -> Result<String> {
    let record = volume::read_record(volume).map_err(|e| e.to_string())?;
    Ok(volume::kernel_path(record.current().ok_or("the boot record names no version")?))
}

/// The first sector of a disk that a file on its EFI partition is in: the boot record, or
/// the settings for the start.
pub fn sector_of(image: &Path, file: &str) -> Result<u64> {
    sector_in(image, |_| Ok(file.into()), |_| 0)
}

/// One in the middle of the kernel of the version that is used. The firmware reads more
/// than it is asked for, so one at its beginning or its end would hide other files too.
pub fn sector_of_used_kernel(image: &Path) -> Result<u64> {
    sector_in(image, used_kernel, |sectors| sectors / 2)
}

/// The sector of a disk with a certain one of a file on its EFI partition. `which` is told
/// how many the file has.
fn sector_in(
    image: &Path,
    file: impl FnOnce(&mut dyn FileSystem) -> Result<String>,
    which: impl FnOnce(u64) -> u64,
) -> Result<u64> {
    let efi = efi_partition(image)?;
    let bytes = ImageFile::open(image)?.contents(&efi)?;
    let (mut runs, mut left, mut name) = (Vec::new(), 0, String::new());
    with_volume(bytes, |volume| {
        name = file(volume)?;
        runs = volume.runs(&name).map_err(|e| format!("{name}: {e}"))?;
        left = which(volume.metadata(&name).map_err(|e| format!("{name}: {e}"))?.size.div_ceil(SECTOR_SIZE as u64));
        Ok(())
    })?;
    for (first, sectors) in runs {
        let sectors = u64::from(sectors);
        if left < sectors {
            return Ok(efi.first_lba + first + left);
        }
        left -= sectors;
    }
    Err(format!("{name} has no place on the disk").into())
}

#[cfg(test)]
mod tests {
    use duffos_boot::record::RecordError;
    use duffos_boot::volume::NoRecord;
    use duffos_fs::VolumeKind;
    use duffos_fs::block::BlockDevice;

    use crate::image::MadeFor;

    use super::super::tests::{Small, Temporary};
    use super::super::{Contents, Secrets, describe, make, read_guest_file, windows};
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
            (520, 512, VolumeKind::Duff, Contents::Setup, "EFI System"),
            (580, 4096, VolumeKind::Duff, Contents::Setup, "EFI System"),
            (520, 512, VolumeKind::Fat32, Contents::Setup, "EFI System"),
            (700, 512, VolumeKind::Duff, Contents::WindowsAndSetup, windows::EFI_NAME),
        ] {
            let disk = Temporary::new("setup");
            let image = &disk.0;
            make(image, 0, mib, &contents, MadeFor { sector_bytes, file_system, ..MadeFor::USUAL }, None, &Small).unwrap();
            let table = describe(image).unwrap();
            let is_on_duff = file_system == VolumeKind::Duff;
            let kind = if is_on_duff { "DuffOS data" } else { "basic data" };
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
            BootChange::Before.apply(image, nothing).unwrap();
            let (with_before, kernels) = boot_files(image);
            let with_before = with_before.unwrap();
            assert_eq!((with_before.current(), with_before.version_before(&kernels)), (Some("0.0.1"), Some(OLDER)));
            assert_eq!((with_before.root(), with_before.is_entry_wanted()), (record.root(), true));
            assert_eq!(read_guest_file(image, SYSTEM_PARTITION, "/System/Versions/0.5.0/Apps/version.txt").unwrap(), b"0.5.0\n");
            // The same with a kernel that is damaged: nobody needs it, and the volume does not say so.
            let damaged = Temporary::new("setup-damaged");
            std::fs::copy(image, &damaged.0).unwrap();
            BootChange::DamagedBefore.apply(&damaged.0, nothing).unwrap();
            let (record, kernels) = boot_files(&damaged.0);
            assert_eq!(record.unwrap().version_before(&kernels), Some(OLDER));
            let efi = efi_partition(&damaged.0).unwrap();
            let bytes = ImageFile::open(&damaged.0).unwrap().contents(&efi).unwrap();
            let mut volume = Fat32::mount(MemoryDisk::from_vec(bytes), clock).unwrap();
            assert!(!volume.was_dirty() && volume.look(&mut |_| {}).unwrap().damage.is_some());
            BootChange::LittleRoom(200_000).apply(image, nothing).unwrap();
            BootChange::NearlyFull(400_000).apply(image, nothing).unwrap();
            let volumes = [(efi_partition(image).unwrap(), 200_000), (partition_named(image, SYSTEM_PARTITION).unwrap(), 400_000)];
            for (partition, left) in volumes {
                with_volume(ImageFile::open(image).unwrap().contents(&partition).unwrap(), |volume| {
                    // What the volume writes down about the file takes a little as well.
                    let free = volume.info().unwrap().free_bytes;
                    assert!((left - 32_768..=left).contains(&free), "{free} of {left}");
                    Ok(())
                })
                .unwrap();
            }
            BootChange::OlderBefore.apply(image, nothing).unwrap();
            let (record, kernels) = boot_files(image);
            let record = record.unwrap();
            assert_eq!((record.current(), record.previous()), (Some("0.0.1"), Some(OLDER)));
            assert!(kernels.contains(&OLDER.into()));
            // What the volume needs is said there still.
            assert_eq!(String::from_utf8_lossy(&record.bytes()).contains("\noldest = 0.0.1\n"), is_on_duff);
            let mut sector = vec![0; SECTOR_SIZE];
            file.read(sector_of_used_kernel(image).unwrap(), &mut sector).unwrap();
            let kernel = read_guest_file(image, partition, &volume::kernel_path("0.0.1")).unwrap();
            let mut pieces = kernel.chunks(SECTOR_SIZE).map(|piece| [piece, &[0; SECTOR_SIZE][piece.len()..]].concat());
            assert!(pieces.any(|piece| piece == sector));
            BootChange::NoKernel.apply(image, nothing).unwrap();
            assert_eq!((boot_files(image).1.contains(&"0.0.1".into()), boot_files(image).1.len()), (false, 2));
            assert!(sector_of_used_kernel(image).is_err());
            BootChange::DamagedRecord.apply(image, nothing).unwrap();
            assert_eq!(boot_files(image).0, Err(NoRecord::Contents(RecordError::Checksum)));
            BootChange::NoRecord.apply(image, nothing).unwrap();
            assert_eq!(boot_files(image).0, Err(NoRecord::File(FsError::NotFound)));
        }
    }

    #[test]
    fn an_encrypted_disk_is_set_up_and_its_boot_files_are_changed() {
        let secrets = Secrets { password: "Quark-7-Zebra".into(), recovery_key: None, password_mib: None };
        for (mib, sector_bytes) in [(520, 512), (580, 4096)] {
            let disk = Temporary::new("setup-encrypted");
            let image = &disk.0;
            let made_for = MadeFor { sector_bytes, ..MadeFor::USUAL };
            make(image, 0, mib, &Contents::Setup, made_for, Some((&secrets, None)), &Small).unwrap();
            let table = describe(image).unwrap();
            assert!(table.contains("\"DuffOS\" (DuffOS data partition"), "{table}");
            // The files of the update go into the encrypted volume, and the others beside it.
            let update = |features: &str| {
                let files = [("/System/Versions/0.0.2/Apps/version.txt".into(), features.as_bytes().to_vec())];
                Ok(Update { version: "0.0.2".into(), kernel: b"MZ new".into(), files: files.into() })
            };
            BootChange::Update("next-version".into()).apply(image, update).unwrap();
            assert_eq!(boot_files(image).0.unwrap().trying(), Some("0.0.2"));
            let kept = read_guest_file(image, SYSTEM_PARTITION, "/System/Versions/0.0.2/Apps/version.txt").unwrap();
            assert_eq!(kept, b"next-version");
            let raw = std::fs::read(image).unwrap();
            assert!(!raw.windows(kept.len()).any(|bytes| bytes == kept), "a file of the volume can be read");
        }
    }
}
