//! Disk image creation.
//!
//! The image is a GPT disk with two FAT32 partitions:
//!
//! 1. the EFI System Partition, holding the kernel as `\EFI\BOOT\BOOTX64.EFI`;
//! 2. the DuffOS data partition, mounted by the kernel as `/` and populated
//!    from the `rootfs/` directory of the repository.
//!
//! Both file systems are formatted with the `fatfs` crate, an independent
//! FAT implementation, so the kernel's own FAT32 driver is always exercised
//! against volumes it did not create itself. What that crate gets wrong at
//! the start of a folder is put right afterwards (see `fatfix.rs`).
//!
//! A live medium (the ISO, see `iso.rs`) is put together from the same
//! parts: its boot volume holds the kernel and, as `\DUFFOS\LIVE.IMG`, a
//! smaller GPT disk with the data partition alone. The kernel has the
//! firmware read that file into memory and uses it as a disk.

use std::fs;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use duffos_desk::standard;

use crate::programs::Program;
use crate::{Result, fatfix};

/// Bytes per sector.
pub const SECTOR: u64 = 512;
/// Sectors per mebibyte.
const MIB: u64 = 1024 * 1024 / SECTOR;

/// Total size of the disk image.
pub const IMAGE_SECTORS: u64 = 128 * MIB;
/// First sector of the EFI System Partition (1 MiB alignment).
pub const ESP_START: u64 = MIB;
/// Size of the EFI System Partition.
pub const ESP_SECTORS: u64 = 40 * MIB;
/// First sector of the DuffOS data partition.
pub const DATA_START: u64 = ESP_START + ESP_SECTORS;
/// Size of the data partition; the last mebibyte holds the backup GPT.
pub const DATA_SECTORS: u64 = IMAGE_SECTORS - DATA_START - MIB;

/// Size of the data partition of the live image. It is held in memory, so it
/// is only as large as FAT32 needs it to be, with some room for files.
pub const LIVE_DATA_SECTORS: u64 = 40 * MIB;
/// Total size of the live image: the partition, and a mebibyte for each copy
/// of the partition table.
pub const LIVE_IMAGE_SECTORS: u64 = MIB + LIVE_DATA_SECTORS + MIB;
/// Size of the boot volume of a live medium, which holds the kernel and the
/// live image.
pub const LIVE_BOOT_SECTORS: u64 = 48 * MIB;

/// Number of GPT partition entries and their size, as used by every common tool.
const GPT_ENTRY_COUNT: u64 = 128;
const GPT_ENTRY_SIZE: u64 = 128;
const GPT_ENTRY_SECTORS: u64 = GPT_ENTRY_COUNT * GPT_ENTRY_SIZE / SECTOR;

// The layout is checked when the tool is compiled.
const _: () = {
    assert!(DATA_START.is_multiple_of(MIB));
    assert!(DATA_START + DATA_SECTORS + 1 + GPT_ENTRY_SECTORS <= IMAGE_SECTORS);
    // FAT32 needs at least 65525 clusters; both volumes use 512-byte clusters.
    assert!(ESP_SECTORS > 70_000);
    assert!(DATA_SECTORS > 70_000);
    assert!(LIVE_DATA_SECTORS > 70_000);
    assert!(LIVE_BOOT_SECTORS > 70_000);
    // The boot volume of a live medium has room for the live image, a
    // kernel of up to 4 MiB and its own tables.
    assert!(LIVE_BOOT_SECTORS >= LIVE_IMAGE_SECTORS + 5 * MIB);
};

/// A GUID in its textual field order; `to_disk` produces the mixed-endian
/// on-disk encoding.
#[derive(Clone, Copy)]
struct Guid(u32, u16, u16, [u8; 8]);

impl Guid {
    fn to_disk(self) -> [u8; 16] {
        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(&self.0.to_le_bytes());
        out[4..6].copy_from_slice(&self.1.to_le_bytes());
        out[6..8].copy_from_slice(&self.2.to_le_bytes());
        out[8..16].copy_from_slice(&self.3);
        out
    }
}

/// EFI System Partition type.
const TYPE_ESP: Guid = Guid(0xC12A7328, 0xF81F, 0x11D2, [0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B]);
/// Microsoft basic data partition type, so other systems can mount the volume.
const TYPE_BASIC_DATA: Guid = Guid(0xEBD0A0A2, 0xB9E5, 0x4433, [0x87, 0xC0, 0x68, 0xB6, 0xB7, 0x26, 0x99, 0xC7]);
// Fixed identifiers keep the image reproducible from build to build.
const DISK_GUID: Guid = Guid(0xD0FF05D1, 0x5C00, 0x4D1F, [0x80, 0x01, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
const ESP_GUID: Guid = Guid(0xD0FF05E5, 0x5C01, 0x4D1F, [0x80, 0x02, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
const DATA_GUID: Guid = Guid(0xD0FF05DA, 0x5C02, 0x4D1F, [0x80, 0x03, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
const LIVE_DISK_GUID: Guid = Guid(0xD0FF0511, 0x5C10, 0x4D1F, [0x80, 0x11, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
const LIVE_DATA_GUID: Guid = Guid(0xD0FF051A, 0x5C12, 0x4D1F, [0x80, 0x13, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);

/// CRC-32 (IEEE 802.3), as required by the GPT header.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

struct Partition {
    type_guid: Guid,
    unique_guid: Guid,
    first_lba: u64,
    sectors: u64,
    name: &'static str,
}

fn gpt_entries(partitions: &[&Partition]) -> Vec<u8> {
    let mut entries = vec![0u8; (GPT_ENTRY_COUNT * GPT_ENTRY_SIZE) as usize];
    for (index, partition) in partitions.iter().enumerate() {
        let entry = &mut entries[index * GPT_ENTRY_SIZE as usize..][..GPT_ENTRY_SIZE as usize];
        entry[0..16].copy_from_slice(&partition.type_guid.to_disk());
        entry[16..32].copy_from_slice(&partition.unique_guid.to_disk());
        entry[32..40].copy_from_slice(&partition.first_lba.to_le_bytes());
        entry[40..48].copy_from_slice(&(partition.first_lba + partition.sectors - 1).to_le_bytes());
        // Attributes (48..56) stay zero. The name is UTF-16LE, up to 36 units.
        for (i, unit) in partition.name.encode_utf16().take(36).enumerate() {
            entry[56 + i * 2..58 + i * 2].copy_from_slice(&unit.to_le_bytes());
        }
    }
    entries
}

/// One copy of the GPT header of a disk of `disk_sectors` sectors.
fn gpt_header(
    disk_sectors: u64,
    disk_guid: Guid,
    current_lba: u64,
    backup_lba: u64,
    entries_lba: u64,
    entries_crc: u32,
) -> Vec<u8> {
    let mut header = vec![0u8; SECTOR as usize];
    header[0..8].copy_from_slice(b"EFI PART");
    header[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes()); // revision 1.0
    header[12..16].copy_from_slice(&92u32.to_le_bytes()); // header size
    header[24..32].copy_from_slice(&current_lba.to_le_bytes());
    header[32..40].copy_from_slice(&backup_lba.to_le_bytes());
    header[40..48].copy_from_slice(&(2 + GPT_ENTRY_SECTORS).to_le_bytes()); // first usable
    header[48..56].copy_from_slice(&(disk_sectors - 2 - GPT_ENTRY_SECTORS).to_le_bytes()); // last usable
    header[56..72].copy_from_slice(&disk_guid.to_disk());
    header[72..80].copy_from_slice(&entries_lba.to_le_bytes());
    header[80..84].copy_from_slice(&(GPT_ENTRY_COUNT as u32).to_le_bytes());
    header[84..88].copy_from_slice(&(GPT_ENTRY_SIZE as u32).to_le_bytes());
    header[88..92].copy_from_slice(&entries_crc.to_le_bytes());
    let crc = crc32(&header[0..92]);
    header[16..20].copy_from_slice(&crc.to_le_bytes());
    header
}

fn protective_mbr(disk_sectors: u64) -> Vec<u8> {
    let mut mbr = vec![0u8; SECTOR as usize];
    let entry = &mut mbr[446..462];
    entry[1..4].copy_from_slice(&[0x00, 0x02, 0x00]); // CHS of LBA 1
    entry[4] = 0xEE; // GPT protective partition
    entry[5..8].copy_from_slice(&[0xFF, 0xFF, 0xFF]);
    entry[8..12].copy_from_slice(&1u32.to_le_bytes());
    let size = (disk_sectors - 1).min(u32::MAX as u64) as u32;
    entry[12..16].copy_from_slice(&size.to_le_bytes());
    mbr[510] = 0x55;
    mbr[511] = 0xAA;
    mbr
}

/// Formats a FAT32 volume of `sectors` sectors in memory.
pub(crate) fn format_fat32(sectors: u64, label: &[u8; 11]) -> Result<Cursor<Vec<u8>>> {
    let mut volume = Cursor::new(vec![0u8; (sectors * SECTOR) as usize]);
    let options = fatfs::FormatVolumeOptions::new()
        .fat_type(fatfs::FatType::Fat32)
        .bytes_per_sector(SECTOR as u16)
        .volume_label(*label);
    fatfs::format_volume(&mut volume, options)?;
    volume.seek(SeekFrom::Start(0))?;
    Ok(volume)
}

/// Recursively copies a host directory into a FAT directory. Files named
/// `.gitkeep` only exist to keep empty directories in version control and are
/// skipped.
fn copy_tree<T: fatfs::ReadWriteSeek>(source: &Path, target: &fatfs::Dir<'_, T>) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(source)?.collect::<std::io::Result<_>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_str().ok_or("non-UTF-8 file name in rootfs")?;
        if entry.file_type()?.is_dir() {
            let child = target.create_dir(name)?;
            copy_tree(&entry.path(), &child)?;
        } else if name != ".gitkeep" {
            let mut file = target.create_file(name)?;
            file.truncate()?;
            file.write_all(&fs::read(entry.path())?)?;
        }
    }
    Ok(())
}

/// Formats the volume a machine starts from: FAT32 with the kernel at the
/// path firmware looks for on removable media, and with `extra`, a file
/// given as folder, name and contents, if there is one.
fn boot_volume(kernel_efi: &Path, sectors: u64, extra: Option<(&str, &str, &[u8])>) -> Result<Vec<u8>> {
    let mut volume = format_fat32(sectors, b"DUFFOS-EFI ")?;
    {
        let fs = fatfs::FileSystem::new(&mut volume, fatfs::FsOptions::new())?;
        let boot = fs.root_dir().create_dir("EFI")?.create_dir("BOOT")?;
        let mut file = boot.create_file("BOOTX64.EFI")?;
        file.truncate()?;
        file.write_all(&fs::read(kernel_efi)?)?;
        file.flush()?;
        drop(file);
        drop(boot);
        if let Some((folder, name, contents)) = extra {
            let mut file = fs.root_dir().create_dir(folder)?.create_file(name)?;
            file.truncate()?;
            file.write_all(contents)?;
            file.flush()?;
        }
        fs.unmount()?;
    }
    let mut volume = volume.into_inner();
    fatfix::tidy_folders(&mut volume)?;
    Ok(volume)
}

/// What goes on the volume the kernel mounts as `/`.
pub struct Contents<'a> {
    /// The `rootfs` directory of the repository: the files of the system
    /// that are not programs.
    pub rootfs: &'a Path,
    /// The programs, each with its place on the volume.
    pub programs: &'a [Program],
    /// What a scenario puts there besides (`option add-file`).
    pub added: &'a [AddedFile],
}

/// A file of this computer that goes on the volume as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddedFile {
    pub file: PathBuf,
    /// Where it goes on the volume, as folders and a file name.
    pub volume_path: Vec<String>,
}

/// Puts a file of this computer on the volume, making the folders on its
/// way. A file that is there already is replaced.
fn copy_file<T: fatfs::ReadWriteSeek>(source: &Path, volume_path: &[String], root: fatfs::Dir<'_, T>) -> Result<()> {
    let Some((name, folders)) = volume_path.split_last() else {
        return Err(format!("{} has no place on the volume", source.display()).into());
    };
    let contents = fs::read(source).map_err(|e| format!("cannot read {}: {e}", source.display()))?;
    let put = || -> Result<()> {
        let mut file = folder_at(root, &folders.join("/"))?.create_file(name)?;
        file.truncate()?;
        file.write_all(&contents)?;
        file.flush()?;
        Ok(())
    };
    put().map_err(|e| format!("cannot put {} on the volume as /{}: {e}", source.display(), volume_path.join("/")).into())
}

/// The folder at `path` (a path of the volume, with `/` between the names),
/// made with the folders on its way if it is not there.
fn folder_at<'a, T: fatfs::ReadWriteSeek>(root: fatfs::Dir<'a, T>, path: &str) -> Result<fatfs::Dir<'a, T>> {
    let mut folder = root;
    for name in path.split('/').filter(|name| !name.is_empty()) {
        // Opens the folder if it is there already.
        folder = folder.create_dir(name)?;
    }
    Ok(folder)
}

/// Puts the icons of a new desktop on the volume: the folder of the desktop
/// with one shortcut for each. They are files like any others from then on;
/// the kernel makes the same ones on a volume that has no such folder.
fn desktop_icons<T: fatfs::ReadWriteSeek>(root: fatfs::Dir<'_, T>) -> Result<()> {
    let folder = folder_at(root, standard::FOLDER)?;
    for icon in standard::SEVEN {
        let mut file = folder.create_file(&icon.file_name())?;
        file.truncate()?;
        file.write_all(icon.shortcut().text().as_bytes())?;
        file.flush()?;
    }
    Ok(())
}

/// Formats the volume the kernel mounts as `/` and fills it.
fn data_volume(contents: &Contents<'_>, sectors: u64) -> Result<Vec<u8>> {
    let mut volume = format_fat32(sectors, b"DUFFOS     ")?;
    {
        let fs = fatfs::FileSystem::new(&mut volume, fatfs::FsOptions::new())?;
        // First, so that the folder of the desktop stands before the other
        // folders of the user, as its name does.
        desktop_icons(fs.root_dir())?;
        copy_tree(contents.rootfs, &fs.root_dir())?;
        for program in contents.programs {
            copy_file(&program.file, &program.volume_path, fs.root_dir())?;
        }
        // Where what the user deletes waits: the Recycle Bin.
        folder_at(fs.root_dir(), standard::BIN)?;
        // Last, because it may take the place of what is there.
        for added in contents.added {
            copy_file(&added.file, &added.volume_path, fs.root_dir())?;
        }
        fs.unmount()?;
    }
    let mut volume = volume.into_inner();
    fatfix::tidy_folders(&mut volume)?;
    Ok(volume)
}

/// Writes a GPT disk of `disk_sectors` sectors: both copies of the partition
/// table, and each partition with its contents.
fn write_disk<W: Write + Seek>(
    out: &mut W,
    disk_sectors: u64,
    disk_guid: Guid,
    partitions: &[(Partition, &[u8])],
) -> Result<()> {
    let table: Vec<&Partition> = partitions.iter().map(|(partition, _)| partition).collect();
    let entries = gpt_entries(&table);
    let entries_crc = crc32(&entries);
    let last_lba = disk_sectors - 1;
    let backup_entries_lba = last_lba - GPT_ENTRY_SECTORS;

    let mut write_at = |lba: u64, bytes: &[u8]| -> Result<()> {
        out.seek(SeekFrom::Start(lba * SECTOR))?;
        out.write_all(bytes)?;
        Ok(())
    };
    write_at(0, &protective_mbr(disk_sectors))?;
    write_at(1, &gpt_header(disk_sectors, disk_guid, 1, last_lba, 2, entries_crc))?;
    write_at(2, &entries)?;
    for (partition, contents) in partitions {
        if contents.len() as u64 != partition.sectors * SECTOR {
            return Err(format!("the contents of partition {:?} do not have its size", partition.name).into());
        }
        write_at(partition.first_lba, contents)?;
    }
    write_at(backup_entries_lba, &entries)?;
    write_at(last_lba, &gpt_header(disk_sectors, disk_guid, last_lba, 1, backup_entries_lba, entries_crc))?;
    out.flush()?;
    Ok(())
}

/// Builds the complete disk image.
pub fn build_image(kernel_efi: &Path, contents: &Contents<'_>, out: &Path) -> Result<()> {
    let esp = boot_volume(kernel_efi, ESP_SECTORS, None)?;
    let data = data_volume(contents, DATA_SECTORS)?;
    let partitions = [
        (
            Partition {
                type_guid: TYPE_ESP,
                unique_guid: ESP_GUID,
                first_lba: ESP_START,
                sectors: ESP_SECTORS,
                name: "EFI System",
            },
            esp.as_slice(),
        ),
        (
            Partition {
                type_guid: TYPE_BASIC_DATA,
                unique_guid: DATA_GUID,
                first_lba: DATA_START,
                sectors: DATA_SECTORS,
                name: "DuffOS",
            },
            data.as_slice(),
        ),
    ];
    let mut image = fs::File::create(out)?;
    image.set_len(IMAGE_SECTORS * SECTOR)?;
    write_disk(&mut image, IMAGE_SECTORS, DISK_GUID, &partitions)
}

/// Builds the live image: a GPT disk, in memory, with the data partition
/// alone. The kernel finds the root file system on it the way it does on
/// the disk image.
pub fn build_live_image(contents: &Contents<'_>) -> Result<Vec<u8>> {
    let data = data_volume(contents, LIVE_DATA_SECTORS)?;
    let partitions = [(
        Partition {
            type_guid: TYPE_BASIC_DATA,
            unique_guid: LIVE_DATA_GUID,
            first_lba: MIB,
            sectors: LIVE_DATA_SECTORS,
            name: "DuffOS",
        },
        data.as_slice(),
    )];
    let mut image = Cursor::new(vec![0u8; (LIVE_IMAGE_SECTORS * SECTOR) as usize]);
    write_disk(&mut image, LIVE_IMAGE_SECTORS, LIVE_DISK_GUID, &partitions)?;
    Ok(image.into_inner())
}

/// Builds the boot volume of a live medium: the kernel, and the live image
/// where the kernel looks for it.
pub fn build_live_boot_volume(kernel_efi: &Path, contents: &Contents<'_>) -> Result<Vec<u8>> {
    let live_image = build_live_image(contents)?;
    boot_volume(kernel_efi, LIVE_BOOT_SECTORS, Some(("DUFFOS", "LIVE.IMG", &live_image)))
}

/// Loads the data partition of an existing image into memory so that host
/// tools can inspect what the guest wrote.
pub fn load_data_partition(image: &Path) -> Result<Cursor<Vec<u8>>> {
    let mut file = fs::File::open(image)?;
    file.seek(SeekFrom::Start(DATA_START * SECTOR))?;
    let mut bytes = vec![0u8; (DATA_SECTORS * SECTOR) as usize];
    file.read_exact(&mut bytes)?;
    Ok(Cursor::new(bytes))
}

/// Reads one file from the data partition of an image.
pub fn read_guest_file(image: &Path, path: &str) -> Result<Vec<u8>> {
    let mut volume = load_data_partition(image)?;
    let fs = fatfs::FileSystem::new(&mut volume, fatfs::FsOptions::new())?;
    let mut file = fs.root_dir().open_file(path.trim_start_matches('/'))?;
    let mut contents = Vec::new();
    file.read_to_end(&mut contents)?;
    Ok(contents)
}

/// Lists a directory of the data partition as `(name, is_dir, size)`.
pub fn list_guest_dir(image: &Path, path: &str) -> Result<Vec<(String, bool, u64)>> {
    let mut volume = load_data_partition(image)?;
    let fs = fatfs::FileSystem::new(&mut volume, fatfs::FsOptions::new())?;
    let trimmed = path.trim_matches('/');
    let dir = if trimmed.is_empty() {
        fs.root_dir()
    } else {
        fs.root_dir().open_dir(trimmed)?
    };
    let mut entries = Vec::new();
    for entry in dir.iter() {
        let entry = entry?;
        let name = entry.file_name();
        if name != "." && name != ".." {
            entries.push((name, entry.is_dir(), entry.len()));
        }
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_reference_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn guid_encoding_is_mixed_endian() {
        let bytes = TYPE_ESP.to_disk();
        assert_eq!(
            bytes,
            [0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B]
        );
    }

    #[test]
    fn a_file_that_is_added_is_on_the_volume_whatever_was_there() {
        let rootfs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rootfs");
        let numbers = rootfs.join("samples/numbers.txt");
        let added = |file: &Path, path: &str| AddedFile {
            file: file.to_path_buf(),
            volume_path: crate::programs::names_in(path).unwrap(),
        };
        let volume_with = |added: &[AddedFile]| {
            data_volume(&Contents { rootfs: &rootfs, programs: &[], added }, LIVE_DATA_SECTORS)
        };
        // Into folders that are not there, in place of a file, and in place
        // of a longer one under a name in other letters.
        let long = rootfs.join("Home/Documents/Welcome.txt");
        let volume = volume_with(&[
            added(&numbers, "/Old Programs/2026/a file with a long name.txt"),
            added(&long, "/samples/hello.txt"),
            added(&numbers, "/HOME/documents/welcome.TXT"),
        ])
        .unwrap();
        let mut volume = Cursor::new(volume);
        let fs = fatfs::FileSystem::new(&mut volume, fatfs::FsOptions::new()).unwrap();
        for (path, source) in [
            ("Old Programs/2026/a file with a long name.txt", &numbers),
            ("samples/hello.txt", &long),
            ("Home/Documents/Welcome.txt", &numbers),
            // What was not named is as it was.
            ("samples/numbers.txt", &numbers),
        ] {
            let mut contents = Vec::new();
            fs.root_dir().open_file(path).unwrap().read_to_end(&mut contents).unwrap();
            assert_eq!(contents, std::fs::read(source).unwrap(), "{path}");
        }

        // A file this computer does not have, and one below a file.
        let error = volume_with(&[added(&rootfs.join("nothing"), "/nothing")]).unwrap_err().to_string();
        assert!(error.starts_with("cannot read "), "{error}");
        let error = volume_with(&[added(&numbers, "/samples/hello.txt/more")]).unwrap_err().to_string();
        assert!(error.starts_with("cannot put ") && error.contains(" as /samples/hello.txt/more: "), "{error}");
    }
}
