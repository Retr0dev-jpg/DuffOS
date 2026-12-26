//! What is on a disk, before anything is written to it.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::block::{BlockDevice, BlockError, LARGEST_SECTOR, Partition, SECTOR_SIZE};
use duffos_fs::gpt::{self, Gpt, GptError, GptPartition, Guid, Table};
use duffos_fs::mbr::{self, MbrError, PartitionKind};
use duffos_fs::probe::{self, Content};
use duffos_fs::{FileSystem, FsError, VolumeKind, words};
use duffos_lang::{Say, Speaker, say};
use duffos_pack::{Sha256, Sum, versions};

use crate::device::{Run, Untouched};
use crate::efi::{self, EfiView, Unusable, WithoutEntry};
use crate::source::{KERNEL_FILE, MANAGER_FILE, version_file, whose};
use crate::swap;
use crate::volumes::Volumes;

/// The name of the partition with the volume of the system. The kernel looks
/// for it, with the type of the partition. No other partition may have it: at the
/// next start it could be taken for the system.
pub const ROOT_NAME: &str = "DuffOS";

/// What Windows keeps on a disk for itself, and its partition for repairs.
const MICROSOFT_RESERVED: Guid = Guid::from_fields(0xE3C9E316, 0x0B5C, 0x4DB8, [0x81, 0x7D, 0xF9, 0x2D, 0xF0, 0x02, 0x15, 0xAE]);
const MICROSOFT_RECOVERY: Guid = Guid::from_fields(0xDE94BBA4, 0x06D1, 0x4D40, [0xA1, 0x6A, 0xBF, 0xD5, 0x01, 0x79, 0xD6, 0xAC]);
/// What is on a disk that Windows divides in a way of its own: a dynamic disk, its
/// notes about all of them and its volumes, and one that is a part of a storage
/// space, or has the volumes of one. What lies there can lie on several disks.
const SPREAD: [Guid; 4] = [
    Guid::from_fields(0x5808C8AA, 0x7E8F, 0x42E0, [0x85, 0xD2, 0xE1, 0xE9, 0x04, 0x34, 0xCF, 0xB3]),
    Guid::from_fields(0xAF9B60A0, 0x1431, 0x4F62, [0xBC, 0x68, 0x33, 0x11, 0x71, 0x4A, 0x69, 0xAD]),
    Guid::from_fields(0xE75CAF8F, 0xF680, 0x4CEE, [0xAF, 0xA3, 0xB0, 0x01, 0xE5, 0x6E, 0xFC, 0x2D]),
    Guid::from_fields(0xE7ADDCB4, 0xDC34, 0x4539, [0x9A, 0x76, 0xEB, 0xBD, 0x07, 0xBE, 0x6F, 0x7E]),
];
/// The same in a table of the older kind.
const SPREAD_MBR: [PartitionKind; 3] = [PartitionKind(0x42), PartitionKind(0xE7), PartitionKind(0xD7)];
/// The types Linux gives its partitions: a file system, the root of a PC,
/// `/home`, `/boot` and swap.
const LINUX: [Guid; 5] = [
    Guid::from_fields(0x0FC63DAF, 0x8483, 0x4772, [0x8E, 0x79, 0x3D, 0x69, 0xD8, 0x47, 0x7D, 0xE4]),
    Guid::from_fields(0x4F68BCE3, 0xE8CD, 0x4DB1, [0x96, 0xE7, 0xFB, 0xCA, 0xF9, 0x84, 0xB7, 0x09]),
    Guid::from_fields(0x933AC7E1, 0x2EB4, 0x4F13, [0xB8, 0x44, 0x0E, 0x14, 0xE2, 0xAE, 0xF9, 0x15]),
    Guid::from_fields(0xBC13C2FF, 0x59E6, 0x4262, [0xA3, 0x52, 0xB2, 0x75, 0xFD, 0x6F, 0x71, 0x72]),
    Guid::from_fields(0x0657FD6D, 0xA4AB, 0x43C4, [0x84, 0xE5, 0x09, 0x33, 0xC8, 0x4B, 0x4F, 0x4F]),
];
/// What Linux can make one of on several disks: room for volumes that are divided
/// further (LVM), and RAID.
const LINUX_POOL: [Guid; 2] = [
    Guid::from_fields(0xE6D6D379, 0xF507, 0x44C2, [0xA2, 0x3C, 0x23, 0x8F, 0x2A, 0x3D, 0xF9, 0x28]),
    Guid::from_fields(0xA19D880F, 0x05FC, 0x4D3B, [0xA0, 0x06, 0x74, 0x3F, 0x0F, 0x84, 0x91, 0x1E]),
];
/// The same in a table of the older kind.
const LINUX_POOL_MBR: [PartitionKind; 2] = [PartitionKind(0x8E), PartitionKind(0xFD)];

/// Everything an installation wants to know about a disk. Two of them are the
/// same if nothing has changed on the disk that matters for one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskView {
    /// The size of the disk, in units of 512 bytes.
    pub sectors: u64,
    /// The size of its own sectors.
    pub sector_bytes: u32,
    pub division: Division,
    /// The partitions, in the order of their numbers.
    pub parts: Vec<Part>,
    /// The room that belongs to no partition, in whole mebibytes.
    pub free: Vec<Run>,
    /// Why nothing can be put beside what is there. `None` if it can.
    pub closed: Option<Closed>,
    /// Which parts of the disk the two copies of the partition table are in.
    pub(crate) table: [Run; 2],
    /// Whether the first of them is damaged and can be made again from the
    /// second.
    pub(crate) can_restore: bool,
    /// Whether nothing else is wrong with the table than that.
    can_mend: bool,
    /// The sum of what is in there. It is not for comparing disks with each
    /// other but for noticing that one has changed.
    sum: Sum,
}

/// How a disk is divided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Division {
    /// Not at all. It is empty, or it is one volume.
    Undivided(Content),
    /// By a GUID partition table.
    Gpt,
    /// By a table of the older kind (MBR).
    Mbr,
    /// There is a table, or there was, and it cannot be relied on. The
    /// partitions are those of the copy that can still be read, if there is
    /// one.
    Damaged,
}

/// A partition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub number: u32,
    pub run: Run,
    /// Its own GUID. Partitions of the older kind have none.
    pub id: Option<Guid>,
    pub name: String,
    pub content: Content,
    pub kind: Kind,
}

/// Whose a partition is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Efi(EfiView),
    /// The volume of a system like this one.
    DuffOs(RootView),
    DuffOsSwap,
    /// Windows starts from it, repairs itself with it or has encrypted it.
    Windows,
    /// What Windows sets aside on each disk that it divides, whether or not it
    /// is itself on that disk.
    WindowsReserved,
    /// A part of volumes of Windows that can lie on several disks.
    Spread,
    Linux,
    /// A part of a RAID or of a group of volumes (LVM) of Linux. That can lie on
    /// several disks, and as well on this one alone: many a Linux is installed so.
    LinuxPool,
    Other,
}

/// What is known about the volume of a DuffOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootView {
    /// `None` if it is encrypted.
    pub kind: Option<VolumeKind>,
    /// Which version it is: the one the boot record names. It may have run last
    /// or not, see `kept`. A system that was not installed but written to the
    /// disk as an image does not say so, and neither does one whose folders are
    /// damaged.
    pub version: Option<String>,
    /// The version that the boot record names, where the volume does not say it.
    pub(crate) recorded: Option<String>,
    /// Whether it has the files that start this version, so that they can be
    /// put back without another DuffOS.
    pub boot_files: bool,
    /// The versions whose programs lie where they are kept while another one
    /// runs (`duffos_pack::versions`), and whether their boot files are there.
    kept: Vec<(String, bool)>,
    /// Whether it is so damaged that not everything here is known. It can be opened, and a
    /// repair of the volume comes before anything else is done with it.
    pub is_damaged: bool,
    /// Why the volume cannot be opened.
    pub trouble: Option<FsError>,
}

impl RootView {
    fn unknown() -> Self {
        Self {
            kind: None,
            version: None,
            recorded: None,
            boot_files: false,
            kept: Vec::new(),
            is_damaged: false,
            trouble: None,
        }
    }
}

/// Why nothing can be put beside what is on a disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    /// It is not divided into partitions.
    Undivided,
    /// Its table is of the older kind.
    OldTable,
    /// Its table is damaged, or one of its two copies is not the one that
    /// counts.
    Damaged,
    /// Two of its partitions have some of the same sectors. Whoever writes to
    /// one of them writes into the other.
    Overlap,
    /// It has a table of either kind, and they do not say the same.
    TwoTables,
    /// The table counts in sectors that the disk does not have: it was made
    /// while the disk was behind another adapter, and the firmware cannot read
    /// it as the disk is now.
    OtherSectors,
    /// There is something at the end of the disk, where the second copy of the
    /// table has to go.
    EndInUse,
    /// Windows uses it together with other disks. Erasing it could take files
    /// that a person knows to be on another disk, so that is refused as well.
    Spread,
    /// A part of it cannot be read.
    Unreadable(BlockError),
}

impl Say for Closed {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Closed::Undivided => say!(to, "The disk is not divided into partitions."),
            Closed::OldTable => {
                say!(to, "The disk has a partition table of the older kind (MBR), which DuffOS cannot start from.")
            }
            Closed::Damaged => say!(to, "The partition table of the disk is damaged."),
            Closed::Overlap => say!(to, "Partitions of the disk overlap."),
            Closed::TwoTables => say!(to, "The disk has two partition tables that do not say the same."),
            Closed::OtherSectors => {
                say!(to, "The disk was divided while it was connected in another way, and its partition table does not fit it now.")
            }
            Closed::EndInUse => {
                say!(to, "The end of the disk, where the copy of the partition table goes, is used by something else.")
            }
            Closed::Spread => say!(
                to,
                "Windows uses this disk as a dynamic disk or for a storage space. What is on it can be spread over several disks, so DuffOS leaves it alone."
            ),
            Closed::Unreadable(error) => say!(to, "A part of the disk cannot be read: {error}.", error = error),
        }
    }
}

/// A system that is on a disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum System {
    Windows,
    Linux,
    /// With its version, if it says which.
    DuffOs(Option<String>),
}

/// How far the parts reach that are looked at for a table, where there is none
/// or a damaged one.
const EDGE: u64 = 64 * 1024 / SECTOR_SIZE as u64;

/// Looks at a disk. Nothing is written to it.
///
/// A partition that cannot be read is one of which nothing is known; an error
/// is returned only if that is so for the disk.
pub fn look(disk: &mut dyn BlockDevice, volumes: &mut dyn Volumes) -> Result<DiskView, BlockError> {
    let sectors = disk.sector_count();
    let edge = EDGE.min(sectors);
    let mut view = DiskView {
        sectors,
        sector_bytes: disk.native_sector_bytes(),
        division: Division::Damaged,
        parts: Vec::new(),
        free: Vec::new(),
        closed: None,
        table: [Run::between(0, edge), Run::between(sectors - edge, sectors)],
        can_restore: false,
        can_mend: false,
        sum: [0; _],
    };
    divide(disk, &mut view)?;
    if view.has_overlaps() {
        view.closed = Some(Closed::Overlap);
        view.free.clear();
    }
    for part in &mut view.parts {
        if let Err(error) = examine(&mut *disk, part, volumes) {
            if error == BlockError::Removed {
                return Err(error);
            }
            view.closed.get_or_insert(Closed::Unreadable(error));
        }
    }
    if view.division == Division::Mbr {
        find_windows(disk, &mut view.parts)?;
    }
    if view.parts.iter().any(|part| part.kind == Kind::Spread) {
        view.closed = Some(Closed::Spread);
        view.free.clear();
    }
    view.name_versions();
    view.sum = sum_of(disk, &view.table)?;
    Ok(view)
}

/// Finds out how the disk is divided, and into what.
fn divide(mut disk: &mut dyn BlockDevice, view: &mut DiskView) -> Result<(), BlockError> {
    let gpt = match gpt::read(&mut disk) {
        Err(GptError::Disk(error)) => return Err(error),
        Ok(gpt) if !gpt.from_backup => return with_table(disk, &gpt, view),
        other => other,
    };
    // Whoever makes one volume of the whole disk, or gives it a table of the
    // older kind, may leave the second copy of the other one where it is.
    let content = probe::look(&mut disk)?;
    if !matches!(content, Content::Unknown | Content::Empty) {
        view.division = Division::Undivided(content);
        view.closed = Some(Closed::Undivided);
        return Ok(());
    }
    let older = match mbr::read(&mut disk) {
        Err(MbrError::Disk(error)) => return Err(error),
        // A volume begins with the same mark, and so may anything else.
        Err(MbrError::NoTable) => Vec::new(),
        Err(MbrError::Corrupt(_)) => {
            view.closed = Some(Closed::Damaged);
            return Ok(());
        }
        Ok(partitions) => partitions,
    };
    let only_protects = older.iter().any(|partition| partition.kind == PartitionKind::PROTECTIVE);
    if !older.is_empty() && !only_protects {
        view.division = Division::Mbr;
        view.closed = Some(Closed::OldTable);
        view.parts = older.iter().map(part_of_mbr).collect();
        return Ok(());
    }
    view.closed = Some(Closed::Damaged);
    match gpt {
        Ok(gpt) => {
            view.parts = gpt.partitions.iter().map(part_of_gpt).collect();
            view.can_restore = match Table::read(&mut disk) {
                Ok(_) => true,
                Err(GptError::Disk(error)) => return Err(error),
                // A partition lies where the first copy has to go.
                Err(_) => false,
            };
            let is_beside = matches!(older[..], [one] if one.kind == PartitionKind::PROTECTIVE);
            view.can_mend = view.can_restore && is_beside && gpt.sector_bytes == view.sector_bytes;
            // Where the first copy ends is not known. It ends before the first
            // partition, and the second one begins behind the last.
            let [first, second] = &mut view.table;
            for part in &view.parts {
                *first = Run::between(0, first.end().min(part.run.first));
                *second = Run::between(second.first.max(part.run.end()).min(second.end()), second.end());
            }
        }
        Err(GptError::NoTable) if !only_protects => {
            view.division = Division::Undivided(content);
            view.closed = Some(Closed::Undivided);
        }
        Err(_) => {}
    }
    Ok(())
}

/// A disk whose first copy of the table is in order.
fn with_table(mut disk: &mut dyn BlockDevice, gpt: &Gpt, view: &mut DiskView) -> Result<(), BlockError> {
    view.division = Division::Gpt;
    view.parts = gpt.partitions.iter().map(part_of_gpt).collect();
    let protects_only = match mbr::read(&mut disk) {
        Err(MbrError::Disk(error)) => return Err(error),
        Ok(older) => matches!(older[..], [one] if one.kind == PartitionKind::PROTECTIVE),
        Err(_) => false,
    };
    if !protects_only {
        view.closed = Some(Closed::TwoTables);
        return Ok(());
    }
    if gpt.sector_bytes != view.sector_bytes {
        view.closed = Some(Closed::OtherSectors);
        return Ok(());
    }
    let table = match Table::read(&mut disk) {
        Ok(table) => table,
        Err(GptError::Disk(error)) => return Err(error),
        Err(_) => {
            view.closed = Some(Closed::Damaged);
            return Ok(());
        }
    };
    let places = Places::read(disk, view)?;
    view.table = [Run::between(0, places.first_end), Run::between(places.second, view.sectors)];
    if !places.has_second_copy(disk, view)? && !is_empty(disk, view.table[1])? {
        view.closed = Some(Closed::EndInUse);
        return Ok(());
    }
    let free = table.free_runs().into_iter();
    view.free = free.filter_map(|(first, sectors)| Run { first, sectors }.whole_mebibytes()).collect();
    Ok(())
}

/// What the header of a table says about where things are, in units of 512
/// bytes.
struct Places {
    /// The first sector behind the first copy.
    first_end: u64,
    /// Where the second copy begins that is at the end of the disk, or will be.
    second: u64,
    /// The last sector, if that is where the second copy is said to be.
    last: Option<u64>,
}

impl Places {
    /// Reads the first header, which is known to be in order.
    fn read(disk: &mut dyn BlockDevice, view: &DiskView) -> Result<Self, BlockError> {
        let units = view.sector_bytes as u64 / SECTOR_SIZE as u64;
        let mut header = vec![0; view.sector_bytes as usize];
        disk.read(units, &mut header)?;
        let number = |at: usize| u64::from_le_bytes(header[at..at + 8].try_into().unwrap_or_default());
        let (counts, _) = header[80..88].as_chunks::<4>();
        let bytes = counts.iter().map(|&count| u32::from_le_bytes(count) as u64).product::<u64>();
        let entries = bytes.div_ceil(view.sector_bytes as u64);
        let last = view.sectors / units - 1;
        Ok(Self {
            first_end: number(72).saturating_add(entries).saturating_mul(units).min(view.sectors),
            second: last.saturating_sub(entries) * units,
            last: (number(32) == last).then_some(last * units),
        })
    }

    /// Whether the end of the disk belongs to the second copy already. If it
    /// says so and there is something else, somebody has written over it: a
    /// controller that makes one disk of several keeps its notes there.
    fn has_second_copy(&self, disk: &mut dyn BlockDevice, view: &DiskView) -> Result<bool, BlockError> {
        let Some(last) = self.last else {
            return Ok(false);
        };
        let mut header = vec![0; view.sector_bytes as usize];
        disk.read(last, &mut header)?;
        Ok(header.starts_with(b"EFI PART"))
    }
}

/// Whether there is nothing but zeros.
fn is_empty(disk: &mut dyn BlockDevice, run: Run) -> Result<bool, BlockError> {
    let mut contents = vec![0; run.bytes() as usize];
    disk.read(run.first, &mut contents)?;
    Ok(contents.iter().all(|&byte| byte == 0))
}

fn sum_of(disk: &mut dyn BlockDevice, runs: &[Run; 2]) -> Result<Sum, BlockError> {
    let mut sum = Sha256::new();
    let mut piece = vec![0; LARGEST_SECTOR as usize * 16];
    for run in runs {
        let mut at = run.first;
        while at < run.end() {
            let sectors = (run.end() - at).min((piece.len() / SECTOR_SIZE) as u64);
            let piece = &mut piece[..sectors as usize * SECTOR_SIZE];
            disk.read(at, piece)?;
            sum.update(piece);
            at += sectors;
        }
    }
    Ok(sum.finish())
}

fn part_of_gpt(partition: &GptPartition) -> Part {
    let kind = if partition.type_guid == Guid::EFI_SYSTEM {
        Kind::Efi(EfiView::unknown())
    } else if [Guid::BASIC_DATA, Guid::DUFFOS_DATA].contains(&partition.type_guid) && partition.name == ROOT_NAME {
        // The one is the type of FAT32, the other one that of DuffFS. With another name
        // it is a volume for somebody's files.
        Kind::DuffOs(RootView::unknown())
    } else if partition.type_guid == swap::PARTITION_TYPE {
        Kind::DuffOsSwap
    } else if partition.type_guid == MICROSOFT_RESERVED {
        Kind::WindowsReserved
    } else if partition.type_guid == MICROSOFT_RECOVERY {
        Kind::Windows
    } else if SPREAD.contains(&partition.type_guid) {
        Kind::Spread
    } else if LINUX.contains(&partition.type_guid) {
        Kind::Linux
    } else if LINUX_POOL.contains(&partition.type_guid) {
        Kind::LinuxPool
    } else {
        Kind::Other
    };
    Part {
        number: partition.number,
        run: Run { first: partition.first_lba, sectors: partition.sectors() },
        id: Some(partition.unique_guid),
        name: partition.name.clone(),
        content: Content::Unknown,
        kind,
    }
}

fn part_of_mbr(partition: &mbr::MbrPartition) -> Part {
    Part {
        number: partition.number,
        run: Run { first: partition.first_lba, sectors: partition.sectors },
        id: None,
        name: String::new(),
        content: Content::Unknown,
        kind: match partition.kind {
            kind if SPREAD_MBR.contains(&kind) => Kind::Spread,
            kind if LINUX_POOL_MBR.contains(&kind) => Kind::LinuxPool,
            _ => Kind::Other,
        },
    }
}

/// On a disk with a table of the older kind, Windows starts from the partition
/// that is marked for it. One whose type says whose it is stays what it is: a
/// dynamic disk has the mark as well.
fn find_windows(disk: &mut dyn BlockDevice, parts: &mut [Part]) -> Result<(), BlockError> {
    /// Where the four entries begin, how long each is, and what the one has
    /// that the computer starts from.
    const ENTRIES: usize = 446;
    const ENTRY: usize = 16;
    const ACTIVE: u8 = 0x80;
    let mut sector = [0; SECTOR_SIZE];
    disk.read(0, &mut sector)?;
    for part in parts.iter_mut().filter(|part| part.kind == Kind::Other && part.content == Content::Ntfs) {
        if sector[ENTRIES + (part.number as usize - 1) * ENTRY] == ACTIVE {
            part.kind = Kind::Windows;
        }
    }
    Ok(())
}

/// Looks into a partition.
fn examine(disk: &mut dyn BlockDevice, part: &mut Part, volumes: &mut dyn Volumes) -> Result<(), BlockError> {
    let mut partition = Partition::new(disk, part.run.first, part.run.sectors)?;
    part.content = probe::look(&mut partition)?;
    match &mut part.kind {
        Kind::Efi(view) if part.content == Content::Fat32 => *view = efi::look_at(partition, volumes.clock()),
        Kind::Efi(view) => view.unusable = Some(Unusable::FileSystem(part.content)),
        Kind::DuffOs(view) => *view = look_at_root(partition, part.content, volumes),
        kind @ Kind::Other => match part.content {
            Content::BitLocker => *kind = Kind::Windows,
            Content::Ext | Content::Luks | Content::Swap => *kind = Kind::Linux,
            _ => {}
        },
        _ => {}
    }
    Ok(())
}

fn look_at_root(partition: Partition<&mut dyn BlockDevice>, content: Content, volumes: &mut dyn Volumes) -> RootView {
    let mut view = RootView::unknown();
    let kind = match content {
        Content::Fat32 => VolumeKind::Fat32,
        Content::Duff => VolumeKind::Duff,
        Content::Encrypted => return view,
        _ => {
            view.trouble = Some(FsError::Unsupported(words::FORMAT_NOT_READ));
            return view;
        }
    };
    view.kind = Some(kind);
    match volumes.open(Box::new(Untouched::new(partition)), kind).map(|mut volume| read_root(&mut *volume, &mut view)) {
        Ok(Ok(())) => {}
        // What is wrong with a folder is no reason to give up all that is in the others.
        Ok(Err(FsError::Corrupt(_))) => view.is_damaged = true,
        Ok(Err(error)) | Err(error) => view.trouble = Some(error),
    }
    view
}

fn read_root(volume: &mut dyn FileSystem, view: &mut RootView) -> Result<(), FsError> {
    match whose(volume, &versions::place(versions::PROGRAMS))? {
        // Nobody can say whose the programs are, so no start puts others in their place.
        Some(None) => return Ok(()),
        Some(Some(version)) => {
            view.version = Some(version.clone());
            view.boot_files = has_boot_files(volume, &version)?;
        }
        // The power may have gone while they changed places.
        None => {}
    }
    let versions = match volume.list(versions::VERSIONS) {
        Err(FsError::NotFound | FsError::NotAFolder) => return Ok(()),
        versions => versions?,
    };
    for name in versions.into_iter().filter(|entry| entry.is_dir).map(|entry| entry.name) {
        let programs = whose(volume, &versions::kept(&name, versions::PROGRAMS))?.flatten();
        if programs.is_some_and(|version| version.eq_ignore_ascii_case(&name)) {
            let boot_files = has_boot_files(volume, &name)?;
            view.kept.push((name, boot_files));
        }
    }
    Ok(())
}

fn has_boot_files(volume: &mut dyn FileSystem, version: &str) -> Result<bool, FsError> {
    for name in [KERNEL_FILE, MANAGER_FILE] {
        if !efi::is_file(volume, &version_file(version, name))? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The systems that these partitions belong to, each once.
pub(crate) fn systems_of<'a>(parts: impl Iterator<Item = &'a Part>) -> Vec<System> {
    let mut systems = Vec::new();
    for part in parts {
        let system = match &part.kind {
            Kind::Windows | Kind::Spread => System::Windows,
            Kind::Efi(view) if view.windows => System::Windows,
            Kind::Linux | Kind::LinuxPool => System::Linux,
            Kind::DuffOs(view) => System::DuffOs(view.version.clone()),
            _ => continue,
        };
        if !systems.contains(&system) {
            systems.push(system);
        }
    }
    systems
}

impl DiskView {
    /// The programs that are in their place are those of the version that ran
    /// last. That can have been an update that did not get to the desktop, or the
    /// version before, for once. The one that is used, and that is to be repaired,
    /// is the one the boot record names.
    fn name_versions(&mut self) {
        let records = self.efi_parts().filter_map(|(_, efi)| efi.own.as_ref()?.record.as_deref());
        let used: Vec<(Guid, String)> =
            records.filter_map(|record| Some((record.root()?, String::from(record.current()?)))).collect();
        for part in &mut self.parts {
            let (Kind::DuffOs(view), Some(id)) = (&mut part.kind, part.id) else {
                continue;
            };
            let Some((_, used)) = used.iter().find(|(root, _)| *root == id) else {
                continue;
            };
            if view.version.as_ref().is_none_or(|last| !last.eq_ignore_ascii_case(used))
                && let Some((version, boot_files)) = view.kept.iter().find(|(kept, _)| kept.eq_ignore_ascii_case(used))
            {
                (view.version, view.boot_files) = (Some(version.clone()), *boot_files);
            }
            if view.version.is_none() {
                view.recorded = Some(used.clone());
            }
        }
    }

    pub fn bytes(&self) -> u64 {
        self.sectors * SECTOR_SIZE as u64
    }

    pub fn part(&self, number: u32) -> Option<&Part> {
        self.parts.iter().find(|part| part.number == number)
    }

    /// Whether two partitions have some of the same sectors.
    pub(crate) fn has_overlaps(&self) -> bool {
        let mut runs: Vec<Run> = self.parts.iter().map(|part| part.run).collect();
        runs.sort_unstable();
        // Up to the first that overlaps, each ends where the next one begins or
        // before that.
        runs.windows(2).any(|pair| pair[0].end() > pair[1].first)
    }

    /// Whether the first copy of the partition table is damaged and nothing else is wrong with
    /// it, as it is when the power goes while that copy is written. The second one says all
    /// there is to know then, and with it the table can be put in order.
    pub fn can_mend_table(&self) -> bool {
        self.can_mend && self.closed == Some(Closed::Damaged)
    }

    /// Where the two copies of the partition table are written to. The first sector
    /// belongs to whoever divided the disk.
    pub fn table_writes(&self) -> [Run; 2] {
        let units = self.sector_bytes as u64 / SECTOR_SIZE as u64;
        let [first, second] = self.table;
        [Run::between(units.min(first.end()), first.end()), second]
    }

    /// The largest piece of free room.
    pub fn largest_free(&self) -> Option<Run> {
        self.free.iter().copied().max_by_key(|run| run.sectors)
    }

    /// The systems on the disk, each once.
    pub fn systems(&self) -> Vec<System> {
        systems_of(self.parts.iter())
    }

    /// Whether Windows is on this disk. The clock of the computer has the local
    /// time then. That Windows has divided the disk does not say so: a disk for
    /// files can have come from another computer.
    pub fn has_windows(&self) -> bool {
        self.systems().contains(&System::Windows)
    }

    /// Whether a part of it is encrypted by Windows.
    pub fn has_bitlocker(&self) -> bool {
        self.parts.iter().any(|part| part.content == Content::BitLocker)
    }

    /// Whether a part of it can belong to something that Linux has made of several
    /// disks.
    pub(crate) fn has_linux_pool(&self) -> bool {
        self.parts.iter().any(|part| part.kind == Kind::LinuxPool)
    }

    /// The volumes of DuffOS on this disk: the number, the GUID and what is
    /// known about each.
    pub(crate) fn roots(&self) -> impl Iterator<Item = (u32, Guid, &RootView)> {
        self.parts.iter().filter_map(|part| match (&part.kind, part.id) {
            (Kind::DuffOs(view), Some(id)) => Some((part.number, id, view)),
            _ => None,
        })
    }

    /// The EFI partitions.
    pub(crate) fn efi_parts(&self) -> impl Iterator<Item = (&Part, &EfiView)> {
        self.parts.iter().filter_map(|part| match &part.kind {
            Kind::Efi(view) => Some((part, view)),
            _ => None,
        })
    }

    /// Whether the DuffOS on this partition has everything on this disk that it
    /// takes to start it. If not, it can be repaired.
    pub fn can_start(&self, number: u32) -> bool {
        let Some((_, id, _)) = self.roots().find(|(root, ..)| *root == number) else {
            return false;
        };
        self.efi_parts().any(|(_, view)| match &view.own {
            None => false,
            // The first versions had their kernel where the firmware looks by
            // itself, and nothing else.
            Some(own) if !own.manager && own.record.is_none() && own.kernels.is_empty() => {
                view.without_entry == WithoutEntry::DuffOs && self.roots().count() == 1
            }
            Some(own) => {
                let current = own.record.as_ref().filter(|record| record.root() == Some(id)).and_then(|record| record.current());
                let has_kernel = |version: &str| own.kernels.iter().any(|kernel| kernel.eq_ignore_ascii_case(version));
                own.manager && current.is_some_and(has_kernel)
            }
        })
    }
}
