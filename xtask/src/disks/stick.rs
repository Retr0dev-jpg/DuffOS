//! Disks with nothing but files, as somebody brings them along: volumes with FAT32 or
//! DuffFS in partitions of the new kind or of the old one, or one volume that begins with
//! the first sector. And one that nobody should trust.

use std::io::Write;
use std::path::Path;

use duffos_fs::block::{BlockDevice, SECTOR_SIZE};
use duffos_fs::gpt::{GptPartition, Guid, Table};
use duffos_fs::{Access, VolumeKind};

use crate::Result;

use super::{ImageFile, MIB, Secrets, encrypted, files, mbr, new_file, own_guid};

/// Sectors in a mebibyte.
const MIB_SECTORS: u64 = MIB / SECTOR_SIZE as u64;
/// What the partitions and the disk are called on the first further disk; each disk has
/// others (see [`own_guid`]), and each partition counts on in the first group.
const DISK: Guid = Guid::from_fields(0x57494C00, 0x5C16, 0x4D1F, [0x80, 0x01, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53]);
/// The types that the older table has for what is on these disks.
const FAT32_BY_NUMBER: u8 = 0x0C;
const OTHER: u8 = 0x83;

/// How the volumes lie on the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// In a GUID partition table, where each partition has the name of its volume.
    Gpt,
    /// In the table of older computers, as most sticks have it.
    Mbr,
    /// In a GUID partition table, but another system has written one of the older kind into the
    /// first sector since, with one partition for everything.
    Redivided,
    /// There is no table: one volume is all of the disk.
    Whole,
}

/// The volumes of such a disk, which share it in equal parts: what they are and what they
/// are called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volumes {
    layout: Layout,
    volumes: Vec<Volume>,
}

/// One of them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Volume {
    kind: VolumeKind,
    label: String,
    /// It is encrypted, and these open it.
    secrets: Option<Secrets>,
}

impl Volumes {
    /// Reads what a script writes for them: `fat32:STICK`, `mbr/fat32:STICK+duff:DATA`,
    /// `whole/fat32:`, `redivided/fat32:BEFORE`, and `duff:SAFE:Password` for one that is encrypted, or
    /// `duff:SAFE:Password:KEY` if there is a recovery key.
    pub fn parse(word: &str) -> Option<Self> {
        let (layout, volumes) = match word.split_once('/') {
            Some(("gpt", rest)) => (Layout::Gpt, rest),
            Some(("mbr", rest)) => (Layout::Mbr, rest),
            Some(("whole", rest)) => (Layout::Whole, rest),
            Some(("redivided", rest)) => (Layout::Redivided, rest),
            Some(_) => return None,
            None => (Layout::Gpt, word),
        };
        let volume = |text: &str| {
            let (kind, label) = text.split_once(':')?;
            let (label, secrets) = label.split_once(':').map_or((label, None), |(label, secrets)| (label, Some(secrets)));
            let secrets = secrets.map(|text| match text.split_once(':') {
                Some((password, key)) => Secrets { password: password.into(), recovery_key: Some(key.into()), password_mib: None },
                None => Secrets { password: text.into(), recovery_key: None, password_mib: None },
            });
            // A FAT32 volume has room for so many, and has its label in capital letters.
            (label.len() <= 11).then(|| {
                Some(Volume { kind: files::kind_of(kind).ok()?, label: label.into(), secrets })
            })?
        };
        let volumes: Vec<_> = volumes.split('+').map(volume).collect::<Option<_>>()?;
        let most = match layout {
            Layout::Gpt | Layout::Mbr | Layout::Redivided => 4,
            Layout::Whole => 1,
        };
        (volumes.len() <= most).then_some(Self { layout, volumes })
    }

    /// The names of those with DuffFS, whose order is looked at when a machine has ended.
    pub fn with_duff(&self) -> impl Iterator<Item = &str> {
        self.volumes.iter().filter(|volume| volume.kind == VolumeKind::Duff).map(|volume| volume.label.as_str())
    }

    /// The name of the first of them.
    pub fn first(&self) -> &str {
        &self.volumes[0].label
    }
}

impl Volume {
    /// Whether another system finds a FAT32 volume here.
    fn is_fat32(&self) -> bool {
        self.kind == VolumeKind::Fat32 && self.secrets.is_none()
    }
}

/// Whose the files of a stick with DuffFS are: somebody's on another computer, who has closed
/// them. Here he is nobody, and whoever has the stick can read and change them.
const ELSEWHERE: Access = Access { owner: 7, mode: 0 };

/// A volume with a file and a folder on it that say which one it is. No other volume of the machine
/// has this `number`.
fn volume(kind: VolumeKind, sectors: u64, sector_bytes: u32, label: &str, number: u8) -> Result<Vec<u8>> {
    let mut volume = files::numbered_volume(kind, sectors, sector_bytes, label, number)
        .map_err(|error| format!("a volume of {} MiB: {error}", sectors / MIB_SECTORS))?;
    files::change(&mut volume, |files| {
        files.put("/hello.txt", format!("Hello from {label}.\r\n").as_bytes())?;
        files.put("/Letters/anna.txt", b"Dear Anna, this one is from Bruno.\r\n")?;
        if kind == VolumeKind::Duff {
            for path in ["/hello.txt", "/Letters"] {
                files.set_rights(path, ELSEWHERE)?;
            }
        }
        Ok(())
    })?;
    Ok(volume)
}

/// Makes the file of such a disk of `mib` MiB, the further disk with this index.
pub fn make(file: &Path, index: usize, mib: u32, sector_bytes: u32, what: &Volumes) -> Result<()> {
    new_file(file, mib)?;
    let mut disk = ImageFile::open_to_change(file)?;
    disk.sector_bytes = sector_bytes;
    // The first MiB is for the table, and the last one for its copy.
    let (first, each) = match what.layout {
        Layout::Whole => (0, disk.sector_count()),
        _ => (MIB_SECTORS, (u64::from(mib).saturating_sub(2) / what.volumes.len() as u64) * MIB_SECTORS),
    };
    let places: Vec<u64> = (0..what.volumes.len() as u64).map(|at| first + at * each).collect();
    match what.layout {
        Layout::Whole => {}
        Layout::Mbr => {
            let kind = |volume: &Volume| if volume.is_fat32() { FAT32_BY_NUMBER } else { OTHER };
            let entries: Vec<_> =
                what.volumes.iter().zip(&places).map(|(volume, &first)| (kind(volume), first, each)).collect();
            disk.write_changes(0, &mbr(&entries, sector_bytes))?;
        }
        Layout::Gpt | Layout::Redivided => {
            let mut table = Table::new(&disk, own_guid(DISK, index)).map_err(|e| e.to_string())?;
            for ((number, volume), &first_lba) in (1..).zip(&what.volumes).zip(&places) {
                let label = &volume.label;
                let mut unique_guid = own_guid(DISK, index);
                unique_guid.0[0] = number;
                let type_guid = if volume.is_fat32() { Guid::BASIC_DATA } else { Guid::DUFFOS_DATA };
                let last_lba = first_lba + each - 1;
                let partition =
                    GptPartition { number: 0, type_guid, unique_guid, first_lba, last_lba, name: label.clone() };
                table.add(&partition).map_err(|e| format!("there is no room for {label:?} on {mib} MiB: {e}"))?;
            }
            table.write(&mut disk).map_err(|e| e.to_string())?;
        }
    }
    if what.layout == Layout::Redivided {
        let all = disk.sector_count() - MIB_SECTORS;
        disk.write_changes(0, &mbr(&[(OTHER, MIB_SECTORS, all)], sector_bytes))?;
    }
    // A disk has four volumes at most.
    for ((number, Volume { kind, label, secrets }), first) in (index as u8 * 4 + 1..).zip(&what.volumes).zip(places) {
        let bytes = match secrets {
            Some(secrets) => {
                let volume = volume(*kind, encrypted::sectors_in(each)?, sector_bytes, label, number)?;
                let mut bytes = encrypted::around(volume, each);
                encrypted::encrypt(&mut bytes, label, secrets, None)?;
                bytes
            }
            None => volume(*kind, each, sector_bytes, label, number)?,
        };
        disk.write_changes(first, &bytes)?;
    }
    Ok(())
}

/// Makes the file of a disk that no one should trust, with two partitions: a FAT32 volume,
/// TRAP, whose folders and files lead in circles, and one that begins like a FAT32 volume
/// and says of itself that it is larger than any disk.
pub fn make_strange(file: &Path, mib: u32) -> Result<()> {
    let half = u64::from(mib) * MIB_SECTORS / 2;
    let entries = [(FAT32_BY_NUMBER, MIB_SECTORS, half - MIB_SECTORS), (FAT32_BY_NUMBER, half, MIB_SECTORS)];
    new_file(file, mib)?.write_all(&mbr(&entries, SECTOR_SIZE as u32))?;
    let mut disk = ImageFile::open_to_change(file)?;
    let trap = trap(half - MIB_SECTORS)?;
    disk.write_changes(MIB_SECTORS, &trap)?;
    let mut liar = trap[..SECTOR_SIZE].to_vec();
    // Sectors of the volume, of each FAT, and the first cluster of the root folder.
    liar[32..36].fill(0xFF);
    liar[36..40].copy_from_slice(&0x1FFF_FFFF_u32.to_le_bytes());
    liar[44..48].copy_from_slice(&0x0FFF_FFF0_u32.to_le_bytes());
    disk.write_changes(half, &liar).map(drop)
}

/// The same with a table that cannot be: a partition behind the end of the disk, and one
/// that begins in the middle of another. What it says of the others is worth nothing then.
pub fn make_strange_table(file: &Path, mib: u32) -> Result<()> {
    make_strange(file, mib)?;
    let end = u64::from(mib) * MIB_SECTORS;
    let entries = [
        (FAT32_BY_NUMBER, MIB_SECTORS, end / 2),
        (FAT32_BY_NUMBER, end + MIB_SECTORS, end),
        (FAT32_BY_NUMBER, end / 4, MIB_SECTORS),
    ];
    ImageFile::open_to_change(file)?.write_changes(0, &mbr(&entries, SECTOR_SIZE as u32)).map(drop)
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// The volume TRAP. `/Round/Again` is `/Round` itself, and `/endless.bin` has a chain that
/// comes back to its beginning and says that it is a GiB long.
fn trap(sectors: u64) -> Result<Vec<u8>> {
    let mut volume = volume(VolumeKind::Fat32, sectors, SECTOR_SIZE as u32, "TRAP", 1)?;
    files::change(&mut volume, |files| {
        files.make_folder("/Round/Again")?;
        files.put("/endless.bin", &[7; 3 * 4096])
    })?;
    let at = |offset: usize| usize::from(volume[offset]) | usize::from(volume[offset + 1]) << 8;
    let (reserved, fats) = (at(14), usize::from(volume[16]));
    let cluster_bytes = usize::from(volume[13]) * SECTOR_SIZE;
    let fat_bytes = u32_at(&volume, 36) as usize * SECTOR_SIZE;
    let data = reserved * SECTOR_SIZE + fats * fat_bytes;
    let place = |cluster: usize| data + (cluster - 2) * cluster_bytes;
    let entry = |volume: &[u8], folder: usize, name: &[u8; 11]| {
        let slots = volume[place(folder)..][..cluster_bytes].chunks(32);
        let found = slots.zip(0..).find(|(slot, _)| slot[..11] == name[..] && slot[11] != 0x0F);
        let (slot, index) = found.ok_or_else(|| format!("{:?} is not in the first cluster", String::from_utf8_lossy(name)))?;
        let cluster = usize::from(slot[26]) | usize::from(slot[27]) << 8 | usize::from(slot[20]) << 16;
        Ok::<_, String>((place(folder) + index * 32, cluster))
    };
    let root = u32_at(&volume, 44) as usize;
    let (_, round) = entry(&volume, root, b"ROUND      ")?;
    let (again, _) = entry(&volume, round, b"AGAIN      ")?;
    let (endless, first) = entry(&volume, root, b"ENDLESS BIN")?;
    volume[again + 20..again + 22].copy_from_slice(&((round >> 16) as u16).to_le_bytes());
    volume[again + 26..again + 28].copy_from_slice(&(round as u16).to_le_bytes());
    volume[endless + 28..endless + 32].copy_from_slice(&(1_u32 << 30).to_le_bytes());
    for fat in 0..fats {
        let fat = reserved * SECTOR_SIZE + fat * fat_bytes;
        let mut last = first;
        while u32_at(&volume, fat + last * 4) & 0x0FFF_FFFF < 0x0FFF_FFF8 {
            last = u32_at(&volume, fat + last * 4) as usize & 0x0FFF_FFFF;
        }
        volume[fat + last * 4..][..4].copy_from_slice(&(first as u32).to_le_bytes());
    }
    Ok(volume)
}

#[cfg(test)]
mod tests {
    use duffos_fs::block::Partition;
    use duffos_fs::fat32::Fat32;
    use duffos_fs::parts::{self, Part};
    use duffos_fs::probe::Content;
    use duffos_fs::words::TWO_TABLES;
    use duffos_fs::{gpt, mbr};
    use duffos_fs::{FileSystem, FsError, Timestamp};

    use super::super::tests::Temporary;
    use super::super::{guest_rights, partition_named, read_guest_file};
    use super::*;

    fn made(mib: u32, sector_bytes: u32, what: &str) -> (Temporary, Vec<Part>) {
        let disk = Temporary::new(&format!("stick-{}-{mib}-{sector_bytes}", what.replace(['/', ':', '+'], "-")));
        make(&disk.0, 1, mib, sector_bytes, &Volumes::parse(what).unwrap()).unwrap();
        let mut image = ImageFile::open(&disk.0).unwrap();
        image.sector_bytes = sector_bytes;
        let parts = parts::find(&mut image).unwrap();
        (disk, parts)
    }

    #[test]
    fn a_script_says_which_volumes_there_are() {
        let volumes = Volumes::parse("mbr/fat32:STICK+duff:Data").unwrap();
        assert_eq!((volumes.first(), volumes.with_duff().collect::<Vec<_>>()), ("STICK", vec!["Data"]));
        assert_eq!(Volumes::parse("duff:A"), Volumes::parse("gpt/duff:A"));
        assert_eq!(Volumes::parse("whole/fat32:").unwrap().first(), "");
        for wrong in ["", "fat32", "ntfs:A", "ext/fat32:A", "whole/fat32:A+fat32:B", "fat32:TWELVELETTER", "mbr"] {
            assert_eq!(Volumes::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn every_layout_is_found_by_the_system() {
        for (what, sector_bytes, mib) in [
            ("fat32:STICK+duff:Data", 512, 80),
            ("mbr/fat32:STICK+duff:Data", 512, 80),
            ("mbr/duff:STICK+duff:Data", 4096, 40),
        ] {
            let (disk, parts) = made(mib, sector_bytes, what);
            let labels: Vec<_> = parts.iter().map(|part| (part.partition, part.label.as_str())).collect();
            assert_eq!(labels, [(1, "STICK"), (2, "Data")], "{what}");
            assert!(parts.iter().all(|part| !part.is_system));
            for name in ["STICK", "Data"] {
                let hello = read_guest_file(&disk.0, name, "/hello.txt").unwrap();
                assert_eq!(hello, format!("Hello from {name}.\r\n").as_bytes(), "{what}");
            }
            assert_eq!(guest_rights(&disk.0, "Data", "/hello.txt").unwrap(), "-- -- 7");
        }
        for (what, content) in [("whole/fat32:ALL", Content::Fat32), ("whole/duff:ALL", Content::Duff)] {
            let (disk, parts) = made(48, 512, what);
            assert_eq!(parts.len(), 1);
            assert_eq!((parts[0].partition, parts[0].content, parts[0].label.as_str()), (0, content, "ALL"));
            assert_eq!(partition_named(&disk.0, "ALL").unwrap().first_lba, 0);
        }
    }

    #[test]
    fn two_disks_with_the_same_names_are_told_apart() {
        let made = |index| {
            let disk = Temporary::new(&format!("same-name-{index}"));
            make(&disk.0, index, 80, 512, &Volumes::parse("fat32:CARD+duff:Card").unwrap()).unwrap();
            parts::find(&mut ImageFile::open(&disk.0).unwrap()).unwrap()
        };
        let (first, second) = (made(0), made(1));
        for (part, other) in first.iter().zip(&second) {
            assert!(part.label == other.label && part.is_same_volume(part) && !part.is_same_volume(other));
        }
    }

    /// What was there before is still where it was, for whoever believes the wrong table.
    #[test]
    fn a_disk_that_was_divided_anew_has_two_tables() {
        let disk = Temporary::new("redivided");
        make(&disk.0, 1, 48, 512, &Volumes::parse("redivided/fat32:BEFORE").unwrap()).unwrap();
        let mut image = ImageFile::open(&disk.0).unwrap();
        assert_eq!(parts::find(&mut image), Err(FsError::Unsupported(TWO_TABLES)));
        let table = gpt::read(&mut image).unwrap();
        assert!(!table.from_backup && table.is_left_over(&mut image).unwrap());
        assert_eq!(table.partitions[0].name, "BEFORE");
        assert_eq!(mbr::read(&mut image).unwrap().len(), 1);
    }

    #[test]
    fn the_strange_disk_is_as_strange_as_it_says() {
        let disk = Temporary::new("strange");
        make_strange(&disk.0, 100).unwrap();
        let parts = parts::find(&mut ImageFile::open(&disk.0).unwrap()).unwrap();
        let found: Vec<_> = parts.iter().map(|part| (part.partition, part.content, part.label.as_str())).collect();
        // The one that lies about itself can still be asked for, and is refused then.
        assert_eq!(found, [(1, Content::Fat32, "TRAP"), (2, Content::Fat32, "")]);
        let image = ImageFile::open_to_change(&disk.0).unwrap();
        let trap = Partition::new(image, parts[0].first, parts[0].sectors).unwrap();
        let mut volume = Fat32::mount(trap, || Timestamp::EPOCH).unwrap();
        assert_eq!(volume.list("/Round/Again").unwrap().len(), 1);
        // Here the driver sees that it has been there.
        assert!(matches!(volume.list("/Round/Again/Again"), Err(FsError::Corrupt(_))));
        let mut buffer = vec![0; 4096];
        // No file can be longer than all of the volume.
        let past = volume.read_at("/endless.bin", 60 * MIB, &mut buffer);
        assert!(matches!(past, Err(FsError::Corrupt(_))), "{past:?}");
        // A repair ends the file where its chain comes back. The entry that leads the folder
        // into itself goes, and the folder that it led to before has lost its name.
        let found = volume.inspect(Some(&|_| String::new()), &mut |_| {}).unwrap();
        assert!(!found.is_damaged(), "{found:?}");
        assert_eq!(volume.metadata("/endless.bin").unwrap().size, 3 * 4096);
        assert!(volume.list("/Round").unwrap().is_empty());
        assert!(volume.list("/Recovered/folder-0001").unwrap().is_empty());

        make_strange_table(&disk.0, 100).unwrap();
        let parts = parts::find(&mut ImageFile::open(&disk.0).unwrap()).unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!((parts[0].partition, parts[0].content), (0, Content::Unknown));
    }
}
