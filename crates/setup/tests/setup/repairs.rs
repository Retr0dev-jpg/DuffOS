//! Repairing a DuffOS that does not start any more, or that is an older one.

use duffos_boot::volume;
use duffos_fs::block::{BlockDevice, Partition};
use duffos_fs::fat32::Fat32;
use duffos_fs::gpt::{self, Guid};
use duffos_fs::{FileSystem, WriteMode};
use duffos_setup::{Kind, Load, MIB, Obstacle, Plan, Run, Way, Wish, plan};

use super::disk::{Contents, Recorder};
use super::looks::lose_a_file;
use super::systems::*;
use super::ways::others_are_untouched;

/// Changes something on a volume, with the driver of the system.
pub fn change(disk: &mut Contents, number: u32, change: impl FnOnce(&mut dyn FileSystem)) {
    let part = partition(disk, number);
    let device: &mut dyn BlockDevice = disk;
    let mut volume = Fat32::mount(Partition::new(device, part.first_lba, part.sectors()).unwrap(), clock).unwrap();
    change(&mut volume);
    volume.unmount().unwrap();
}

pub fn repair(disk: &Contents, number: u32, load: Option<&Load>) -> Result<Plan, Obstacle> {
    plan(&look_at(disk), &wish(Way::Repair(number)), load, &fat())
}

/// A computer with Windows and DuffOS.
pub fn both() -> (Contents, Medium, Firmware) {
    let before = windows(16, 14, 512);
    let mut medium = Medium::new(VERSION);
    let mut firmware = Firmware::with_windows();
    let plan = beside(&look_at(&before), &medium.load(true));
    (installed(&before, &plan, &mut medium, &mut firmware), medium, firmware)
}

/// A repair that needs nothing but the disk.
fn repaired_alone(disk: &Contents, firmware: &mut Firmware) -> Contents {
    let plan = repair(disk, 5, None).unwrap_or_else(|why| panic!("{}", english(&why)));
    let mut disk = Recorder::new(disk.clone());
    install_on(&mut disk, &plan, &mut duffos_setup::NoSource, firmware).unwrap_or_else(|failed| panic!("{failed}"));
    disk.contents
}

#[test]
fn boot_files_that_are_gone_come_back_from_the_volume() {
    let (disk, _, firmware) = both();
    let kernel = volume::kernel_path(VERSION);
    type Damage<'a> = Box<dyn FnOnce(&mut dyn FileSystem) + 'a>;
    let damages: [Damage<'_>; 6] = [
        Box::new(|efi| efi.remove(&kernel).unwrap()),
        Box::new(|efi| efi.remove(volume::BOOT_MANAGER).unwrap()),
        Box::new(|efi| efi.remove(volume::RECORD).unwrap()),
        Box::new(|efi| efi.write(volume::RECORD, &[b'?'; 512], WriteMode::Replace).unwrap()),
        Box::new(|efi| efi.write(&kernel, b"MZ something else", WriteMode::Replace).unwrap()),
        Box::new(|efi| {
            for file in [kernel.as_str(), volume::BOOT_MANAGER, volume::RECORD, "/EFI/DUFFOS"] {
                efi.remove(file).unwrap();
            }
        }),
    ];
    for (index, damage) in damages.into_iter().enumerate() {
        let mut damaged = disk.clone();
        change(&mut damaged, 1, damage);
        // A kernel that is another one is the only thing nobody sees who does
        // not compare it.
        assert_eq!(look_at(&damaged).can_start(5), index == 4, "{index}");
        // The firmware may have forgotten its entry as well.
        let mut firmware = if index % 2 == 0 { firmware.clone() } else { Firmware::with_windows() };
        let after = repaired_alone(&damaged, &mut firmware);
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()), "{index}");
        others_are_untouched(&damaged, &after, true);
        assert_eq!(firmware.entries().len(), 2);
        assert_eq!(look_at(&after).efi_record().wait(), 5);
    }

    // Where everything is in order nothing is written but the note that the
    // entry is there.
    let before = disk.clone();
    let after = repaired_alone(&before, &mut firmware.clone());
    assert_eq!(files_by_fatfs(&before, 1), files_by_fatfs(&after, 1));
}

/// What the tests want to know of the boot record.
trait EfiRecord {
    fn efi_record(&self) -> &duffos_boot::record::Record;
}

impl EfiRecord for duffos_setup::DiskView {
    fn efi_record(&self) -> &duffos_boot::record::Record {
        let own = self.parts.iter().find_map(|part| match &part.kind {
            Kind::Efi(efi) => efi.own.as_ref(),
            _ => None,
        });
        own.unwrap().record.as_ref().unwrap()
    }
}

#[test]
fn a_record_that_knows_more_is_kept() {
    let (mut disk, _, mut firmware) = both();
    change(&mut disk, 1, |efi| {
        // What an update leaves: the version before, and its kernel.
        let text = String::from_utf8(contents(efi, volume::RECORD).unwrap()).unwrap();
        let mut record = volume::read_record(efi).unwrap();
        assert!(text.contains("current = 0.7.0"));
        assert!(record.try_version("0.7.1"));
        record.set_wait(12);
        volume::write_kernel(efi, "0.7.1", &kernel("0.7.1")).unwrap();
        volume::write_record(efi, &record).unwrap();
        efi.remove(volume::BOOT_MANAGER).unwrap();
    });
    let words = all_english(&repair(&disk, 5, None).unwrap().in_words());
    assert!(words.contains("At every start you have 12 seconds to choose another system (Windows)."), "{words}");
    let after = repaired_alone(&disk, &mut firmware);
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
    let view = look_at(&after);
    assert_eq!((view.efi_record().trying(), view.efi_record().wait()), (Some("0.7.1"), 12));
    assert!(files_by_fatfs(&after, 1).contains_key("/efi/duffos/kernel-0.7.1.efi"));
}

#[test]
fn damaged_files_of_the_system_are_replaced_by_those_of_the_medium() {
    let (mut disk, mut medium, mut firmware) = both();
    change(&mut disk, 5, |root| {
        root.write("/System/Apps/files.app", b"rubbish", WriteMode::Replace).unwrap();
        root.remove("/System/Fonts/OFL.txt").unwrap();
        root.write("/System/Apps/stray.app", b"of nobody", WriteMode::Replace).unwrap();
        root.write("/Home/Documents/letter.txt", b"Dear Marta,", WriteMode::Replace).unwrap();
        root.write("/docs/shell.txt", b"my notes", WriteMode::Replace).unwrap();
        root.write("/System/Registry/system.txt", b"language = de\n# End of the branch.\n", WriteMode::Replace).unwrap();
    });
    let load = medium.load(false);
    let plan = repair(&disk, 5, Some(&load)).unwrap();
    assert_eq!(
        all_english(&plan.in_words()),
        "The files of DuffOS 0.7.0 are compared with those of this system, and the ones that are damaged are replaced.\n\
         Your files, your programs and your settings stay.\n\
         The files that start DuffOS go to the EFI partition that is there. Nothing else on it changes.\n\
         The computer starts DuffOS first from then on.\n\
         At every start you have 5 seconds to choose another system (Windows).\n\
         Windows must not be asleep now. If you have turned the computer off in Windows, start it once more and choose Restart there.\n"
    );
    let before = files_by_fatfs(&disk, 5);
    let mut recorder = Recorder::new(disk.clone());
    let done = install_on(&mut recorder, &plan, &mut medium, &mut firmware).unwrap();
    let after = recorder.contents;
    assert_eq!(done.files, 3);
    let files = files_by_fatfs(&after, 5);
    assert_eq!(files["/system/apps/files.app"], medium.files["/System/Apps/files.app"]);
    assert_eq!(files["/system/fonts/ofl.txt"], medium.files["/System/Fonts/OFL.txt"]);
    assert!(!files.contains_key("/system/apps/stray.app"));
    for (path, contents) in before.iter().filter(|(path, _)| !path.starts_with("/system/apps/")) {
        assert_eq!(files.get(path), Some(contents), "{path}");
    }
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
    others_are_untouched_but(&disk, &after, 5);
}

/// The same as [`others_are_untouched`] for a disk on which one more partition
/// may have changed.
fn others_are_untouched_but(before: &Contents, after: &Contents, number: u32) {
    let but = partition(&mut before.clone(), number);
    let mut without = after.clone();
    for lba in before.all_differences(after, but.first_lba, but.sectors()) {
        without.put_sector(lba, &before.sector(lba));
    }
    others_are_untouched(before, &without, true);
}

/// A volume of which one copy of the table is damaged is mended first, whether
/// or not it was closed. A write before that would spoil the other copy too.
#[test]
fn a_volume_with_half_of_its_table_loses_nothing() {
    let (disk, mut medium, firmware) = both();
    for number in [1, 5] {
        let mut disk = disk.clone();
        change(&mut disk, number, |volume| volume.write("/mine.txt", b"Dear Marta,", WriteMode::Replace).unwrap());
        change(&mut disk, 5, |root| root.remove("/System/Fonts/OFL.txt").unwrap());
        change(&mut disk, 1, |efi| efi.remove(volume::BOOT_MANAGER).unwrap());
        let before = files_by_fatfs(&disk, number);
        lose_a_file(&mut disk, number, 0);
        let plan = repair(&disk, 5, Some(&medium.load(false))).unwrap_or_else(|why| panic!("{number}: {}", english(&why)));
        let mut firmware = firmware.clone();
        let after = installed(&disk, &plan, &mut medium, &mut firmware);
        let files = files_by_fatfs(&after, number);
        for (path, contents) in &before {
            assert_eq!(files.get(path), Some(contents), "{number}: {path}");
        }
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()), "{number}");
    }
}

/// The files of another version are not begun with where they do not all fit: the
/// system would be half of one and half of the other for good.
#[test]
fn a_volume_that_is_too_full_for_another_version_stays_as_it_is() {
    let mut disk = older_duffos(8);
    let free = |disk: &mut Contents| {
        let mut free = 0;
        change(disk, 2, |root| free = root.info().unwrap().free_bytes);
        free
    };
    let all = free(&mut disk);
    let mut medium = Medium::new(VERSION);
    let plan_it = |disk: &Contents, medium: &mut Medium| repair(disk, 2, Some(&medium.load(false))).unwrap();
    // 20 KB are left, and the largest of the new programs alone has as much.
    change(&mut disk, 2, |root| root.write("/Home/film.mkv", &vec![7; all as usize - 20 * 1024], WriteMode::Replace).unwrap());
    let plan = plan_it(&disk, &mut medium);
    let mut recorder = Recorder::new(disk.clone());
    let failed = install_on(&mut recorder, &plan, &mut medium, &mut Firmware::default()).unwrap_err();
    assert!(failed.to_string().starts_with("The volume of DuffOS cannot be written: no space left."), "{failed}");
    assert_eq!(files_by_fatfs(&disk, 2), files_by_fatfs(&recorder.contents, 2));
    assert_eq!(files_by_fatfs(&disk, 1), files_by_fatfs(&recorder.contents, 1));
    // With a little more it goes, and a second time as well.
    change(&mut disk, 2, |root| root.write("/Home/film.mkv", &vec![7; all as usize - 80 * 1024], WriteMode::Replace).unwrap());
    let plan = plan_it(&disk, &mut medium);
    let after = installed(&disk, &plan, &mut medium, &mut Firmware::default());
    assert_eq!(start(&after, None), Ok(VERSION.into()));
}

/// The EFI partition the system starts from may have become full since. What is
/// put back there takes no more room than there is.
#[test]
fn an_efi_partition_that_has_become_full_is_still_the_one_it_starts_from() {
    let (mut disk, mut medium, mut firmware) = both();
    let rest = look_at(&disk).largest_free().unwrap();
    let mut table = gpt::Table::read(&mut disk).unwrap();
    let full = gpt::GptPartition {
        number: 0,
        type_guid: Guid::BASIC_DATA,
        unique_guid: guid(0x66),
        first_lba: rest.first,
        last_lba: rest.end() - 1,
        name: "Data".into(),
    };
    table.add(&full).unwrap();
    table.write(&mut disk).unwrap();
    change(&mut disk, 1, |efi| {
        efi.remove(volume::BOOT_MANAGER).unwrap();
        efi.write("/EFI/firmware.bin", &vec![1; 85 << 20], WriteMode::Replace).unwrap();
    });
    let load = medium.load(false);
    for load in [None, Some(&load)] {
        let plan = repair(&disk, 5, load).unwrap_or_else(|why| panic!("{}", english(&why)));
        assert!(!all_english(&plan.in_words()).contains("not marked as closed"));
        let after = installed(&disk, &plan, &mut medium, &mut firmware);
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
        others_are_untouched_but(&disk, &after, 5);
    }
}

#[test]
fn an_older_duffos_becomes_this_one_and_keeps_what_people_have_on_it() {
    let disk = older_duffos(8);
    let mut medium = Medium::new(VERSION);
    let view = look_at(&disk);
    assert!(view.can_start(2));
    assert_eq!(repair(&disk, 2, None), Err(Obstacle::NeedsMedium));
    let plan = repair(&disk, 2, Some(&medium.load(false))).unwrap();
    let words = all_english(&plan.in_words());
    assert!(words.starts_with("The files of the DuffOS that is there are replaced by those of version 0.7.0.\n"), "{words}");
    assert!(!words.contains("not on this computer any more"), "{words}");

    let before = files_by_fatfs(&disk, 2);
    let mut firmware = Firmware::default();
    let after = installed(&disk, &plan, &mut medium, &mut firmware);
    let files = files_by_fatfs(&after, 2);
    for path in ["/home/documents/letter.txt", "/apps/draughts/draughts.app", "/system/registry/system.txt", "/docs/shell.txt"] {
        assert_eq!(files[path], before[path], "{path}");
    }
    assert_eq!(files["/system/apps/notepad.app"], b"the Notepad of 0.7.0");
    assert!(!files.contains_key("/system/apps/gone.app"));
    // It starts with an entry and without one: the kernel of the older version
    // is not what the firmware finds any more.
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
    assert_eq!(start(&after, None), Ok(VERSION.into()));
    let mut table = after.clone();
    assert_eq!(gpt::read(&mut table).unwrap(), gpt::read(&mut disk.clone()).unwrap());
}

#[test]
fn a_volume_the_power_was_taken_from_is_put_in_order_first() {
    let (mut disk, mut medium, mut firmware) = both();
    let part = partition(&mut disk, 5);
    {
        // A file is written and the volume never closed.
        let device: &mut dyn BlockDevice = &mut disk;
        let mut root = Fat32::mount(Partition::new(device, part.first_lba, part.sectors()).unwrap(), clock).unwrap();
        root.write("/Home/new.txt", b"just written", WriteMode::Replace).unwrap();
        root.sync().unwrap();
    }
    change(&mut disk, 1, |efi| efi.remove(volume::BOOT_MANAGER).unwrap());
    let plan = repair(&disk, 5, Some(&medium.load(false))).unwrap();
    let after = installed(&disk, &plan, &mut medium, &mut firmware);
    let mut whole = after.clone();
    let mut root = Fat32::mount(Partition::new(&mut whole, part.first_lba, part.sectors()).unwrap(), clock).unwrap();
    assert!(!root.was_dirty());
    assert_eq!(contents(&mut root, "/Home/new.txt").unwrap(), b"just written");
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
}

#[test]
fn a_new_efi_partition_for_a_duffos_that_has_lost_its_own() {
    // The one that is there is damaged; there is room for another one.
    let before = windows(16, 14, 512);
    let mut medium = Medium::new(VERSION);
    let mut firmware = Firmware::with_windows();
    let free = look_at(&before).largest_free().unwrap();
    let load = medium.load(false);
    let run = Run { first: free.first, sectors: 700 * MIB };
    let plan = plan(&look_at(&before), &wish(Way::Beside(run)), Some(&load), &fat()).unwrap();
    let mut disk = installed(&before, &plan, &mut medium, &mut firmware);
    let efi = partition(&mut disk, 1).first_lba;
    for lba in 0..200 {
        disk.put_sector(efi + lba, &[0xEE; 512]);
    }
    assert!(!look_at(&disk).can_start(5));
    let after = repaired_alone(&disk, &mut firmware);
    let parts = gpt::read(&mut after.clone()).unwrap().partitions;
    assert_eq!((parts.len(), parts[5].type_guid, parts[5].sectors()), (6, Guid::EFI_SYSTEM, 200 * MIB));
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
    others_are_untouched(&disk, &after, false);

    // The first copy of the table is damaged as well: that is put in order from
    // the second one, but nothing is added to it.
    let (mut disk, _, mut firmware) = both();
    mark(&mut disk, 2, 40, b"!");
    let plan = repair(&disk, 5, None).unwrap();
    assert!(all_english(&plan.in_words()).contains("The partition table of the disk is damaged. It is put in order from its second copy."));
    let after = repaired_alone(&disk, &mut firmware);
    let gpt = gpt::read(&mut after.clone()).unwrap();
    assert!(!gpt.from_backup && gpt.partitions.len() == 5);
    let efi = partition(&mut disk.clone(), 1).first_lba;
    disk.put_sector(efi, &[0xEE; 512]);
    assert_eq!(repair(&disk, 5, None), Err(Obstacle::NoEfi));
}

#[test]
fn an_efi_partition_that_is_not_closed_is_used_where_there_is_no_other_way() {
    // DuffOS has all of the free room, its boot files are gone, and the EFI
    // partition is marked.
    let (mut disk, mut medium, mut firmware) = both();
    change(&mut disk, 1, |efi| {
        for file in [volume::kernel_path(VERSION).as_str(), volume::BOOT_MANAGER, volume::RECORD, "/EFI/DUFFOS"] {
            efi.remove(file).unwrap();
        }
    });
    let first = partition(&mut disk, 1).first_lba;
    mark(&mut disk, first, 65, &[1]);
    assert!(all_english(&repair(&disk, 5, None).unwrap().in_words()).contains("A new EFI partition"));
    let rest = look_at(&disk).largest_free().unwrap();
    let mut table = gpt::Table::read(&mut disk).unwrap();
    let full = gpt::GptPartition {
        number: 0,
        type_guid: Guid::BASIC_DATA,
        unique_guid: guid(0x66),
        first_lba: rest.first,
        last_lba: rest.end() - 1,
        name: "Data".into(),
    };
    table.add(&full).unwrap();
    table.write(&mut disk).unwrap();
    let plan = repair(&disk, 5, None).unwrap();
    let words = all_english(&plan.in_words());
    assert!(words.contains("That partition is not marked as closed. If another system on this disk is only asleep,"), "{words}");
    let after = repaired_alone(&disk, &mut firmware);
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
    others_are_untouched(&disk, &after, true);

    // A new installation makes one of its own rather than that.
    let mut before = windows(16, 14, 512);
    mark(&mut before, first, 65, &[1]);
    let words = all_english(&beside(&look_at(&before), &medium.load(false)).in_words());
    assert!(words.contains("The one that is there is left alone: another system has not closed it."), "{words}");
}

#[test]
fn why_something_cannot_be_repaired() {
    let (disk, mut medium, _) = both();
    let load = medium.load(false);
    // Another system, and a partition that is not there.
    for number in [1, 3, 9] {
        assert_eq!(repair(&disk, number, Some(&load)), Err(Obstacle::NoDuffOs), "{number}");
    }
    let used = [look_at(&disk).part(5).unwrap().run];
    let in_use = plan(&look_at(&disk), &Wish { in_use: &used, ..wish(Way::Repair(5)) }, Some(&load), &fat());
    assert_eq!(in_use, Err(Obstacle::InUse));

    // Without its own boot files it needs a medium, and not an older one.
    let mut bare = disk.clone();
    change(&mut bare, 5, |root| root.remove("/System/Versions/0.7.0/kernel.efi").unwrap());
    assert_eq!(repair(&bare, 5, None), Err(Obstacle::NeedsMedium));
    let older = repair(&bare, 5, Some(&Medium::new("0.6.9").load(false))).unwrap_err();
    assert_eq!(
        english(&older),
        "The DuffOS on this partition is version 0.7.0, and this one is only 0.6.9. Use a medium with version 0.7.0 or a later one."
    );
    assert!(repair(&bare, 5, Some(&Medium::new("0.7.1").load(false))).is_ok());
    assert!(repair(&bare, 5, Some(&load)).is_ok());

    // The volume is encrypted, and it is damaged.
    let first = partition(&mut disk.clone(), 5).first_lba;
    let mut encrypted = disk.clone();
    encrypted.put_sector(first, &[&b"DUFFLOCK"[..], &[7; 504]].concat());
    assert_eq!(repair(&encrypted, 5, Some(&load)), Err(Obstacle::Encrypted));
    let mut damaged = disk.clone();
    for lba in 0..64 {
        damaged.put_sector(first + lba, &[0xEE; 512]);
    }
    let why = repair(&damaged, 5, Some(&load)).unwrap_err();
    assert!(matches!(why, Obstacle::Damaged(_)));
    assert!(english(&why).starts_with("The volume of this DuffOS cannot be opened: "), "{}", english(&why));
}
