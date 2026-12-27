//! A disk that another system has divided and lives on, as Windows does it:
//! an EFI partition with its boot program, a small one that is only reserved,
//! its volume, and room behind it that belongs to nobody.
//!
//! None of it is from Windows. The boot program is the stand-in of
//! `tests/stand-in`, and the volume has the mark of NTFS in its first and its
//! last sector and known bytes between them: enough to be taken for one, and
//! to show if somebody has written to it.

use std::ops::Range;
use std::path::Path;

use duffos_fs::block::{BlockDevice, SECTOR_SIZE};
use duffos_fs::gpt::{GptPartition, Guid};

use crate::{Result, image};

use super::{ImageFile, Part, SYSTEM_PARTITION, divide, files, partition_named};

/// The disk and its partitions as they are called on the first further disk;
/// each disk has others (see [`own_guid`]).
const DISK: Guid = Guid::from_fields(0x57494E00, 0x5C50, 0x4D1F, [0x80, 0x01, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
const EFI: Guid = Guid::from_fields(0x57494E01, 0x5C50, 0x4D1F, [0x80, 0x02, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
const RESERVED: Guid = Guid::from_fields(0x57494E02, 0x5C50, 0x4D1F, [0x80, 0x03, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
const VOLUME: Guid = Guid::from_fields(0x57494E03, 0x5C50, 0x4D1F, [0x80, 0x04, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);

/// The type of the partition that Windows keeps for itself on every disk.
const MICROSOFT_RESERVED: Guid =
    Guid::from_fields(0xE3C9E316, 0x0B5C, 0x4DB8, [0x81, 0x7D, 0xF9, 0x2D, 0xF0, 0x02, 0x15, 0xAE]);
/// The type of the partition with the volumes of a dynamic disk.
const DYNAMIC_DATA: Guid =
    Guid::from_fields(0xAF9B60A0, 0x1431, 0x4F62, [0xBC, 0x68, 0x33, 0x11, 0x71, 0x4A, 0x69, 0xAD]);

/// What the EFI partition is called.
pub const EFI_NAME: &str = "EFI system partition";

/// The partitions with the names and, but for the volume, the sizes that the
/// setup of Windows gives them: type, identifier, MiB, name.
const PARTITIONS: [(Guid, Guid, u64, &str); 3] = [
    (Guid::EFI_SYSTEM, EFI, 100, EFI_NAME),
    (MICROSOFT_RESERVED, RESERVED, 16, "Microsoft reserved partition"),
    (Guid::BASIC_DATA, VOLUME, 32, "Basic data partition"),
];

/// Where the boot program is: the place the entry in the firmware names, and
/// the one a firmware looks in that has no entry.
const BOOT_PROGRAM: [&str; 2] = ["EFI/Microsoft/Boot/bootmgfw.efi", "EFI/BOOT/BOOTX64.EFI"];

/// What is special about such a disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Usual,
    /// Its volume is encrypted with BitLocker.
    Encrypted,
    /// It is a dynamic disk, whose volumes can be on several.
    Dynamic,
    /// Both copies of its partition table are damaged: the sums say so.
    Damaged,
}

/// Makes the file of such a disk of `mib` MiB, the further disk with this
/// index. `stand_in` is the boot program.
pub fn make(file: &Path, index: usize, mib: u32, stand_in: &[u8]) -> Result<()> {
    make_with(State::Usual, file, index, mib, stand_in)
}

/// The same with something special about it.
pub fn make_with(state: State, file: &Path, index: usize, mib: u32, stand_in: &[u8]) -> Result<()> {
    let kind = |type_guid| match state {
        State::Dynamic if type_guid == Guid::BASIC_DATA => DYNAMIC_DATA,
        _ => type_guid,
    };
    let parts = PARTITIONS.map(|(type_guid, unique_guid, mib, name)| Part { type_guid: kind(type_guid), unique_guid, mib, name });
    let (mut disk, table) = divide(file, index, mib, DISK, &parts)?;

    let (efi, volume) = (&table.partitions()[0], &table.partitions()[2]);
    disk.write_changes(efi.first_lba, &boot_volume(efi.sectors(), stand_in)?)?;
    disk.write_changes(volume.first_lba, &known_volume(volume, state == State::Encrypted))?;
    if state == State::Damaged {
        // The number of entries, in the header at the start and in the one at the end.
        for header in [1, disk.sectors - 1] {
            let mut sector = [0; SECTOR_SIZE];
            disk.read(header, &mut sector).map_err(|e| e.to_string())?;
            sector[80] ^= 0xFF;
            disk.write_changes(header, &sector)?;
        }
    }
    Ok(())
}

/// The EFI partition: FAT32, with the boot program in both of its places.
fn boot_volume(sectors: u64, stand_in: &[u8]) -> Result<Vec<u8>> {
    let mut volume = image::format_fat32(sectors, image::USUAL_SECTOR_BYTES, b"SYSTEM     ")?.into_inner();
    files::change(&mut volume, |volume| BOOT_PROGRAM.iter().try_for_each(|path| volume.put(path, stand_in)))?;
    Ok(volume)
}

/// The volume: every sector says which one it is, but for the first and the
/// last, which are those of NTFS, or of a volume that BitLocker has encrypted.
fn known_volume(partition: &GptPartition, is_encrypted: bool) -> Vec<u8> {
    let sectors = partition.sectors();
    let mut volume = Vec::with_capacity(sectors as usize * SECTOR_SIZE);
    for sector in 0..sectors {
        let text = format!("Sector {sector} of what plays the volume of Windows. ");
        volume.extend(text.bytes().cycle().take(SECTOR_SIZE));
    }
    let mut boot_sector = ntfs_boot_sector(partition);
    if is_encrypted {
        boot_sector[3..11].copy_from_slice(b"-FVE-FS-");
    }
    volume[..SECTOR_SIZE].copy_from_slice(&boot_sector);
    let last = volume.len() - SECTOR_SIZE;
    volume[last..].copy_from_slice(&boot_sector);
    volume
}

/// Has the partition of the system on the disk `image` begin and end as a volume of Windows does,
/// as if somebody had formatted it there by mistake. What Windows writes between the two is left
/// out. Returns which bytes of the disk are others now.
pub fn format_over(image: &Path) -> Result<Vec<Range<u64>>> {
    let partition = partition_named(image, SYSTEM_PARTITION)?;
    let boot_sector = ntfs_boot_sector(&partition);
    let mut disk = ImageFile::open_to_change(image)?;
    [partition.first_lba, partition.last_lba].into_iter().try_fold(Vec::new(), |mut changed, sector| {
        changed.extend(disk.write_changes(sector, &boot_sector)?);
        Ok(changed)
    })
}

/// The first sector of an NTFS volume, as far as it describes the volume.
fn ntfs_boot_sector(partition: &GptPartition) -> [u8; SECTOR_SIZE] {
    /// Sectors in a cluster of 4 KiB, which is what volumes of up to 16 TiB
    /// have.
    const CLUSTER: u64 = 8;
    let mut sector = [0; SECTOR_SIZE];
    let mut put = |at: usize, bytes: &[u8]| sector[at..at + bytes.len()].copy_from_slice(bytes);
    // A jump over what follows, and the name.
    put(0, &[0xEB, 0x52, 0x90]);
    put(3, b"NTFS    ");
    put(11, &(SECTOR_SIZE as u16).to_le_bytes());
    put(13, &[CLUSTER as u8]);
    // A fixed disk.
    put(21, &[0xF8]);
    put(28, &(partition.first_lba as u32).to_le_bytes());
    // The last sector, with the copy of this one, does not count.
    put(40, &(partition.sectors() - 1).to_le_bytes());
    // The clusters with the two copies of the table of the files.
    put(48, &(partition.sectors() / CLUSTER / 3).to_le_bytes());
    put(56, &2u64.to_le_bytes());
    // The number of the volume.
    put(72, &0x5744_5546_464F_5301u64.to_le_bytes());
    put(510, &[0x55, 0xAA]);
    sector
}

#[cfg(test)]
mod tests {
    use duffos_fs::block::MemoryDisk;
    use duffos_fs::probe::{self, Content};
    use duffos_setup::Closed;

    use super::super::{describe, read_guest_file, setup, tests::Temporary};
    use super::*;

    #[test]
    fn a_disk_of_another_system_is_divided_the_way_windows_does_it() {
        let disk = Temporary::new("windows");
        make(&disk.0, 0, 200, b"plays Windows").unwrap();
        let wanted = "3 partitions\n\
                      1 \"EFI system partition\" (EFI system partition, 100.0 MiB from sector 2048 on)\n\
                      2 \"Microsoft reserved partition\" (partition of another type, 16.0 MiB from sector 206848 on)\n\
                      3 \"Basic data partition\" (basic data partition, 32.0 MiB from sector 239616 on)\n\
                      largest free piece: 51.0 MiB";
        assert_eq!(describe(&disk.0).unwrap(), wanted);
        for path in BOOT_PROGRAM {
            assert_eq!(read_guest_file(&disk.0, "EFI system partition", path).unwrap(), b"plays Windows", "{path}");
        }
        let volume = partition_named(&disk.0, "Basic data partition").unwrap();
        assert_eq!(volume.unique_guid.to_string(), "57494E03-5C50-4D1F-8104-445546464F53");
        let bytes = ImageFile::open(&disk.0).unwrap().contents(&volume).unwrap();
        assert!(bytes[5 * SECTOR_SIZE..].starts_with(b"Sector 5 of what plays the volume of Windows. Sector 5 of"));
        assert_eq!(probe::look(&mut MemoryDisk::from_vec(bytes)).unwrap(), Content::Ntfs);
    }

    #[test]
    fn what_is_special_about_a_disk_is_what_the_installation_sees() {
        let disk = Temporary::new("windows-special");
        for (state, closed, has_bitlocker) in [
            (State::Usual, None, false),
            (State::Encrypted, None, true),
            (State::Dynamic, Some(Closed::Spread), false),
            (State::Damaged, Some(Closed::Damaged), false),
        ] {
            make_with(state, &disk.0, 0, 200, &[]).unwrap();
            let view = duffos_setup::look(&mut ImageFile::open(&disk.0).unwrap(), &mut setup::volumes()).unwrap();
            assert_eq!((view.closed, view.has_bitlocker()), (closed, has_bitlocker), "{state:?}");
        }
    }

    #[test]
    fn a_disk_of_another_system_can_be_full_and_not_smaller() {
        let disk = Temporary::new("windows-full");
        make(&disk.0, 1, 150, &[]).unwrap();
        // What is left is less than a partition begins with.
        assert!(describe(&disk.0).unwrap().ends_with("\nlargest free piece: 1.0 MiB"));
        let error = make(&disk.0, 1, 149, &[]).unwrap_err().to_string();
        assert!(error.starts_with("there is no room for \"Basic data partition\" on 32 MiB: "), "{error}");
    }
}
