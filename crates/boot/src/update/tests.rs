use duffos_fs::block::MemoryDisk;
use duffos_fs::fat32::{Fat32, Format, format};
use duffos_fs::gpt::Guid;
use duffos_fs::{Timestamp, WriteMode};

use super::*;
use crate::signature::CERTIFICATE;
use crate::volume::{BOOT_MANAGER, WITHOUT_ENTRY, kernels, read_record, write_kernel, write_program, write_record};

fn clock() -> Timestamp {
    Timestamp::EPOCH
}

fn kernel(byte: u8) -> Vec<u8> {
    alloc::vec![byte; 1_000_000]
}

fn manager(version: &str) -> Vec<u8> {
    format!("MZ, and: DuffOS boot manager \nDuffOS boot manager {version}\nThe firmware").into_bytes()
}

/// An EFI partition of a system on which 0.7.0 runs and 0.6.0 is kept.
fn partition() -> Fat32<MemoryDisk> {
    let mut disk = MemoryDisk::new(34 * 2048);
    let wanted = Format { label: "EFI", serial: 1, hidden_sectors: 0, cluster_bytes: Some(512), made: clock() };
    format(&mut disk, &wanted, &mut |_, _| {}).unwrap();
    let mut volume = Fat32::mount(disk, clock).unwrap();
    let mut record = Record::new("0.6.0", Guid::DUFFOS_DATA).unwrap();
    write_kernel(&mut volume, "0.6.0", &kernel(6)).unwrap();
    write_kernel(&mut volume, "0.7.0", &kernel(7)).unwrap();
    assert!(record.try_version("0.7.0"));
    record.next(false, &["0.6.0".into(), "0.7.0".into()]);
    assert!(record.started_well("0.7.0", false, None));
    write_record(&mut volume, &record).unwrap();
    volume
}

/// Leaves only so many bytes free, by a file of somebody else.
fn fill(volume: &mut Fat32<MemoryDisk>, left: u64) {
    let free = volume.info().unwrap().free_bytes;
    volume.write("/filler", &alloc::vec![0; (free - left) as usize], WriteMode::Replace).unwrap();
}

fn sorted(volume: &mut Fat32<MemoryDisk>) -> Vec<String> {
    let mut versions = kernels(volume).unwrap();
    versions.sort();
    versions
}

#[test]
fn an_update_is_entered() {
    let mut volume = partition();
    assert_eq!(enter(&mut volume, "0.7.0", "0.8.0", &kernel(8)), Ok(Plan::default()));
    let record = read_record(&mut volume).unwrap();
    assert_eq!((record.current(), record.previous(), record.trying()), (Some("0.7.0"), Some("0.6.0"), Some("0.8.0")));
    assert_eq!(sorted(&mut volume), ["0.6.0", "0.7.0", "0.8.0"]);
    assert!(volume::is_same(&mut volume, &volume::kernel_path("0.8.0"), &kernel(8)).unwrap());

    // A later one that comes before that was tried takes its place, and one can take
    // the same once more.
    for (byte, version) in [(9, "0.9.0"), (10, "0.9.0")] {
        assert_eq!(enter(&mut volume, "0.7.0", version, &kernel(byte)), Ok(Plan::default()));
        assert_eq!(read_record(&mut volume).unwrap().trying(), Some("0.9.0"));
        assert_eq!(sorted(&mut volume), ["0.6.0", "0.7.0", "0.9.0"]);
    }
    // So does the one before: it comes back as an update.
    assert_eq!(enter(&mut volume, "0.7.0", "0.6.0", &kernel(6)), Ok(Plan::default()));
    assert_eq!(sorted(&mut volume), ["0.6.0", "0.7.0"]);
}

#[test]
fn what_cannot_be_entered_changes_nothing() {
    let mut volume = partition();
    let mut record = read_record(&mut volume).unwrap();
    record.root_needs("0.7.0");
    write_record(&mut volume, &record).unwrap();
    for (version, why) in [
        ("0.7.0", NoUpdate::Used),
        ("0.6.9", NoUpdate::CannotRead),
        ("0/8", NoUpdate::NoVersion),
        ("0.8.0.new", NoUpdate::NoVersion),
    ] {
        assert_eq!(enter(&mut volume, "0.7.0", version, &kernel(0)), Err(why), "{version}");
    }
    let too_large = alloc::vec![0; 40_000_000];
    let info = volume.info().unwrap();
    match enter(&mut volume, "0.7.0", "0.8.0", &too_large) {
        Err(NoUpdate::Room { needs, free }) => {
            assert!(needs > 40_000_000 && free < needs);
            // The version before would have gone, too.
            assert_eq!(free, info.free_bytes + 1_000_000u64.next_multiple_of(512));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(read_record(&mut volume), Ok(record));
    assert_eq!(sorted(&mut volume), ["0.6.0", "0.7.0"]);

    volume.remove(volume::RECORD).unwrap();
    assert_eq!(enter(&mut volume, "0.7.0", "0.8.0", &kernel(8)), Err(NoUpdate::Record(NoRecord::File(FsError::NotFound))));
    write_record(&mut volume, &Record::lost()).unwrap();
    assert_eq!(enter(&mut volume, "0.7.0", "0.8.0", &kernel(8)), Err(NoUpdate::Used));
    assert_eq!(sorted(&mut volume), ["0.6.0", "0.7.0"]);
}

#[test]
fn a_partition_with_little_room_gives_up_what_it_can() {
    // What nobody needs goes first: a kernel of nobody, one that was not finished, and
    // the update that waits.
    let mut volume = partition();
    enter(&mut volume, "0.7.0", "0.7.5", &kernel(75)).unwrap();
    write_kernel(&mut volume, "0.5.0", &kernel(5)).unwrap();
    volume.write("/EFI/DUFFOS/kernel.new", &kernel(1), WriteMode::Replace).unwrap();
    fill(&mut volume, 10_000);
    let large = alloc::vec![8; 2_900_000];
    assert_eq!(prepare(&mut volume, "0.7.0", "0.8.0", large.len() as u64), Ok(Plan::default()));
    assert_eq!(enter(&mut volume, "0.7.0", "0.8.0", &large), Ok(Plan::default()));
    assert_eq!(sorted(&mut volume), ["0.6.0", "0.7.0", "0.8.0"]);

    // Then the version before.
    let mut volume = partition();
    fill(&mut volume, 10_000);
    let plan = Plan { gives_up: Some("0.6.0".into()) };
    assert_eq!(prepare(&mut volume, "0.7.0", "0.8.0", 1_000_000), Ok(plan.clone()));
    assert_eq!(read_record(&mut volume).unwrap().previous(), Some("0.6.0"));
    assert_eq!(enter(&mut volume, "0.7.0", "0.8.0", &kernel(8)), Ok(plan));
    let record = read_record(&mut volume).unwrap();
    assert_eq!((record.current(), record.previous(), record.trying()), (Some("0.7.0"), None, Some("0.8.0")));
    assert_eq!(sorted(&mut volume), ["0.7.0", "0.8.0"]);

    // The one that runs stays, also if the record gives it up: it was started because
    // the one that is used cannot be.
    let mut volume = partition();
    fill(&mut volume, 10_000);
    assert!(matches!(enter(&mut volume, "0.6.0", "0.8.0", &kernel(8)), Err(NoUpdate::Room { .. })));
    assert_eq!(sorted(&mut volume), ["0.6.0", "0.7.0"]);
    assert_eq!(read_record(&mut volume).unwrap().previous(), Some("0.6.0"));
}

/// What [`look`] says: the next start, the one before, what waits, what is on trial.
fn seen(volume: &mut Fat32<MemoryDisk>) -> [String; 4] {
    let Versions { next, before, waiting, on_trial, .. } = look(volume).unwrap();
    [next, before, waiting, on_trial].map(Option::unwrap_or_default)
}

#[test]
fn going_back_is_for_good_and_leads_back_again() {
    let mut volume = partition();
    assert_eq!(seen(&mut volume), ["0.7.0", "0.6.0", "", ""]);
    // Not to one that was not shown, whatever the reason.
    for other in ["0.7.0", "0.5.0", ""] {
        assert_eq!(go_back(&mut volume, other), Err(NoUpdate::NoneBefore), "{other}");
    }
    assert_eq!(seen(&mut volume), ["0.7.0", "0.6.0", "", ""]);
    go_back(&mut volume, "0.6.0").unwrap();
    // The one that runs is the one to go back to now.
    assert_eq!(seen(&mut volume), ["0.6.0", "0.7.0", "", ""]);
    let kernels = sorted(&mut volume);
    match read_record(&mut volume).unwrap().next(false, &kernels) {
        crate::record::Next::Start(start) => assert_eq!((start.version.as_str(), start.options.trial), ("0.6.0", None)),
        other => panic!("{other:?}"),
    }
    go_back(&mut volume, "0.7.0").unwrap();
    assert_eq!(seen(&mut volume), ["0.7.0", "0.6.0", "", ""]);

    // An update that waits does not wait any more. That the next start would have been
    // the first one of it changes nothing for the version before.
    enter(&mut volume, "0.7.0", "0.8.0", &kernel(8)).unwrap();
    assert_eq!(seen(&mut volume), ["0.8.0", "0.6.0", "0.8.0", ""]);
    // Whichever runs, 0.6.0 for once as well: this is the one there will be if it fails.
    assert_eq!(look(&mut volume).unwrap().used.as_deref(), Some("0.7.0"));
    go_back(&mut volume, "0.6.0").unwrap();
    assert_eq!(seen(&mut volume), ["0.6.0", "0.7.0", "", ""]);
    assert_eq!(look(&mut volume).unwrap().used.as_deref(), Some("0.6.0"));
}

#[test]
fn a_version_on_trial_can_be_left() {
    let mut volume = partition();
    enter(&mut volume, "0.7.0", "0.8.0", &kernel(8)).unwrap();
    let mut record = read_record(&mut volume).unwrap();
    record.next(false, &sorted(&mut volume));
    write_record(&mut volume, &record).unwrap();
    // The kernel of 0.8.0 runs, and has not written down a good start yet.
    assert_eq!(seen(&mut volume), ["0.8.0", "0.7.0", "", "0.8.0"]);
    go_back(&mut volume, "0.7.0").unwrap();
    // It has taken nobody's place, so nothing leads back to it.
    assert_eq!(seen(&mut volume), ["0.7.0", "0.6.0", "", ""]);
    let mut record = read_record(&mut volume).unwrap();
    assert!(!record.started_well("0.8.0", false, Some("0.7.0")));
}

#[test]
fn a_version_without_its_kernel_is_none_to_go_back_to() {
    let mut volume = partition();
    volume.remove(&volume::kernel_path("0.6.0")).unwrap();
    assert_eq!(seen(&mut volume), ["0.7.0", "", "", ""]);
    let before = read_record(&mut volume);
    assert_eq!(go_back(&mut volume, "0.6.0"), Err(NoUpdate::NoneBefore));
    assert_eq!(read_record(&mut volume), before);

    // If it is the one that is used, the one before starts by itself. To use that one is
    // still something that can be asked for, and then there is none before it.
    let mut volume = partition();
    volume.remove(&volume::kernel_path("0.7.0")).unwrap();
    assert_eq!(seen(&mut volume), ["0.6.0", "0.6.0", "", ""]);
    go_back(&mut volume, "0.6.0").unwrap();
    assert_eq!(seen(&mut volume), ["0.6.0", "", "", ""]);

    // Nor is one that cannot read the volume of the system any more.
    let mut volume = partition();
    let mut record = read_record(&mut volume).unwrap();
    record.root_needs("0.7.0");
    write_record(&mut volume, &record).unwrap();
    assert_eq!(seen(&mut volume), ["0.7.0", "", "", ""]);

    volume.remove(volume::RECORD).unwrap();
    let none = NoUpdate::Record(NoRecord::File(FsError::NotFound));
    assert_eq!((look(&mut volume), go_back(&mut volume, "0.6.0")), (Err(none.clone()), Err(none)));
}

#[test]
fn an_update_that_failed_is_said_until_there_is_another_one() {
    let mut volume = partition();
    enter(&mut volume, "0.7.0", "0.8.0", &kernel(8)).unwrap();
    let mut record = read_record(&mut volume).unwrap();
    let kernels = sorted(&mut volume);
    record.next(false, &kernels);
    record.next(false, &kernels);
    write_record(&mut volume, &record).unwrap();
    let versions = look(&mut volume).unwrap();
    assert_eq!((versions.failed.as_deref(), versions.next.as_deref()), (Some("0.8.0"), Some("0.7.0")));
    enter(&mut volume, "0.7.0", "0.9.0", &kernel(9)).unwrap();
    assert_eq!(look(&mut volume).unwrap().failed, None);
}

#[test]
fn a_volume_that_an_older_version_cannot_read() {
    assert_eq!(oldest_reader(VolumeKind::Fat32, false, "0.8.0"), None);
    assert_eq!(oldest_reader(VolumeKind::Fat32, true, "0.8.0"), Some("0.7.0"));
    assert_eq!(oldest_reader(VolumeKind::Duff, false, "0.8.0"), Some("0.7.0"));
    assert_eq!(oldest_reader(VolumeKind::Duff, true, "0.7.0"), Some("0.7.0"));
    // Never one that comes after the one that runs: nothing could be started any more.
    assert_eq!(oldest_reader(VolumeKind::Duff, false, "0.6.0"), Some("0.6.0"));
    // And after an update there is a way back to the one that has read it until then.
    for (installed, next) in [("0.6.0", "0.6.0.1"), ("0.7.0", "0.7.0.1"), ("0.7.0", "0.8.0")] {
        for (kind, is_encrypted) in [(VolumeKind::Duff, false), (VolumeKind::Duff, true), (VolumeKind::Fat32, true)] {
            let mut record = Record::new(installed, Guid::DUFFOS_DATA).unwrap();
            record.root_needs(oldest_reader(kind, is_encrypted, installed).unwrap());
            assert!(record.try_version(next), "{next}");
            let kernels = [installed.into(), next.into()];
            record.next(false, &kernels);
            record.started_well(next, false, None);
            record.root_needs(oldest_reader(kind, is_encrypted, next).unwrap());
            assert_eq!((record.current(), record.version_before(&kernels)), (Some(next), Some(installed)));
        }
    }
}

#[test]
fn a_newer_boot_manager_takes_the_place_of_the_older_one() {
    let versions = |volume: &mut Fat32<MemoryDisk>| {
        [BOOT_MANAGER, WITHOUT_ENTRY].map(|path| manager_on(volume, path).unwrap().unwrap_or_default())
    };
    let mut volume = partition();
    for path in [BOOT_MANAGER, WITHOUT_ENTRY] {
        write_program(&mut volume, path, &manager("0.6.0")).unwrap();
    }
    let nobody_asks = || panic!("it is not wanted");
    let start = |running, by| Start { running, by, signed_only: false };
    // The first good start of the new version, which the old one has started.
    assert_eq!(renew_manager(&mut volume, &start("0.7.0", Some("0.6.0")), || Some(manager("0.7.0"))), Ok(Some(Replaced::Usual)));
    assert_eq!(versions(&mut volume), ["0.7.0", "0.6.0"]);
    // It is started by the old one once more, because the firmware could not start the
    // new one or has no entry for it: then that one stays.
    for by in [Some("0.6.0"), None] {
        assert_eq!(renew_manager(&mut volume, &start("0.7.0", by), nobody_asks), Ok(None));
    }
    assert_eq!(renew_manager(&mut volume, &start("0.7.0", Some("0.7.0")), || Some(manager("0.7.0"))), Ok(Some(Replaced::WithoutEntry)));
    assert_eq!(versions(&mut volume), ["0.7.0", "0.7.0"]);
    // From then on, and after going back, there is nothing to be done.
    for running in ["0.7.0", "0.6.0"] {
        assert_eq!(renew_manager(&mut volume, &start(running, Some("0.7.0")), nobody_asks), Ok(None));
    }

    // What is read is not there, is none, or is an old one.
    for wrong in [None, Some(b"MZ".to_vec()), Some(manager("0.7.0"))] {
        assert_eq!(renew_manager(&mut volume, &start("0.8.0", Some("0.7.0")), || wrong), Ok(None));
    }
    // The one of another system stays whoever has started this one, and where there is
    // none, none is made.
    volume.write(WITHOUT_ENTRY, b"MZ, of somebody else", WriteMode::Replace).unwrap();
    write_program(&mut volume, BOOT_MANAGER, &manager("0.8.0")).unwrap();
    assert_eq!(renew_manager(&mut volume, &start("0.8.0", Some("0.8.0")), nobody_asks), Ok(None));
    volume.remove(WITHOUT_ENTRY).unwrap();
    assert_eq!(renew_manager(&mut volume, &start("0.8.0", Some("0.8.0")), nobody_asks), Ok(None));
    // One that does not say its version is from before they did.
    write_program(&mut volume, BOOT_MANAGER, b"MZ, DuffOS").unwrap();
    assert_eq!(renew_manager(&mut volume, &start("0.8.0", None), || Some(manager("0.8.0"))), Ok(Some(Replaced::Usual)));

    // There is no room for it: the one that is there stays, whole.
    fill(&mut volume, 100);
    let mut large = manager("0.9.0");
    large.resize(200_000, 0);
    let full = Err(NoUpdate::Kernel(ProgramError::File(FsError::NoSpace)));
    assert_eq!(renew_manager(&mut volume, &start("0.9.0", None), || Some(large)), full);
    assert_eq!(manager_on(&mut volume, BOOT_MANAGER).unwrap().as_deref(), Some("0.8.0"));
}

/// A program signed by `sbsign`.
const SIGNED: &[u8] = include_bytes!("../../../../tests/secure-boot/small-signed.efi");

/// The same program with the certificate of somebody else: a letter of the name is another
/// one. It stands there twice, as whoever has made the certificate and as whose it is; the
/// signature refers to the first.
fn signed_by_another() -> Vec<u8> {
    let mut program = SIGNED.to_vec();
    let name = SIGNED.windows(8).enumerate().filter(|(_, word)| *word == b"TEST KEY").nth(1).unwrap().0;
    program[name] ^= 0x20;
    let [one, other] = [SIGNED, &program].map(|program| signature::signer_in(program).unwrap());
    assert!(one.certificate != other.certificate && other.name.as_deref() == Some("DuffOS tEST KEY, everybody has it"));
    program
}

/// With Secure Boot a boot manager that the firmware refuses is the end of every DuffOS on
/// the disk. So it has to be signed with the key that the kernel which runs is signed with.
#[test]
fn a_boot_manager_that_the_firmware_would_refuse_is_not_taken() {
    let text = b"DuffOS boot manager 0.7.0\n";
    let [by_the_same, by_another] = [SIGNED, &signed_by_another()].map(|program| [program, text].concat());
    let start = Start { running: "0.7.0", by: Some("0.6.0"), signed_only: true };

    let mut volume = partition();
    write_program(&mut volume, BOOT_MANAGER, &manager("0.6.0")).unwrap();
    // The kernel is signed by nobody: somebody has told the firmware to take this one file.
    for new in [manager("0.7.0"), by_the_same.clone()] {
        assert_eq!(renew_manager(&mut volume, &start, || Some(new)), Err(NoUpdate::Signature));
    }
    write_kernel(&mut volume, "0.7.0", SIGNED).unwrap();
    for new in [manager("0.7.0"), by_another] {
        assert_eq!(renew_manager(&mut volume, &start, || Some(new)), Err(NoUpdate::Signature));
    }
    assert_eq!(manager_on(&mut volume, BOOT_MANAGER).unwrap().as_deref(), Some("0.6.0"));
    assert!(volume.metadata(CERTIFICATE).is_err());
    assert_eq!(renew_manager(&mut volume, &start, || Some(by_the_same)), Ok(Some(Replaced::Usual)));
    assert_eq!(manager_on(&mut volume, BOOT_MANAGER).unwrap().as_deref(), Some("0.7.0"));
}

/// Whoever puts the certificate that lies beside the boot manager into the firmware has a
/// computer that starts this boot manager, also after updates that are signed with another
/// key, or with one for the first time.
#[test]
fn the_certificate_beside_the_boot_manager_is_the_one_it_is_signed_with() {
    let signed = |version: &str| [SIGNED, &manager(version)].concat();
    let certificate = signature::signer_in(SIGNED).unwrap().certificate;
    let mut volume = partition();
    write_program(&mut volume, BOOT_MANAGER, &manager("0.6.0")).unwrap();
    let mut renew = |running: &str, by: &str, new: Vec<u8>| {
        let start = Start { running, by: Some(by), signed_only: false };
        let done = renew_manager(&mut volume, &start, || Some(new));
        (done, volume::is_same(&mut volume, CERTIFICATE, &certificate).unwrap(), volume.metadata(CERTIFICATE).is_ok())
    };
    assert_eq!(renew("0.7.0", "0.6.0", signed("0.7.0")), (Ok(Some(Replaced::Usual)), true, true));

    let by_another = [signed_by_another(), manager("0.8.0")].concat();
    assert_eq!(renew("0.8.0", "0.7.0", by_another), (Ok(Some(Replaced::Usual)), false, true));
    assert_eq!(renew("0.9.0", "0.8.0", signed("0.9.0")), (Ok(Some(Replaced::Usual)), true, true));
    // One that nobody has signed starts with no certificate.
    assert_eq!(renew("0.9.5", "0.9.0", manager("0.9.5")), (Ok(Some(Replaced::Usual)), false, false));
    assert_eq!(renew("0.9.6", "0.9.5", manager("0.9.6")), (Ok(Some(Replaced::Usual)), false, false));
}

/// The first good start of an update on a partition that is full: the kernel that nobody
/// needs any more makes room for the boot manager.
#[test]
fn what_is_not_needed_goes_before_something_new_comes() {
    let mut volume = partition();
    write_program(&mut volume, BOOT_MANAGER, &manager("0.7.0")).unwrap();
    enter(&mut volume, "0.7.0", "0.8.0", &kernel(8)).unwrap();
    let mut record = read_record(&mut volume).unwrap();
    record.next(false, &sorted(&mut volume));
    assert!(record.started_well("0.8.0", false, Some("0.7.0")));
    write_record(&mut volume, &record).unwrap();
    fill(&mut volume, 1000);
    let mut large = manager("0.8.0");
    large.resize(200_000, 0);
    let start = Start { running: "0.8.0", by: Some("0.7.0"), signed_only: false };
    let done = put_in_order(&mut volume, &record, &start, || Some(large.clone())).unwrap();
    assert_eq!(done, InOrder { removed: 1, manager: Ok(Some(Replaced::Usual)) });
    assert_eq!(sorted(&mut volume), ["0.7.0", "0.8.0"]);
    assert!(volume::is_same(&mut volume, BOOT_MANAGER, &large).unwrap());
}

#[test]
fn why_in_words() {
    // Between the two sizes there is no room for a doubt, however near they are.
    for (needs, free, sizes) in [
        (1_000_001, 1023, "977 KB are needed, and 0 KB"),
        (9 * 1_048_576 + 1, 9 * 1_048_576, "9.1 MB are needed, and 9.0 MB"),
    ] {
        assert_eq!(
            NoUpdate::Room { needs, free }.to_string(),
            format!("the partition the computer starts from has not enough room: {sizes} can be made free")
        );
    }
    assert_eq!(NoUpdate::File(FsError::NoSpace).to_string(), "no space left");
    let error = NoUpdate::Record(NoRecord::File(FsError::NotFound));
    assert!(error.to_string().starts_with("the boot record cannot be used: "), "{error}");
}
