//! The parts of a disk that can be a volume: the partitions of its table, of the new kind
//! or of the old one, or all of the disk where it has no table. What is in each is told by
//! [`probe::look`], and what it is called by the volume itself.
//!
//! A disk may come from anywhere. Nothing is written here, nothing that a table says is
//! believed before it was found to lie on the disk, and there is an end to how many parts
//! are looked at.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::Timestamp;
use crate::FsError;
use crate::block::{BlockDevice, BlockError, Partition};
use crate::duff;
use crate::fat32::{self, Fat32};
use crate::gpt::{self, GptError, Guid};
use crate::mbr::{self, MbrError, PartitionKind};
use crate::memory::list;
use crate::name::{names_equal, validate};
use crate::probe::{self, Content};
use crate::words;

/// How many parts of one disk are looked at. A new table has room for so many partitions,
/// and nobody has as many; a table can say that there are thousands, and each takes a few
/// requests.
pub const MOST_PARTS: usize = 128;

/// Partitions that Windows makes for itself, and does not show: one without contents, and
/// one it is repaired from.
const RESERVED: Guid = Guid::from_fields(0xE3C9E316, 0x0B5C, 0x4DB8, [0x81, 0x7D, 0xF9, 0x2D, 0xF0, 0x02, 0x15, 0xAE]);
const RECOVERY: Guid = Guid::from_fields(0xDE94BBA4, 0x06D1, 0x4D40, [0xA1, 0x6A, 0xBF, 0xD5, 0x01, 0x79, 0xD6, 0xAC]);
/// What takes the place of a name in a volume that was given none.
const NO_NAME: &str = "NO NAME";

/// A part of a disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// Its number in the table, counted from 1; 0 for all of a disk without a table.
    pub partition: u32,
    /// Its first sector and how many it has, in units of 512 bytes.
    pub first: u64,
    pub sectors: u64,
    pub content: Content,
    /// Whether nobody knows what is in it because the disk cannot read the places that would say
    /// it.
    pub is_unreadable: bool,
    /// What the volume in it calls itself, if that can be told without opening it.
    pub label: String,
    /// The number that it was given when it was made, if it has one: another volume with the same
    /// name has another one.
    pub id: Option<[u8; 16]>,
    /// Whether it is there for the start of the computer or for another system itself, and
    /// not for anybody's files.
    pub is_system: bool,
}

/// Finds the parts of a disk. Fails if the disk does not answer: then there is no use in
/// asking it for more, and each question takes its time. Or if there is no memory for a table, or
/// if there are two that do not say the same: whichever is wrong, somebody would write to the
/// wrong places.
pub fn find<D: BlockDevice>(device: &mut D) -> Result<Vec<Part>, FsError> {
    let mut parts = by_table(device)?;
    parts.truncate(MOST_PARTS);
    for part in &mut parts {
        match look(device, part) {
            Ok(()) | Err(BlockError::OutOfRange | BlockError::Unsupported | BlockError::WriteProtected | BlockError::NoMemory) => {}
            // What cannot be read is no reason to leave out the others.
            Err(BlockError::DeviceError) => part.is_unreadable = true,
            Err(error @ (BlockError::Timeout | BlockError::Removed)) => return Err(error.into()),
        }
    }
    Ok(parts)
}

/// What the tables say, and nothing about what is in the parts.
fn by_table<D: BlockDevice>(device: &mut D) -> Result<Vec<Part>, FsError> {
    let new = |partition: u32, first: u64, sectors: u64, is_system: bool| Part {
        partition,
        first,
        sectors,
        content: Content::Unknown,
        is_unreadable: false,
        label: String::new(),
        id: None,
        is_system,
    };
    let whole = vec![new(0, 0, device.sector_count(), false)];
    match gpt::read(device) {
        Ok(table) if !table.is_left_over(device)? => {
            let is_system = |guid: Guid| [Guid::EFI_SYSTEM, RESERVED, RECOVERY].contains(&guid);
            // As many as anybody looks at: a table can say that there are thousands.
            let parts = table.partitions.iter().take(MOST_PARTS);
            return list(parts.map(|part| new(part.number, part.first_lba, part.sectors(), is_system(part.type_guid))));
        }
        // Both copies of it are in order, and nobody but the user can know which table is
        // the right one.
        Ok(table) if !table.from_backup => return Err(FsError::Unsupported(words::TWO_TABLES)),
        // Its copy alone, at the end of the disk, does not stand in the way of anything.
        Ok(_) | Err(GptError::NoTable) => {}
        // There is one, and it does not say where anything is.
        Err(GptError::Corrupt(_)) => return Ok(whole),
        // Where a table would be the disk cannot read, and it has no copy: there may be a volume
        // that has the whole disk.
        Err(GptError::Disk(BlockError::DeviceError)) => {}
        Err(GptError::Disk(error)) => return Err(error.into()),
        Err(GptError::NoMemory) => return Err(FsError::NoMemory),
    }
    // The boot sector of a volume ends with the same mark as the older table. Some volumes
    // leave the first sector alone, and what stands behind it can be older than the table.
    match probe::look(device) {
        // Nor does it speak against a table if something behind that cannot be read.
        Ok(Content::Unknown | Content::Empty | Content::Ext | Content::Swap) | Err(BlockError::DeviceError) => {}
        Err(error) => return Err(error.into()),
        Ok(_) if !probe::is_first_sector_marked(device)? => {}
        Ok(_) => return Ok(whole),
    }
    let table = match mbr::read(device) {
        Ok(table) => table,
        // A sector that cannot be read is no table either: what was found behind it counts.
        Err(MbrError::NoTable | MbrError::Corrupt(_) | MbrError::Disk(BlockError::DeviceError)) => return Ok(whole),
        Err(MbrError::Disk(error)) => return Err(error.into()),
    };
    // One that is there for a table that is gone says nothing.
    let parts: Vec<Part> = table
        .iter()
        .filter(|part| part.kind != PartitionKind::PROTECTIVE)
        .map(|part| new(part.number, part.first_lba, part.sectors, part.kind == PartitionKind::EFI_SYSTEM))
        .collect();
    Ok(if parts.is_empty() { whole } else { parts })
}

/// Looks what is in a part.
fn look<D: BlockDevice>(device: &mut D, part: &mut Part) -> Result<(), BlockError> {
    let mut inside = Partition::new(device, part.first, part.sectors)?;
    part.content = probe::look(&mut inside)?;
    let (label, id) = match part.content {
        Content::Fat32 => {
            let label = Fat32::mount(&mut inside, || Timestamp::EPOCH).ok().map(|volume| volume.label().into());
            (label, fat32::serial_of(&mut inside).map(|serial| u128::from(serial).to_le_bytes()))
        }
        Content::Duff => duff::label_and_id_of(&mut inside).unzip(),
        Content::Encrypted => probe::label_and_id_of_encrypted(&mut inside).unzip(),
        _ => (None, None),
    };
    (part.label, part.id) = (label.unwrap_or_default(), id);
    Ok(())
}

impl Part {
    /// Whether the volume in it is the one that is in `other`, on whatever disk that is, or was. Two
    /// that were made without a number of their own are never taken for the same.
    pub fn is_same_volume(&self, other: &Self) -> bool {
        self.id.is_some()
            && self.id == other.id
            && (self.content, self.sectors) == (other.content, other.sectors)
            && self.label == other.label
    }
}

/// What a volume is called: its label, or else where it is, on disk `disk`. The result can
/// be the name of a folder, and is none for which `is_taken` says yes.
pub fn name_of(label: &str, disk: usize, partition: u32, is_taken: impl Fn(&str) -> bool) -> String {
    let allowed = |ch: char| match ch {
        '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|' | char::REPLACEMENT_CHARACTER => '_',
        ch if ch.is_control() => '_',
        ch => ch,
    };
    let label: String = label.chars().map(allowed).collect();
    let label = label.trim_matches(' ').trim_end_matches([' ', '.']);
    let name = if validate(label).is_ok() && !names_equal(label, NO_NAME) {
        label.into()
    } else if partition == 0 {
        format!("Disk {disk}")
    } else {
        format!("Disk {disk} partition {partition}")
    };
    if !is_taken(&name) {
        return name;
    }
    (2u32..).map(|number| format!("{name} {number}")).find(|name| !is_taken(name)).unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::{MemoryDisk, Whole};
    use crate::gpt::{GptPartition, Table};
    use crate::FileSystem;

    /// 64 MiB, of which each volume gets a part.
    const SECTORS: u64 = 64 * 2048;
    /// A FAT32 volume has more clusters than fit into less than this.
    const FAT32_SECTORS: u64 = 40 * 2048;
    const DUFF_SECTORS: u64 = 8 * 2048;

    fn make_fat32<D: BlockDevice>(device: &mut D, first: u64, sectors: u64, label: &str) {
        let cluster_bytes = (device.native_sector_bytes() == 512).then_some(512);
        let format = fat32::Format {
            label,
            serial: 1,
            hidden_sectors: first,
            cluster_bytes,
            made: Timestamp::EPOCH,
        };
        fat32::format(&mut Partition::new(device, first, sectors).unwrap(), &format, &mut |_, _| {}).unwrap();
    }

    fn make_duff<D: BlockDevice>(device: &mut D, first: u64, sectors: u64, label: &str) {
        let format = duff::Format { label, id: [7; 16], made: Timestamp::EPOCH, owner: 0 };
        duff::format(&mut Partition::new(device, first, sectors).unwrap(), &format, &mut |_, _| {}).unwrap();
    }

    fn put_table(disk: &mut MemoryDisk, partitions: &[(Guid, u64, u64)]) {
        let mut table = Table::new(disk, Guid([9; 16])).unwrap();
        for (index, &(type_guid, first, sectors)) in partitions.iter().enumerate() {
            let partition = GptPartition {
                number: 0,
                type_guid,
                unique_guid: Guid([index as u8 + 1; 16]),
                first_lba: first,
                last_lba: first + sectors - 1,
                name: "x".into(),
            };
            table.add(&partition).unwrap();
        }
        table.write(disk).unwrap();
    }

    /// Writes a table of the older kind into the first sector: type, first sector, sectors.
    fn put_old_table(disk: &mut MemoryDisk, entries: &[(u8, u32, u32)]) {
        let sector = &mut disk.as_mut_slice()[..512];
        sector[446..].fill(0);
        for (index, &(kind, first, sectors)) in entries.iter().enumerate() {
            let entry = &mut sector[446 + index * 16..][..16];
            entry[4] = kind;
            entry[8..12].copy_from_slice(&first.to_le_bytes());
            entry[12..].copy_from_slice(&sectors.to_le_bytes());
        }
        sector[510..].copy_from_slice(&[0x55, 0xAA]);
    }

    fn seen(disk: &mut MemoryDisk) -> Vec<(u32, u64, Content, String, bool)> {
        let parts = find(disk).unwrap();
        parts.into_iter().map(|part| (part.partition, part.first, part.content, part.label, part.is_system)).collect()
    }

    #[test]
    fn the_partitions_of_a_new_table() {
        let mut disk = MemoryDisk::new(SECTORS);
        let duff = 2048 + FAT32_SECTORS;
        let behind = duff + DUFF_SECTORS;
        put_table(&mut disk, &[
            (Guid::BASIC_DATA, 2048, FAT32_SECTORS),
            (Guid::DUFFOS_DATA, duff, DUFF_SECTORS),
            (Guid::EFI_SYSTEM, behind, 2048),
            (RESERVED, behind + 2048, 2048),
            (Guid::BASIC_DATA, behind + 4096, 2048),
        ]);
        make_fat32(&mut disk, 2048, FAT32_SECTORS, "STICK");
        make_duff(&mut disk, duff, DUFF_SECTORS, "Work of Anna");
        let ntfs = (behind + 4096) as usize * 512;
        disk.as_mut_slice()[ntfs + 3..ntfs + 11].copy_from_slice(b"NTFS    ");
        assert_eq!(seen(&mut disk), [
            (1, 2048, Content::Fat32, "STICK".into(), false),
            (2, duff, Content::Duff, "Work of Anna".into(), false),
            (3, behind, Content::Empty, "".into(), true),
            (4, behind + 2048, Content::Empty, "".into(), true),
            (5, behind + 4096, Content::Ntfs, "".into(), false),
        ]);
    }

    #[test]
    fn an_encrypted_volume_has_its_name_in_front_of_it() {
        let mut disk = MemoryDisk::new(SECTORS);
        // The second one ends with sectors that are no whole block.
        put_table(&mut disk, &[(Guid::DUFFOS_DATA, 2048, 4096), (Guid::DUFFOS_DATA, 8192, 4099)]);
        let copies = [2048 * 512, (2048 + 4096 - 8) * 512, (8192 + 4096 - 8) * 512];
        for (at, label) in copies.into_iter().zip([&b"Anna's disk"[..], b"another one", &[b'x'; 64]]) {
            disk.as_mut_slice()[at..at + 9].copy_from_slice(b"DUFFLOCK\x01");
            disk.as_mut_slice()[at + 64..at + 64 + label.len()].copy_from_slice(label);
        }
        disk.as_mut_slice()[copies[1] + 16..][..16].fill(9);
        disk.as_mut_slice()[copies[2] + 16..][..16].fill(7);
        // Of the second only the copy is there, and what follows is no part of a name.
        disk.as_mut_slice()[copies[2] + 128] = b'y';
        let long = "x".repeat(64);
        assert_eq!(seen(&mut disk), [
            (1, 2048, Content::Encrypted, "Anna's disk".into(), false),
            (2, 8192, Content::Encrypted, long, false),
        ]);
        // The number as well, for whoever has two with the same name.
        let ids: Vec<_> = find(&mut disk).unwrap().into_iter().map(|part| part.id).collect();
        assert_eq!(ids, [Some([0; 16]), Some([7; 16])]);
    }

    /// A disk that cannot read these sectors.
    struct Worn(MemoryDisk, Vec<u64>);

    impl BlockDevice for Worn {
        fn sector_count(&self) -> u64 {
            self.0.sector_count()
        }

        fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
            let asked = lba..lba + (buffer.len() / 512) as u64;
            if self.1.iter().any(|sector| asked.contains(sector)) {
                return Err(BlockError::DeviceError);
            }
            self.0.read(lba, buffer)
        }

        fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
            self.0.write(lba, data)
        }

        fn flush(&mut self) -> Result<(), BlockError> {
            self.0.flush()
        }
    }

    /// What is found on a disk that cannot read these sectors: where, what, its name, and
    /// whether nobody knows.
    fn seen_on_a_worn(disk: &MemoryDisk, unreadable: &[u64]) -> Vec<(u64, Content, String, bool)> {
        let parts = find(&mut Worn(MemoryDisk::from_vec(disk.as_slice().to_vec()), unreadable.to_vec())).unwrap();
        parts.into_iter().map(|part| (part.first, part.content, part.label, part.is_unreadable)).collect()
    }

    #[test]
    fn a_sector_that_cannot_be_read_hides_no_volume() {
        let mut disk = MemoryDisk::new(SECTORS);
        let (duff, locked, other) = (2048, 2048 + DUFF_SECTORS, 8192 + DUFF_SECTORS);
        put_table(&mut disk, &[
            (Guid::DUFFOS_DATA, duff, DUFF_SECTORS),
            (Guid::DUFFOS_DATA, locked, 4096),
            (Guid::BASIC_DATA, other, 4096),
        ]);
        make_duff(&mut disk, duff, DUFF_SECTORS, "Work of Anna");
        for block in [locked, locked + 4096 - 8] {
            let at = block as usize * 512;
            disk.as_mut_slice()[at..at + 9].copy_from_slice(b"DUFFLOCK\x01");
            disk.as_mut_slice()[at + 64..at + 68].copy_from_slice(b"Anna");
        }
        let ntfs = other as usize * 512;
        disk.as_mut_slice()[ntfs + 3..ntfs + 11].copy_from_slice(b"NTFS    ");
        let all: Vec<(u64, Content, String, bool)> = vec![
            (duff, Content::Duff, "Work of Anna".into(), false),
            (locked, Content::Encrypted, "Anna".into(), false),
            (other, Content::Ntfs, "".into(), false),
        ];
        // The first or the last sector of a volume that has it twice, and the table in front.
        for unreadable in [duff, duff + DUFF_SECTORS - 8, locked, locked + 4096 - 8, 0, 1, 2] {
            assert_eq!(seen_on_a_worn(&disk, &[unreadable]), all, "{unreadable}");
        }
        // Of the one that has it once nobody knows what it is, and the others are there.
        let found = seen_on_a_worn(&disk, &[other]);
        assert_eq!((&found[..2], &found[2]), (&all[..2], &(other, Content::Unknown, "".into(), true)));
        // Without its table there is one part, of which nobody knows either.
        let found = seen_on_a_worn(&disk, &[1, SECTORS - 1]);
        assert_eq!(found, [(0, Content::Unknown, "".into(), true)]);
    }

    #[test]
    fn a_volume_without_a_table_is_found_by_its_copy() {
        let mut disk = MemoryDisk::new(SECTORS);
        make_duff(&mut disk, 0, SECTORS, "Work of Anna");
        for unreadable in [0, 1, 2, 7, SECTORS - 8, SECTORS - 1] {
            let found = seen_on_a_worn(&disk, &[unreadable]);
            assert_eq!(found, [(0, Content::Duff, "Work of Anna".into(), false)], "{unreadable}");
        }
        // A table of the older kind does not go with a sector behind it.
        let mut disk = MemoryDisk::new(SECTORS);
        put_old_table(&mut disk, &[(0x0B, 2048, FAT32_SECTORS as u32)]);
        make_fat32(&mut disk, 2048, FAT32_SECTORS, "STICK");
        for unreadable in [1, 3, 200] {
            let found = seen_on_a_worn(&disk, &[unreadable]);
            assert_eq!(found, [(2048, Content::Fat32, "STICK".into(), false)], "{unreadable}");
        }
        assert_eq!(seen_on_a_worn(&disk, &[0]), [(0, Content::Unknown, "".into(), true)]);
        // Whoever has made one volume of all of the disk has left the backup copy of the table
        // that was there before.
        let mut disk = MemoryDisk::new(SECTORS);
        put_table(&mut disk, &[(Guid::DUFFOS_DATA, 2048, DUFF_SECTORS)]);
        make_duff(&mut disk, 2048, DUFF_SECTORS, "Work of Anna");
        let whole = SECTORS - 2048;
        make_fat32(&mut disk, 0, whole, "STICK");
        for unreadable in [&[][..], &[0]] {
            let found = seen_on_a_worn(&disk, unreadable);
            assert_eq!(found, [(0, Content::Fat32, if unreadable.is_empty() { "STICK" } else { "" }.into(), false)], "{unreadable:?}");
        }
    }

    #[test]
    fn a_disk_with_large_sectors() {
        let raw = MemoryDisk::new(320 * 2048).with_sectors_of(4096);
        let mut disk = Whole::new(raw).unwrap();
        let mut table = Table::new(&disk, Guid([9; 16])).unwrap();
        let partition = GptPartition {
            number: 0,
            type_guid: Guid::BASIC_DATA,
            unique_guid: Guid([1; 16]),
            first_lba: 2048,
            last_lba: 2048 + 300 * 2048 - 1,
            name: "x".into(),
        };
        table.add(&partition).unwrap();
        table.write(&mut disk).unwrap();
        make_fat32(&mut disk, 2048, 300 * 2048, "LARGE");
        let parts = find(&mut disk).unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!((parts[0].first, parts[0].sectors), (2048, 300 * 2048));
        assert_eq!((parts[0].content, parts[0].label.as_str()), (Content::Fat32, "LARGE"));
    }

    #[test]
    fn the_partitions_of_an_old_table() {
        let mut disk = MemoryDisk::new(SECTORS);
        let duff = 2048 + FAT32_SECTORS;
        put_old_table(&mut disk, &[
            (0x0C, 2048, FAT32_SECTORS as u32),
            (0x05, duff as u32, 2048),
            (0xEF, duff as u32 + 2048, 2048),
        ]);
        make_fat32(&mut disk, 2048, FAT32_SECTORS, "CAMERA");
        assert_eq!(seen(&mut disk), [
            (1, 2048, Content::Fat32, "CAMERA".into(), false),
            (2, duff, Content::Empty, "".into(), false),
            (3, duff + 2048, Content::Empty, "".into(), true),
        ]);
    }

    #[test]
    fn a_disk_that_is_one_volume() {
        let mut disk = MemoryDisk::new(SECTORS);
        make_fat32(&mut disk, 0, SECTORS, "FLOPPY");
        assert_eq!(seen(&mut disk), [(0, 0, Content::Fat32, "FLOPPY".into(), false)]);
        let mut disk = MemoryDisk::new(SECTORS);
        make_duff(&mut disk, 0, SECTORS, "");
        assert_eq!(seen(&mut disk), [(0, 0, Content::Duff, "".into(), false)]);
        assert_eq!(seen(&mut MemoryDisk::new(SECTORS)), [(0, 0, Content::Empty, "".into(), false)]);
        let mut disk = MemoryDisk::new(SECTORS);
        disk.as_mut_slice()[70_000] = 1;
        assert_eq!(seen(&mut disk), [(0, 0, Content::Unknown, "".into(), false)]);
        // A disk without room for a table is none.
        assert_eq!(find(&mut MemoryDisk::new(1)), Err(FsError::Disk(BlockError::OutOfRange)));
    }

    /// All cards of a camera have the same name, and are not the same.
    #[test]
    fn a_volume_is_told_from_others_with_its_name() {
        let card = |serial| {
            let mut disk = MemoryDisk::new(SECTORS);
            let format =
                fat32::Format { label: "CARD", serial, hidden_sectors: 0, cluster_bytes: Some(512), made: Timestamp::EPOCH };
            fat32::format(&mut disk, &format, &mut |_, _| {}).unwrap();
            disk
        };
        let only = |disk: &mut MemoryDisk| find(disk).unwrap().remove(0);
        let first = only(&mut card(1));
        assert!(!first.is_same_volume(&only(&mut card(2))));
        // What was done with it meanwhile makes no other of it, whether it was closed or not.
        let mut volume = Fat32::mount(card(1), || Timestamp::EPOCH).unwrap();
        volume.create_dir("/New").unwrap();
        let mut disk = volume.into_device();
        assert_eq!(disk.as_slice()[0x41] & 1, 1);
        assert!(first.is_same_volume(&only(&mut disk)));
        // Some devices make volumes without a number, or with one for all. Then nobody can say.
        for serial in [0, 0x1234_5678] {
            assert!(!only(&mut card(serial)).is_same_volume(&only(&mut card(serial))));
        }

        let duff = |id| {
            let mut disk = MemoryDisk::new(SECTORS);
            let format = duff::Format { label: "Card", id: [id; 16], made: Timestamp::EPOCH, owner: 0 };
            duff::format(&mut disk, &format, &mut |_, _| {}).unwrap();
            only(&mut disk)
        };
        assert!(duff(7).is_same_volume(&duff(7)) && !duff(7).is_same_volume(&duff(8)));
        let empty = only(&mut MemoryDisk::new(SECTORS));
        assert!(!empty.is_same_volume(&empty));
    }

    /// Whoever gives a disk another table leaves most of what was there.
    #[test]
    fn what_was_there_before_the_table_does_not_count() {
        // One volume before, and an older table now: the copy of its boot sector is there.
        let mut disk = MemoryDisk::new(SECTORS);
        make_fat32(&mut disk, 0, SECTORS, "BEFORE");
        disk.as_mut_slice()[..512].fill(0);
        put_old_table(&mut disk, &[(0x0B, 2048, FAT32_SECTORS as u32)]);
        make_fat32(&mut disk, 2048, FAT32_SECTORS, "NOW");
        assert_eq!(seen(&mut disk), [(1, 2048, Content::Fat32, "NOW".into(), false)]);
        // The same with a volume that leaves the first sector alone.
        let mut disk = MemoryDisk::new(SECTORS);
        disk.as_mut_slice()[1080..1082].copy_from_slice(&[0x53, 0xEF]);
        assert_eq!(seen(&mut disk), [(0, 0, Content::Ext, "".into(), false)]);
        put_old_table(&mut disk, &[(0x0B, 2048, FAT32_SECTORS as u32)]);
        assert_eq!(seen(&mut disk), [(1, 2048, Content::Empty, "".into(), false)]);

        // A new table before, of which the copy at the end of the disk is left.
        let mut disk = MemoryDisk::new(SECTORS);
        put_table(&mut disk, &[(Guid::BASIC_DATA, 4096, 2048)]);
        put_old_table(&mut disk, &[(0x0B, 2048, FAT32_SECTORS as u32)]);
        disk.as_mut_slice()[512..1024].fill(0);
        make_fat32(&mut disk, 2048, FAT32_SECTORS, "NOW");
        assert_eq!(seen(&mut disk), [(1, 2048, Content::Fat32, "NOW".into(), false)]);
        let mut disk = MemoryDisk::new(SECTORS);
        put_table(&mut disk, &[(Guid::BASIC_DATA, 4096, 2048)]);
        make_fat32(&mut disk, 0, SECTORS - 64, "NOW");
        assert_eq!(seen(&mut disk), [(0, 0, Content::Fat32, "NOW".into(), false)]);

        // Both copies are left, and the first sector says something else: a table of the older
        // kind, or a volume that leaves the sector behind it alone.
        for sector in [&[(0x0B, 2048, FAT32_SECTORS as u32)][..], &[]] {
            let mut disk = MemoryDisk::new(SECTORS);
            put_table(&mut disk, &[(Guid::BASIC_DATA, 2048, FAT32_SECTORS)]);
            make_fat32(&mut disk, 2048, FAT32_SECTORS, "BEFORE");
            assert_eq!(seen(&mut disk), [(1, 2048, Content::Fat32, "BEFORE".into(), false)]);
            put_old_table(&mut disk, sector);
            assert_eq!(find(&mut disk), Err(FsError::Unsupported(words::TWO_TABLES)));
            // With its entry in the first sector the newer one counts, whatever is there besides.
            put_old_table(&mut disk, &[&[(0xEE, 1, 2047)][..], sector].concat());
            assert_eq!(seen(&mut disk), [(1, 2048, Content::Fat32, "BEFORE".into(), false)]);
            // Without anything there it counts as well.
            disk.as_mut_slice()[..512].fill(0);
            assert_eq!(seen(&mut disk).len(), 1);
        }

        // But a table that is only damaged is used by its copy.
        let mut disk = MemoryDisk::new(SECTORS);
        put_table(&mut disk, &[(Guid::BASIC_DATA, 4096, 2048)]);
        disk.as_mut_slice()[512..1024].fill(0);
        assert_eq!(seen(&mut disk), [(1, 4096, Content::Empty, "".into(), false)]);
        // Without either there is a partition that stands for the table, and for nothing.
        let last = (SECTORS as usize - 1) * 512;
        disk.as_mut_slice()[last..].fill(0);
        assert_eq!(seen(&mut disk).len(), 1);
        assert_eq!(seen(&mut disk)[0].0, 0);
    }

    #[test]
    fn a_table_with_thousands_of_partitions_has_an_end() {
        let mut disk = MemoryDisk::new(SECTORS);
        put_table(&mut disk, &[(Guid::BASIC_DATA, 4096, 1)]);
        // 8192 entries of 128 bytes, all of them the first one.
        let entry: Vec<u8> = disk.as_slice()[1024..1024 + 128].to_vec();
        let entries: Vec<u8> = (0..8192u32).flat_map(|_| entry.clone()).collect();
        let bytes = disk.as_mut_slice();
        bytes[1024..1024 + entries.len()].copy_from_slice(&entries);
        bytes[512 + 80..512 + 84].copy_from_slice(&8192u32.to_le_bytes());
        let sum = crate::crc::crc32(&entries).to_le_bytes();
        bytes[512 + 88..512 + 92].copy_from_slice(&sum);
        bytes[512 + 16..512 + 20].fill(0);
        let sum = crate::crc::crc32(&bytes[512..512 + 92]).to_le_bytes();
        bytes[512 + 16..512 + 20].copy_from_slice(&sum);
        assert_eq!(gpt::read(&mut disk).unwrap().partitions.len(), 8192);
        assert_eq!(find(&mut disk).unwrap().len(), MOST_PARTS);
    }

    /// Every sector that matters, with anything in it.
    #[test]
    fn no_table_does_any_harm() {
        let mut state = 0x1234_5678_9ABC_DEF1u64;
        let mut random = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        const ALL: u64 = 4096 + DUFF_SECTORS;
        let mut disk = MemoryDisk::new(ALL);
        put_table(&mut disk, &[(Guid::BASIC_DATA, 2048, DUFF_SECTORS)]);
        make_duff(&mut disk, 2048, DUFF_SECTORS, "x");
        let good = disk.as_slice().to_vec();
        for _ in 0..4000 {
            let mut bytes = good.clone();
            let places = [0, 440, 512, 1024, 2048 * 512, good.len() - 512];
            for _ in 0..1 + random() % 6 {
                let place = places[random() as usize % places.len()] + random() as usize % 128;
                bytes[place] = random() as u8;
            }
            if random().is_multiple_of(2) {
                // One that is right as far as its sums go.
                let mut entry = bytes[1024..1024 + 128 * 128].to_vec();
                entry[32 + random() as usize % 16] = random() as u8;
                bytes[1024..1024 + 128 * 128].copy_from_slice(&entry);
                bytes[600..604].copy_from_slice(&crate::crc::crc32(&entry).to_le_bytes());
                bytes[528..532].fill(0);
                let sum = crate::crc::crc32(&bytes[512..512 + 92]).to_le_bytes();
                bytes[528..532].copy_from_slice(&sum);
            }
            let mut disk = MemoryDisk::from_vec(bytes);
            match find(&mut disk) {
                Ok(parts) => assert!(parts.iter().all(|part| part.first + part.sectors <= ALL)),
                Err(error) => assert_eq!(error, FsError::Unsupported(words::TWO_TABLES)),
            }
        }
    }

    #[test]
    fn names_can_be_those_of_folders() {
        let free = |_: &str| false;
        assert_eq!(name_of("STICK", 1, 1, free), "STICK");
        assert_eq!(name_of("Work of Anna", 1, 1, free), "Work of Anna");
        assert_eq!(name_of("", 1, 2, free), "Disk 1 partition 2");
        assert_eq!(name_of("NO NAME", 3, 0, free), "Disk 3");
        assert_eq!(name_of("..", 1, 2, free), "Disk 1 partition 2");
        assert_eq!(name_of("../x", 1, 2, free), ".._x");
        assert_eq!(name_of(" a:b\u{1}. ", 1, 2, free), "a_b_");
        assert_eq!(name_of("\u{FFFD}\u{FFFD}", 1, 2, free), "__");
        assert!(validate(&name_of(&"x".repeat(300), 1, 2, free)).is_ok());
    }

    #[test]
    fn two_volumes_never_have_one_name() {
        let mut names: Vec<String> = Vec::new();
        for label in ["STICK", "stick", "STICK 2", "STICK", "", ""] {
            let name = name_of(label, 1, 1, |name| names.iter().any(|other| names_equal(other, name)));
            names.push(name);
        }
        assert_eq!(names, ["STICK", "stick 2", "STICK 2 2", "STICK 3", "Disk 1 partition 1", "Disk 1 partition 1 2"]);
    }

    #[test]
    fn a_volume_that_was_looked_at_is_as_it_was() {
        let mut disk = MemoryDisk::new(SECTORS);
        make_fat32(&mut disk, 0, SECTORS, "FLOPPY");
        // One that is in use, as a power cut leaves it.
        let mut volume = Fat32::mount(disk, || Timestamp::EPOCH).unwrap();
        volume.create_dir("/x").unwrap();
        let mut disk = volume.into_device();
        let before = disk.as_slice().to_vec();
        assert_eq!(seen(&mut disk)[0].3, "FLOPPY");
        assert!(disk.as_slice() == before);
    }
}
