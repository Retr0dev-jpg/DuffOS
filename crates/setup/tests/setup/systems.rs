//! Computers for the tests: disks divided the way other systems and earlier
//! versions of DuffOS divide them, a system to install from, and a firmware.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::rc::Rc;

use duffos_boot::entry::{self, LoadOption, Variables};
use duffos_boot::secure::SecureBoot;
use duffos_boot::volume;
use duffos_fs::block::{BlockDevice, Partition, SECTOR_SIZE, Whole};
use duffos_fs::duff::{self, Duff};
use duffos_fs::fat32::{self, Fat32, report_text};
use duffos_fs::gpt::{self, GptPartition, Guid, Table};
use duffos_fs::{Access, FileSystem, FsError, Metadata, Timestamp, VolumeKind, WriteMode};
use duffos_setup::{DiskView, Done, Load, MIB, Plan, Source, SystemVolumes, Tools, Way, Wish, look, plan, survey};

use super::disk::{Contents, Recorder, Rng, Slice};
use super::locks;

pub const GIB: u64 = 1024 * MIB;
/// The version that is installed in the tests.
pub const VERSION: &str = "0.7.0";

pub const NOW: Timestamp = Timestamp { year: 2026, month: 12, day: 23, hour: 17, minute: 30, second: 0 };

pub fn clock() -> Timestamp {
    NOW
}

/// The file systems of the system that installs.
pub fn ours() -> SystemVolumes {
    SystemVolumes { clock, report: |repair| report_text(repair, "23 December 2026, 17:30", &|text| text) }
}

/// Which one a volume of the system has, by the type of its partition.
pub fn kind_on(part: &GptPartition) -> VolumeKind {
    if part.type_guid == Guid::DUFFOS_DATA { VolumeKind::Duff } else { VolumeKind::Fat32 }
}

/// A GUID that is easy to tell from others.
pub fn guid(number: u8) -> Guid {
    Guid([number; 16])
}

pub const MICROSOFT_RESERVED: Guid = Guid::from_fields(0xE3C9E316, 0x0B5C, 0x4DB8, [0x81, 0x7D, 0xF9, 0x2D, 0xF0, 0x02, 0x15, 0xAE]);
pub const MICROSOFT_RECOVERY: Guid = Guid::from_fields(0xDE94BBA4, 0x06D1, 0x4D40, [0xA1, 0x6A, 0xBF, 0xD5, 0x01, 0x79, 0xD6, 0xAC]);
pub const LINUX: Guid = Guid::from_fields(0x0FC63DAF, 0x8483, 0x4772, [0x8E, 0x79, 0x3D, 0x69, 0xD8, 0x47, 0x7D, 0xE4]);
pub const LINUX_SWAP: Guid = Guid::from_fields(0x0657FD6D, 0xA4AB, 0x43C4, [0x84, 0xE5, 0x09, 0x33, 0xC8, 0x4B, 0x4F, 0x4F]);

// --- Disks ------------------------------------------------------------------

/// Gives a disk a new table with these partitions, one after the other from the
/// first mebibyte on: type, sectors, name. A partition without a type is a gap.
pub fn divide(disk: &mut Contents, partitions: &[(Guid, u64, &str)]) {
    let mut table = Table::new(disk, guid(0xD0)).unwrap();
    let mut first = MIB;
    for (index, &(type_guid, sectors, name)) in partitions.iter().enumerate() {
        if type_guid != Guid::UNUSED {
            let partition = GptPartition {
                number: 0,
                type_guid,
                unique_guid: guid(0xA0 + index as u8),
                first_lba: first,
                last_lba: first + sectors - 1,
                name: name.into(),
            };
            table.add(&partition).unwrap();
        }
        first += sectors;
    }
    table.write(disk).unwrap();
}

/// Bytes that say where they are, here and there in a part of a disk: at its
/// beginning, at its end and in between.
pub fn scatter(disk: &mut Contents, first: u64, sectors: u64) {
    let mut rng = Rng::new(first);
    let mut write = |lba: u64| {
        let data = Rng::new(lba).bytes(SECTOR_SIZE);
        disk.put_sector(lba, &data);
    };
    for near in 0..64 {
        write(first + near);
        write(first + sectors - 1 - near);
    }
    for _ in 0..2000 {
        write(first + rng.next() % sectors);
    }
}

/// Puts a mark of a file system somewhere.
pub fn mark(disk: &mut Contents, lba: u64, at: usize, mark: &[u8]) {
    let mut sector = disk.sector(lba);
    sector[at..at + mark.len()].copy_from_slice(mark);
    disk.put_sector(lba, &sector);
}

/// Makes a volume with FAT32 on a partition and puts files on it, all with the
/// independent implementation.
pub fn fat_volume(disk: Contents, number: u32, label: &[u8; 11], files: &[(&str, &[u8])]) -> Contents {
    let mut disk = disk;
    let part = partition(&mut disk, number);
    let sector_bytes = disk.sector_bytes as u16;
    let shared = Rc::new(RefCell::new(disk));
    let options = fatfs::FormatVolumeOptions::new()
        .fat_type(fatfs::FatType::Fat32)
        .bytes_per_sector(sector_bytes)
        .bytes_per_cluster(sector_bytes as u32)
        .total_sectors((part.sectors() * SECTOR_SIZE as u64 / sector_bytes as u64) as u32)
        .volume_label(*label);
    let mut slice = Slice::new(shared.clone(), part.first_lba, part.sectors());
    fatfs::format_volume(&mut slice, options).unwrap();
    {
        let volume = fatfs::FileSystem::new(slice, fatfs::FsOptions::new()).unwrap();
        for (path, contents) in files {
            let mut folder = volume.root_dir();
            let mut names = path.split('/').peekable();
            while let Some(name) = names.next() {
                if names.peek().is_some() {
                    folder = folder.create_dir(name).unwrap();
                } else {
                    folder.create_file(name).unwrap().write_all(contents).unwrap();
                }
            }
        }
        volume.unmount().unwrap();
    }
    let mut disk = Rc::into_inner(shared).unwrap().into_inner();
    tidy_folders(&mut disk, &part);
    disk
}

/// Puts right how that implementation begins a folder (`xtask/src/fatfix.rs` says what is
/// wrong with it), so that folders are as other systems make them. To the check it is
/// damage, as it is to `fsck.vfat`, but a repair of it leaves nothing else behind.
fn tidy_folders(disk: &mut Contents, part: &GptPartition) {
    let whole = Whole::new(disk).unwrap();
    let mut volume = Fat32::mount(Partition::new(whole, part.first_lba, part.sectors()).unwrap(), clock).unwrap();
    let found = volume.inspect(Some(&|_| String::new()), &mut |_| {}).unwrap();
    assert!(!found.is_damaged(), "{found:?}");
    volume.unmount().unwrap();
}

/// Everything on a volume, read by an implementation that is not the one of the system:
/// the paths in small letters, and what is in the files.
pub fn files_on(disk: &Contents, number: u32) -> BTreeMap<String, Vec<u8>> {
    let mut disk = disk.clone();
    let part = partition(&mut disk, number);
    let slice = Slice::new(Rc::new(RefCell::new(disk)), part.first_lba, part.sectors());
    match kind_on(&part) {
        VolumeKind::Fat32 => files_by_fatfs(slice),
        VolumeKind::Duff => files_by_the_second_reader(slice, part.sectors() * SECTOR_SIZE as u64),
    }
}

fn files_by_fatfs(slice: Slice) -> BTreeMap<String, Vec<u8>> {
    fn walk(dir: &fatfs::Dir<'_, Slice>, path: &str, found: &mut BTreeMap<String, Vec<u8>>) {
        for entry in dir.iter() {
            let entry = entry.unwrap();
            let name = entry.file_name();
            if name == "." || name == ".." {
                continue;
            }
            let path = format!("{path}/{}", name.to_lowercase());
            if entry.is_dir() {
                walk(&entry.to_dir(), &path, found);
            } else {
                let mut contents = Vec::new();
                entry.to_file().read_to_end(&mut contents).unwrap();
                found.insert(path, contents);
            }
        }
    }
    let volume = fatfs::FileSystem::new(slice, fatfs::FsOptions::new().update_accessed_date(false)).unwrap();
    let mut found = BTreeMap::new();
    walk(&volume.root_dir(), "", &mut found);
    found
}

/// This one checks the whole volume as well.
fn files_by_the_second_reader(slice: Slice, bytes: u64) -> BTreeMap<String, Vec<u8>> {
    let mut part = duffos_duff_reader::Part::new(slice, 0, bytes);
    let volume = duffos_duff_reader::read(&mut part).unwrap();
    assert!(volume.faults.is_empty(), "{}", volume.faults);
    let tree = volume.tree();
    let files = tree.iter().filter(|item| item.node.kind == duffos_duff_reader::Kind::File);
    files.map(|item| (item.path.to_lowercase(), volume.contents(&mut part, item.node).unwrap())).collect()
}

pub fn partition(disk: &mut Contents, number: u32) -> GptPartition {
    let gpt = gpt::read(disk).unwrap();
    gpt.partitions.into_iter().find(|partition| partition.number == number).unwrap()
}

/// The files of Windows on its EFI partition.
pub const WINDOWS_FILES: [(&str, &[u8]); 5] = [
    ("EFI/Microsoft/Boot/bootmgfw.efi", b"MZ plays the Windows Boot Manager"),
    ("EFI/Microsoft/Boot/BCD", b"plays what the Windows Boot Manager knows"),
    ("EFI/Microsoft/Boot/it-IT/bootmgfw.efi.mui", b"parla italiano"),
    ("EFI/Microsoft/Recovery/BCD", b"plays the other one"),
    ("EFI/Boot/bootx64.efi", b"MZ plays the Windows Boot Manager"),
];

/// A disk of `gib` GiB as the setup of Windows leaves it, with `gib - 1 - used`
/// free after somebody has shrunk the volume. On a disk with sectors of 4096
/// bytes the EFI partition is larger, as Windows makes it.
pub fn windows(gib: u64, used: u64, sector_bytes: u32) -> Contents {
    let mut disk = Contents::new(gib * GIB, sector_bytes);
    let efi = if sector_bytes == 512 { 100 } else { 300 };
    divide(
        &mut disk,
        &[
            (Guid::EFI_SYSTEM, efi * MIB, "EFI system partition"),
            (MICROSOFT_RESERVED, 16 * MIB, "Microsoft reserved partition"),
            (Guid::BASIC_DATA, used * GIB, "Basic data partition"),
            (Guid::UNUSED, (gib - used - 1) * GIB, ""),
            (MICROSOFT_RECOVERY, 512 * MIB, ""),
        ],
    );
    for number in [2, 3, 4] {
        let part = partition(&mut disk, number);
        scatter(&mut disk, part.first_lba, part.sectors());
    }
    for number in [3, 4] {
        let first = partition(&mut disk, number).first_lba;
        mark(&mut disk, first, 0, b"\xEB\x52\x90NTFS    ");
    }
    fat_volume(disk, 1, b"SYSTEM     ", &WINDOWS_FILES)
}

/// A disk with a Linux that starts through its own program, and room behind it.
pub fn linux(gib: u64) -> Contents {
    let mut disk = Contents::new(gib * GIB, 512);
    divide(
        &mut disk,
        &[
            (Guid::EFI_SYSTEM, 512 * MIB, "EFI System Partition"),
            (LINUX, 2 * GIB, ""),
            (LINUX_SWAP, GIB, ""),
        ],
    );
    for number in [2, 3] {
        let part = partition(&mut disk, number);
        scatter(&mut disk, part.first_lba, part.sectors());
    }
    let (root, swap) = (partition(&mut disk, 2).first_lba, partition(&mut disk, 3).first_lba);
    mark(&mut disk, root + 2, 56, &[0x53, 0xEF]);
    mark(&mut disk, swap + 7, 512 - 10, b"SWAPSPACE2");
    fat_volume(
        disk,
        1,
        b"NO NAME    ",
        &[
            ("EFI/ubuntu/shimx64.efi", b"MZ plays shim"),
            ("EFI/ubuntu/grubx64.efi", b"MZ plays GRUB"),
            ("EFI/ubuntu/grub.cfg", b"search.fs_uuid 01234567 root\n"),
            ("EFI/BOOT/BOOTX64.EFI", b"MZ plays shim"),
            ("EFI/BOOT/fbx64.efi", b"MZ plays the fallback"),
        ],
    )
}

/// What the image of a DuffOS before 0.8.0 is on a larger disk: the kernel is
/// where the firmware looks by itself, and nothing says which version it is.
pub fn older_duffos(gib: u64) -> Contents {
    older_duffos_on(gib, VolumeKind::Fat32)
}

/// The same with one of the two file systems, as an image is made with either.
pub fn older_duffos_on(gib: u64, kind: VolumeKind) -> Contents {
    const FILES: [(&str, &[u8]); 7] = [
        ("System/Apps/notepad.app", b"the Notepad of 0.6.0"),
        ("System/Apps/gone.app", b"a program that 0.7.0 does not have"),
        ("System/Fonts/OFL.txt", b"the licence of the letters"),
        ("System/Registry/system.txt", b"language = it\n# End of the branch.\n"),
        ("Home/Documents/letter.txt", b"Dear Bruno,"),
        ("Apps/draughts/draughts.app", b"a program somebody has installed"),
        ("docs/shell.txt", b"what somebody has written over"),
    ];
    let mut disk = Contents::new(gib * GIB, 512);
    let type_guid = match kind {
        VolumeKind::Fat32 => Guid::BASIC_DATA,
        VolumeKind::Duff => Guid::DUFFOS_DATA,
    };
    divide(&mut disk, &[(Guid::EFI_SYSTEM, 40 * MIB, "EFI System"), (type_guid, 87 * MIB, "DuffOS")]);
    let mut disk = fat_volume(disk, 1, b"EFI        ", &[("EFI/BOOT/BOOTX64.EFI", b"MZ plays the kernel of DuffOS 0.6.0")]);
    if kind == VolumeKind::Fat32 {
        return fat_volume(disk, 2, b"DUFFOS     ", &FILES);
    }
    let part = partition(&mut disk, 2);
    let mut root = Partition::new(&mut disk, part.first_lba, part.sectors()).unwrap();
    let format = duff::Format { label: "DUFFOS", id: [6; 16], made: NOW, owner: 1 };
    duff::format(&mut root, &format, &mut |_, _| {}).unwrap();
    let mut root = Duff::mount(root, clock).unwrap();
    let files = FILES.map(|(path, contents)| (format!("/{path}"), contents.to_vec()));
    write_all(&mut root, &files.into());
    root.unmount().unwrap();
    drop(root);
    disk
}

/// Writes files to a volume, with the folders on the way to them.
fn write_all(volume: &mut dyn FileSystem, files: &BTreeMap<String, Vec<u8>>) {
    for (path, contents) in files {
        for (at, _) in path.match_indices('/').skip(1) {
            match volume.create_dir(&path[..at]) {
                Ok(()) | Err(FsError::AlreadyExists) => {}
                Err(error) => panic!("{path}: {error}"),
            }
        }
        volume.write(path, contents, WriteMode::Replace).unwrap();
    }
}

/// A disk with a table of the older kind, and Windows on it.
pub fn old_table(active: bool) -> Contents {
    let mut disk = Contents::new(20 * GIB, 512);
    let mut sector = [0; SECTOR_SIZE];
    for (index, (kind, first, sectors)) in [(0x07, 2048, 100 * MIB), (0x07, 300_000, 10 * GIB)].into_iter().enumerate() {
        let entry = &mut sector[446 + index * 16..][..16];
        entry[0] = if active && index == 0 { 0x80 } else { 0 };
        entry[4] = kind;
        entry[8..12].copy_from_slice(&(first as u32).to_le_bytes());
        entry[12..16].copy_from_slice(&(sectors as u32).to_le_bytes());
    }
    sector[510..].copy_from_slice(&[0x55, 0xAA]);
    disk.put_sector(0, &sector);
    for first in [2048, 300_000] {
        scatter(&mut disk, first, 50 * MIB);
        mark(&mut disk, first, 0, b"\xEB\x52\x90NTFS    ");
    }
    disk
}

// --- The system that is installed -------------------------------------------

/// A system to install from, in memory.
#[derive(Clone)]
pub struct Medium {
    pub files: BTreeMap<String, Vec<u8>>,
    /// Folders with nothing in them.
    pub empty: Vec<String>,
    /// The file that cannot be read, and from which byte on.
    pub broken: Option<(String, u64)>,
    /// Whether it says whose its files are.
    pub has_owners: bool,
}

/// The programs that start a version.
pub fn kernel(version: &str) -> Vec<u8> {
    let mut contents = format!("MZ plays the kernel of DuffOS {version}. ").into_bytes();
    contents.extend(Rng::new(7).bytes(9_000));
    contents
}

pub fn manager(version: &str) -> Vec<u8> {
    let mut contents = b"MZ".to_vec();
    contents.extend(Rng::new(9).bytes(3_000));
    contents.extend(format!("DuffOS {version}, the boot manager").encode_utf16().flat_map(u16::to_le_bytes));
    contents
}

impl Medium {
    pub fn new(version: &str) -> Self {
        let mut files = BTreeMap::new();
        let mut add = |path: &str, contents: Vec<u8>| files.insert(path.to_string(), contents);
        add(&format!("/System/Versions/{version}/kernel.efi"), kernel(version));
        add(&format!("/System/Versions/{version}/bootmgr.efi"), manager(version));
        add("/System/Versions/0.1.0/kernel.efi", b"MZ of another version".to_vec());
        add("/System/Apps/notepad.app", format!("the Notepad of {version}").into_bytes());
        add("/System/Apps/files.app", Rng::new(1).bytes(20_000));
        add("/System/Apps/version.txt", b"0.0.1\n".to_vec());
        add("/System/Libraries/tls.dlib", b"the library that encrypts".to_vec());
        add("/System/Fonts/OFL.txt", b"the licence of the letters".to_vec());
        add("/System/Languages/it/common.txt", "\"Close\" = \"Chiudi\"\n".into());
        add("/System/Registry/system.txt", b"language = it\nkeyboard/layout = it\nmouse/speed = 7\nnetwork/time zone = Rome\n# End of the branch.\n".to_vec());
        add("/System/Registry/apps.notepad.txt", b"wrap = yes\n# End of the branch.\n".to_vec());
        add("/System/Registry/secret.txt", b"wireless/Quark = strange\n# End of the branch.\n".to_vec());
        add("/System/Users/users.txt", b"somebody".to_vec());
        add("/System/Users/anna/Recycle/old.txt", b"thrown away".to_vec());
        add("/System/Users/anna/Registry/system.txt", b"theme = dark\n".to_vec());
        add("/System/Logs/system.log", b"what this system has done".to_vec());
        add("/System/Installer/half.app", b"half a program".to_vec());
        add("/System/Recycle/old.txt", b"thrown away".to_vec());
        add("/System/random seed", vec![5; 64]);
        add("/System/network secret", vec![6; 32]);
        add("/System/firmware.txt", b"asked for BootOrder".to_vec());
        add("/System/firmware-once.txt", b"GetVariable\n".to_vec());
        add("/Home/Desktop/Notepad.link", b"DuffOS shortcut 1\n".to_vec());
        add("/Home/Desktop/Install DuffOS.link", b"DuffOS shortcut 1\n".to_vec());
        add("/Home/Pictures/cat.bmp", Rng::new(2).bytes(9_000));
        add("/Apps/draughts/draughts.app", b"a program somebody has installed".to_vec());
        add("/tmp/scratch", b"nobody needs it".to_vec());
        add("/docs/shell.txt", b"how to use the Shell".to_vec());
        add("/samples/hello.txt", b"Hello!".to_vec());
        add("/samples/nothing.txt", Vec::new());
        add("/readme.txt", b"Welcome".to_vec());
        add("/shopping.txt", b"bread, milk".to_vec());
        Self { files, empty: vec!["/Home/Documents".into()], broken: None, has_owners: true }
    }

    /// The paths a new system has without the files of the people who use this
    /// one, or with them. Folders and what the installation writes itself are
    /// not among them.
    pub fn copied(&self, along: bool) -> Vec<&str> {
        const NEVER: [&str; 13] = [
            "/System/Versions/0.1.0/",
            "/System/Apps/version.txt",
            "/System/Users/anna/Recycle/",
            "/System/Logs/",
            "/System/Installer/",
            "/System/Recycle/",
            "/System/random seed",
            "/System/network secret",
            "/System/firmware.txt",
            "/System/firmware-once.txt",
            "/System/Registry/secret.txt",
            "/Home/Desktop/Install DuffOS.link",
            "/tmp/",
        ];
        const ALONG: [&str; 5] = ["/System/Registry/", "/System/Users/", "/Home/", "/Apps/", "/shopping.txt"];
        let is_in = |path: &str, list: &[&str]| list.iter().any(|start| path.starts_with(start));
        let paths = self.files.keys().map(String::as_str);
        paths.filter(|path| !is_in(path, &NEVER) && (along || !is_in(path, &ALONG))).collect()
    }

    pub fn load(&mut self, along: bool) -> Load {
        let version = self.version();
        survey(self, &version, along).unwrap()
    }

    /// The version the medium is of: the one that is not the odd one out.
    fn version(&self) -> String {
        let mut versions = self.files.keys().filter_map(|path| path.strip_prefix("/System/Versions/")?.strip_suffix("/bootmgr.efi"));
        versions.next().unwrap().into()
    }
}

impl Source for Medium {
    fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError> {
        let start = if folder == "/" { "/".to_string() } else { format!("{folder}/") };
        let mut entries: BTreeMap<String, Metadata> = BTreeMap::new();
        let mut add = |path: &str, size: Option<u64>| {
            let Some(rest) = path.strip_prefix(&start) else { return };
            let (name, is_dir) = match rest.split_once('/') {
                Some((name, _)) => (name, true),
                None => (rest, size.is_none()),
            };
            let size = if is_dir { 0 } else { size.unwrap_or(0) };
            entries.insert(name.into(), Metadata { name: name.into(), is_dir, size, modified: Some(NOW) });
        };
        for (path, contents) in &self.files {
            add(path, Some(contents.len() as u64));
        }
        for path in &self.empty {
            add(path, None);
        }
        if entries.is_empty() && !self.empty.iter().any(|empty| empty == folder) {
            return Err(FsError::NotFound);
        }
        Ok(entries.into_values().collect())
    }

    fn read(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, FsError> {
        if let Some((broken, from)) = &self.broken
            && broken == path
            && at >= *from
        {
            return Err(FsError::Disk(duffos_fs::block::BlockError::DeviceError));
        }
        let contents = self.files.get(path).ok_or(FsError::NotFound)?;
        let rest = contents.get(at as usize..).unwrap_or_default();
        let len = rest.len().min(into.len());
        into[..len].copy_from_slice(&rest[..len]);
        Ok(len)
    }

    /// The system belongs to itself and everybody may read it; what people have
    /// is theirs alone.
    fn access(&mut self, path: &str) -> Option<Access> {
        let whose = [("/Home", 1), ("/System/Users/anna", 1), ("/Users/anna", 1), ("/Users/bruno", 2)];
        let of = whose.iter().find(|(folder, _)| path.starts_with(folder)).map(|(_, user)| Access { owner: *user, mode: 3 });
        self.has_owners.then_some(of.unwrap_or(Access { owner: 0, mode: 7 }))
    }
}

// --- The firmware -----------------------------------------------------------

/// The variables of a firmware.
#[derive(Clone, Default)]
pub struct Firmware {
    pub variables: BTreeMap<String, Vec<u8>>,
    pub refuses: bool,
}

impl Firmware {
    /// One that starts Windows.
    pub fn with_windows() -> Self {
        let drive = duffos_boot::origin::HardDrive { number: 1, first: 2048, sectors: 100 * MIB, guid: Some(guid(0xA0)) };
        let windows = LoadOption::file(&drive, "/EFI/Microsoft/Boot/bootmgfw.efi", "Windows Boot Manager");
        let mut firmware = Self::default();
        entry::install_entry(&mut firmware, &windows).unwrap();
        firmware
    }

    /// The entries in the order the firmware tries them.
    pub fn entries(&self) -> Vec<LoadOption> {
        let order = self.variables.get("BootOrder").cloned().unwrap_or_default();
        let numbers = order.as_chunks::<2>().0.iter().map(|&number| u16::from_le_bytes(number));
        numbers.filter_map(|number| LoadOption::parse(self.variables.get(&format!("Boot{number:04X}"))?)).collect()
    }
}

impl Variables for Firmware {
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.variables.get(name).cloned())
    }

    fn write(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        if self.refuses {
            return Err("WRITE_PROTECTED".into());
        }
        if data.is_empty() {
            self.variables.remove(name);
        } else {
            self.variables.insert(name.into(), data.into());
        }
        Ok(())
    }
}

// --- Installing ---------------------------------------------------------------

pub fn look_at(disk: &Contents) -> DiskView {
    look(&mut disk.clone(), &mut ours()).unwrap()
}

/// What a new installation is asked for: the volume of the system gets DuffFS.
pub fn wish(way: Way) -> Wish<'static> {
    Wish { way, kind: VolumeKind::Duff, swap: None, others: &[], in_use: &[], secure_boot: SecureBoot::NotOffered, is_encrypted: false }
}

/// The plan that puts DuffOS into the largest free piece.
pub fn beside(view: &DiskView, load: &Load) -> Plan {
    beside_on(view, load, VolumeKind::Duff)
}

/// The same, with one of the two file systems.
pub fn beside_on(view: &DiskView, load: &Load, kind: VolumeKind) -> Plan {
    let run = view.largest_free().unwrap();
    plan(view, &Wish { kind, ..wish(Way::Beside(run)) }, Some(load), &ours()).unwrap_or_else(|why| panic!("{}", english(&why)))
}

pub fn english(what: &dyn duffos_lang::Say) -> String {
    duffos_lang::Said::of(what).to_string()
}

pub fn all_english(words: &[duffos_lang::Said]) -> String {
    words.iter().map(|said| format!("{said}\n")).collect()
}

/// Installs on a disk that writes down what it is told.
pub fn install_on(
    disk: &mut Recorder,
    plan: &Plan,
    medium: &mut dyn Source,
    firmware: &mut Firmware,
) -> Result<Done, duffos_setup::Failed> {
    install_until(disk, plan, medium, firmware, &mut || false)
}

/// The same for somebody who may change their mind: `stop` is asked on the way.
pub fn install_until(
    disk: &mut Recorder,
    plan: &Plan,
    medium: &mut dyn Source,
    firmware: &mut Firmware,
    stop: &mut dyn FnMut() -> bool,
) -> Result<Done, duffos_setup::Failed> {
    let mut rng = Rng::new(42);
    let mut random = || rng.bytes(16).try_into().unwrap();
    let mut volumes = ours();
    let lock = plan.encrypted_bytes().map(locks::lock);
    let mut tools = Tools {
        volumes: &mut volumes,
        random: &mut random,
        lock: lock.as_ref(),
        firmware: Some(firmware),
        say: &mut |_, done, all| assert!(done <= all),
        stop,
    };
    let mut disk = Whole::new(disk).unwrap();
    duffos_setup::install(&mut disk, plan, medium, &mut tools)
}

/// Installs and returns the disk, or says what went wrong.
pub fn installed(disk: &Contents, plan: &Plan, medium: &mut Medium, firmware: &mut Firmware) -> Contents {
    let mut disk = Recorder::new(disk.clone());
    install_on(&mut disk, plan, medium, firmware).unwrap_or_else(|failed| panic!("{failed}"));
    disk.contents
}

/// Starts the computer from a disk the way the firmware, the boot manager and
/// the kernel do, and says which version runs, or why none does. Everything is
/// read again; nothing on the way is taken from the installation.
pub fn start(disk: &Contents, firmware: Option<&Firmware>) -> Result<String, String> {
    let mut disk = disk.clone();
    let gpt = gpt::read(&mut disk).map_err(|error| error.to_string())?;
    // With an entry the firmware starts the file it names, without one the file
    // that every disk may have.
    let (efi, path) = match firmware {
        Some(firmware) => {
            let entries = firmware.entries();
            let ours = entries.iter().find(|entry| entry.description == "DuffOS").ok_or("no entry")?;
            let (drive, file) = ours.target().ok_or("the entry leads nowhere")?;
            let efi = gpt.partitions.iter().find(|part| drive.is(part, gpt.sector_bytes)).ok_or("the entry is for no partition")?;
            (efi, file.replace('\\', "/"))
        }
        None => {
            let efi = gpt.partitions.iter().find(|part| part.type_guid == Guid::EFI_SYSTEM).ok_or("no EFI partition")?;
            (efi, volume::WITHOUT_ENTRY.to_string())
        }
    };
    let mut whole = Whole::new(&mut disk).unwrap();
    let mut volume = mounted(&mut whole, efi)?;
    let started = contents(&mut *volume, &path).map_err(|error| format!("{path}: {error}"))?;
    let record = volume::read_record(&mut *volume).map_err(|error| format!("the boot record: {error}"))?;
    let version = record.current().ok_or("the record names no version")?.to_string();
    let kernel = contents(&mut *volume, &volume::kernel_path(&version)).map_err(|error| format!("the kernel: {error}"))?;
    drop(volume);

    let id = record.root().ok_or("the record names no volume")?;
    let root = gpt.partitions.iter().find(|part| part.unique_guid == id).ok_or("the volume is not there")?;
    if root.name != "DuffOS" || ![Guid::BASIC_DATA, Guid::DUFFOS_DATA].contains(&root.type_guid) {
        return Err("the kernel would not know the volume".into());
    }
    let mut root = if locks::is_there(&mut whole, root) { locks::mounted(&mut whole, root)? } else { mounted(&mut whole, root)? };
    // The kernel takes its programs from where they are kept if another version ran last.
    let kept = contents(&mut *root, &format!("/System/Versions/{version}/Apps/version.txt"));
    let apps = kept.or_else(|_| contents(&mut *root, "/System/Apps/version.txt")).map_err(|error| format!("version.txt: {error}"))?;
    for (file, found) in [("kernel", &kernel), ("bootmgr", &started)] {
        let kept = contents(&mut *root, &format!("/System/Versions/{version}/{file}.efi")).map_err(|error| error.to_string())?;
        if kept != *found {
            return Err(format!("the {file} is not the one of {version}"));
        }
    }
    if apps != format!("{version}\n").as_bytes() {
        return Err("the programs are of another version".into());
    }
    Ok(version)
}

/// Mounts a volume the way a start does, and checks it.
pub fn mounted<'a>(disk: &'a mut dyn BlockDevice, part: &GptPartition) -> Result<Box<dyn FileSystem + 'a>, String> {
    checked(Box::new(Partition::new(disk, part.first_lba, part.sectors()).unwrap()), kind_on(part))
}

/// The same for what is on a device of its own.
pub fn checked<'a>(device: Box<dyn BlockDevice + 'a>, kind: VolumeKind) -> Result<Box<dyn FileSystem + 'a>, String> {
    let mut volume: Box<dyn FileSystem + 'a> = match kind {
        VolumeKind::Fat32 => Box::new(Fat32::mount(device, clock).map_err(|error| error.to_string())?),
        VolumeKind::Duff => Box::new(Duff::mount(device, clock).map_err(|error| error.to_string())?),
    };
    let found = volume.inspect(None, &mut |_| {}).map_err(|error| error.to_string())?;
    if found.is_damaged() { Err(format!("damaged: {found:?}")) } else { Ok(volume) }
}

pub fn contents(volume: &mut dyn FileSystem, path: &str) -> Result<Vec<u8>, FsError> {
    let mut contents = vec![0; volume.metadata(path)?.size as usize];
    let read = volume.read_at(path, 0, &mut contents)?;
    contents.truncate(read);
    Ok(contents)
}

/// A volume with FAT32 in memory, for a system that is one.
pub fn volume_of(medium: &Medium, sectors: u64) -> Fat32<Contents> {
    let mut disk = Contents::new(sectors, 512);
    let format = fat32::Format { label: "LIVE", serial: 1, hidden_sectors: 0, cluster_bytes: None, made: NOW };
    fat32::format(&mut disk, &format, &mut |_, _| {}).unwrap();
    let mut volume = Fat32::mount(disk, clock).unwrap();
    write_all(&mut volume, &medium.files);
    for path in &medium.empty {
        volume.create_dir(path).unwrap();
    }
    volume
}
