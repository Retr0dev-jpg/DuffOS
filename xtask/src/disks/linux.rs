//! A disk that another system has divided and lives on, as Linux does it: an EFI
//! partition with its boot programs, a volume with the system, and one with the
//! files of the people who use it. Between the two and behind the second is room
//! that belongs to nobody, so that somebody who installs DuffOS has a choice.
//!
//! None of it is from Linux. The boot programs are the stand-in of
//! `tests/stand-in`, and the volumes have the mark of ext4 at its place and known
//! bytes everywhere else: enough to be taken for that, and to show if somebody has
//! written to them.

use std::path::Path;

use duffos_fs::block::SECTOR_SIZE;
use duffos_fs::gpt::Guid;

use crate::{Result, image};

use super::{Part, divide, files};

/// The disk and its partitions as they are called on the first further disk;
/// each disk has others (see [`super::own_guid`]).
const DISK: Guid = Guid::from_fields(0x4C4E5800, 0x5C50, 0x4D1F, [0x80, 0x01, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
const EFI: Guid = Guid::from_fields(0x4C4E5801, 0x5C50, 0x4D1F, [0x80, 0x02, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
const ROOT: Guid = Guid::from_fields(0x4C4E5802, 0x5C50, 0x4D1F, [0x80, 0x03, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
const HOME: Guid = Guid::from_fields(0x4C4E5803, 0x5C50, 0x4D1F, [0x80, 0x04, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);

/// The type of the partitions that Linux has its files on.
const LINUX_FILES: Guid = Guid::from_fields(0x0FC63DAF, 0x8483, 0x4772, [0x8E, 0x79, 0x3D, 0x69, 0xD8, 0x47, 0x7D, 0xE4]);

/// The sizes in MiB, but for the room between the two volumes.
const EFI_MIB: u64 = 64;
const ROOT_MIB: u64 = 48;
const HOME_MIB: u64 = 24;
/// What the volumes are called.
const ROOT_NAME: &str = "root";
const HOME_NAME: &str = "home";

/// Where the boot programs are: the place the entry in the firmware names, and
/// the one a firmware looks in that has no entry.
const BOOT_PROGRAM: [&str; 2] = ["EFI/ubuntu/shimx64.efi", "EFI/BOOT/BOOTX64.EFI"];
/// What the first of them reads.
const BOOT_MENU: (&str, &[u8]) = ("EFI/ubuntu/grub.cfg", b"search.fs_uuid 0d0ff05d root\nset prefix=($root)'/boot/grub'\n");

/// Makes the file of such a disk of `mib` MiB, the further disk with this index.
/// `stand_in` is the boot program.
pub fn make(file: &Path, index: usize, mib: u32, stand_in: &[u8]) -> Result<()> {
    // Three fifths of what is left lie before the second volume.
    let free = u64::from(mib).saturating_sub(EFI_MIB + ROOT_MIB + HOME_MIB + 2);
    let part = |type_guid, unique_guid, mib, name| Part { type_guid, unique_guid, mib, name };
    let parts = [
        part(Guid::EFI_SYSTEM, EFI, EFI_MIB, "EFI System Partition"),
        part(LINUX_FILES, ROOT, ROOT_MIB, ROOT_NAME),
        part(LINUX_FILES, ROOT, free * 3 / 5, ""),
        part(LINUX_FILES, HOME, HOME_MIB, HOME_NAME),
    ];
    let (mut disk, table) = divide(file, index, mib, DISK, &parts)?;
    let [efi, volumes @ ..] = table.partitions() else {
        return Err("the disk was not divided".into());
    };

    let mut volume = image::format_fat32(efi.sectors(), image::USUAL_SECTOR_BYTES, b"NO NAME    ")?.into_inner();
    files::change(&mut volume, |volume| {
        BOOT_PROGRAM.iter().try_for_each(|path| volume.put(path, stand_in))?;
        volume.put(BOOT_MENU.0, BOOT_MENU.1)
    })?;
    disk.write_changes(efi.first_lba, &volume)?;
    for part in volumes {
        disk.write_changes(part.first_lba, &known_volume(part.sectors(), &part.name))?;
    }
    Ok(())
}

/// A volume in which every sector says which one it is, but for the one with the
/// mark of ext4.
fn known_volume(sectors: u64, name: &str) -> Vec<u8> {
    /// Where the mark is, and what it is: 1080 bytes from the start.
    const MARK: (usize, u16) = (1080, 0xEF53);
    /// The features that only ext4 has: files that are described by their runs.
    const FEATURES: (usize, u32) = (1024 + 96, 0x40);
    let mut volume = Vec::with_capacity(sectors as usize * SECTOR_SIZE);
    for sector in 0..sectors {
        let text = format!("Sector {sector} of what plays the volume {name} of Linux. ");
        volume.extend(text.bytes().cycle().take(SECTOR_SIZE));
    }
    volume[1024..1536].fill(0);
    volume[MARK.0..MARK.0 + 2].copy_from_slice(&MARK.1.to_le_bytes());
    volume[FEATURES.0..FEATURES.0 + 4].copy_from_slice(&FEATURES.1.to_le_bytes());
    volume
}

#[cfg(test)]
mod tests {
    use duffos_fs::Timestamp;
    use duffos_setup::{FatVolumes, System, look};

    use super::super::{ImageFile, describe, read_guest_file, tests::Temporary};
    use super::*;

    #[test]
    fn a_disk_is_divided_the_way_linux_does_it_and_has_free_room_twice() {
        let disk = Temporary::new("linux");
        make(&disk.0, 0, 638, b"plays Linux").unwrap();
        let wanted = "3 partitions\n\
                      1 \"EFI System Partition\" (EFI system partition, 64.0 MiB from sector 2048 on)\n\
                      2 \"root\" (partition of another type, 48.0 MiB from sector 133120 on)\n\
                      3 \"home\" (partition of another type, 24.0 MiB from sector 845824 on)\n\
                      largest free piece: 300.0 MiB";
        assert_eq!(describe(&disk.0).unwrap(), wanted);
        for path in BOOT_PROGRAM {
            assert_eq!(read_guest_file(&disk.0, "EFI System Partition", path).unwrap(), b"plays Linux", "{path}");
        }
        let mut volumes = FatVolumes { clock: || Timestamp::EPOCH };
        let view = look(&mut ImageFile::open(&disk.0).unwrap(), &mut volumes).unwrap();
        assert_eq!((view.closed, view.systems()), (None, [System::Linux].into()));
        assert_eq!(view.free.iter().map(|run| run.bytes() >> 20).collect::<Vec<_>>(), [300, 200]);
    }
}
