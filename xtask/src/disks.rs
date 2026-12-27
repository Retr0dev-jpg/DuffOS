//! The disks of a scenario's machine as this computer has them: files. They
//! are made here if they are further disks (`option target-disk`), changed
//! before the machine starts, and looked at after it has ended.
//!
//! The partition table is read with the code of the kernel (`crates/fs`),
//! the volumes in the partitions as [`files`] says.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::Path;

use duffos_boot::volume;
use duffos_fs::block::{BlockDevice, BlockError, Partition, SECTOR_SIZE, check_range};
use duffos_fs::gpt::{self, GptError, GptPartition, Guid, Table};
use duffos_fs::{parts, swap};

use crate::image::{MadeFor, USUAL_SECTOR_BYTES};
use crate::Result;

mod boot;
pub mod cuts;
mod damage;
pub mod encrypted;
pub mod files;
mod newer;
mod linux;
mod original;
pub mod overlay;
pub mod recording;
pub mod second;
mod setup;
mod stick;
mod table;
mod windows;

pub use boot::{BootChange, Update, sector_of, sector_of_used_kernel};
pub use damage::{Damage, cut_repair_off as cut_fat32_repair_off};
pub use encrypted::Secrets;
use encrypted::Whose;
use files::Entry;
pub use newer::{Newer, cut_repair_off, make_newer};
pub use original::Original;
pub use stick::Volumes;
#[cfg(test)]
pub use stick::make as make_stick;
pub use table::describe;
pub use windows::format_over;

const MIB: u64 = 1024 * 1024;
/// The partition the system has its volume in, by the name in the table.
pub const SYSTEM_PARTITION: &str = "DuffOS";

/// What a further disk holds before the machine starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Contents {
    /// Nothing: every sector is full of zeros, as on a new disk.
    Empty,
    /// The partition table of an older computer (an MBR), with one
    /// partition of the type Windows gives its volumes, and nothing in it.
    Mbr,
    /// DuffOS, as on a disk the disk image was written to.
    System,
    /// The same with identifiers of its own in the partition table, as on a
    /// disk that DuffOS was installed on: nothing on it can be taken for
    /// the disk image.
    Installed,
    /// Another system, in the way Windows divides a disk, and free room
    /// behind it (see `windows.rs`).
    Windows,
    /// The same with something that keeps DuffOS from going beside it.
    WindowsBut(windows::State),
    /// Another system, in the way Linux divides a disk, with free room before
    /// and behind its last partition (see `linux.rs`).
    Linux,
    /// DuffOS as its own installation puts it on an empty disk: it starts with
    /// the boot manager (see `setup.rs`).
    Setup,
    /// The same beside the other system, in the room behind it.
    WindowsAndSetup,
    /// Volumes with files, as on a stick that somebody brings along (see `stick.rs`).
    Volumes(Volumes),
    /// The mark of a volume that is locked with a password, and nothing behind it: what
    /// there is to see of one from outside.
    Locked,
    /// Nothing but a partition for memory of programs.
    Swap,
    /// Volumes that nobody should trust.
    Strange,
    /// The same with a table that cannot be.
    StrangeTable,
}

impl Contents {
    /// The name a script uses for it.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "empty" => Some(Contents::Empty),
            "mbr" => Some(Contents::Mbr),
            "system" => Some(Contents::System),
            "installed" => Some(Contents::Installed),
            "windows" => Some(Contents::Windows),
            "bitlocker" => Some(Contents::WindowsBut(windows::State::Encrypted)),
            "dynamic" => Some(Contents::WindowsBut(windows::State::Dynamic)),
            "damaged" => Some(Contents::WindowsBut(windows::State::Damaged)),
            "linux" => Some(Contents::Linux),
            "setup" => Some(Contents::Setup),
            "windows+setup" => Some(Contents::WindowsAndSetup),
            "locked" => Some(Contents::Locked),
            "swap" => Some(Contents::Swap),
            "strange" => Some(Contents::Strange),
            "strange-table" => Some(Contents::StrangeTable),
            _ => Volumes::parse(name).map(Contents::Volumes),
        }
    }

    /// The partition that is meant on such a disk if nobody says which one.
    pub fn main_partition(&self) -> &str {
        match self {
            Contents::Volumes(volumes) => volumes.first(),
            Contents::Swap => swap::PARTITION_NAME,
            _ => SYSTEM_PARTITION,
        }
    }

    /// Whether DuffOS starts from such a disk.
    pub fn is_duffos(&self) -> bool {
        matches!(self, Contents::System | Contents::Installed) || self.has_boot_manager()
    }

    /// Whether it is divided as the disk image, whose volume can leave room for a key area.
    pub fn is_a_copy(&self) -> bool {
        matches!(self, Contents::System | Contents::Installed)
    }

    /// Whether the boot manager starts it.
    pub fn has_boot_manager(&self) -> bool {
        matches!(self, Contents::Setup | Contents::WindowsAndSetup)
    }

    /// Whether another system is on it, which a program plays.
    pub fn has_other_system(&self) -> bool {
        matches!(self, Contents::Windows | Contents::WindowsBut(_) | Contents::Linux | Contents::WindowsAndSetup)
    }
}

/// What the further disks hold that is built first.
pub trait Sources {
    /// Writes the disk image to a file.
    fn system(&self, file: &Path, made_for: MadeFor) -> Result<()>;
    /// The program that plays another system.
    fn stand_in(&self) -> Result<Vec<u8>>;
}

/// What opens a volume of the system that is to be encrypted, and whose password it is.
pub type Encryption<'a> = Option<(&'a Secrets, Whose<'a>)>;

/// Makes the file of the further disk with this index, counted from 0, of
/// `mib` MiB. The file system it is made for is that of the system, if it holds
/// one. The `encryption` is for one that is installed; a copy of the disk image is
/// encrypted afterwards ([`encrypt`]).
pub fn make(
    file: &Path,
    index: usize,
    mib: u32,
    contents: &Contents,
    made_for: MadeFor,
    encryption: Encryption<'_>,
    sources: &impl Sources,
) -> Result<()> {
    let sector_bytes = made_for.sector_bytes;
    match contents {
        Contents::Empty => new_file(file, mib).map(drop),
        Contents::Mbr => {
            /// The type of NTFS volumes.
            const NTFS: u8 = 0x07;
            let (first, end) = (MIB / SECTOR_SIZE as u64, u64::from(mib) * MIB / SECTOR_SIZE as u64);
            let sector = mbr(&[(NTFS, first, end.saturating_sub(first))], sector_bytes);
            Ok(new_file(file, mib)?.write_all(&sector)?)
        }
        Contents::System => {
            sources.system(file, made_for)?;
            grow(file, u64::from(mib)).map(drop)
        }
        Contents::Installed => {
            sources.system(file, made_for)?;
            grow(file, u64::from(mib))?;
            identify(file, index)
        }
        _ if contents.has_other_system() && sector_bytes != USUAL_SECTOR_BYTES => {
            Err(format!("a disk with another system is not made for sectors of {sector_bytes} bytes").into())
        }
        Contents::Windows => windows::make(file, index, mib, &sources.stand_in()?),
        &Contents::WindowsBut(state) => windows::make_with(state, file, index, mib, &sources.stand_in()?),
        Contents::Linux => linux::make(file, index, mib, &sources.stand_in()?),
        Contents::Setup => setup::make(file, index, mib, made_for, false, encryption, sources),
        Contents::WindowsAndSetup => setup::make(file, index, mib, made_for, true, encryption, sources),
        Contents::Volumes(volumes) => stick::make(file, index, mib, sector_bytes, volumes),
        Contents::Locked => Ok(new_file(file, mib)?.write_all(b"DUFFLOCK\x01")?),
        Contents::Swap => make_swap(file, index, mib),
        Contents::Strange => stick::make_strange(file, mib),
        Contents::StrangeTable => stick::make_strange_table(file, mib),
    }
}

/// An empty disk of `mib` MiB. What was in the file before is gone, and what
/// it gets here is full of zeros without taking room on this computer.
fn new_file(file: &Path, mib: u32) -> Result<File> {
    let disk = File::create(file)?;
    disk.set_len(u64::from(mib) * MIB)?;
    Ok(disk)
}

/// A partition of a disk that another system has divided.
struct Part {
    type_guid: Guid,
    /// As it is on the first further disk (see [`own_guid`]).
    unique_guid: Guid,
    mib: u64,
    /// Without a name it is room that belongs to nobody.
    name: &'static str,
}

/// Makes the file of a disk of `mib` MiB, the further disk with this index, and
/// divides it: the parts lie one behind the other from the first MiB on.
fn divide(file: &Path, index: usize, mib: u32, disk_guid: Guid, parts: &[Part]) -> Result<(ImageFile, Table)> {
    const MIB_SECTORS: u64 = MIB / SECTOR_SIZE as u64;
    new_file(file, mib)?;
    let mut disk = ImageFile::open_to_change(file)?;
    let mut table = Table::new(&disk, own_guid(disk_guid, index)).map_err(|e| e.to_string())?;
    let mut first_lba = MIB_SECTORS;
    for &Part { type_guid, unique_guid, mib, name } in parts {
        let last_lba = first_lba + mib * MIB_SECTORS - 1;
        if !name.is_empty() {
            let unique_guid = own_guid(unique_guid, index);
            let partition = GptPartition { number: 0, type_guid, unique_guid, first_lba, last_lba, name: name.into() };
            table.add(&partition).map_err(|e| format!("there is no room for {name:?} on {mib} MiB: {e}"))?;
        }
        first_lba = last_lba + 1;
    }
    table.write(&mut disk).map_err(|e| e.to_string())?;
    Ok((disk, table))
}

/// Makes a disk with a partition for memory of programs, which takes all but the first and the last MiB.
fn make_swap(file: &Path, index: usize, mib: u32) -> Result<()> {
    let guid = |last| Guid::from_fields(0xD0FF_055A, 0x5C04, 0x4D1F, [0x80, last, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
    let part = Part {
        type_guid: swap::PARTITION_TYPE,
        unique_guid: guid(2),
        mib: u64::from(mib).saturating_sub(2),
        name: swap::PARTITION_NAME,
    };
    let (mut disk, table) = divide(file, index, mib, guid(1), &[part])?;
    let partition = &table.partitions()[0];
    disk.write(partition.first_lba, &swap::header(partition.sectors())).map_err(|e| e.to_string())?;
    Ok(())
}

/// Gives a disk that holds a copy of the disk image identifiers of its own, and
/// a table that knows how large the disk is.
fn identify(file: &Path, index: usize) -> Result<()> {
    let mut disk = ImageFile::open_to_change(file)?;
    let old = gpt::read(&mut disk).map_err(|e| e.to_string())?;
    // The new one is to count in the same sectors.
    disk.sector_bytes = old.sector_bytes;
    let mut table = Table::new(&disk, own_guid(old.disk_guid, index)).map_err(|e| e.to_string())?;
    for partition in old.partitions {
        let unique_guid = own_guid(partition.unique_guid, index);
        table.add(&GptPartition { unique_guid, ..partition }).map_err(|e| e.to_string())?;
    }
    Ok(table.write(&mut disk).map_err(|e| e.to_string())?)
}

/// The identifier that something has on the further disk with this index, if
/// it has `guid` on the disk image or in the source: the fourth group begins
/// with 81 on the first of them, with 82 on the second and so on, in place of
/// 80. So a script can name a partition, and no two disks have the same.
fn own_guid(guid: Guid, index: usize) -> Guid {
    let mut bytes = guid.0;
    bytes[8] = 0x81 + index as u8;
    Guid(bytes)
}

/// The beginning of a disk with an MBR and these partitions, at most four: type, first
/// sector and how many there are, in units of 512 bytes. The numbers in it are of the
/// sectors of the disk, which have `sector_bytes` bytes.
fn mbr(partitions: &[(u8, u64, u64)], sector_bytes: u32) -> [u8; SECTOR_SIZE] {
    /// A place that cannot be said in cylinders, heads and sectors.
    const BY_NUMBER: [u8; 3] = [0xFE, 0xFF, 0xFF];
    let units = u64::from(sector_bytes) / SECTOR_SIZE as u64;
    let number = |sectors: u64| u32::try_from(sectors / units).unwrap_or(u32::MAX).to_le_bytes();
    let mut sector = [0; SECTOR_SIZE];
    for (&(kind, first, count), entry) in partitions.iter().zip(sector[446..510].chunks_mut(16)) {
        entry[1..4].copy_from_slice(&BY_NUMBER);
        entry[4] = kind;
        entry[5..8].copy_from_slice(&BY_NUMBER);
        entry[8..12].copy_from_slice(&number(first));
        entry[12..16].copy_from_slice(&number(count));
    }
    sector[510..].copy_from_slice(&[0x55, 0xAA]);
    sector
}

/// Fills one 512-byte sector of a disk with zeros. Returns which bytes of the
/// disk those are, as [`grow`] does.
pub fn zero_sector(image: &Path, sector: u64) -> Result<Range<u64>> {
    let mut file = fs::OpenOptions::new().write(true).open(image)?;
    let sectors = file.metadata()?.len() / SECTOR_SIZE as u64;
    if sector >= sectors {
        return Err(format!("sector {sector} is not on the disk image, which has {sectors} sectors").into());
    }
    let start = sector * SECTOR_SIZE as u64;
    file.seek(SeekFrom::Start(start))?;
    file.write_all(&[0; SECTOR_SIZE])?;
    Ok(start..start + SECTOR_SIZE as u64)
}

/// Makes the file of a disk `mib` MiB long by adding zeros to its end. The
/// partition table in it goes on describing a disk of the old size.
pub fn grow(image: &Path, mib: u64) -> Result<Range<u64>> {
    let file = fs::OpenOptions::new().write(true).open(image)?;
    let now = file.metadata()?.len();
    match mib.checked_mul(MIB) {
        Some(wanted) if wanted >= now => {
            file.set_len(wanted)?;
            Ok(now..wanted)
        }
        _ => Err(format!("a disk of {mib} MiB is not as large as the disk image, which has {} MiB", now / MIB).into()),
    }
}

/// A file that the kernel looks for on the volume the firmware starts it from: its path
/// and what is in it.
pub type ForTheKernel = (&'static str, Vec<u8>);

/// The file in which a person tells the kernel how it is to start.
pub fn boot_options(text: &str) -> ForTheKernel {
    (volume::OPTIONS, format!("{text}\r\n").into_bytes())
}

/// Puts files for the kernel on the volume of a disk that the firmware starts from.
/// Returns which bytes of the disk are others now.
pub fn write_for_the_kernel(image: &Path, files: &[ForTheKernel]) -> Result<Vec<Range<u64>>> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    change_efi_partition(image, |mut volume| {
        put_for_the_kernel(&mut volume, files)?;
        Ok(volume)
    })
}

/// The EFI partition of a disk.
fn efi_partition(image: &Path) -> Result<GptPartition> {
    let table = gpt::read(&mut ImageFile::open(image)?).map_err(|e| format!("{}: {e}", image.display()))?;
    let efi = table.partitions.iter().find(|partition| partition.type_guid == Guid::EFI_SYSTEM);
    Ok(efi.ok_or_else(|| format!("{} has no EFI partition", image.display()))?.clone())
}

/// Has `change` make another one of the EFI partition of a disk, which it gets as
/// its bytes. Returns which bytes of the disk are others now.
fn change_efi_partition(image: &Path, change: impl FnOnce(Vec<u8>) -> Result<Vec<u8>>) -> Result<Vec<Range<u64>>> {
    change_partition(image, &efi_partition(image)?, change)
}

/// The same for any partition. Of one that is encrypted `change` gets what is in it.
fn change_partition(
    image: &Path,
    partition: &GptPartition,
    change: impl FnOnce(Vec<u8>) -> Result<Vec<u8>>,
) -> Result<Vec<Range<u64>>> {
    let mut disk = ImageFile::open_to_change(image)?;
    let there = disk.contents(partition)?;
    let volume = change(encrypted::decrypted(there.clone())?)?;
    disk.write_changes(partition.first_lba, &encrypted::encrypted_again(there, volume)?)
}

/// The same on the volume itself, before it goes on a medium.
pub fn put_for_the_kernel(volume: &mut Vec<u8>, files: &[ForTheKernel]) -> Result<()> {
    files::change(volume, |volume| files.iter().try_for_each(|(path, contents)| volume.put(path, contents)))
}

/// The file of a disk, for the code of the kernel. It can also be a disk of this
/// computer, where the system shows one as a file.
pub struct ImageFile {
    file: File,
    sectors: u64,
    /// Bytes in the sectors of the disk. It takes smaller requests all the same.
    sector_bytes: u32,
}

impl ImageFile {
    pub fn open(image: &Path) -> Result<Self> {
        Self::with(image, File::open(image))
    }

    pub fn open_to_change(image: &Path) -> Result<Self> {
        Self::with(image, fs::OpenOptions::new().read(true).write(true).open(image))
    }

    fn with(image: &Path, file: std::io::Result<File>) -> Result<Self> {
        let said = |e: std::io::Error| format!("cannot open {}: {e}", image.display());
        let mut file = file.map_err(said)?;
        // Of a disk only its end says how large it is.
        let sectors = file.seek(SeekFrom::End(0)).map_err(said)? / SECTOR_SIZE as u64;
        Ok(Self { file, sectors, sector_bytes: USUAL_SECTOR_BYTES })
    }

    /// The bytes of a partition.
    fn contents(&mut self, partition: &GptPartition) -> Result<Vec<u8>> {
        let mut bytes = vec![0; partition_bytes(partition)?];
        self.read(partition.first_lba, &mut bytes).map_err(|e| format!("partition {:?}: {e}", partition.name))?;
        Ok(bytes)
    }

    /// Writes `bytes` from the sector `lba` on, but leaves out what is there
    /// already. The zeros of a new file are not written then, so that a
    /// large empty volume takes no room on this computer. Returns which bytes
    /// of the disk are others now, in whole sectors.
    fn write_changes(&mut self, lba: u64, bytes: &[u8]) -> Result<Vec<Range<u64>>> {
        let mut changed: Vec<Range<u64>> = Vec::new();
        let mut there = vec![0; MIB as usize];
        for (index, piece) in (0..).zip(bytes.chunks(MIB as usize)) {
            let place = lba + index * (MIB / SECTOR_SIZE as u64);
            let there = &mut there[..piece.len()];
            self.read(place, there).map_err(|e| e.to_string())?;
            if there == piece {
                continue;
            }
            self.write(place, piece).map_err(|e| e.to_string())?;
            for (sector, (old, new)) in (place..).zip(there.chunks(SECTOR_SIZE).zip(piece.chunks(SECTOR_SIZE))) {
                if old == new {
                    continue;
                }
                let start = sector * SECTOR_SIZE as u64;
                let end = start + SECTOR_SIZE as u64;
                match changed.last_mut() {
                    Some(last) if last.end == start => last.end = end,
                    _ => changed.push(start..end),
                }
            }
        }
        Ok(changed)
    }

    fn go_to(&mut self, lba: u64, bytes: usize) -> std::result::Result<(), BlockError> {
        check_range(self.sectors, lba, bytes)?;
        let place = SeekFrom::Start(lba * SECTOR_SIZE as u64);
        self.file.seek(place).map(drop).map_err(|_| BlockError::DeviceError)
    }
}

impl BlockDevice for ImageFile {
    fn sector_count(&self) -> u64 {
        self.sectors
    }

    fn native_sector_bytes(&self) -> u32 {
        self.sector_bytes
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> std::result::Result<(), BlockError> {
        self.go_to(lba, buffer.len())?;
        self.file.read_exact(buffer).map_err(|_| BlockError::DeviceError)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> std::result::Result<(), BlockError> {
        self.go_to(lba, data.len())?;
        self.file.write_all(data).map_err(|_| BlockError::DeviceError)
    }

    fn flush(&mut self) -> std::result::Result<(), BlockError> {
        self.file.flush().map_err(|_| BlockError::DeviceError)
    }
}

/// The partition with the name `name` of a disk. The old table has no names, and a disk
/// without one has none either: there it is the volume that calls itself so.
fn partition_named(image: &Path, name: &str) -> Result<GptPartition> {
    let mut disk = ImageFile::open(image)?;
    let table = match gpt::read(&mut disk) {
        Ok(table) => table,
        Err(GptError::NoTable) => return volume_named(image, &mut disk, name),
        Err(error) => return Err(format!("{}: {error}", image.display()).into()),
    };
    match table.partitions.iter().find(|partition| partition.name == name) {
        Some(partition) => Ok(partition.clone()),
        None => {
            let names: Vec<&str> = table.partitions.iter().map(|partition| partition.name.as_str()).collect();
            Err(format!("{} has no partition {name:?}, only: {}", image.display(), names.join(", ")).into())
        }
    }
}

fn volume_named(image: &Path, disk: &mut ImageFile, name: &str) -> Result<GptPartition> {
    // Nothing on the disk says how large its sectors are. Only one of the sizes fits.
    for sector_bytes in [USUAL_SECTOR_BYTES, 4096] {
        disk.sector_bytes = sector_bytes;
        let parts = parts::find(disk).map_err(|e| format!("{}: {e}", image.display()))?;
        if let Some(part) = parts.into_iter().find(|part| part.label == name) {
            return Ok(GptPartition {
                number: part.partition,
                type_guid: Guid::BASIC_DATA,
                unique_guid: Guid([0; 16]),
                first_lba: part.first,
                last_lba: part.first + part.sectors - 1,
                name: part.label,
            });
        }
    }
    Err(format!("{} has no GUID partition table, and no volume {name:?}", image.display()).into())
}

/// Bytes in the sectors that the partition table of a disk counts in.
pub fn table_counts_in(image: &Path) -> Result<u32> {
    let table = gpt::read(&mut ImageFile::open(image)?).map_err(|e| format!("{}: {e}", image.display()))?;
    Ok(table.sector_bytes)
}

/// Writes the partition with the name `name` of a disk into a file of its own, for a
/// program that wants a volume and no disk. Its zeros take no room there.
pub fn copy_partition(image: &Path, name: &str, to: &Path) -> Result<()> {
    let partition = partition_named(image, name)?;
    let contents = ImageFile::open(image)?.contents(&partition)?;
    File::create(to)?.set_len(contents.len() as u64)?;
    ImageFile::open_to_change(to)?.write_changes(0, &contents)?;
    Ok(())
}

/// Loads the partition with the name `name` of a disk into memory, so that
/// the volume in it can be looked at. Of one that is encrypted that is what the system sees.
fn load_partition(image: &Path, name: &str) -> Result<Vec<u8>> {
    let partition = partition_named(image, name)?;
    encrypted::decrypted(ImageFile::open(image)?.contents(&partition)?)
}

/// Encrypts the volume of a partition that was made for it ([`MadeFor::is_encrypted`]).
/// Returns which bytes of the disk are others now.
pub fn encrypt(image: &Path, name: &str, secrets: &Secrets, whose: Whose<'_>) -> Result<Vec<Range<u64>>> {
    let partition = partition_named(image, name)?;
    let mut disk = ImageFile::open_to_change(image)?;
    let mut bytes = disk.contents(&partition)?;
    encrypted::encrypt(&mut bytes, name, secrets, whose)?;
    disk.write_changes(partition.first_lba, &bytes)
}

/// Whether a password or a recovery key opens the volume in a partition. Whoever looks at that
/// from now on sees what is in it.
pub fn unlock(image: &Path, name: &str, typed: &str) -> Result<bool> {
    let partition = partition_named(image, name)?;
    let mut place = Partition::new(ImageFile::open(image)?, partition.first_lba, partition.sectors());
    encrypted::unlock(place.as_mut().map_err(|e| e.to_string())?, typed)
}

/// Where a text is on a disk, on any of its sectors: the first byte of it. The name of a file is
/// there as it is written on a DuffFS volume; FAT32 has it in the form of old, in eleven large
/// letters with blanks between the name and what is behind the dot.
pub fn find_on_disk(image: &Path, text: &str) -> Result<Option<u64>> {
    const PIECE: usize = 16 * MIB as usize;
    let mut disk = File::open(image)?;
    let mut piece = Vec::new();
    let mut at = 0;
    loop {
        // What was cut in two at the end of the last piece is looked at once more.
        let kept = piece.split_off(piece.len().saturating_sub(text.len() - 1));
        at += piece.len() as u64;
        piece = kept;
        let before = piece.len();
        Read::by_ref(&mut disk).take(PIECE as u64).read_to_end(&mut piece)?;
        if let Some(found) = piece.windows(text.len()).position(|bytes| bytes == text.as_bytes()) {
            return Ok(Some(at + found as u64));
        }
        if piece.len() == before {
            return Ok(None);
        }
    }
}

fn partition_bytes(partition: &GptPartition) -> Result<usize> {
    let bytes = partition.sectors().checked_mul(SECTOR_SIZE as u64).and_then(|bytes| usize::try_from(bytes).ok());
    bytes.ok_or_else(|| format!("partition {:?} is too large to be loaded", partition.name).into())
}

/// Whether a disk has a partition with the name `name` in its GUID partition table.
pub fn has_partition(image: &Path, name: &str) -> Result<bool> {
    let table = gpt::read(&mut ImageFile::open(image)?).map_err(|error| format!("{}: {error}", image.display()))?;
    Ok(table.partitions.iter().any(|partition| partition.name == name))
}

/// The sector of a disk with which the free room of the volume in one of its
/// partitions begins, if what is on the volume lies together at its start, as it
/// does on an image that was just built. The clusters fill the end of the
/// partition, so it is found from there.
pub fn first_free_sector(image: &Path, partition: &str) -> Result<u64> {
    let place = partition_named(image, partition)?;
    let free = files::look_at(load_partition(image, partition)?, |volume| volume.free_at_the_end())?;
    Ok(place.first_lba + place.sectors() - free / SECTOR_SIZE as u64)
}

/// The sector of a disk with which the pages begin that are moved to it, behind the header of the
/// partition for that.
pub fn first_sector_of_swap(image: &Path) -> Result<u64> {
    let place = partition_named(image, swap::PARTITION_NAME)?;
    Ok(place.first_lba + swap::PAGE_SECTORS)
}

/// How many pages of programs were moved to the partition of a disk for that. An error if one of them
/// is there so that it can be read.
///
/// What is encrypted looks like chance: that sixteen bytes are there twice in a page does not happen.
/// In a page of a program it does, if only because something in it is zero.
pub fn encrypted_pages(image: &Path) -> Result<usize> {
    const BLOCK: usize = 16;
    let pages = load_partition(image, swap::PARTITION_NAME)?;
    let mut count = 0;
    for (index, page) in pages.as_chunks::<{ swap::PAGE_BYTES }>().0.iter().enumerate().skip(1) {
        if page.iter().all(|&byte| byte == 0) {
            continue;
        }
        let mut blocks = page.as_chunks::<BLOCK>().0.to_vec();
        blocks.sort_unstable();
        if blocks.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(format!("page {index} of the partition {:?} is not encrypted", swap::PARTITION_NAME).into());
        }
        count += 1;
    }
    Ok(count)
}

/// Reads one file from a partition of a disk.
pub fn read_guest_file(image: &Path, partition: &str, path: &str) -> Result<Vec<u8>> {
    files::look_at(load_partition(image, partition)?, |volume| volume.read(path))
}

/// Says whose something in a partition of a disk is and who may do what with it: "rw r- 2".
pub fn guest_rights(image: &Path, partition: &str, path: &str) -> Result<String> {
    files::look_at(load_partition(image, partition)?, |volume| volume.rights(path))
}

/// Lists a folder of a partition of a disk.
pub fn list_guest_dir(image: &Path, partition: &str, path: &str) -> Result<Vec<Entry>> {
    files::look_at(load_partition(image, partition)?, |volume| volume.list(path))
}

/// Every file below a folder of a partition, by its path from there on.
pub fn files_below(image: &Path, partition: &str, folder: &str) -> Result<BTreeMap<String, Vec<u8>>> {
    files::look_at(load_partition(image, partition)?, |volume| {
        let (mut files, mut folders) = (BTreeMap::new(), vec![String::new()]);
        while let Some(below) = folders.pop() {
            for (name, is_dir, _) in volume.list(&format!("{folder}/{below}"))? {
                let path = format!("{below}{name}");
                if is_dir {
                    folders.push(format!("{path}/"));
                } else {
                    let contents = volume.read(&format!("{folder}/{path}"))?;
                    files.insert(path, contents);
                }
            }
        }
        Ok(files)
    })
}

/// Whether a partition of a disk has a file or a folder at `path`. What
/// cannot be read is an error, and no answer.
pub fn has_guest_path(image: &Path, partition: &str, path: &str) -> Result<bool> {
    files::look_at(load_partition(image, partition)?, |volume| {
        let mut folder = String::from("/");
        let mut is_folder = true;
        for name in path.split('/').filter(|name| !name.is_empty()) {
            // A file is no folder that could hold something with this name.
            if !is_folder {
                return Ok(false);
            }
            let entries = volume.list(&folder)?;
            let Some((name, is_dir, _)) = entries.into_iter().find(|(there, ..)| there.eq_ignore_ascii_case(name)) else {
                return Ok(false);
            };
            folder = format!("{}/{name}", folder.trim_end_matches('/'));
            is_folder = is_dir;
        }
        Ok(true)
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::image;
    use duffos_fs::block::MemoryDisk;
    use duffos_fs::duff::Duff;
    use duffos_fs::probe::{self, Content};
    use duffos_fs::{Timestamp, VolumeKind};
    use duffos_secrets::keyarea::{self, AREA_BYTES, KeyArea};
    use std::path::PathBuf;

    /// Nothing special, the other file system, and that one on a disk with large sectors.
    const USUAL: MadeFor = MadeFor::USUAL;
    const ON_FAT32: MadeFor = MadeFor { file_system: VolumeKind::Fat32, ..USUAL };
    const LARGE: MadeFor = MadeFor { sector_bytes: 4096, ..ON_FAT32 };

    /// A file in the folder for temporary files that goes when the test
    /// ends, and the one of the copy that can belong to it.
    pub(crate) struct Temporary(pub PathBuf);

    impl Temporary {
        pub fn new(name: &str) -> Self {
            Self(std::env::temp_dir().join(format!("duffos-xtask-{name}-{}.img", std::process::id())))
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
            let _ = fs::remove_file(self.0.with_extension("img.made"));
        }
    }

    /// What a disk is made from that holds nothing which is built.
    pub(super) struct NothingBuilt;

    impl Sources for NothingBuilt {
        fn system(&self, _: &Path, _: MadeFor) -> Result<()> {
            panic!("no system goes on this disk");
        }

        fn stand_in(&self) -> Result<Vec<u8>> {
            panic!("no other system goes on this disk");
        }
    }

    /// A small system without programs, and what plays another one.
    pub(super) struct Small;

    /// A file that plays the kernel.
    fn kernel() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")
    }

    impl Sources for Small {
        fn system(&self, file: &Path, made_for: MadeFor) -> Result<()> {
            let rootfs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rootfs");
            // A program for the firmware begins with these two letters, and a boot manager
            // says of which version it is.
            let program = file.with_extension("program");
            fs::write(&program, "MZ plays the kernel and the\nDuffOS boot manager 0.0.1\n")?;
            let boot_files = image::BootFiles { version: "0.0.1".into(), kernel: program.clone(), manager: program.clone(), certificate: None };
            // An installation says in the folder of the programs which version they are of.
            let added = image::Added { files: vec![image::AddedFile {
                file: program.clone(),
                volume_path: ["System", "Apps", "test.app"].map(String::from).to_vec(),
            }], ..Default::default() };
            let contents =
                image::Contents { rootfs: &rootfs, programs: &[], languages: &[], licences: "MIT\n", boot_files: Some(&boot_files), added: &added };
            let built = image::build_image(&kernel(), &contents, made_for, file);
            fs::remove_file(&program)?;
            built
        }

        fn stand_in(&self) -> Result<Vec<u8>> {
            Ok(b"plays another system".into())
        }
    }

    fn table_of(image: &Path) -> std::result::Result<gpt::Gpt, gpt::GptError> {
        gpt::read(&mut ImageFile::open(image).unwrap())
    }

    #[test]
    fn a_volume_is_looked_at_by_the_name_of_its_partition() {
        let rootfs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rootfs");
        let contents = image::Contents { rootfs: &rootfs, programs: &[], languages: &[], licences: "MIT\n", boot_files: None, added: &image::Added::default() };
        let disk = Temporary::new("volume");
        let image = &disk.0;
        // The live image is a disk with one partition, the volume of the
        // system; written to a larger disk, its table is where it was.
        fs::write(image, image::build_live_image(&contents).unwrap()).unwrap();
        assert_eq!(grow(image, 64).unwrap().end, 64 * MIB);
        assert_eq!(fs::metadata(image).unwrap().len(), 64 * MIB);
        assert_eq!(table_of(image).unwrap().partitions.len(), 1);

        let hello = read_guest_file(image, "DuffOS", "/samples/hello.txt").unwrap();
        assert_eq!(hello, fs::read(rootfs.join("samples/hello.txt")).unwrap());
        let entries = list_guest_dir(image, "DuffOS", "/samples").unwrap();
        assert!(entries.contains(&("hello.txt".into(), false, hello.len() as u64)), "{entries:?}");
        assert!(list_guest_dir(image, "DuffOS", "/").unwrap().iter().any(|(name, is_dir, _)| name == "Home" && *is_dir));
        for (path, there) in [
            ("/", true),
            ("/samples/hello.txt", true),
            ("SAMPLES/Hello.TXT", true),
            ("/samples/", true),
            ("/samples/nothing.txt", false),
            ("/nothing/hello.txt", false),
            ("/samples/hello.txt/more", false),
        ] {
            assert_eq!(has_guest_path(image, "DuffOS", path).unwrap(), there, "{path}");
        }

        // The free room begins behind everything that is there: the bytes from
        // there on are the zeros the image was made of.
        let free = first_free_sector(image, SYSTEM_PARTITION).unwrap();
        let volume = partition_named(image, SYSTEM_PARTITION).unwrap();
        let end = volume.first_lba + volume.sectors();
        let bytes = fs::read(image).unwrap();
        let (used, rest) = bytes[..end as usize * SECTOR_SIZE].split_at(free as usize * SECTOR_SIZE);
        assert!(used[used.len() - 4096..].iter().any(|&byte| byte != 0));
        assert!(rest.iter().all(|&byte| byte == 0));

        // A partition that is not there is no volume without files.
        let error = has_guest_path(image, "EFI System", "/samples").unwrap_err().to_string();
        assert!(error.ends_with("has no partition \"EFI System\", only: DuffOS"), "{error}");
        // A sector of the table that is gone: the copy at the end of the
        // disk is where the smaller disk ended.
        zero_sector(image, 1).unwrap();
        assert!(read_guest_file(image, "DuffOS", "/samples/hello.txt").is_err());
        assert!(zero_sector(image, 64 * MIB / 512).is_err());
        assert!(grow(image, 63).is_err());
        assert!(grow(image, u64::MAX).is_err());
    }

    #[test]
    fn a_further_disk_is_empty_or_that_of_an_older_computer() {
        let disk = Temporary::new("further");
        let image = &disk.0;
        make(image, 0, 3, &Contents::Mbr, USUAL, None, &NothingBuilt).unwrap();
        let bytes = fs::read(image).unwrap();
        assert_eq!(bytes.len(), 3 * MIB as usize);
        assert_eq!(bytes[510..512], [0x55, 0xAA]);
        // One partition: its type, its first sector and how many it has.
        assert_eq!(bytes[446 + 4], 0x07);
        assert_eq!(bytes[446 + 8..446 + 12], 2048u32.to_le_bytes());
        assert_eq!(bytes[446 + 12..446 + 16], 4096u32.to_le_bytes());
        assert!(bytes[462..510].iter().chain(&bytes[512..]).all(|&byte| byte == 0));
        assert_eq!(table_of(image), Err(gpt::GptError::NoTable));
        assert!(list_guest_dir(image, "DuffOS", "/").is_err());

        // What was there before is gone from an empty one.
        make(image, 1, 1, &Contents::Empty, USUAL, None, &NothingBuilt).unwrap();
        assert_eq!(fs::read(image).unwrap(), vec![0; MIB as usize]);

        // The same partition in larger sectors.
        make(image, 0, 3, &Contents::Mbr, LARGE, None, &NothingBuilt).unwrap();
        let bytes = fs::read(image).unwrap();
        assert_eq!(bytes[446 + 8..446 + 12], 256u32.to_le_bytes());
        assert_eq!(bytes[446 + 12..446 + 16], 512u32.to_le_bytes());
    }

    #[test]
    fn a_disk_the_system_was_installed_on_is_not_a_copy_of_the_disk_image() {
        let (copy, installed) = (Temporary::new("copy"), Temporary::new("installed"));
        make(&copy.0, 0, 160, &Contents::System, USUAL, None, &Small).unwrap();
        make(&installed.0, 1, 160, &Contents::Installed, USUAL, None, &Small).unwrap();
        let (copied, own) = (table_of(&copy.0).unwrap(), table_of(&installed.0).unwrap());
        let guids = |table: &gpt::Gpt| -> Vec<String> {
            let partitions = table.partitions.iter().map(|partition| partition.unique_guid.to_string());
            std::iter::once(table.disk_guid.to_string()).chain(partitions).collect()
        };
        let image = ["D0FF05D1-5C00-4D1F-8001-", "D0FF05E5-5C01-4D1F-8002-", "D0FF05DA-5C02-4D1F-8003-"];
        let image = image.map(|guid| format!("{guid}445546464F53"));
        assert_eq!(guids(&copied), image);
        assert_eq!(guids(&own), image.map(|guid| guid.replace("-80", "-82")));
        for (one, other) in copied.partitions.iter().zip(&own.partitions) {
            assert_eq!((one.first_lba, one.last_lba, &one.name), (other.first_lba, other.last_lba, &other.name));
        }
        // Its table knows how large the disk is; that of the copy does not.
        assert!(describe(&installed.0).unwrap().ends_with("largest free piece: 33.0 MiB"));
        let error = describe(&copy.0).unwrap_err().to_string();
        assert!(error.contains("the backup copy of the partition table is not in order"), "{error}");
        assert!(read_guest_file(&installed.0, "DuffOS", "/samples/hello.txt").is_ok());
        assert_eq!(Contents::parse("installed").as_ref().map(Contents::is_duffos), Some(true));
        assert_eq!(Contents::parse("windows").as_ref().map(Contents::is_duffos), Some(false));
    }

    #[test]
    fn the_system_goes_on_a_disk_with_large_sectors() {
        let (disk, kept) = (Temporary::new("large"), Temporary::new("large-kept"));
        let image = &disk.0;
        make(image, 0, 600, &Contents::Installed, LARGE, None, &Small).unwrap();
        // Both copies of the table are in order, and count in those sectors.
        assert_eq!(table_of(image).unwrap().sector_bytes, 4096);
        assert_eq!(
            describe(image).unwrap(),
            "2 partitions\n\
             1 \"EFI System\" (EFI system partition, 264.0 MiB from sector 2048 on)\n\
             2 \"DuffOS\" (basic data partition, 264.0 MiB from sector 542720 on)\n\
             largest free piece: 71.0 MiB"
        );
        // So do the volumes, which the host can read and write.
        for partition in ["EFI System", "DuffOS"] {
            let volume = load_partition(image, partition).unwrap();
            assert_eq!(volume[11..13], 4096u16.to_le_bytes(), "{partition}");
        }
        assert!(read_guest_file(image, "DuffOS", "/samples/hello.txt").is_ok());
        let changed = write_for_the_kernel(image, &[boot_options("safe")]).unwrap();
        assert!(!changed.is_empty());
        assert_eq!(read_guest_file(image, "EFI System", "/DUFFOS/OPTIONS.TXT").unwrap(), b"safe\r\n");
        // Everything behind the first free sector is empty.
        let free = first_free_sector(image, SYSTEM_PARTITION).unwrap();
        let mut rest = vec![1; 4096 * 1024];
        let mut file = ImageFile::open(image).unwrap();
        file.read(free, &mut rest).unwrap();
        assert!(free.is_multiple_of(8) && rest.iter().all(|&byte| byte == 0));
        file.read(free - 8, &mut rest[..4096]).unwrap();
        assert!(rest[..4096].iter().any(|&byte| byte != 0));

        // An image for the usual sectors is another one, and there is none for any
        // other size; the one that plays Windows is for the usual ones only.
        make(&kept.0, 0, 128, &Contents::System, USUAL, None, &Small).unwrap();
        assert_eq!(table_of(&kept.0).unwrap().sector_bytes, 512);
        assert!(make(&kept.0, 0, 600, &Contents::System, MadeFor { sector_bytes: 2048, ..USUAL }, None, &Small).is_err());
        assert!(make(&kept.0, 0, 600, &Contents::Windows, LARGE, None, &Small).is_err());
    }

    #[test]
    fn memory_of_programs_has_a_partition_where_it_is_asked_for() {
        let pages = |file: &Path, first| {
            let place = partition_named(file, swap::PARTITION_NAME).unwrap();
            assert_eq!((place.first_lba, first_sector_of_swap(file).unwrap()), (first, first + 8));
            swap::look(&mut duffos_fs::block::Partition::new(ImageFile::open(file).unwrap(), first, place.sectors()).unwrap())
        };
        // Behind the others, which are where they always are.
        let image = Temporary::new("swap");
        make(&image.0, 0, 152, &Contents::System, MadeFor { swap_mib: 24, ..USUAL }, None, &Small).unwrap();
        let described = describe(&image.0).unwrap();
        let expected = "3 partitions\n\
             1 \"EFI System\" (EFI system partition, 40.0 MiB from sector 2048 on)\n\
             2 \"DuffOS\" (DuffOS data partition, 86.0 MiB from sector 83968 on)\n\
             3 \"DuffOS swap\" (DuffOS swap partition, 24.0 MiB from sector 260096 on)\n";
        assert!(described.starts_with(expected), "{described}");
        assert_eq!(pages(&image.0, 260_096), Ok(24 * 256 - 1));
        // Alone on a disk of its own.
        make(&image.0, 1, 16, &Contents::Swap, USUAL, None, &NothingBuilt).unwrap();
        let described = describe(&image.0).unwrap();
        assert!(described.contains("1 \"DuffOS swap\" (DuffOS swap partition, 14.0 MiB from sector 2048 on)"), "{described}");
        assert_eq!(pages(&image.0, 2048), Ok(14 * 256 - 1));

        // Nothing is there yet; then something that looks like chance, and then something that does not.
        assert_eq!(encrypted_pages(&image.0).unwrap(), 0);
        let mut disk = ImageFile::open_to_change(&image.0).unwrap();
        let first = first_sector_of_swap(&image.0).unwrap();
        let mut page: Vec<u8> = (0u64..512).flat_map(|word| word.wrapping_mul(0x9E37_79B9_7F4A_7C15).to_le_bytes()).collect();
        disk.write(first + 8, &page).unwrap();
        assert_eq!(encrypted_pages(&image.0).unwrap(), 1);
        page[4080..].fill(0);
        page[..16].fill(0);
        disk.write(first + 80, &page).unwrap();
        let error = encrypted_pages(&image.0).unwrap_err().to_string();
        assert!(error.contains("page 11 "), "{error}");
    }

    #[test]
    fn the_system_can_be_on_a_duff_volume() {
        for (made_for, mib, data) in [(USUAL, 160, "86.0"), (MadeFor { sector_bytes: 4096, ..USUAL }, 560, "264.0")] {
            let disk = Temporary::new(&format!("duff-{mib}"));
            let image = &disk.0;
            make(image, 0, mib, &Contents::Installed, made_for, None, &Small).unwrap();
            assert!(describe(image).unwrap().contains(&format!("\"DuffOS\" (DuffOS data partition, {data} MiB ")));
            let partition = partition_named(image, SYSTEM_PARTITION).unwrap();
            assert!(partition.first_lba.is_multiple_of(8));
            assert!(read_guest_file(image, SYSTEM_PARTITION, "/samples/hello.txt").is_ok());
            assert!(has_guest_path(image, SYSTEM_PARTITION, "/HOME/documents").unwrap());
            assert!(!has_guest_path(image, SYSTEM_PARTITION, "/samples/hello.txt/more").unwrap());
            assert!(read_guest_file(image, "EFI System", "/EFI/BOOT/BOOTX64.EFI").is_ok());

            // One of a version to come says so in both superblocks.
            let device = |newer: Newer| {
                assert_eq!(make_newer(image, newer).unwrap().len(), 2, "{newer:?}");
                let volume = load_partition(image, SYSTEM_PARTITION).unwrap();
                Duff::mount(MemoryDisk::from_vec(volume), || Timestamp::EPOCH)
            };
            assert!(device(Newer::OnlyToRead).is_ok_and(|volume| volume.is_newer()));
            let error = device(Newer::Unreadable).err().unwrap().to_string();
            assert_eq!(error, "unsupported volume (made by a newer version of DuffOS)");
        }
    }

    #[test]
    fn a_text_is_found_on_any_sector_of_a_disk() {
        let disk = Temporary::new("found");
        let image = &disk.0;
        // It is cut in two where one piece ends and the next one begins.
        let mut bytes = vec![0; 33 * MIB as usize];
        for at in [16 * MIB as usize - 5, 33 * MIB as usize - 11] {
            bytes[at..at + 11].copy_from_slice(b"Dear Bruno,");
            fs::write(image, &bytes).unwrap();
            assert_eq!(find_on_disk(image, "Dear Bruno,").unwrap(), Some(at as u64));
            bytes[at] = 0;
        }
        fs::write(image, &bytes).unwrap();
        assert_eq!(find_on_disk(image, "Dear Bruno,").unwrap(), None);

        // What a volume that is not encrypted tells about its files, by the kind of the volume.
        for (kind, name) in [(VolumeKind::Duff, "Welcome.txt"), (VolumeKind::Fat32, "WELCOME TXT")] {
            make(image, 0, 160, &Contents::Installed, MadeFor { file_system: kind, ..USUAL }, None, &Small).unwrap();
            assert!(find_on_disk(image, name).unwrap().is_some(), "{name}");
            let made_for = MadeFor { file_system: kind, is_encrypted: true, ..USUAL };
            make(image, 0, 160, &Contents::Installed, made_for, None, &Small).unwrap();
            let secrets = Secrets { password: "seven crows".into(), recovery_key: None, password_mib: None };
            encrypt(image, SYSTEM_PARTITION, &secrets, None).unwrap();
            assert_eq!(find_on_disk(image, name).unwrap(), None);
        }
    }

    #[test]
    fn a_volume_that_was_formatted_over_opens_by_the_copy_at_its_end() {
        let disk = Temporary::new("formatted-over");
        let image = &disk.0;
        make(image, 0, 160, &Contents::Installed, MadeFor { is_encrypted: true, ..USUAL }, None, &Small).unwrap();
        let secrets = Secrets { password: "seven crows".into(), recovery_key: None, password_mib: None };
        encrypt(image, SYSTEM_PARTITION, &secrets, None).unwrap();
        // The first sector and the last one, which has no part in the copy.
        assert_eq!(format_over(image).unwrap().len(), 2);
        let partition = partition_named(image, SYSTEM_PARTITION).unwrap();
        let bytes = ImageFile::open(image).unwrap().contents(&partition).unwrap();
        assert_eq!(probe::look(&mut MemoryDisk::from_vec(bytes.clone())).unwrap(), Content::Ntfs);
        let copies = keyarea::places(bytes.len() as u64).unwrap().map(|at| &bytes[at as usize..][..AREA_BYTES]);
        assert!(KeyArea::read(bytes.len() as u64, &[0; AREA_BYTES], copies[1]).is_ok());
    }

    #[test]
    fn a_duff_volume_can_say_that_a_repair_of_it_was_cut_off() {
        let disk = Temporary::new("cut-off");
        let image = &disk.0;
        make(image, 0, 160, &Contents::Installed, USUAL, None, &Small).unwrap();
        assert_eq!(cut_repair_off(image).unwrap().len(), 2);
        let volume = load_partition(image, SYSTEM_PARTITION).unwrap();
        let mut volume = Duff::mount(MemoryDisk::from_vec(volume), || Timestamp::EPOCH).unwrap();
        assert!(volume.is_in_repair() && volume.wants_repair().is_some());
        // Nothing is wrong with it but that.
        assert_eq!(volume.check(true, &mut |_| {}).unwrap().damage, None);
        assert!(!volume.is_in_repair() && volume.wants_repair().is_none());
        // FAT32 has nothing that could say so.
        make(image, 0, 160, &Contents::Installed, ON_FAT32, None, &Small).unwrap();
        assert!(cut_repair_off(image).is_err());
    }

    #[test]
    fn a_duff_volume_that_a_machine_leaves_has_to_be_in_order() {
        let disk = Temporary::new("in-order");
        let image = &disk.0;
        make(image, 0, 160, &Contents::Installed, USUAL, None, &Small).unwrap();
        cuts::is_in_order(image, SYSTEM_PARTITION, VolumeKind::Duff).unwrap();
        assert!(cuts::is_in_order(image, "Data", VolumeKind::Duff).is_err());
        // The map of the blocks: it has a sum, and nothing needs it to read a file.
        let volume = load_partition(image, SYSTEM_PARTITION).unwrap();
        let block_map = u64::from(u32::from_le_bytes(volume[36..40].try_into().unwrap()));
        let first = partition_named(image, SYSTEM_PARTITION).unwrap().first_lba;
        zero_sector(image, first + block_map * 8).unwrap();
        assert!(cuts::is_in_order(image, SYSTEM_PARTITION, VolumeKind::Duff).is_err());
    }

    #[test]
    fn the_free_room_of_a_duff_volume_is_empty() {
        for (made_for, mib) in [(USUAL, 161), (MadeFor { sector_bytes: 4096, ..USUAL }, 561)] {
            let disk = Temporary::new(&format!("duff-{mib}"));
            let image = &disk.0;
            make(image, 0, mib, &Contents::Installed, made_for, None, &Small).unwrap();
            let partition = partition_named(image, SYSTEM_PARTITION).unwrap();
            // Behind the first free sector is nothing but the copy of the superblock.
            let free = first_free_sector(image, SYSTEM_PARTITION).unwrap();
            let volume = load_partition(image, SYSTEM_PARTITION).unwrap();
            let (used, rest) = volume.split_at((free - partition.first_lba) as usize * SECTOR_SIZE);
            assert!(used[used.len() - 4096..].iter().any(|&byte| byte != 0));
            assert!(rest[..rest.len() - 4096].iter().all(|&byte| byte == 0));
        }
    }

    #[test]
    fn what_the_kernel_is_told_is_on_the_volume_the_firmware_starts_from() {
        let disk = Temporary::new("told");
        let image = &disk.0;
        make(image, 0, 128, &Contents::System, USUAL, None, &Small).unwrap();
        for text in ["safe root=D0FF05DA-5C02-4D1F-8103-445546464F53", "choices"] {
            let changed = write_for_the_kernel(image, &[boot_options(text)]).unwrap();
            assert!(!changed.is_empty());
            assert!(changed.iter().all(|bytes| bytes.start >= MIB && bytes.end <= 41 * MIB), "{changed:?}");
            let there = read_guest_file(image, "EFI System", "/DUFFOS/OPTIONS.TXT").unwrap();
            assert_eq!(String::from_utf8(there).unwrap(), format!("{text}\r\n"));
        }
        // What was there is there still, and the volume of the system does
        // not have it.
        assert_eq!(read_guest_file(image, "EFI System", "/EFI/BOOT/BOOTX64.EFI").unwrap(), fs::read(kernel()).unwrap());
        assert!(!has_guest_path(image, "DuffOS", "/DUFFOS").unwrap());

        make(image, 0, 3, &Contents::Mbr, USUAL, None, &NothingBuilt).unwrap();
        assert!(write_for_the_kernel(image, &[boot_options("safe")]).is_err());
    }

    #[test]
    fn telling_the_kernel_something_hides_nothing_that_was_written_before() {
        let disk = Temporary::new("told-later");
        let (image, original) = (&disk.0, Original::of(&disk.0));
        make(image, 0, 128, &Contents::System, USUAL, None, &Small).unwrap();
        original.take(image).unwrap();
        // The last sector of the EFI partition, which no file is in, was
        // written to by the machine that had the disk before.
        ImageFile::open_to_change(image).unwrap().write(41 * 2048 - 1, &[7; SECTOR_SIZE]).unwrap();
        for bytes in write_for_the_kernel(image, &[boot_options("safe")]).unwrap() {
            original.follow(image, bytes).unwrap();
        }
        let error = original.compare(image, Some("EFI System")).unwrap_err().to_string();
        assert!(error.ends_with("(sectors that differ: 1, the first is sector 83967 of the disk)"), "{error}");
        assert!(original.compare(image, Some("DuffOS")).is_ok());
    }
}
