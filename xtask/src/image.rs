//! Disk image creation.
//!
//! The image is a GPT disk with two partitions:
//!
//! 1. the EFI System Partition, holding the kernel as `\EFI\BOOT\BOOTX64.EFI`;
//! 2. the DuffOS data partition, mounted by the kernel as `/` and populated
//!    from the `rootfs/` directory of the repository. It has the kernel and the
//!    boot manager once more, in `/System/Versions`: from there they go onto a
//!    disk that DuffOS is installed on. The image itself does without a boot
//!    manager.
//!
//! If it is asked for ([`MadeFor::swap_mib`]), there is a third one behind them that memory
//! of programs is moved to, as the installation makes it.
//!
//! Where they are signed for Secure Boot, the certificate lies in both places as well, as
//! `duffos.cer`: the firmware of a computer reads it from the first partition when its
//! owner adds it to what it accepts (see `secure_boot.rs`).
//!
//! The first one is FAT32, because the firmware reads it. The second one is DuffFS,
//! unless FAT32 is asked for ([`MadeFor::file_system`]), and only for that one the
//! table has the type that other systems show as a drive.
//!
//! FAT32 is formatted with the `fatfs` crate, an independent FAT
//! implementation, so the kernel's own FAT32 driver is always exercised
//! against volumes it did not create itself. What that crate gets wrong at
//! the start of a folder is put right afterwards (see `fatfix.rs`). DuffFS is
//! written by its driver, and read by somebody else in the tests and by
//! `scripts/check-images.sh`.
//!
//! A live medium (the ISO, see `iso.rs`) is put together from the same
//! parts: its boot volume holds the kernel and, as `\DUFFOS\LIVE.IMG`, a
//! smaller GPT disk with the data partition alone, which is always FAT32: the
//! files are in memory and gone at the next start, and a journal would protect
//! them from nothing. The kernel has the firmware read that file into memory and
//! uses it as a disk.
//!
//! A scenario can ask for an image for a disk with sectors of 4096 bytes. Its
//! partition table and its volumes count in those, and both volumes are larger
//! ([`Layout`]). Here, as in the kernel, places are said in sectors of 512 bytes
//! all the same.

use std::fs;
use std::io::{Cursor, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use duffos_boot::{signature, volume};
use duffos_desk::standard;
use duffos_fs::{VolumeKind, swap};
use duffos_fs::fat32::efi_partition_bytes;
use duffos_pack::{SUMS_FILE, Sums, versions};
use duffos_setup::{CERTIFICATE_FILE, KERNEL_FILE, MANAGER_FILE, version_file};
use duffos_registry::programs::LICENCES;
use duffos_guard::users::Users;
use duffos_guard::view::View;

use crate::disks::encrypted;
use crate::disks::files::{self, Files};
use crate::languages::LanguageFile;
use crate::programs::Program;
use crate::{Result, accounts, fonts};

/// Bytes in a sector, wherever nothing else is said: the unit of every place here.
pub const SECTOR: u64 = 512;
/// Bytes in the sectors of nearly every disk, and of all images but those for the
/// disks of a scenario that asks for larger ones.
pub const USUAL_SECTOR_BYTES: u32 = SECTOR as u32;
/// Sectors per mebibyte.
const MIB: u64 = 1024 * 1024 / SECTOR;

/// First sector of the EFI System Partition (1 MiB alignment).
const ESP_START: u64 = MIB;

/// What a disk image is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MadeFor {
    /// Bytes in the sectors of the disk: 512, as nearly all disks have them, or
    /// 4096.
    pub sector_bytes: u32,
    /// The file system of the volume that is mounted as `/`.
    pub file_system: VolumeKind,
    /// The size of the partition for memory that is moved to the disk; none if it is zero.
    pub swap_mib: u32,
    /// That volume is about to be encrypted ([`crate::disks::encrypt`]): it leaves the first MiB
    /// of its partition free.
    pub is_encrypted: bool,
}

impl MadeFor {
    /// What every image is made for of which nothing else is said.
    pub const USUAL: Self = Self {
        sector_bytes: USUAL_SECTOR_BYTES,
        file_system: VolumeKind::Duff,
        swap_mib: 0,
        is_encrypted: false,
    };

    /// A live medium. Its files are in memory: there is nothing that DuffFS could save.
    const LIVE: Self = Self {
        sector_bytes: USUAL_SECTOR_BYTES,
        file_system: VolumeKind::Fat32,
        swap_mib: 0,
        is_encrypted: false,
    };
}

/// How large the parts of a disk image are. The data partition is right behind the
/// EFI System Partition, and the last mebibyte holds the backup GPT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Layout {
    /// Bytes in the sectors of the disk that the image is for.
    sector_bytes: u32,
    esp_sectors: u64,
    data_sectors: u64,
}

impl Layout {
    /// The disk image as it is everywhere: 128 MiB.
    const USUAL: Self = Self {
        sector_bytes: USUAL_SECTOR_BYTES,
        esp_sectors: 40 * MIB,
        data_sectors: 86 * MIB,
    };

    /// The one for a disk with sectors of 4096 bytes. FAT32 has 65,525 clusters or
    /// more, and none of them is smaller than a sector.
    const LARGE_SECTORS: Self = Self {
        sector_bytes: 4096,
        esp_sectors: efi_partition_bytes(4096) / SECTOR,
        data_sectors: efi_partition_bytes(4096) / SECTOR,
    };

    /// The one for sectors of so many bytes. DuffFS would be content with less on a
    /// disk with large ones, but a scenario is to find the same room on both.
    fn of(sector_bytes: u32) -> Result<Self> {
        let layout = [Self::USUAL, Self::LARGE_SECTORS].into_iter().find(|layout| layout.sector_bytes == sector_bytes);
        layout.ok_or_else(|| format!("there is no disk image for sectors of {sector_bytes} bytes").into())
    }

    /// This one, with a larger data partition if so many bytes are added to it that the usual
    /// one has no room for them: a scenario with two updates of the system has two systems more
    /// to carry. An image that nothing is added to is what it is everywhere.
    fn with_room_for(self, bytes: u64) -> Self {
        let more = bytes.saturating_sub(ADDED_BYTES).div_ceil(MIB * SECTOR);
        Self { data_sectors: self.data_sectors + more * MIB, ..self }
    }

    /// First sector of the DuffOS data partition.
    const fn data_start(self) -> u64 {
        ESP_START + self.esp_sectors
    }

    /// First sector behind it, where the partition for swap begins if there is one. The others
    /// are where they are without it.
    const fn data_end(self) -> u64 {
        self.data_start() + self.data_sectors
    }

    const fn image_sectors(self) -> u64 {
        self.data_end() + MIB
    }
}

/// So much can be added to an image without its being larger for that: one update of the
/// system, and small things.
const ADDED_BYTES: u64 = 32 * MIB * SECTOR;
/// Size of the data partition of the live image. Some of it is free for what
/// somebody saves there: below a twentieth he is told that the disk is nearly
/// full, and that must not be what a live system begins with (`m8-iso-room`).
/// It is held in memory, but what is empty takes none before something is
/// written there. What fills it costs: a computer with 128 MiB has little left
/// (`m8-iso-memory-128m`).
pub const LIVE_DATA_SECTORS: u64 = 52 * MIB;
/// Total size of the live image: the partition, and a mebibyte for each copy
/// of the partition table.
pub const LIVE_IMAGE_SECTORS: u64 = MIB + LIVE_DATA_SECTORS + MIB;
/// Size of the boot volume of a live medium, which holds the kernel and the
/// live image.
pub const LIVE_BOOT_SECTORS: u64 = 64 * MIB;

/// Number of GPT partition entries and their size, as used by every common tool.
const GPT_ENTRY_COUNT: u64 = 128;
const GPT_ENTRY_SIZE: u64 = 128;
const GPT_ENTRY_BYTES: u64 = GPT_ENTRY_COUNT * GPT_ENTRY_SIZE;

// The layout is checked when the tool is compiled.
const _: () = {
    assert!(Layout::USUAL.image_sectors() == 128 * MIB);
    // FAT32 needs at least 65525 clusters; the volumes use clusters of one sector.
    assert!(Layout::USUAL.esp_sectors > 70_000);
    assert!(Layout::USUAL.data_sectors > 70_000);
    assert!(Layout::LARGE_SECTORS.data_start().is_multiple_of(MIB));
    assert!(Layout::LARGE_SECTORS.esp_sectors / 8 > 67_000);
    assert!(Layout::LARGE_SECTORS.data_sectors / 8 > 67_000);
    assert!(LIVE_DATA_SECTORS > 70_000);
    assert!(LIVE_BOOT_SECTORS > 70_000);
    // The boot volume of a live medium has room for the live image, a
    // kernel of up to 9 MiB and its own tables.
    assert!(LIVE_BOOT_SECTORS >= LIVE_IMAGE_SECTORS + 10 * MIB);
};

/// A GUID in its textual field order; `to_disk` produces the mixed-endian
/// on-disk encoding.
#[derive(Clone, Copy)]
pub struct Guid(pub u32, pub u16, pub u16, pub [u8; 8]);

impl Guid {
    pub fn to_disk(self) -> [u8; 16] {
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
/// The type of a partition with a DuffFS volume, so that no other system offers to
/// format it.
const TYPE_DUFFOS_DATA: Guid = Guid(0xD0FF0500, 0x5C21, 0x4D1F, [0x80, 0x21, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
/// The type of the partition for swap.
const TYPE_DUFFOS_SWAP: Guid = Guid(0xD0FF0500, 0x5C20, 0x4D1F, [0x80, 0x20, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
// Fixed identifiers keep the image reproducible from build to build.
const DISK_GUID: Guid = Guid(0xD0FF05D1, 0x5C00, 0x4D1F, [0x80, 0x01, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
const ESP_GUID: Guid = Guid(0xD0FF05E5, 0x5C01, 0x4D1F, [0x80, 0x02, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
const DATA_GUID: Guid = Guid(0xD0FF05DA, 0x5C02, 0x4D1F, [0x80, 0x03, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
const SWAP_GUID: Guid = Guid(0xD0FF055A, 0x5C03, 0x4D1F, [0x80, 0x04, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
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

/// A disk that gets a partition table.
#[derive(Clone, Copy)]
struct Disk {
    guid: Guid,
    /// Its size, and the places of its partitions, are in sectors of 512 bytes.
    sectors: u64,
    /// Bytes in the sectors it really has. Every number in the table counts those.
    sector_bytes: u32,
}

impl Disk {
    /// How many sectors of 512 bytes one of its own has.
    fn units(self) -> u64 {
        u64::from(self.sector_bytes) / SECTOR
    }
}

fn gpt_entries(partitions: &[&Partition], units: u64) -> Vec<u8> {
    let mut entries = vec![0u8; GPT_ENTRY_BYTES as usize];
    for (index, partition) in partitions.iter().enumerate() {
        let entry = &mut entries[index * GPT_ENTRY_SIZE as usize..][..GPT_ENTRY_SIZE as usize];
        entry[0..16].copy_from_slice(&partition.type_guid.to_disk());
        entry[16..32].copy_from_slice(&partition.unique_guid.to_disk());
        entry[32..40].copy_from_slice(&(partition.first_lba / units).to_le_bytes());
        entry[40..48].copy_from_slice(&((partition.first_lba + partition.sectors) / units - 1).to_le_bytes());
        // Attributes (48..56) stay zero. The name is UTF-16LE, up to 36 units.
        for (i, unit) in partition.name.encode_utf16().take(36).enumerate() {
            entry[56 + i * 2..58 + i * 2].copy_from_slice(&unit.to_le_bytes());
        }
    }
    entries
}

/// One copy of the GPT header of a disk. The places are in sectors of the disk.
fn gpt_header(
    disk: Disk,
    current_lba: u64,
    backup_lba: u64,
    entries_lba: u64,
    entries_crc: u32,
) -> Vec<u8> {
    let mut header = vec![0u8; SECTOR as usize];
    let entry_sectors = GPT_ENTRY_BYTES / u64::from(disk.sector_bytes);
    let disk_sectors = disk.sectors / disk.units();
    header[0..8].copy_from_slice(b"EFI PART");
    header[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes()); // revision 1.0
    header[12..16].copy_from_slice(&92u32.to_le_bytes()); // header size
    header[24..32].copy_from_slice(&current_lba.to_le_bytes());
    header[32..40].copy_from_slice(&backup_lba.to_le_bytes());
    header[40..48].copy_from_slice(&(2 + entry_sectors).to_le_bytes()); // first usable
    header[48..56].copy_from_slice(&(disk_sectors - 2 - entry_sectors).to_le_bytes()); // last usable
    header[56..72].copy_from_slice(&disk.guid.to_disk());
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

/// Formats a FAT32 volume of `sectors` sectors in memory, for a disk whose own
/// sectors have `sector_bytes` bytes.
pub(crate) fn format_fat32(sectors: u64, sector_bytes: u32, label: &[u8; 11]) -> Result<Cursor<Vec<u8>>> {
    let mut volume = Cursor::new(vec![0u8; (sectors * SECTOR) as usize]);
    let options = fatfs::FormatVolumeOptions::new()
        .fat_type(fatfs::FatType::Fat32)
        .bytes_per_sector(sector_bytes as u16)
        .volume_label(*label);
    fatfs::format_volume(&mut volume, options)?;
    volume.seek(SeekFrom::Start(0))?;
    Ok(volume)
}

/// Recursively copies a host directory into the folder `target` of a volume, the
/// root folder if that is empty, or where `view` has that. Files named `.gitkeep`
/// only exist to keep empty directories in version control and are skipped.
pub fn copy_tree(source: &Path, target: &str, view: &View, volume: &mut dyn Files) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(source)?.collect::<std::io::Result<_>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_str().ok_or("non-UTF-8 file name in rootfs")?;
        let path = format!("{target}/{name}");
        if entry.file_type()?.is_dir() {
            volume.make_folder(&view.to_disk(&path))?;
            copy_tree(&entry.path(), &path, view, volume)?;
        } else if name != ".gitkeep" {
            volume.put(&view.to_disk(&path), &fs::read(entry.path())?)?;
        }
    }
    Ok(())
}

/// Formats the volume a machine starts from: FAT32 with the kernel at the
/// path firmware looks for on removable media, with the certificate if it is
/// signed, and with `extra`, further files by their paths.
fn boot_volume(
    kernel_efi: &Path,
    contents: &Contents<'_>,
    sectors: u64,
    sector_bytes: u32,
    extra: &[(&str, &[u8])],
) -> Result<Vec<u8>> {
    let mut volume = format_fat32(sectors, sector_bytes, b"DUFFOS-EFI ")?.into_inner();
    let certificate = contents.boot_files.and_then(|files| files.certificate.as_deref());
    let certificate = certificate.map(|certificate| (signature::CERTIFICATE, certificate));
    files::change(&mut volume, |volume| {
        volume.put("/EFI/BOOT/BOOTX64.EFI", &fs::read(kernel_efi)?)?;
        extra.iter().copied().chain(certificate).try_for_each(|(path, contents)| volume.put(path, contents))
    })?;
    Ok(volume)
}

/// What a version of the system is started with where it is installed.
pub struct BootFiles {
    pub version: String,
    /// The two programs, on this computer.
    pub kernel: PathBuf,
    pub manager: PathBuf,
    /// The certificate of whoever has signed them, if somebody has.
    pub certificate: Option<Vec<u8>>,
}

impl BootFiles {
    /// The files of the version by their paths on the volume, and the list with
    /// their sums.
    fn files(&self) -> Result<Vec<(String, Vec<u8>)>> {
        let mut sums = Sums::default();
        let mut files = Vec::new();
        for (name, file) in [(KERNEL_FILE, &self.kernel), (MANAGER_FILE, &self.manager)] {
            let contents = fs::read(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
            // Only by that a good start knows whether it is newer than the one it finds.
            if name == MANAGER_FILE && volume::manager_version(&contents) != Some(&self.version) {
                return Err(format!("the boot manager {} does not say that it is {}", file.display(), self.version).into());
            }
            sums.add(name, &contents);
            files.push((version_file(&self.version, name), contents));
        }
        if let Some(certificate) = &self.certificate {
            sums.add(CERTIFICATE_FILE, certificate);
            files.push((version_file(&self.version, CERTIFICATE_FILE), certificate.clone()));
        }
        files.push((version_file(&self.version, SUMS_FILE), sums.text().into_bytes()));
        Ok(files)
    }
}

/// What goes on the volume the kernel mounts as `/`.
pub struct Contents<'a> {
    /// The `rootfs` directory of the repository: the files of the system
    /// that are not programs. (The font files are made: see
    /// [`crate::fonts`].)
    pub rootfs: &'a Path,
    /// The programs, each with its place on the volume.
    pub programs: &'a [Program],
    /// The texts of the languages other than English.
    pub languages: &'a [LanguageFile],
    /// What the volume has as [`LICENCES`]: the licences of what others have written in all this.
    pub licences: &'a str,
    /// What an installation of this system needs. Without it nothing can be
    /// installed from the volume.
    pub boot_files: Option<&'a BootFiles>,
    /// What a scenario puts there besides.
    pub added: &'a Added,
}

/// What a scenario puts on the volume.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Added {
    /// `option add-file`.
    pub files: Vec<AddedFile>,
    /// `option users`. The files of `rootfs/Home` belong to the first of them.
    pub users: Users,
}

impl Added {
    /// How long the files are, all together.
    fn bytes(&self) -> Result<u64> {
        let mut bytes = 0;
        for AddedFile { file, .. } in &self.files {
            bytes += fs::metadata(file).map_err(|error| format!("{}: {error}", file.display()))?.len();
        }
        Ok(bytes)
    }
}

impl Contents<'_> {
    /// What of all that belongs to the version, at the place where a volume keeps it for a
    /// version that does not run: the files it is started with, the programs with their licences,
    /// the libraries, the texts and the fonts.
    pub fn of_the_version(&self) -> Result<Vec<(String, Vec<u8>)>> {
        let boot_files = self.boot_files.ok_or("without boot files there is no version")?;
        let mut files = boot_files.files()?;
        let kept = |path: &str| {
            let (folder, name) = path.strip_prefix("/System/")?.split_once('/')?;
            versions::FOLDERS.contains(&folder).then(|| format!("{}/{name}", versions::kept(&boot_files.version, folder)))
        };
        for program in self.programs {
            if let Some(path) = kept(&format!("/{}", program.volume_path.join("/"))) {
                files.push((path, fs::read(&program.file)?));
            }
        }
        for (path, text) in self.languages {
            files.extend(kept(path).map(|path| (path, text.clone().into_bytes())));
        }
        files.extend(kept(LICENCES).map(|path| (path, self.licences.into())));
        files.extend(fonts::files().filter_map(|(path, contents)| Some((kept(&path)?, contents))));
        for folder in versions::FOLDERS {
            // The licence of the fonts is one of the files that nobody makes.
            for entry in fs::read_dir(self.rootfs.join("System").join(folder)).into_iter().flatten() {
                let entry = entry?;
                let path = versions::kept(&boot_files.version, folder);
                files.push((format!("{path}/{}", entry.file_name().display()), fs::read(entry.path())?));
            }
            let path = format!("{}/{}", versions::kept(&boot_files.version, folder), versions::VERSION_FILE);
            files.push((path, versions::version_text(&boot_files.version).into_bytes()));
        }
        Ok(files)
    }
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
fn copy_file(source: &Path, volume_path: &[String], volume: &mut dyn Files) -> Result<()> {
    if volume_path.is_empty() {
        return Err(format!("{} has no place on the volume", source.display()).into());
    }
    let path = volume_path.join("/");
    let contents = fs::read(source).map_err(|e| format!("cannot read {}: {e}", source.display()))?;
    volume
        .put(&path, &contents)
        .map_err(|e| format!("cannot put {} on the volume as /{path}: {e}", source.display()).into())
}

/// Puts the icons of a new desktop on the volume: the folder of the desktop
/// with one shortcut for each. They are files like any others from then on;
/// the kernel makes the same ones on a volume that has no such folder. A live
/// medium has one more, for installing the system from there.
fn desktop_icons(is_live: bool, view: &View, volume: &mut dyn Files) -> Result<()> {
    let folder = view.to_disk(standard::FOLDER);
    volume.make_folder(&folder)?;
    for icon in standard::SEVEN.into_iter().chain(is_live.then_some(standard::INSTALL)) {
        volume.put(&format!("{folder}/{}", icon.file_name()), icon.shortcut().text().as_bytes())?;
    }
    Ok(())
}

/// Formats the volume the kernel mounts as `/` and fills it.
fn data_volume(contents: &Contents<'_>, sectors: u64, made_for: MadeFor, is_live: bool) -> Result<Vec<u8>> {
    let view = accounts::view(&contents.added.users);
    let mut volume = files::new_volume(made_for.file_system, sectors, made_for.sector_bytes, "DUFFOS")?;
    files::change(&mut volume, |volume| {
        // First, so that the folder of the desktop stands before the other
        // folders of the user, as its name does.
        desktop_icons(is_live, &view, volume)?;
        copy_tree(contents.rootfs, "", &view, volume)?;
        for (path, font) in fonts::files() {
            volume.put(&path, &font)?;
        }
        for (path, text) in contents.languages {
            volume.put(path, text.as_bytes())?;
        }
        volume.put(LICENCES, contents.licences.as_bytes())?;
        for program in contents.programs {
            copy_file(&program.file, &program.volume_path, volume)?;
        }
        for (path, contents) in contents.boot_files.map_or(Ok(Vec::new()), BootFiles::files)? {
            volume.put(&path, &contents)?;
        }
        // Where what the user deletes waits: the Recycle Bin.
        volume.make_folder(&view.to_disk(standard::BIN))?;
        for folder in accounts::folders(&contents.added.users) {
            volume.make_folder(&folder)?;
        }
        for (path, list) in accounts::lists(&contents.added.users) {
            volume.put(path, list.as_bytes())?;
        }
        // Last, because it may take the place of what is there.
        for added in &contents.added.files {
            copy_file(&added.file, &added.volume_path, volume)?;
        }
        Ok(())
    })?;
    Ok(volume)
}

/// Writes a GPT disk: both copies of the partition table, and each partition with its contents, of
/// which zeros at the end can be left out. What `out` holds already has to be zeros, as in a new file:
/// those of the partitions are not written, so that a large volume takes no more room on this computer
/// than what is on it.
fn write_disk<W: Write + Seek>(out: &mut W, disk: Disk, partitions: &[(Partition, &[u8])]) -> Result<()> {
    /// The pieces that are looked at, and left out if they are zeros.
    const PIECE: usize = 64 * 1024;
    let units = disk.units();
    let table: Vec<&Partition> = partitions.iter().map(|(partition, _)| partition).collect();
    let entries = gpt_entries(&table, units);
    let entries_crc = crc32(&entries);
    // These three are in sectors of the disk, as the table has them.
    let last_lba = disk.sectors / units - 1;
    let backup_entries_lba = last_lba - GPT_ENTRY_BYTES / u64::from(disk.sector_bytes);
    let header = |current_lba, backup_lba, entries_lba| {
        gpt_header(disk, current_lba, backup_lba, entries_lba, entries_crc)
    };

    let mut write_at = |lba: u64, bytes: &[u8]| -> Result<()> {
        for (index, piece) in (0..).zip(bytes.chunks(PIECE)) {
            if piece.iter().any(|&byte| byte != 0) {
                out.seek(SeekFrom::Start(lba * SECTOR + index * PIECE as u64))?;
                out.write_all(piece)?;
            }
        }
        Ok(())
    };
    write_at(0, &protective_mbr(disk.sectors / units))?;
    write_at(units, &header(1, last_lba, 2))?;
    write_at(2 * units, &entries)?;
    for (partition, contents) in partitions {
        if contents.len() as u64 > partition.sectors * SECTOR {
            return Err(format!("the contents of partition {:?} do not fit into it", partition.name).into());
        }
        write_at(partition.first_lba, contents)?;
    }
    write_at(backup_entries_lba * units, &entries)?;
    write_at(last_lba * units, &header(last_lba, 1, backup_entries_lba))?;
    out.flush()?;
    Ok(())
}

/// Builds the complete disk image.
pub fn build_image(kernel_efi: &Path, contents: &Contents<'_>, made_for: MadeFor, out: &Path) -> Result<()> {
    let layout = Layout::of(made_for.sector_bytes)?.with_room_for(contents.added.bytes()?);
    let sector_bytes = made_for.sector_bytes;
    let esp = boot_volume(kernel_efi, contents, layout.esp_sectors, sector_bytes, &[])?;
    let data = if made_for.is_encrypted {
        let volume = data_volume(contents, encrypted::sectors_in(layout.data_sectors)?, made_for, false)?;
        encrypted::around(volume, layout.data_sectors)
    } else {
        data_volume(contents, layout.data_sectors, made_for, false)?
    };
    let swap_sectors = u64::from(made_for.swap_mib) * MIB;
    let swap = swap::header(swap_sectors);
    let mut partitions = vec![
        (
            Partition {
                type_guid: TYPE_ESP,
                unique_guid: ESP_GUID,
                first_lba: ESP_START,
                sectors: layout.esp_sectors,
                name: "EFI System",
            },
            esp.as_slice(),
        ),
        (
            Partition {
                type_guid: match made_for.file_system {
                    VolumeKind::Fat32 if !made_for.is_encrypted => TYPE_BASIC_DATA,
                    _ => TYPE_DUFFOS_DATA,
                },
                unique_guid: DATA_GUID,
                first_lba: layout.data_start(),
                sectors: layout.data_sectors,
                name: "DuffOS",
            },
            data.as_slice(),
        ),
    ];
    if swap_sectors != 0 {
        let partition = Partition {
            type_guid: TYPE_DUFFOS_SWAP,
            unique_guid: SWAP_GUID,
            first_lba: layout.data_end(),
            sectors: swap_sectors,
            name: swap::PARTITION_NAME,
        };
        partitions.push((partition, swap.as_slice()));
    }
    let sectors = layout.image_sectors() + swap_sectors;
    let mut image = fs::File::create(out)?;
    image.set_len(sectors * SECTOR)?;
    write_disk(&mut image, Disk { guid: DISK_GUID, sectors, sector_bytes }, &partitions)
}

/// Builds the live image: a GPT disk, in memory, with the data partition
/// alone. The kernel finds the root file system on it the way it does on
/// the disk image. That is FAT32: the image is made for memory, where no power cut
/// leaves anything behind, and another computer can read what is on the medium.
pub fn build_live_image(contents: &Contents<'_>) -> Result<Vec<u8>> {
    let data = data_volume(contents, LIVE_DATA_SECTORS, MadeFor::LIVE, true)?;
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
    let disk = Disk { guid: LIVE_DISK_GUID, sectors: LIVE_IMAGE_SECTORS, sector_bytes: USUAL_SECTOR_BYTES };
    write_disk(&mut image, disk, &partitions)?;
    Ok(image.into_inner())
}

/// Builds the boot volume of a live medium: the kernel, and the live image
/// where the kernel looks for it.
pub fn build_live_boot_volume(kernel_efi: &Path, contents: &Contents<'_>) -> Result<Vec<u8>> {
    let live_image = build_live_image(contents)?;
    boot_volume(kernel_efi, contents, LIVE_BOOT_SECTORS, USUAL_SECTOR_BYTES, &[("/DUFFOS/LIVE.IMG", &live_image)])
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
    fn the_type_of_the_partition_says_which_file_system_it_has() {
        assert_eq!(TYPE_BASIC_DATA.to_disk(), duffos_fs::gpt::Guid::BASIC_DATA.0);
        assert_eq!(TYPE_DUFFOS_DATA.to_disk(), duffos_fs::gpt::Guid::DUFFOS_DATA.0);
        assert_eq!(TYPE_DUFFOS_SWAP.to_disk(), swap::PARTITION_TYPE.0);
    }

    #[test]
    fn a_file_that_is_added_is_on_the_volume_whatever_was_there() {
        let rootfs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rootfs");
        let numbers = rootfs.join("samples/numbers.txt");
        let added = |file: &Path, path: &str| AddedFile {
            file: file.to_path_buf(),
            volume_path: crate::programs::names_in(path).unwrap(),
        };
        let long = rootfs.join("Home/Documents/Welcome.txt");
        for file_system in [VolumeKind::Fat32, VolumeKind::Duff] {
            let volume_with = |files: &[AddedFile]| {
                let added = &Added { files: files.to_vec(), users: Users::default() };
                let contents = Contents { rootfs: &rootfs, programs: &[], languages: &[], licences: "MIT\n", boot_files: None, added };
                data_volume(&contents, LIVE_DATA_SECTORS, MadeFor { file_system, ..MadeFor::USUAL }, false)
            };
            // Into folders that are not there, in place of a file, and in place
            // of a longer one under a name in other letters.
            let volume = volume_with(&[
                added(&numbers, "/Old Programs/2026/a file with a long name.txt"),
                added(&long, "/samples/hello.txt"),
                added(&numbers, "/HOME/documents/welcome.TXT"),
            ])
            .unwrap();
            files::look_at(volume, |volume| {
                for (path, source) in [
                    ("Old Programs/2026/a file with a long name.txt", &numbers),
                    ("samples/hello.txt", &long),
                    ("Home/Documents/Welcome.txt", &numbers),
                    // What was not named is as it was.
                    ("samples/numbers.txt", &numbers),
                ] {
                    assert_eq!(volume.read(path)?, std::fs::read(source)?, "{path}");
                }
                Ok(())
            })
            .unwrap();

            // A file this computer does not have, and one below a file.
            let error = volume_with(&[added(&rootfs.join("nothing"), "/nothing")]).unwrap_err().to_string();
            assert!(error.starts_with("cannot read "), "{error}");
            let error = volume_with(&[added(&numbers, "/samples/hello.txt/more")]).unwrap_err().to_string();
            assert!(error.starts_with("cannot put ") && error.contains(" as /samples/hello.txt/more: "), "{error}");
        }
    }

    #[test]
    fn an_image_is_larger_for_what_the_usual_one_has_no_room_for() {
        let mib_with = |bytes| Layout::USUAL.with_room_for(bytes).image_sectors() / MIB;
        assert_eq!([0, ADDED_BYTES, ADDED_BYTES + 1, 2 * ADDED_BYTES].map(mib_with), [128, 128, 129, 160]);
    }

    #[test]
    fn a_volume_with_users_has_a_home_for_each_and_none_for_everybody() {
        let rootfs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rootfs");
        let mut added = Added::default();
        for words in ["Anna:secret", "Bruno::standard"] {
            accounts::add(&mut added.users, words).unwrap();
        }
        let contents = Contents { rootfs: &rootfs, programs: &[], languages: &[], licences: "MIT\n", boot_files: None, added: &added };
        for file_system in [VolumeKind::Fat32, VolumeKind::Duff] {
            let volume = data_volume(&contents, LIVE_DATA_SECTORS, MadeFor { file_system, ..MadeFor::USUAL }, false).unwrap();
            files::look_at(volume, |volume| {
                for file in ["Users/anna/Documents/Welcome.txt", "System/Users/users.txt", "System/Users/users.old"] {
                    volume.read(file).unwrap_or_else(|error| panic!("{file}: {error}"));
                }
                assert_eq!(volume.list("Users/anna/Desktop")?.len(), standard::SEVEN.len());
                for (inside, folder) in [("Users", "bruno"), ("System/Users/2", "Registry"), ("System/Users/1", "Recycle")] {
                    let is_there = volume.list(inside)?.iter().any(|(name, is_folder, _)| name == folder && *is_folder);
                    assert!(is_there, "{inside}/{folder}");
                }
                if file_system == VolumeKind::Duff {
                    // The system has its own, and who is given what is for the first start to say.
                    for (path, rights) in [("/System", "rw r- 0"), ("/System/Users/users.txt", "rw r- 0"), ("/docs", "rw rw 1")] {
                        assert_eq!(volume.rights(path)?, rights, "{path}");
                    }
                }
                // These are what a computer has without accounts.
                for (inside, folder) in [("", "Home"), ("System", "Recycle")] {
                    assert!(volume.list(inside)?.iter().all(|(name, ..)| name != folder), "{inside}/{folder}");
                }
                Ok(())
            })
            .unwrap();
        }
    }

    #[test]
    fn a_live_medium_has_the_icon_that_installs_and_nobody_gets_it_from_there() {
        let rootfs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rootfs");
        let contents = Contents { rootfs: &rootfs, programs: &[], languages: &[], licences: "MIT\n", boot_files: None, added: &Added::default() };
        for is_live in [true, false] {
            let volume = data_volume(&contents, LIVE_DATA_SECTORS, MadeFor::LIVE, is_live).unwrap();
            let icons = files::look_at(volume, |volume| volume.list(standard::FOLDER)).unwrap();
            assert_eq!(icons.iter().any(|(name, ..)| *name == standard::INSTALL.file_name()), is_live);
        }
        // What the installation leaves out is this very file.
        assert_eq!(duffos_setup::LIVE_ICON, format!("{}/{}", standard::FOLDER, standard::INSTALL.file_name()));
    }
}
