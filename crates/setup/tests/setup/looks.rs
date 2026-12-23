//! What is seen of a disk, and the words for it.

use duffos_fs::block::BlockDevice;
use duffos_fs::gpt::{Guid, Table};
use duffos_fs::probe::Content;
use duffos_setup::{Closed, Division, Kind, MIB, Run, System, Unusable, WithoutEntry};

use super::disk::Contents;
use super::systems::*;

#[test]
fn a_disk_with_windows_is_seen_as_one() {
    let disk = windows(64, 40, 512);
    let view = look_at(&disk);
    assert_eq!(view.division, Division::Gpt);
    assert_eq!(view.closed, None);
    assert_eq!(view.systems(), [System::Windows]);
    assert!(view.is_for_windows() && !view.has_bitlocker());
    assert_eq!(view.in_words().to_string(), "Windows, 3 more partitions");
    assert_eq!(
        view.losses().unwrap().to_string(),
        "volume of Windows (40.0 GB), volume of Windows (512 MB), EFI partition (100 MB), 1 more partition"
    );
    // One piece between the volume of Windows and its partition for repairs,
    // and what is behind that one.
    let (volume, recovery) = (view.part(3).unwrap().run, view.part(4).unwrap().run);
    assert_eq!(view.free, [Run::between(volume.end(), recovery.first), Run::between(recovery.end(), 64 * GIB - MIB)]);
    let Kind::Efi(efi) = &view.part(1).unwrap().kind else { panic!("{:?}", view.part(1)) };
    assert!(efi.windows && efi.own.is_none() && efi.unusable.is_none());
    assert_eq!(efi.without_entry, WithoutEntry::Another);
    // The same disk with sectors of 4096 bytes says the same.
    let large = look_at(&windows(64, 40, 4096));
    assert_eq!((large.closed, large.in_words()), (None, view.in_words()));
    assert_eq!(large.free.len(), 2);
}

#[test]
fn a_disk_with_linux_and_one_with_an_older_duffos() {
    let view = look_at(&linux(8));
    assert_eq!(view.systems(), [System::Linux]);
    assert!(!view.is_for_windows());
    assert_eq!(view.in_words().to_string(), "Linux, 2 more partitions");

    let view = look_at(&older_duffos(8));
    assert_eq!(view.systems(), [System::DuffOs(None)]);
    assert_eq!(view.in_words().to_string(), "DuffOS, 1 more partition");
    assert!(view.can_start(2));
    // Its table was made for this disk here. An image that was written to a
    // larger one is in another test.
    assert_eq!(view.closed, None);
}

#[test]
fn disks_that_are_not_divided() {
    let empty = look_at(&Contents::new(GIB, 512));
    assert_eq!((empty.division, empty.closed), (Division::Undivided(Content::Empty), Some(Closed::Undivided)));
    assert_eq!(empty.in_words().to_string(), "empty");
    assert_eq!(empty.losses(), None);

    let mut disk = Contents::new(GIB, 512);
    scatter(&mut disk, 0, GIB);
    let unknown = look_at(&disk);
    assert_eq!(unknown.in_words().to_string(), "nothing that DuffOS knows");
    assert_eq!(unknown.losses().unwrap().to_string(), "one volume (nothing that DuffOS knows)");

    // One volume from the first sector on, over a table whose second copy is
    // still there.
    let mut disk = windows(8, 4, 512);
    mark(&mut disk, 0, 0, b"\xEB\x52\x90NTFS    ");
    mark(&mut disk, 1, 0, b"gone    ");
    let view = look_at(&disk);
    assert_eq!(view.division, Division::Undivided(Content::Ntfs));
    assert_eq!(view.in_words().to_string(), "one volume (NTFS)");
}

#[test]
fn a_table_of_the_older_kind_can_only_be_erased() {
    let view = look_at(&old_table(true));
    assert_eq!((view.division, view.closed), (Division::Mbr, Some(Closed::OldTable)));
    assert_eq!(view.in_words().to_string(), "Windows, 1 more partition");
    assert!(view.free.is_empty() && view.is_for_windows());
    // Not marked: a disk for files.
    let view = look_at(&old_table(false));
    assert_eq!(view.in_words().to_string(), "2 partitions");
    assert!(!view.is_for_windows());
}

#[test]
fn a_table_with_something_odd_about_it_is_left_alone() {
    let whole = windows(16, 8, 512);

    // The first sector names a partition of its own beside the one that
    // protects the others.
    let mut hybrid = whole.clone();
    let mut sector = hybrid.sector(0);
    sector.copy_within(446..462, 462);
    sector[466] = 0x07;
    hybrid.put_sector(0, &sector);
    assert_eq!(look_at(&hybrid).closed, Some(Closed::TwoTables));
    // None that protects them.
    let mut bare = whole.clone();
    bare.put_sector(0, &[0; 512]);
    assert_eq!(look_at(&bare).closed, Some(Closed::TwoTables));

    // The first copy is damaged. What the second one says is still shown.
    let mut damaged = whole.clone();
    mark(&mut damaged, 2, 40, b"!");
    let view = look_at(&damaged);
    assert_eq!((view.division, view.closed), (Division::Damaged, Some(Closed::Damaged)));
    assert_eq!(view.parts.len(), 4);
    assert_eq!(view.in_words().to_string(), "a damaged partition table");
    assert!(view.losses().is_some() && view.free.is_empty());
    // Both are.
    mark(&mut damaged, 16 * GIB - 33, 40, b"!");
    assert!(look_at(&damaged).parts.is_empty());

    // A disk that was divided behind an adapter with sectors of 4096 bytes.
    let mut other = windows(16, 8, 4096);
    other.sector_bytes = 512;
    let view = look_at(&other);
    assert_eq!((view.closed, view.parts.len()), (Some(Closed::OtherSectors), 4));
}

#[test]
fn a_disk_that_has_grown_can_be_used_unless_something_is_at_its_end() {
    let mut disk = older_duffos(1);
    disk.sectors = 16 * GIB;
    let view = look_at(&disk);
    assert_eq!(view.closed, None);
    assert_eq!(view.largest_free().unwrap().end(), 16 * GIB - MIB);
    // What a RAID controller keeps there, for example.
    mark(&mut disk, 16 * GIB - 1, 100, b"mine");
    let view = look_at(&disk);
    assert_eq!((view.closed, view.free.len()), (Some(Closed::EndInUse), 0));

    // The same over the second copy of a disk that has not grown. One that is
    // simply not there is made again.
    let mut disk = windows(16, 8, 512);
    let last = disk.sectors - 1;
    disk.put_sector(last, &[0x55; 512]);
    assert_eq!(look_at(&disk).closed, Some(Closed::EndInUse));
    for lba in last - 32..=last {
        disk.put_sector(lba, &[0; 512]);
    }
    assert_eq!(look_at(&disk).closed, None);
}

#[test]
fn an_efi_partition_with_the_least_thing_wrong_is_not_used() {
    let whole = windows(16, 8, 512);
    let first = partition(&mut whole.clone(), 1).first_lba;
    let unusable = |disk: &Contents| {
        let view = look_at(disk);
        let Kind::Efi(efi) = &view.part(1).unwrap().kind else { panic!() };
        if efi.left_open { Some(Unusable::LeftOpen) } else { efi.unusable }
    };
    assert_eq!(unusable(&whole), None);

    // Not closed: the mark in the second entry of the FAT is taken away.
    let reserved = u16::from_le_bytes([whole.sector(first)[14], whole.sector(first)[15]]) as u64;
    let mut open = whole.clone();
    let mut fat = open.sector(first + reserved);
    fat[7] &= !0x08;
    open.put_sector(first + reserved, &fat);
    assert_eq!(unusable(&open), Some(Unusable::LeftOpen));

    // Two files with the same clusters, and a boot sector that is gone.
    let mut damaged = whole.clone();
    let mut fat = damaged.sector(first + reserved);
    fat[12..16].copy_from_slice(&3u32.to_le_bytes());
    damaged.put_sector(first + reserved, &fat);
    assert!(matches!(unusable(&damaged), Some(Unusable::Damaged(_))), "{:?}", unusable(&damaged));
    let mut headless = whole.clone();
    headless.put_sector(first, &[0; 512]);
    assert!(unusable(&headless).is_some());

    // Another file system, and one that is nearly full.
    let mut other = whole.clone();
    scatter(&mut other, first, 1000);
    assert_eq!(unusable(&other), Some(Unusable::FileSystem(Content::Unknown)));
    let mut small = Contents::new(GIB, 512);
    divide(&mut small, &[(Guid::EFI_SYSTEM, 40 * MIB, "EFI")]);
    let full = fat_volume(small, 1, b"EFI        ", &[("EFI/HP/firmware.bin", &vec![1; 25 << 20])]);
    let view = look_at(&full);
    let Kind::Efi(efi) = &view.part(1).unwrap().kind else { panic!() };
    assert!(matches!(efi.unusable, Some(Unusable::Full(free)) if free < 20 << 20 && free == efi.free));
}

#[test]
fn looking_writes_nothing_and_notices_every_change() {
    /// A disk that nobody may write to.
    struct Glass(Contents);
    impl BlockDevice for Glass {
        fn sector_count(&self) -> u64 {
            self.0.sectors
        }
        fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), duffos_fs::block::BlockError> {
            self.0.read(lba, buffer)
        }
        fn write(&mut self, lba: u64, _data: &[u8]) -> Result<(), duffos_fs::block::BlockError> {
            panic!("sector {lba} was written")
        }
        fn flush(&mut self) -> Result<(), duffos_fs::block::BlockError> {
            panic!("the disk was flushed")
        }
    }
    let disks = [windows(16, 8, 512), linux(8), older_duffos(4), old_table(true)];
    for disk in disks {
        let view = duffos_setup::look(&mut Glass(disk.clone()), &mut fat()).unwrap();
        assert_eq!(view, look_at(&disk));

        let mut table = disk.clone();
        mark(&mut table, 0, 440, b"another");
        assert_ne!(view, look_at(&table));
    }

    // A partition more, a file less, a system that is another one.
    let disk = windows(16, 8, 512);
    let view = look_at(&disk);
    let mut table = Table::read(&mut disk.clone()).unwrap();
    table.remove(4).unwrap();
    let mut changed = disk.clone();
    table.write(&mut changed).unwrap();
    assert_ne!(view, look_at(&changed));
    let formatted = fat_volume(disk, 1, b"SYSTEM     ", &WINDOWS_FILES[1..]);
    assert_ne!(view, look_at(&formatted));
}

#[test]
fn a_part_that_cannot_be_read_closes_the_disk() {
    struct Scratched(Contents, std::ops::Range<u64>);
    impl BlockDevice for Scratched {
        fn sector_count(&self) -> u64 {
            self.0.sectors
        }
        fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), duffos_fs::block::BlockError> {
            if lba < self.1.end && self.1.start < lba + buffer.len() as u64 / 512 {
                return Err(duffos_fs::block::BlockError::DeviceError);
            }
            self.0.read(lba, buffer)
        }
        fn write(&mut self, _lba: u64, _data: &[u8]) -> Result<(), duffos_fs::block::BlockError> {
            unreachable!()
        }
        fn flush(&mut self) -> Result<(), duffos_fs::block::BlockError> {
            unreachable!()
        }
    }
    let disk = windows(16, 8, 512);
    let volume = partition(&mut disk.clone(), 3).first_lba;
    let view = duffos_setup::look(&mut Scratched(disk.clone(), volume..volume + 1), &mut fat()).unwrap();
    assert_eq!(view.closed, Some(Closed::Unreadable(duffos_fs::block::BlockError::DeviceError)));
    // Without the table there is nothing to say.
    assert!(duffos_setup::look(&mut Scratched(disk, 1..2), &mut fat()).is_err());
}
