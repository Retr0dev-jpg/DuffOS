//! Repairing a DuffOS that does not start any more, or that is an older one.

use std::cell::RefCell;
use std::rc::Rc;

use duffos_boot::volume;
use duffos_fs::block::{Partition, SECTOR_SIZE};
use duffos_fs::duff::Duff;
use duffos_fs::fat32::Fat32;
use duffos_fs::gpt::{self, Guid};
use duffos_fs::{FileSystem, FsError, VolumeKind, WriteMode};
use duffos_setup::{Closed, Division, Kind, Left, Load, MIB, Obstacle, Plan, Run, Way, Wish, plan};

use super::disk::{Contents, Recorder, Slice};
use super::looks::{lose_a_file, lose_clusters, renew_sums_at};
use super::systems::*;
use super::ways::others_are_untouched;

/// Changes something on a volume, with the driver of the system.
pub fn change(disk: &mut Contents, number: u32, change: impl FnOnce(&mut dyn FileSystem)) {
    let part = partition(disk, number);
    let mut volume = mounted(disk, &part).unwrap();
    change(&mut *volume);
    volume.unmount().unwrap();
}

pub fn repair(disk: &Contents, number: u32, load: Option<&Load>) -> Result<Plan, Obstacle> {
    plan(&look_at(disk), &wish(Way::Repair(number)), load, &ours())
}

/// A computer with Windows and DuffOS.
pub fn both() -> (Contents, Medium, Firmware) {
    both_on(VolumeKind::Duff)
}

/// The same, with one of the two file systems for DuffOS.
pub fn both_on(kind: VolumeKind) -> (Contents, Medium, Firmware) {
    let before = windows(16, 14, 512);
    let mut medium = Medium::new(VERSION);
    let mut firmware = Firmware::with_windows();
    let plan = beside_on(&look_at(&before), &medium.load(true), kind);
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
    assert_eq!(files_on(&before, 1), files_on(&after, 1));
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
    assert!(files_on(&after, 1).contains_key("/efi/duffos/kernel-0.7.1.efi"));
}

#[test]
fn damaged_files_of_the_system_are_replaced_by_those_of_the_medium() {
    let (mut disk, mut medium, mut firmware) = both();
    change(&mut disk, 5, |root| {
        root.write("/System/Apps/files.app", b"rubbish", WriteMode::Replace).unwrap();
        root.remove("/System/Fonts/OFL.txt").unwrap();
        root.write("/System/Apps/stray.app", b"of nobody", WriteMode::Replace).unwrap();
        root.write("/Home/Documents/letter.txt", b"Dear Bruno,", WriteMode::Replace).unwrap();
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
    let before = files_on(&disk, 5);
    let mut recorder = Recorder::new(disk.clone());
    let done = install_on(&mut recorder, &plan, &mut medium, &mut firmware).unwrap();
    let after = recorder.contents;
    assert_eq!(done.files, 3);
    let files = files_on(&after, 5);
    assert_eq!(files["/system/apps/files.app"], medium.files["/System/Apps/files.app"]);
    assert_eq!(files["/system/fonts/ofl.txt"], medium.files["/System/Fonts/OFL.txt"]);
    assert!(!files.contains_key("/system/apps/stray.app"));
    for (path, contents) in before.iter().filter(|(path, _)| !path.starts_with("/system/apps/")) {
        assert_eq!(files.get(path), Some(contents), "{path}");
    }
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
    others_are_untouched_but(&disk, &after, 5);
}

/// Somebody repairs the system when the last start was one of another version than the one
/// that is used: an update that did not get to the desktop, or the version before, for once.
/// The programs in their place are those of that one then.
#[test]
fn it_is_the_version_that_is_used_that_is_repaired() {
    // The older one cannot read DuffFS.
    for (kind, other) in [(VolumeKind::Duff, "0.7.1"), (VolumeKind::Fat32, "0.7.1"), (VolumeKind::Fat32, "0.6.0")] {
        let (mut disk, mut medium, firmware) = both_on(kind);
        change(&mut disk, 5, |root| {
            for folder in ["Apps", "Libraries", "Languages", "Fonts"] {
                let (place, kept) = (format!("/System/{folder}"), format!("/System/Versions/{VERSION}/{folder}"));
                root.rename(&place, &kept).unwrap();
                root.create_dir(&place).unwrap();
                root.write(&format!("{place}/version.txt"), format!("{other}\n").as_bytes(), WriteMode::Replace).unwrap();
            }
            root.write("/System/Apps/files.app", other.as_bytes(), WriteMode::Replace).unwrap();
            root.create_dir(&format!("/System/Versions/{other}")).unwrap();
            for name in ["kernel.efi", "bootmgr.efi"] {
                root.write(&format!("/System/Versions/{other}/{name}"), b"MZ of another version", WriteMode::Replace).unwrap();
            }
        });
        change(&mut disk, 1, |efi| {
            volume::write_kernel(efi, other, &kernel(other)).unwrap();
            let mut record = volume::read_record(efi).unwrap();
            assert!(record.try_version(other));
            record.next(false, &volume::kernels(efi).unwrap());
            volume::write_record(efi, &record).unwrap();
            efi.remove(volume::BOOT_MANAGER).unwrap();
        });
        // Without a medium the files that start it come from its own volume.
        let after = repaired_alone(&disk, &mut firmware.clone());
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()), "{other}");
        assert_eq!(look_at(&after).efi_record().current(), Some(VERSION));
        let load = medium.load(false);
        let words = all_english(&repair(&disk, 5, Some(&load)).unwrap().in_words());
        assert!(words.starts_with("The files of DuffOS 0.7.0 are compared with those of this system"), "{words}");

        // What is damaged of it is replaced where it is, and the other one is left alone.
        change(&mut disk, 5, |root| {
            root.write("/System/Versions/0.7.0/Apps/files.app", b"rubbish", WriteMode::Replace).unwrap();
            root.remove("/System/Versions/0.7.0/Fonts/OFL.txt").unwrap();
        });
        let plan = repair(&disk, 5, Some(&load)).unwrap();
        let mut recorder = Recorder::new(disk.clone());
        let done = install_on(&mut recorder, &plan, &mut medium, &mut firmware.clone()).unwrap();
        assert_eq!(done.files, 2);
        let files = files_on(&recorder.contents, 5);
        assert_eq!(files["/system/versions/0.7.0/apps/files.app"], medium.files["/System/Apps/files.app"]);
        assert_eq!(files["/system/versions/0.7.0/fonts/ofl.txt"], medium.files["/System/Fonts/OFL.txt"]);
        assert_eq!(files["/system/versions/0.7.0/apps/version.txt"], b"0.7.0\n");
        assert_eq!(files["/system/apps/files.app"], other.as_bytes());
        assert_eq!(files["/system/apps/version.txt"], format!("{other}\n").as_bytes());
        assert_eq!(look_at(&recorder.contents).efi_record().current(), Some(VERSION));

        // The power went while the programs changed places: none are in theirs.
        change(&mut disk, 5, |root| {
            for file in ["files.app", "version.txt"] {
                root.remove(&format!("/System/Apps/{file}")).unwrap();
            }
            root.remove("/System/Apps").unwrap();
        });
        let after = repaired_alone(&disk, &mut firmware.clone());
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()), "{other}");
    }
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
    let (disk, mut medium, firmware) = both_on(VolumeKind::Fat32);
    for number in [1, 5] {
        let mut disk = disk.clone();
        change(&mut disk, number, |volume| volume.write("/mine.txt", b"Dear Bruno,", WriteMode::Replace).unwrap());
        change(&mut disk, 5, |root| root.remove("/System/Fonts/OFL.txt").unwrap());
        change(&mut disk, 1, |efi| efi.remove(volume::BOOT_MANAGER).unwrap());
        let before = files_on(&disk, number);
        lose_a_file(&mut disk, number, 0);
        let plan = repair(&disk, 5, Some(&medium.load(false))).unwrap_or_else(|why| panic!("{number}: {}", english(&why)));
        let mut firmware = firmware.clone();
        let after = installed(&disk, &plan, &mut medium, &mut firmware);
        let files = files_on(&after, number);
        for (path, contents) in &before {
            assert_eq!(files.get(path), Some(contents), "{number}: {path}");
        }
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()), "{number}");
    }
}

/// Takes the place on the volume away where DuffFS says what a file is.
fn lose_a_node(disk: &mut Contents, number: u32, path: &str) {
    let part = partition(disk, number);
    let slice = Slice::new(Rc::new(RefCell::new(disk.clone())), part.first_lba, part.sectors());
    let mut volume = duffos_duff_reader::Part::new(slice, 0, part.sectors() * SECTOR_SIZE as u64);
    let volume = duffos_duff_reader::read(&mut volume).unwrap();
    // A node is as large as a sector, and a block has eight of them.
    let table = u64::from(volume.superblock.node_table) * 8;
    let node = u64::from(volume.find(path).unwrap().number);
    disk.put_sector(part.first_lba + table + node, &[0xEE; 512]);
}

/// The system repairs its volume at a start. A repair from a medium does the same, for a
/// system that does not start any more.
#[test]
fn a_volume_that_is_damaged_is_put_in_order_as_far_as_that_goes() {
    for kind in [VolumeKind::Fat32, VolumeKind::Duff] {
        let (mut disk, mut medium, mut firmware) = both_on(kind);
        change(&mut disk, 1, |efi| efi.remove(volume::BOOT_MANAGER).unwrap());
        // Three clusters of FAT32, and all but the first of them are lost there.
        let mine = b"Dear Bruno,".repeat(1000);
        change(&mut disk, 5, |root| root.write("/mine.txt", &mine, WriteMode::Replace).unwrap());
        let before = files_on(&disk, 5);
        match kind {
            VolumeKind::Fat32 => (0..2).for_each(|copy| lose_clusters(&mut disk, 5, copy, 2)),
            VolumeKind::Duff => lose_a_node(&mut disk, 5, "/mine.txt"),
        }
        let plan = repair(&disk, 5, Some(&medium.load(false))).unwrap();
        let mut recorder = Recorder::new(disk.clone());
        let done = install_on(&mut recorder, &plan, &mut medium, &mut firmware).unwrap();
        let after = recorder.contents;
        // Whoever has lost something hears of it. DuffFS knows only where the file was.
        let heard = match kind {
            VolumeKind::Fat32 => {
                "Something is damaged or gone here: /mine.txt.\nWhat has lost its folder is in /Recovered now.\n"
            }
            VolumeKind::Duff => "Something is damaged or gone here: /.\n",
        };
        let heard = ["DuffOS is on this disk now.\nThe volume of this DuffOS was damaged, and it has been repaired.\n", heard].concat();
        assert_eq!(all_english(&done.in_words()), heard);
        let mut files = files_on(&after, 5);
        let left = files.remove("/mine.txt");
        assert_eq!(left.as_deref(), (kind == VolumeKind::Fat32).then_some(&mine[..4096]), "{kind:?}");
        for (path, contents) in before.iter().filter(|(path, _)| *path != "/mine.txt") {
            assert_eq!(files.get(path), Some(contents), "{kind:?}: {path}");
        }
        // On FAT32 it is written down what has lost something.
        let report = files.get("/recovered/report.txt").map(|text| String::from_utf8_lossy(text).contains("    /mine.txt\n"));
        assert_eq!(report, (kind == VolumeKind::Fat32).then_some(true));
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()), "{kind:?}");
    }
}

/// A volume without the folders of the system does not say which version it is of. No other
/// system can read DuffFS, so a DuffOS that did not repair such a volume would leave the
/// files on it to nobody.
#[test]
fn a_volume_that_has_lost_folders_of_the_system_is_repaired() {
    let damaged = "The volume of this DuffOS is damaged, and it is repaired first.";
    for (lost, is_known) in [
        ("/System/Apps", false),
        ("/System/Apps/version.txt", false),
        ("/System/Versions", true),
        ("/System", false),
        ("/System/Fonts", true),
        ("/System/Fonts/version.txt", true),
        ("/Home", true),
        ("/", false),
    ] {
        let (mut disk, mut medium, mut firmware) = both_on(VolumeKind::Duff);
        change(&mut disk, 5, |root| root.write("/mine.txt", b"Dear Bruno,", WriteMode::Replace).unwrap());
        change(&mut disk, 1, |efi| efi.remove(volume::BOOT_MANAGER).unwrap());
        let before = files_on(&disk, 5);
        lose_a_node(&mut disk, 5, lost);

        let load = medium.load(false);
        let plan = repair(&disk, 5, Some(&load)).unwrap_or_else(|why| panic!("{lost}: {why:?}"));
        let words = all_english(&plan.in_words());
        let compared = words.contains("The files of DuffOS 0.7.0 are compared with those of this system");
        assert_eq!(compared, is_known, "{lost}: {words}");
        // What is behind the folders of the system is found by the repair only.
        assert_eq!(words.contains(damaged), !is_known || lost == "/System/Versions", "{lost}: {words}");
        if !is_known {
            // The boot record still says it, and an older one is not put over it.
            let older = repair(&disk, 5, Some(&Medium::new("0.6.9").load(false)));
            assert_eq!(older, Err(Obstacle::Later { there: VERSION.into(), here: "0.6.9".into() }), "{lost}");
            assert_eq!(repair(&disk, 5, None), Err(Obstacle::NeedsMedium), "{lost}");
        }

        let mut recorder = Recorder::new(disk.clone());
        let done = install_on(&mut recorder, &plan, &mut medium, &mut firmware).unwrap_or_else(|failed| panic!("{lost}: {failed}"));
        let after = recorder.contents;
        assert!(done.repaired.is_some(), "{lost}");
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()), "{lost}");
        let files = files_on(&after, 5);
        // All of the system is there, with the word that every update asks for, and so is
        // everything else that was not in the folder.
        for (path, contents) in &before {
            let is_of_system = ["/system/apps/", "/system/fonts/", "/system/languages/", "/system/versions/"]
                .iter()
                .any(|folder| path.starts_with(folder));
            if is_of_system || !path.starts_with(&lost.to_ascii_lowercase()) {
                assert_eq!(files.get(path), Some(contents), "{lost}: {path}");
            }
        }
        assert!(files.values().any(|contents| contents == b"Dear Bruno,"), "{lost}");
        assert!(!repair(&after, 5, Some(&load)).map(|plan| all_english(&plan.in_words())).unwrap().contains(damaged), "{lost}");
    }
}

/// If the repair fails after the volume was put in order, the next one finds nothing wrong
/// with that. So this one says what is gone.
#[test]
fn what_a_repair_has_lost_is_said_also_if_it_fails_later() {
    let (mut disk, mut medium, mut firmware) = both_on(VolumeKind::Duff);
    change(&mut disk, 5, |root| {
        root.write("/Home/letter.txt", b"Dear Bruno,", WriteMode::Replace).unwrap();
        root.write("/System/Apps/files.app", b"rubbish", WriteMode::Replace).unwrap();
    });
    lose_a_node(&mut disk, 5, "/Home/letter.txt");
    let plan = repair(&disk, 5, Some(&medium.load(false))).unwrap();
    medium.broken = Some(("/System/Apps/files.app".into(), 0));
    let failed = install_on(&mut Recorder::new(disk.clone()), &plan, &mut medium, &mut firmware).unwrap_err();
    assert_eq!(failed.left, Left::HalfRepaired);
    assert_eq!(failed.repaired.map(|repaired| repaired.damaged.paths), Some(vec!["/Home".into()]));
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
    assert_eq!(files_on(&disk, 2), files_on(&recorder.contents, 2));
    assert_eq!(files_on(&disk, 1), files_on(&recorder.contents, 1));
    // With a little more it goes, and a second time as well.
    change(&mut disk, 2, |root| root.write("/Home/film.mkv", &vec![7; all as usize - 80 * 1024], WriteMode::Replace).unwrap());
    let plan = plan_it(&disk, &mut medium);
    let mut after = installed(&disk, &plan, &mut medium, &mut Firmware::default());
    assert_eq!(start(&after, None), Ok(VERSION.into()));

    // Files of the same version are looked at one by one. One that has no room
    // does not take away the last there is.
    let large = medium.files.iter().filter(|(path, _)| path.starts_with("/System/Apps/")).max_by_key(|(_, file)| file.len()).unwrap();
    let (large, bytes) = (large.0.clone(), large.1.len() as u64);
    let all = free(&mut after);
    change(&mut after, 2, |root| {
        root.write(&large, b"rubbish", WriteMode::Replace).unwrap();
        root.write("/Home/more.mkv", &vec![7; (all + bytes / 2) as usize], WriteMode::Replace).unwrap();
    });
    let left = free(&mut after);
    assert!(left < bytes, "{left} {bytes}");
    let plan = plan_it(&after, &mut medium);
    let mut recorder = Recorder::new(after.clone());
    let failed = install_on(&mut recorder, &plan, &mut medium, &mut Firmware::default()).unwrap_err();
    assert_eq!(failed.to_string(), format!("{large} cannot be written to the disk: no space left. The repair is not finished. Your files are still there. Start the repair again."));
    assert_eq!(free(&mut recorder.contents), left);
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
    for kind in [VolumeKind::Fat32, VolumeKind::Duff] {
        becomes_this_one(older_duffos_on(8, kind));
    }
}

fn becomes_this_one(disk: Contents) {
    let mut medium = Medium::new(VERSION);
    let view = look_at(&disk);
    assert!(view.can_start(2));
    assert_eq!(repair(&disk, 2, None), Err(Obstacle::NeedsMedium));
    let plan = repair(&disk, 2, Some(&medium.load(false))).unwrap();
    let words = all_english(&plan.in_words());
    assert!(words.starts_with("The files of the DuffOS that is there are replaced by those of version 0.7.0.\n"), "{words}");
    assert!(!words.contains("not on this computer any more"), "{words}");

    let before = files_on(&disk, 2);
    let mut firmware = Firmware::default();
    let after = installed(&disk, &plan, &mut medium, &mut firmware);
    let files = files_on(&after, 2);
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
    for kind in [VolumeKind::Fat32, VolumeKind::Duff] {
        let (mut disk, mut medium, mut firmware) = both_on(kind);
        let part = partition(&mut disk, 5);
        {
            // A file is written and the volume never closed.
            let mut root = mounted(&mut disk, &part).unwrap();
            root.write("/Home/new.txt", b"just written", WriteMode::Replace).unwrap();
            root.sync().unwrap();
        }
        change(&mut disk, 1, |efi| efi.remove(volume::BOOT_MANAGER).unwrap());
        let plan = repair(&disk, 5, Some(&medium.load(false))).unwrap();
        let after = installed(&disk, &plan, &mut medium, &mut firmware);
        assert_eq!(files_on(&after, 5)["/home/new.txt"], b"just written");
        assert!(is_closed(&after, 5), "{kind:?}");
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
    }
}

/// Whether nothing is left to be done on a volume at the next start.
fn is_closed(disk: &Contents, number: u32) -> bool {
    let mut disk = disk.clone();
    let part = partition(&mut disk, number);
    let run = Partition::new(&mut disk, part.first_lba, part.sectors()).unwrap();
    match kind_on(&part) {
        VolumeKind::Fat32 => !Fat32::mount(run, clock).unwrap().was_dirty(),
        VolumeKind::Duff => Duff::mount(run, clock).unwrap().replayed() == 0,
    }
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
    let plan = plan(&look_at(&before), &wish(Way::Beside(run)), Some(&load), &ours()).unwrap();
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
    // The first sector of the EFI partition has a copy of its own, and comes back from there.
    let mut cut = disk.clone();
    cut.put_sector(efi, &[0xEE; 512]);
    let after = repaired_alone(&cut, &mut firmware);
    assert_eq!((after.sector(efi), start(&after, Some(&firmware))), (disk.sector(efi), Ok(VERSION.into())));
    others_are_untouched(&disk, &after, true);
    // Without the copy nothing is left to go by.
    (0..200).for_each(|lba| disk.put_sector(efi + lba, &[0xEE; 512]));
    assert_eq!(repair(&disk, 5, None), Err(Obstacle::NoEfi));
}

/// A disk that DuffOS has for itself has no room for a second EFI partition.
/// Nothing on the first one belongs to anybody else, so it is made anew where
/// it is damaged.
#[test]
fn the_efi_partition_of_a_duffos_that_is_alone_is_made_anew() {
    let mut medium = Medium::new(VERSION);
    let mut firmware = Firmware::default();
    let load = medium.load(true);
    let memory = Wish { swap: Some(1 << 30), ..wish(Way::Erase) };
    let new = plan(&look_at(&Contents::new(16 * GIB, 512)), &memory, Some(&load), &ours()).unwrap();
    let whole = installed(&Contents::new(16 * GIB, 512), &new, &mut medium, &mut firmware);
    let efi = look_at(&whole).part(1).unwrap().run;
    let boot = whole.sector(efi.first);
    let reserved = u16::from_le_bytes([boot[14], boot[15]]) as u64;
    let sectors = u32::from_le_bytes(boot[36..40].try_into().unwrap()) as u64;
    type Damage = Box<dyn Fn(&mut Contents)>;
    let damages: [(Damage, &str); 3] = [
        (Box::new(move |disk| (0..200).for_each(|lba| disk.put_sector(efi.first + lba, &[0xEE; 512]))), "it has another file system (something that DuffOS does not know)"),
        (Box::new(move |disk| (0..200).for_each(|lba| disk.put_sector(efi.first + lba, &[0; 512]))), "it has another file system (empty)"),
        (
            // Both copies of the table say of every file that it goes on
            // somewhere else.
            Box::new(move |disk| (0..2 * sectors).for_each(|lba| disk.put_sector(efi.first + reserved + lba, &[0x05; 512]))),
            "it cannot be read (file system is damaged (",
        ),
    ];
    for (damage, why) in damages {
        let mut disk = whole.clone();
        damage(&mut disk);
        assert!(!look_at(&disk).can_start(2));
        for load in [None, Some(&load)] {
            let plan = repair(&disk, 2, load).unwrap_or_else(|error| panic!("{why}: {}", english(&error)));
            let words = all_english(&plan.in_words());
            assert!(words.contains(&format!("the files that start DuffOS. It cannot be used as it is: {why}")), "{words}");
            assert!(!words.contains("Nothing else on it changes"), "{words}");
            let after = installed(&disk, &plan, &mut medium, &mut firmware);
            assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
            assert_eq!(start(&after, None), Ok(VERSION.into()));
            assert_eq!(files_on(&disk, 2), files_on(&after, 2));
            let rest = Run::between(partition(&mut disk, 3).first_lba, disk.sectors);
            assert_eq!(disk.differences(&after, rest.first, rest.sectors), [0u64; 0]);
        }

        // Somebody else could have files there, or start from there.
        let mut linux = Contents::new(8 * GIB, 512);
        divide(&mut linux, &[(LINUX, 7 * GIB, "root")]);
        let others = [look_at(&linux)];
        let wish = Wish { others: &others, ..wish(Way::Repair(2)) };
        assert_eq!(plan(&look_at(&disk), &wish, None, &ours()), Err(Obstacle::NoEfi));
        let others = [look_at(&windows(16, 14, 512))];
        assert!(plan(&look_at(&disk), &Wish { others: &others, ..wish }, None, &ours()).is_ok());
        let in_use = [efi];
        assert_eq!(plan(&look_at(&disk), &Wish { others: &[], in_use: &in_use, ..wish }, None, &ours()), Err(Obstacle::NoEfi));
        let mut table = gpt::Table::read(&mut disk).unwrap();
        let mut swap = partition(&mut disk, 3);
        table.remove(3).unwrap();
        swap.type_guid = Guid::BASIC_DATA;
        table.add(&swap).unwrap();
        table.write(&mut disk).unwrap();
        assert_eq!(repair(&disk, 2, None), Err(Obstacle::NoEfi));
    }
}

/// A table can say of a partition that it is where the table itself is. Making
/// that one anew, or the first copy of the table, would take the other away.
#[test]
fn a_partition_over_the_partition_table_is_not_written_to() {
    let empty = Contents::new(8 * GIB, 512);
    let mut medium = Medium::new(VERSION);
    let erase = plan(&look_at(&empty), &wish(Way::Erase), Some(&medium.load(false)), &ours()).unwrap();
    let mut disk = installed(&empty, &erase, &mut medium, &mut Firmware::default());
    let last = disk.sectors - 1;
    for header in [last, 1] {
        let entries = u64::from_le_bytes(disk.sector(header)[72..80].try_into().unwrap());
        mark(&mut disk, entries, 32, &1u64.to_le_bytes());
        renew_sums_at(&mut disk, header);
    }
    let view = look_at(&disk);
    assert_eq!((view.division, view.closed, view.part(1).unwrap().run.first), (Division::Gpt, Some(Closed::Damaged), 1));
    assert_eq!(repair(&disk, 2, None), Err(Obstacle::NoEfi));

    // The same with the first copy damaged.
    mark(&mut disk, 1, 30, b"!");
    let view = look_at(&disk);
    assert_eq!((view.division, view.closed, view.parts.len()), (Division::Damaged, Some(Closed::Damaged), 2));
    assert_eq!(repair(&disk, 2, None), Err(Obstacle::NoEfi));

    // Where the EFI partition is another one, DuffOS gets its files there again
    // and the table stays as it is.
    let (mut disk, _, mut firmware) = both();
    let entries = disk.sectors - 33;
    mark(&mut disk, entries, 128 + 32, &5u64.to_le_bytes());
    mark(&mut disk, entries, 128 + 40, &6u64.to_le_bytes());
    let last = disk.sectors - 1;
    renew_sums_at(&mut disk, last);
    mark(&mut disk, 1, 30, b"!");
    change(&mut disk, 1, |efi| efi.remove(volume::BOOT_MANAGER).unwrap());
    let words = all_english(&repair(&disk, 5, None).unwrap().in_words());
    assert!(!words.contains("partition table"), "{words}");
    let after = repaired_alone(&disk, &mut firmware);
    assert_eq!(disk.differences(&after, 0, 34), [0u64; 0]);
    assert!(look_at(&after).can_start(5));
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
    let in_use = plan(&look_at(&disk), &Wish { in_use: &used, ..wish(Way::Repair(5)) }, Some(&load), &ours());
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

    // The volume is encrypted, or it has lost its beginning. One with DuffFS has a second one.
    let first = partition(&mut disk.clone(), 5).first_lba;
    let mut encrypted = disk.clone();
    encrypted.put_sector(first, &[&b"DUFFLOCK"[..], &[7; 504]].concat());
    assert_eq!(repair(&encrypted, 5, Some(&load)), Err(Obstacle::Encrypted));
    let without_beginning = |mut disk: Contents| {
        let first = partition(&mut disk, 5).first_lba;
        (0..64).for_each(|lba| disk.put_sector(first + lba, &[0xEE; 512]));
        disk
    };
    assert!(repair(&without_beginning(disk), 5, Some(&load)).is_ok());
    let damaged = without_beginning(both_on(VolumeKind::Fat32).0);
    let why = repair(&damaged, 5, Some(&load)).unwrap_err();
    assert!(matches!(why, Obstacle::Damaged(None, _)));
    assert!(english(&why).starts_with("The volume of this DuffOS cannot be opened: "), "{}", english(&why));
    // Nobody is sent to another system with a volume that no other system can read.
    let error = FsError::Corrupt("superblock");
    assert_eq!(
        english(&Obstacle::Damaged(Some(VolumeKind::Duff), error)),
        "The volume of this DuffOS cannot be opened: file system is damaged (superblock). No other system can read it, so try a \
         later version of DuffOS before you give up the files on it."
    );
    assert!(english(&Obstacle::Damaged(Some(VolumeKind::Fat32), error)).contains("Copy your files from it with another system"));
}
