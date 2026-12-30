//! Putting the start of a system in order from within: what is missing comes back from the
//! system's own volume, what is there stays, and no power cut on the way costs a start that
//! there was before.

use duffos_boot::volume;
use duffos_fs::block::{BlockDevice, Partition};
use duffos_fs::{FileSystem, FsError, VolumeKind, WriteMode};
use duffos_setup::{
    Entry, KERNEL_FILE, MANAGER_FILE, Mended, NoBootFiles, NotMended, Running, Way, is_only_for_this_duffos, mend_start, plan, version_file,
};

use super::disk::{Contents, Lost, Recorder, each_cut};
use super::looks::lose_a_file;
use super::repairs::{both, change, repair};
use super::signed::signed;
use super::systems::*;
use super::ways::others_are_untouched;

/// The version before the one that is used.
const BEFORE: &str = "0.6.0";
const WAYS: [Lost; 6] = [Lost::Nothing, Lost::Everything, Lost::One(0), Lost::Last, Lost::Some(1), Lost::Some(2)];

/// The volume of a system that keeps two versions.
fn kept() -> Medium {
    let mut medium = Medium::new(VERSION);
    let mut add = |name: &str, contents: Vec<u8>| medium.files.insert(format!("/System/Versions/{BEFORE}/{name}"), contents);
    add("kernel.efi", kernel(BEFORE));
    add("bootmgr.efi", manager(BEFORE));
    medium
}

/// Puts the start in order as Recovery does, on a disk that writes down what it is told.
/// `root` is the number of the partition with the system.
fn mend(disk: &mut Recorder, root: u32, medium: &mut Medium, firmware: &mut Firmware, signed_only: bool) -> Result<Mended, NotMended> {
    let is_alone = is_only_for_this_duffos(&look_at(&disk.contents), &[]);
    let (efi, root) = (partition(&mut disk.contents, 1), partition(&mut disk.contents, root));
    let running =
        Running { version: VERSION, root: root.unique_guid, kind: VolumeKind::Fat32, is_encrypted: false, signed_only, is_alone };
    let device = Partition::new(disk, efi.first_lba, efi.sectors()).unwrap();
    mend_start(device, &efi, 512, clock, medium, &running, Some(firmware))
}

fn mended(disk: &Contents, root: u32, firmware: &mut Firmware) -> (Contents, Mended) {
    let mut disk = Recorder::new(disk.clone());
    let done = mend(&mut disk, root, &mut kept(), firmware, false).unwrap_or_else(|why| panic!("{}", english(&why)));
    (disk.contents, done)
}

/// A disk with nothing else on it, on which an update was there once: two versions can be
/// started, and the boot manager lies in both of its places.
fn alone() -> (Contents, Firmware) {
    let empty = Contents::new(8 * GIB, 512);
    let mut medium = Medium::new(VERSION);
    let plan = plan(&look_at(&empty), &wish(Way::Erase), Some(&medium.load(false)), &ours()).unwrap();
    let mut firmware = Firmware::default();
    let mut disk = installed(&empty, &plan, &mut medium, &mut firmware);
    change(&mut disk, 1, |efi| {
        volume::write_kernel(efi, BEFORE, &kernel(BEFORE)).unwrap();
        // The record of an update from the one to the other.
        let mut record = duffos_boot::record::Record::new(BEFORE, volume::read_record(efi).unwrap().root().unwrap()).unwrap();
        assert!(record.try_version(VERSION));
        record.next(false, &volume::kernels(efi).unwrap());
        assert!(record.started_well(VERSION, false, Some(BEFORE)));
        assert_eq!((record.current(), record.previous()), (Some(VERSION), Some(BEFORE)));
        record.entry_made();
        volume::write_record(efi, &record).unwrap();
    });
    (disk, firmware)
}

fn overwrite(volume: &mut dyn FileSystem, path: &str, contents: &[u8]) {
    volume.write(path, contents, WriteMode::Replace).unwrap();
}

#[test]
fn whatever_is_missing_comes_back() {
    let (disk, _, firmware) = both();
    let own = volume::kernel_path(VERSION);
    type Damage<'a> = (&'a str, Box<dyn Fn(&mut dyn FileSystem) + 'a>);
    let damages: [Damage<'_>; 6] = [
        ("DuffOS 0.7.0 has its kernel again.", Box::new(|efi| efi.remove(&own).unwrap())),
        ("DuffOS 0.7.0 has its kernel again.", Box::new(|efi| overwrite(efi, &own, b"MZ something else"))),
        ("The program that starts DuffOS was written again.", Box::new(|efi| efi.remove(volume::BOOT_MANAGER).unwrap())),
        ("The program that starts DuffOS was written again.", Box::new(|efi| overwrite(efi, volume::BOOT_MANAGER, b"MZ?"))),
        ("The boot record was made anew. DuffOS 0.7.0 is the version that is used from now on.", Box::new(|efi| overwrite(efi, volume::RECORD, &[b'?'; 512]))),
        ("The boot record was made anew. DuffOS 0.7.0 is the version that is used from now on.", Box::new(|efi| {
            for file in [own.as_str(), volume::BOOT_MANAGER, volume::RECORD, "/EFI/DUFFOS"] {
                efi.remove(file).unwrap();
            }
        })),
    ];
    for (index, (words, damage)) in damages.iter().enumerate() {
        let mut damaged = disk.clone();
        change(&mut damaged, 1, damage);
        // The firmware may have forgotten its entry as well.
        let mut firmware = if index % 2 == 0 { firmware.clone() } else { Firmware::with_windows() };
        let (after, done) = mended(&damaged, 5, &mut firmware);
        assert!(!done.was_in_order() && all_english(&done.in_words()).contains(words), "{index}: {}", all_english(&done.in_words()));
        assert!(matches!(done.entry, Entry::Made(_)), "{index}");
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()), "{index}");
        others_are_untouched(&damaged, &after, true);
        // Windows still starts first if it is chosen, and there is one entry for each.
        assert_eq!(firmware.entries().len(), 2);
        // Nothing is left to do the next time.
        let (_, again) = mended(&after, 5, &mut firmware);
        assert!(again.was_in_order(), "{index}: {again:?}");
        assert!(all_english(&again.in_words()).starts_with("The files that start DuffOS were in order.\n"));
    }
}

#[test]
fn what_is_in_order_stays_as_it_is() {
    let (disk, mut firmware) = alone();
    let (after, done) = mended(&disk, 2, &mut firmware);
    assert!(done.was_in_order() && done.beyond.is_empty());
    assert_eq!(files_on(&disk, 1), files_on(&after, 1));

    // A boot manager that is that of the version before is as good as the newer one, and may
    // be the only one that has started this computer yet.
    let mut disk = disk;
    change(&mut disk, 1, |efi| overwrite(efi, volume::WITHOUT_ENTRY, &manager(BEFORE)));
    let (after, done) = mended(&disk, 2, &mut firmware);
    assert!(done.was_in_order());
    assert_eq!(files_on(&after, 1)["/efi/boot/bootx64.efi"], manager(BEFORE));
    // One that nobody knows is damaged.
    change(&mut disk, 1, |efi| overwrite(efi, volume::WITHOUT_ENTRY, &manager("0.0.9")));
    let (after, done) = mended(&disk, 2, &mut firmware);
    assert!(done.manager);
    assert_eq!(start(&after, None), Ok(VERSION.into()));
}

#[test]
fn the_version_before_can_be_started_again_as_well() {
    let (mut disk, mut firmware) = alone();
    change(&mut disk, 1, |efi| {
        efi.remove(&volume::kernel_path(BEFORE)).unwrap();
        let mut record = volume::read_record(efi).unwrap();
        record.set_wait(12);
        volume::write_record(efi, &record).unwrap();
    });
    let (after, done) = mended(&disk, 2, &mut firmware);
    assert_eq!((done.kernels.as_slice(), done.record, done.manager), ([BEFORE.to_string()].as_slice(), false, false));
    let files = files_on(&after, 1);
    assert_eq!(files["/efi/duffos/kernel-0.6.0.efi"], kernel(BEFORE));
    change(&mut after.clone(), 1, |efi| {
        let record = volume::read_record(efi).unwrap();
        // What the record knows besides is as it was.
        assert_eq!((record.current(), record.previous(), record.wait()), (Some(VERSION), Some(BEFORE), 12));
    });

    // Without its files it stays out of reach, and that is said. The one that is used does
    // not suffer for it.
    let mut medium = kept();
    medium.files.remove("/System/Versions/0.6.0/kernel.efi");
    let mut recorder = Recorder::new(disk);
    let done = mend(&mut recorder, 2, &mut medium, &mut firmware, false).unwrap();
    assert_eq!(done.beyond, [(BEFORE.into(), NoBootFiles::File("/System/Versions/0.6.0/kernel.efi".into(), FsError::NotFound))]);
    assert!(all_english(&done.in_words()).contains("DuffOS 0.6.0 stays as it is, because its files are not whole on this disk: "));
    assert_eq!(start(&recorder.contents, Some(&firmware)), Ok(VERSION.into()));
}

#[test]
fn a_record_that_is_lost_knows_both_versions_again() {
    let (mut disk, mut firmware) = alone();
    change(&mut disk, 1, |efi| efi.remove(volume::RECORD).unwrap());
    let (after, done) = mended(&disk, 2, &mut firmware);
    assert!(done.record);
    change(&mut after.clone(), 1, |efi| {
        let record = volume::read_record(efi).unwrap();
        assert_eq!((record.current(), record.previous()), (Some(VERSION), Some(BEFORE)));
        assert!(!record.is_entry_wanted());
    });
    assert_eq!(start(&after, None), Ok(VERSION.into()));
}

/// Where it cannot be done nothing is written, and somebody is told what to do.
#[test]
fn what_is_not_touched() {
    let (disk, firmware) = alone();
    let refused = |disk: &Contents, medium: &mut Medium, signed_only: bool| {
        let mut recorder = Recorder::new(disk.clone());
        let mut its_firmware = firmware.clone();
        let why = mend(&mut recorder, 2, medium, &mut its_firmware, signed_only).unwrap_err();
        assert_eq!(files_on(disk, 1), files_on(&recorder.contents, 1), "{why:?}");
        assert_eq!(its_firmware.variables, firmware.variables, "{why:?}");
        why
    };
    // A later version has made the record, and may have reasons this one knows nothing of.
    let mut later = disk.clone();
    change(&mut later, 1, |efi| {
        let text = String::from_utf8(contents(efi, volume::RECORD).unwrap()).unwrap();
        overwrite(efi, volume::RECORD, text.replacen("boot record 1", "boot record 2", 1).as_bytes());
    });
    assert_eq!(refused(&later, &mut kept(), false), NotMended::LaterRecord);

    // The files of the version that is used are not on the volume, or not whole.
    let mut damaged = disk.clone();
    change(&mut damaged, 1, |efi| efi.remove(volume::BOOT_MANAGER).unwrap());
    let mut medium = kept();
    let path = format!("/System/Versions/{VERSION}/kernel.efi");
    medium.files.insert(path.clone(), b"nothing that could start".to_vec());
    let why = refused(&damaged, &mut medium, false);
    assert_eq!(why, NotMended::NoFiles(NoBootFiles::NoProgram(path)));
    assert!(english(&why).ends_with("Start the computer from the medium DuffOS was installed from, and choose Repair in Install DuffOS."));

    // Nobody has signed them, and the firmware would refuse to start them.
    assert_eq!(refused(&damaged, &mut kept(), true), NotMended::Signature(VERSION.into()));

    // The partition itself cannot be read any more.
    let first = partition(&mut damaged, 1).first_lba;
    for lba in 0..64 {
        damaged.put_sector(first + lba, &[0xEE; 512]);
    }
    let mut recorder = Recorder::new(damaged);
    let why = mend(&mut recorder, 2, &mut kept(), &mut firmware.clone(), false).unwrap_err();
    assert!(matches!(why, NotMended::Partition(_)), "{why:?}");
    assert_eq!(recorder.writes(), 0);
}

/// The record is that of a system that was on this disk before, on a partition that is gone.
#[test]
fn a_record_for_another_volume_is_replaced() {
    let (mut disk, mut firmware) = alone();
    change(&mut disk, 1, |efi| {
        let record = duffos_boot::record::Record::new("0.5.0", guid(0x77)).unwrap();
        volume::write_record(efi, &record).unwrap();
    });
    let (after, done) = mended(&disk, 2, &mut firmware);
    assert!(done.record);
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
}

#[test]
fn the_power_goes_during_a_repair_of_the_start() {
    let (disk, firmware) = alone();
    let kernel_path = volume::kernel_path(VERSION);
    type Damage<'a> = (bool, Box<dyn Fn(&mut dyn FileSystem) + 'a>);
    let damages: [Damage<'_>; 3] = [
        // What starts every day is whole, so it has to be so after every cut as well.
        (true, Box::new(|efi| {
            efi.remove(&volume::kernel_path(BEFORE)).unwrap();
            // It still says whose it is. One that does not may be that of another system.
            overwrite(efi, volume::WITHOUT_ENTRY, &manager("0.0.9"));
        })),
        (false, Box::new(|efi| {
            overwrite(efi, volume::RECORD, &[b'?'; 512]);
            efi.remove(volume::BOOT_MANAGER).unwrap();
        })),
        (false, Box::new(|efi| {
            for file in [kernel_path.as_str(), &volume::kernel_path(BEFORE), volume::BOOT_MANAGER, volume::RECORD] {
                efi.remove(file).unwrap();
            }
        })),
    ];
    for (index, (starts, damage)) in damages.iter().enumerate() {
        let mut before = disk.clone();
        change(&mut before, 1, damage);
        let mut recorder = Recorder::new(before.clone());
        mend(&mut recorder, 2, &mut kept(), &mut firmware.clone(), false).unwrap();
        let (mut cuts, mut whole) = (0, 0);
        each_cut(&before, &recorder.events, &WAYS, |event, lost, medium| {
            let root = partition(&mut medium.clone(), 2);
            assert_eq!(before.differences(&medium, root.first_lba, root.sectors()), [0u64; 0], "{index} {event} {lost:?}");
            // The firmware still has its entry. What it leads to is whole or not there.
            let started = start(&medium, Some(&firmware));
            whole += usize::from(started.is_ok());
            assert!(started.is_ok() || !starts, "{index} {event} {lost:?}: {started:?}");
            // Whoever starts in some way does it once more, and then everything is there.
            let mut firmware = firmware.clone();
            let (after, _) = mended(&medium, 2, &mut firmware);
            assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()), "{index} {event} {lost:?}");
            assert_eq!(start(&after, None), Ok(VERSION.into()), "{index} {event} {lost:?}");
            // Without the record and without its kernel nobody knows of the version before.
            let kept = files_on(&after, 1).remove("/efi/duffos/kernel-0.6.0.efi");
            assert_eq!(kept, (index < 2).then(|| kernel(BEFORE)), "{index} {event} {lost:?}");
            cuts += 1;
        });
        assert!(cuts > 60 && whole > 0, "{index}: {whole} of {cuts}");
    }
}

/// Some computers have no variables to use while a system runs, and after a start that ended
/// while the firmware was at work nobody asks it for a while. The boot manager does it then.
#[test]
fn the_entry_is_left_to_the_boot_manager_where_it_cannot_be_made() {
    let (disk, _) = alone();
    let mut disk = Recorder::new(disk);
    let (efi, root) = (partition(&mut disk.contents, 1), partition(&mut disk.contents, 2));
    let running = Running { version: VERSION, root: root.unique_guid, kind: VolumeKind::Fat32, is_encrypted: false, signed_only: false, is_alone: true };
    let device = Partition::new(&mut disk, efi.first_lba, efi.sectors()).unwrap();
    let done = mend_start(device, &efi, 512, clock, &mut kept(), &running, None).unwrap();
    assert!(done.was_in_order() && done.entry == Entry::NotOffered);
    assert_eq!(
        all_english(&done.in_words()),
        "The files that start DuffOS were in order.\n\
         The next start sees to it that the firmware of the computer has its entry for DuffOS.\n"
    );
    change(&mut disk.contents, 1, |efi| assert!(volume::read_record(efi).unwrap().is_entry_wanted()));
    // Once it can be made there is nothing left for the boot manager.
    let (mut after, _) = mended(&disk.contents, 2, &mut Firmware::default());
    change(&mut after, 1, |efi| assert!(!volume::read_record(efi).unwrap().is_entry_wanted()));
}

/// The repair on the partition that Windows starts from as well.
#[test]
fn the_power_goes_during_a_repair_beside_windows() {
    let (mut disk, _, firmware) = both();
    change(&mut disk, 1, |efi| {
        efi.remove(volume::BOOT_MANAGER).unwrap();
        efi.remove(volume::RECORD).unwrap();
    });
    let mut recorder = Recorder::new(disk.clone());
    mend(&mut recorder, 5, &mut kept(), &mut firmware.clone(), false).unwrap();
    each_cut(&disk, &recorder.events, &WAYS, |_, _, medium| {
        others_are_untouched(&disk, &medium, true);
        let mut firmware = firmware.clone();
        let (after, _) = mended(&medium, 5, &mut firmware);
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
    });
}

#[test]
fn a_disk_that_does_not_do_what_it_is_told() {
    let (mut disk, mut firmware) = alone();
    change(&mut disk, 1, |efi| efi.remove(&volume::kernel_path(VERSION)).unwrap());
    let mut recorder = Recorder::new(disk.clone());
    mend(&mut recorder, 2, &mut kept(), &mut firmware.clone(), false).unwrap();
    for write in 0..recorder.writes() {
        let mut failing = Recorder::failing(disk.clone(), super::disk::Fails::FromThen(write));
        assert!(mend(&mut failing, 2, &mut kept(), &mut firmware.clone(), false).is_err(), "{write}");
        let (after, _) = mended(&failing.contents, 2, &mut firmware);
        assert_eq!(start(&after, None), Ok(VERSION.into()), "{write}");
    }
}

/// A repair from a medium finds nothing left to do after one from within.
#[test]
fn a_medium_finds_nothing_left_to_do() {
    let (mut disk, _, mut firmware) = both();
    change(&mut disk, 1, |efi| efi.remove(volume::BOOT_MANAGER).unwrap());
    let (after, _) = mended(&disk, 5, &mut firmware);
    let plan = repair(&after, 5, None).unwrap();
    let mut recorder = Recorder::new(after.clone());
    install_on(&mut recorder, &plan, &mut duffos_setup::NoSource, &mut firmware).unwrap();
    assert_eq!(files_on(&after, 1), files_on(&recorder.contents, 1));
}

/// The sector of the disk with byte `at` of a file on the EFI partition.
fn sector_of(disk: &Contents, path: &str, at: usize) -> u64 {
    let bytes = files_on(disk, 1)[&path.to_lowercase()].clone();
    let wanted: Vec<u8> = bytes[at..].iter().copied().chain([0; 512]).take(512).collect();
    let part = partition(&mut disk.clone(), 1);
    let mut found = (part.first_lba..=part.last_lba).filter(|lba| disk.sector(*lba)[..] == wanted[..]);
    // The same boot manager lies there twice, and the one of the folder was written first.
    found.nth(usize::from(path == volume::WITHOUT_ENTRY)).unwrap()
}

/// A disk wears out where it was written to, and the kernel is what lies there longest. A
/// file that cannot be read is as good as none.
#[test]
fn what_the_disk_does_not_give_out_any_more_is_written_again() {
    let (disk, firmware) = alone();
    for (path, at, words) in [
        (volume::kernel_path(VERSION).as_str(), 1024, "DuffOS 0.7.0 has its kernel again."),
        (volume::BOOT_MANAGER, 512, "The program that starts DuffOS was written again."),
        (volume::RECORD, 0, "The boot record was made anew. DuffOS 0.7.0 is the version that is used from now on."),
        // Nobody can say whose it is, so it stays. The firmware has its entry for the other one.
        (volume::WITHOUT_ENTRY, 512, "The files that start DuffOS were in order."),
    ] {
        let mut recorder = Recorder::new(disk.clone());
        recorder.worn = vec![sector_of(&disk, path, at)];
        let mut firmware = firmware.clone();
        let done = mend(&mut recorder, 2, &mut kept(), &mut firmware, false).unwrap_or_else(|why| panic!("{path}: {}", english(&why)));
        assert!(all_english(&done.in_words()).contains(words), "{path}: {}", all_english(&done.in_words()));
        assert_eq!(start(&recorder.contents, Some(&firmware)), Ok(VERSION.into()), "{path}");
    }
}

/// With Secure Boot on nothing is written that the firmware would refuse, and what it has
/// started before is.
#[test]
fn signed_files_are_written_where_only_those_are_started() {
    let empty = Contents::new(8 * GIB, 512);
    let mut medium = signed();
    let first = plan(&look_at(&empty), &wish(Way::Erase), Some(&medium.load(false)), &ours()).unwrap();
    let mut firmware = Firmware::default();
    let mut disk = installed(&empty, &first, &mut medium, &mut firmware);
    // Its own kernel is there and says whose key the computer takes.
    change(&mut disk, 1, |efi| efi.remove(volume::BOOT_MANAGER).unwrap());
    let mut recorder = Recorder::new(disk.clone());
    let done = mend(&mut recorder, 2, &mut medium, &mut firmware, true).unwrap_or_else(|why| panic!("{}", english(&why)));
    assert!(done.manager && done.kernels.is_empty());
    assert_eq!(files_on(&recorder.contents, 1), {
        let mut before = files_on(&disk, 1);
        before.insert("/efi/duffos/bootmgr.efi".into(), before["/efi/boot/bootx64.efi"].clone());
        before
    });
    // It is gone, or cannot be read: then they have to be signed at all.
    let own = volume::kernel_path(VERSION);
    let mut without = disk.clone();
    change(&mut without, 1, |efi| efi.remove(&own).unwrap());
    let mut worn = Recorder::new(disk.clone());
    worn.worn = vec![sector_of(&disk, &own, 0)];
    for mut recorder in [Recorder::new(without), worn] {
        let done = mend(&mut recorder, 2, &mut medium, &mut firmware, true).unwrap_or_else(|why| panic!("{}", english(&why)));
        assert_eq!(done.kernels, [VERSION]);
        assert_eq!(start(&recorder.contents, Some(&firmware)), Ok(VERSION.into()));
    }
    // What the system keeps is signed by somebody else than what the computer has started.
    let mut others = signed();
    let list = version_file(VERSION, duffos_pack::SUMS_FILE);
    others.files.remove(&list);
    for name in [KERNEL_FILE, MANAGER_FILE] {
        let program = others.files.get_mut(&version_file(VERSION, name)).unwrap();
        let name: Vec<usize> = program.windows(8).enumerate().filter(|(_, word)| *word == b"TEST KEY").map(|(at, _)| at).collect();
        program[name[1]] ^= 0x20;
    }
    let mut recorder = Recorder::new(disk.clone());
    let why = mend(&mut recorder, 2, &mut others, &mut firmware, true).unwrap_err();
    assert_eq!(why, NotMended::Signature(VERSION.into()));
    assert_eq!(files_on(&disk, 1), files_on(&recorder.contents, 1));
}

/// Has both copies of the table of the EFI partition say of a file that it goes on nowhere. There
/// is no second source for that, and the volume does not say that anything is wrong with it.
fn damage(disk: &mut Contents) {
    [0, 1].into_iter().for_each(|copy| lose_a_file(disk, 1, copy));
}

#[test]
fn a_damaged_partition_is_put_in_order_where_nobody_else_is() {
    let (whole, firmware) = alone();
    let mut disk = whole.clone();
    damage(&mut disk);
    assert!(!look_at(&disk).can_start(2));
    let mut its_firmware = firmware.clone();
    let (after, done) = mended(&disk, 2, &mut its_firmware);
    assert!(done.partition && !done.was_in_order());
    let words = all_english(&done.in_words());
    assert!(words.starts_with("The partition the computer starts from was damaged, and is in order again.\n"), "{words}");
    assert!(look_at(&after).can_start(2));
    assert_eq!(start(&after, Some(&its_firmware)), Ok(VERSION.into()));
    assert_eq!(start(&after, None), Ok(VERSION.into()));
    // Everything is there again, and nothing of what was saved from the damage is left.
    assert_eq!(files_on(&after, 1), files_on(&whole, 1));
    let root = partition(&mut disk, 2);
    assert_eq!(disk.differences(&after, root.first_lba, root.sectors()), [0u64; 0]);
    let (_, again) = mended(&after, 2, &mut its_firmware);
    assert!(again.was_in_order(), "{again:?}");

    // One copy of the table is enough for that, and then nothing at all is lost.
    let (mut disk, _, mut firmware) = both();
    let before = files_on(&disk, 1);
    lose_a_file(&mut disk, 1, 0);
    let (after, done) = mended(&disk, 5, &mut firmware);
    assert!(done.partition);
    assert_eq!(files_on(&after, 1), before);
    others_are_untouched(&disk, &after, true);
}

/// Whose a file of the partition is nobody can say any more once it is damaged, so it is left to
/// whoever else uses it.
#[test]
fn a_damaged_partition_that_others_may_use_is_left_alone() {
    let is_left_alone = |disk: &Contents, root: u32, firmware: &Firmware| {
        let mut recorder = Recorder::new(disk.clone());
        let why = mend(&mut recorder, root, &mut kept(), &mut firmware.clone(), false).unwrap_err();
        assert!(matches!(why, NotMended::Shared(_)), "{why:?}");
        assert!(english(&why).contains("another system may have files there, so DuffOS leaves it as it is"));
        let efi = partition(&mut recorder.contents, 1);
        assert_eq!(disk.differences(&recorder.contents, efi.first_lba, efi.sectors()), [0u64; 0]);
    };
    // Windows is on the same disk.
    let (mut disk, _, firmware) = both();
    damage(&mut disk);
    is_left_alone(&disk, 5, &firmware);

    // Nobody else is on the disk, but somebody has a file there.
    let others: [(&str, &[u8]); 3] = [("/backup.bin", b"Bruno's"), ("/EFI/OTHER", b"another"), (volume::WITHOUT_ENTRY, b"MZ another system")];
    for (path, contents) in others {
        let (mut disk, firmware) = alone();
        change(&mut disk, 1, |efi| overwrite(efi, path, contents));
        damage(&mut disk);
        is_left_alone(&disk, 2, &firmware);
    }

    // A system on another disk can start from it, unless that has a partition for that itself.
    let (disk, _) = alone();
    let mut windows = windows(16, 14, 512);
    assert!(is_only_for_this_duffos(&look_at(&disk), &[look_at(&windows)]));
    // As long as anybody knows what is on that disk: its table has a second copy.
    windows.put_sector(1, &[0; 512]);
    assert!(is_only_for_this_duffos(&look_at(&disk), &[look_at(&windows)]));
    let end = windows.sector_count();
    windows.put_sector(end - 1, &[0; 512]);
    assert!(!is_only_for_this_duffos(&look_at(&disk), &[look_at(&windows)]));
    // One on which nothing is yet is nobody's.
    assert!(is_only_for_this_duffos(&look_at(&disk), &[look_at(&Contents::new(8 * GIB, 512))]));
    let mut linux = Contents::new(8 * GIB, 512);
    divide(&mut linux, &[(LINUX, 7 * GIB, "root")]);
    assert!(!is_only_for_this_duffos(&look_at(&disk), &[look_at(&linux)]));
}

#[test]
fn the_power_goes_during_the_repair_of_the_partition() {
    let (mut disk, firmware) = alone();
    damage(&mut disk);
    let mut recorder = Recorder::new(disk.clone());
    mend(&mut recorder, 2, &mut kept(), &mut firmware.clone(), false).unwrap();
    let mut cuts = 0;
    each_cut(&disk, &recorder.events, &WAYS, |event, lost, medium| {
        let root = partition(&mut medium.clone(), 2);
        assert_eq!(disk.differences(&medium, root.first_lba, root.sectors()), [0u64; 0], "{event} {lost:?}");
        let mut firmware = firmware.clone();
        let (after, _) = mended(&medium, 2, &mut firmware);
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()), "{event} {lost:?}");
        assert_eq!(start(&after, None), Ok(VERSION.into()), "{event} {lost:?}");
        assert!(!files_on(&after, 1).keys().any(|path| path.starts_with("/recovered")), "{event} {lost:?}");
        cuts += 1;
    });
    assert!(cuts > 30, "{cuts}");
}
