//! Repairing a DuffOS from a newer medium: it is said which version is there, which one the
//! medium has and what becomes of it, and the newer one comes to the disk as an update does.

use std::collections::BTreeMap;

use duffos_boot::record::Choice;
use duffos_boot::volume;
use duffos_fs::{FsError, WriteMode};
use duffos_setup::{Done, Failed, Left, Obstacle, Plan, Way, Why, plan};

use super::disk::{Contents, Lost, Recorder, each_cut};
use super::repairs::{both, change, repair};
use super::systems::*;
use super::ways::others_are_untouched;

const NEWER: &str = "0.8.0";

/// The medium of a later version.
fn newer() -> Medium {
    let mut medium = Medium::new(NEWER);
    // One that the version before does not have.
    medium.files.insert("/System/Apps/recovery.app".into(), b"a program of 0.8.0".to_vec());
    medium
}

fn bringing(disk: &Contents, medium: &mut Medium) -> Result<Plan, Obstacle> {
    plan(&look_at(disk), &wish(Way::Bring(5)), Some(&medium.load(false)), &fat())
}

fn bring(disk: &mut Recorder, medium: &mut Medium, firmware: &mut Firmware) -> Result<Done, Failed> {
    let plan = bringing(&disk.contents, medium).unwrap_or_else(|why| panic!("{}", english(&why)));
    install_on(disk, &plan, medium, firmware)
}

/// What is on the volume without the versions that wait there.
fn in_use(files: &BTreeMap<String, Vec<u8>>) -> BTreeMap<&String, &Vec<u8>> {
    files.iter().filter(|(path, _)| !path.starts_with("/system/versions/0.8.0")).collect()
}

/// The newer version is on the volume with everything that belongs to it, or not at all.
fn is_whole(files: &BTreeMap<String, Vec<u8>>, medium: &Medium) -> bool {
    if !files.keys().any(|path| path.starts_with("/system/versions/0.8.0/")) {
        return false;
    }
    let place = |path: &str| {
        let own = ["Apps", "Languages", "Fonts"].iter().find_map(|folder| {
            path.strip_prefix(&format!("/System/{folder}/")).map(|rest| format!("{folder}/{rest}"))
        });
        own.or_else(|| path.strip_prefix(&format!("/System/Versions/{NEWER}/")).map(String::from))
    };
    let mut count = 0;
    for (path, contents) in &medium.files {
        let Some(place) = place(path).filter(|place| place != "Apps/version.txt") else {
            continue;
        };
        assert_eq!(files.get(&format!("/system/versions/0.8.0/{place}").to_lowercase()), Some(contents), "{path}");
        count += 1;
    }
    assert!(count >= 6, "{count}");
    for folder in ["apps", "languages", "fonts"] {
        assert_eq!(files[&format!("/system/versions/0.8.0/{folder}/version.txt")], b"0.8.0\n", "{folder}");
    }
    true
}

#[test]
fn both_versions_are_named_before_anything_happens() {
    let (disk, ..) = both();
    let mut medium = newer();
    let load = medium.load(false);
    let words = all_english(&repair(&disk, 5, Some(&load)).unwrap().in_words());
    assert!(
        words.starts_with(
            "DuffOS 0.7.0 gets the files again that start it.\n\
             It stays version 0.7.0. This medium has 0.8.0: to have that one, go back and choose the repair that brings it.\n"
        ),
        "{words}"
    );
    let plan = bringing(&disk, &mut medium).unwrap();
    assert_eq!((plan.version(), plan.brings()), (VERSION, Some(NEWER)));
    let words = all_english(&plan.in_words());
    assert!(
        words.starts_with(
            "DuffOS 0.7.0 gets the files again that start it.\n\
             After that DuffOS 0.8.0 comes to the disk as well, and the next start tries it. If it does not get to the desktop, the computer goes back by itself to the one that is there now.\n"
        ),
        "{words}"
    );

    // An older medium, and one of the same version, have nothing to bring.
    for (version, tells) in [("0.6.5", "It stays version 0.7.0. This medium has 0.6.5, which is older."), (VERSION, "are compared with those of this system")] {
        let mut medium = Medium::new(version);
        assert_eq!(bringing(&disk, &mut medium).unwrap_err(), Obstacle::NothingNewer, "{version}");
        let words = all_english(&repair(&disk, 5, Some(&medium.load(false))).unwrap().in_words());
        assert!(words.contains(tells), "{version}: {words}");
    }
}

#[test]
fn the_newer_version_waits_beside_the_one_that_is_used() {
    let (mut disk, _, mut firmware) = both();
    // What made somebody take the medium.
    change(&mut disk, 1, |efi| efi.remove(volume::BOOT_MANAGER).unwrap());
    let mut medium = newer();
    let mut recorder = Recorder::new(disk.clone());
    let done = bring(&mut recorder, &mut medium, &mut firmware).unwrap_or_else(|failed| panic!("{failed}"));
    assert_eq!(done.brought.as_deref(), Some(NEWER));
    let after = recorder.contents;

    // The one that is there is in order, and is the one to go back to.
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
    others_are_untouched_beside_the_system(&disk, &after);
    let (old, new) = (files_by_fatfs(&disk, 5), files_by_fatfs(&after, 5));
    assert_eq!(in_use(&old), in_use(&new));
    assert!(is_whole(&new, &medium));
    assert!(!new.keys().any(|path| path.contains(".new")));
    change(&mut after.clone(), 1, |efi| {
        let mut record = volume::read_record(efi).unwrap();
        assert_eq!((record.current(), record.trying()), (Some(VERSION), Some(NEWER)));
        assert!(!record.is_entry_wanted());
        assert_eq!(contents(efi, &volume::kernel_path(NEWER)), Ok(kernel(NEWER)));
        // The next start tries it, and goes back if it does not get to the desktop.
        let kernels = volume::kernels(efi).unwrap();
        let mut started = || record.choose(&Choice::Normal, &kernels).unwrap().version;
        assert_eq!([started(), started()], [NEWER, VERSION]);
    });

    // Somebody who does it once more gets the same.
    let mut recorder = Recorder::new(after);
    bring(&mut recorder, &mut medium, &mut firmware).unwrap_or_else(|failed| panic!("{failed}"));
    let again = files_by_fatfs(&recorder.contents, 5);
    assert!(is_whole(&again, &medium));
    assert_eq!(new.keys().collect::<Vec<_>>(), again.keys().collect::<Vec<_>>());
}

/// Every other partition has the bytes it had, and the EFI partition the files of the others.
fn others_are_untouched_beside_the_system(before: &Contents, after: &Contents) {
    let mut after = after.clone();
    let root = partition(&mut after, 5);
    // The volume of the system is the one that may be different: it is taken as it was.
    for lba in before.all_differences(&after, root.first_lba, root.sectors()) {
        after.put_sector(lba, &before.sector(lba));
    }
    others_are_untouched(before, &after, true);
}

#[test]
fn the_power_goes_while_the_newer_version_is_brought() {
    let (disk, _, firmware) = both();
    let mut medium = newer();
    // An update of the same version that was left again lies there already.
    let mut disk = disk;
    change(&mut disk, 5, |root| {
        root.create_dir("/System/Versions/0.8.0").unwrap();
        root.write("/System/Versions/0.8.0/kernel.efi", b"MZ of an earlier try", WriteMode::Replace).unwrap();
    });
    let mut recorder = Recorder::new(disk.clone());
    bring(&mut recorder, &mut medium, &mut firmware.clone()).unwrap();
    let old = files_by_fatfs(&disk, 5);
    let (mut cuts, mut tried) = (0, 0);
    let ways = [Lost::Nothing, Lost::Everything, Lost::One(0), Lost::Last, Lost::Some(1)];
    each_cut(&disk, &recorder.events, &ways, |event, lost, left| {
        cuts += 1;
        // What was there starts, whatever has become of the newer one.
        assert_eq!(start(&left, Some(&firmware)), Ok(VERSION.into()), "{event} {lost:?}");
        let mut left = left;
        let mut is_tried = false;
        change(&mut left, 1, |efi| is_tried = volume::read_record(efi).unwrap().trial(&volume::kernels(efi).unwrap()).is_some());
        if is_tried || cuts % 9 == 0 {
            // The driver puts in order what the cut has left, as every start does.
            change(&mut left, 5, |root| assert_eq!(root.list("/System/Apps").unwrap().len(), 3));
            let files = files_by_fatfs(&left, 5);
            let of_users = |files: &BTreeMap<String, Vec<u8>>| files.iter().filter(|(path, _)| path.starts_with("/home/") || path.starts_with("/system/registry/")).map(|(path, contents)| (path.clone(), contents.clone())).collect::<Vec<_>>();
            assert_eq!(of_users(&old), of_users(&files), "{event} {lost:?}");
            // It is only tried when it is whole.
            assert!(!is_tried || is_whole(&files, &medium), "{event} {lost:?}");
        }
        tried += usize::from(is_tried);
        if cuts % 41 == 0 {
            let mut recorder = Recorder::new(left);
            bring(&mut recorder, &mut medium, &mut firmware.clone()).unwrap_or_else(|failed| panic!("{event} {lost:?}: {failed}"));
            let files = files_by_fatfs(&recorder.contents, 5);
            assert!(is_whole(&files, &medium), "{event} {lost:?}");
            assert!(!files.keys().any(|path| path.contains(".new")), "{event} {lost:?}");
        }
    });
    assert!(cuts > 300 && tried > 0, "{tried} of {cuts}");
}

/// The one that is there is repaired in any case. That the newer one is not there is said.
#[test]
fn when_it_cannot_be_brought() {
    let (disk, _, firmware) = both();
    let whole = |recorder: Recorder, failed: Failed| {
        assert_eq!(failed.left, Left::NothingNewer);
        assert!(failed.to_string().ends_with("The DuffOS that was on the disk is repaired and starts again. The newer version is not used."), "{failed}");
        assert_eq!(start(&recorder.contents, Some(&firmware)), Ok(VERSION.into()));
        let files = files_by_fatfs(&recorder.contents, 5);
        assert!(!files.keys().any(|path| path.starts_with("/system/versions/0.8.0")), "{failed}");
        failed.why
    };

    // There is no room for it.
    let mut full = disk.clone();
    change(&mut full, 5, |root| {
        let mut piece = vec![0; 1 << 20];
        while !piece.is_empty() {
            match root.write("/Home/full.bin", &piece, WriteMode::Append) {
                Ok(()) => {}
                Err(FsError::NoSpace) => piece.truncate(piece.len() / 2),
                Err(error) => panic!("{error}"),
            }
        }
    });
    let mut recorder = Recorder::new(full);
    let failed = bring(&mut recorder, &mut newer(), &mut firmware.clone()).unwrap_err();
    assert!(matches!(whole(recorder, failed), Why::To(path, FsError::NoSpace) if path == "/"));

    // The medium cannot be read.
    let mut medium = newer();
    let load = bringing(&disk, &mut medium).unwrap();
    medium.broken = Some(("/System/Apps/files.app".into(), 5_000));
    let mut recorder = Recorder::new(disk.clone());
    let failed = install_on(&mut recorder, &load, &mut medium, &mut firmware.clone()).unwrap_err();
    assert!(matches!(whole(recorder, failed), Why::From(path, _) if path == "/System/Apps/files.app"));
}
