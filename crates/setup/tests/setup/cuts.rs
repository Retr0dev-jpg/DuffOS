//! The power goes, or the disk fails, after every single write of an
//! installation.
//!
//! What has to hold on a disk with other systems: every partition that was
//! there is there and has the same bytes, the EFI partition has the same files,
//! and it can be read by whoever reads it. DuffOS itself starts, or it is not
//! there at all and can be installed once more.
//!
//! The sizes here are such that a run takes some seconds. The same with more
//! throws of the dice, and with an installation or repair after each cut, is
//! in the tests that are not run by themselves.

use duffos_fs::VolumeKind;
use duffos_fs::block::BlockDevice;
use duffos_fs::gpt::{self, Guid};
use duffos_fs::probe::Content;
use duffos_setup::{Closed, DiskView, Division, Failed, Kind, Left, Load, MIB, NoSource, Plan, Run, Way, Why, Wish, plan};

use super::disk::{Contents, Event, Fails, Lost, Recorder, each_cut};
use super::repairs::{both, change, repair};
use super::systems::*;
use super::ways::others_are_untouched;

const FEW: [Lost; 5] = [Lost::Nothing, Lost::Everything, Lost::One(0), Lost::Last, Lost::Some(1)];

/// What the volume of the system can have.
const KINDS: [VolumeKind; 2] = [VolumeKind::Fat32, VolumeKind::Duff];

/// How much a run looks at.
#[derive(Clone, Copy)]
struct Pace {
    /// Further throws of the dice.
    throws: u64,
    /// After every how many cuts the installation is tried again.
    again: usize,
}

const QUICK: Pace = Pace { throws: 0, again: 23 };
const SLOW: Pace = Pace { throws: 12, again: 1 };

impl Pace {
    fn ways(self) -> Vec<Lost> {
        FEW.into_iter().chain((0..self.throws).map(|throw| Lost::Some(100 + throw))).collect()
    }
}

/// An installation that went well, with everything the disk was told.
struct Session {
    before: Contents,
    after: Contents,
    events: Vec<Event>,
    medium: Medium,
    load: Load,
    firmware: Firmware,
}

fn session(before: Contents, firmware: Firmware, plan_it: impl Fn(&Contents, &Load) -> Plan) -> Session {
    let mut medium = Medium::new(VERSION);
    let load = medium.load(false);
    let plan = plan_it(&before, &load);
    let mut disk = Recorder::new(before.clone());
    let mut firmware = firmware;
    install_on(&mut disk, &plan, &mut medium, &mut firmware).unwrap_or_else(|failed| panic!("{failed}"));
    Session { before, after: disk.contents, events: disk.events, medium, load, firmware }
}

/// What a disk with other systems is like after a cut or a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Found {
    /// There is no DuffOS. It can be installed as if nothing had happened.
    Nothing,
    /// It is there and starts.
    Whole,
}

/// The room for memory has its header, or there is none.
fn swap_is_whole(view: &DiskView) {
    let mut swap = view.parts.iter().filter(|part| part.kind == Kind::DuffOsSwap);
    assert!(swap.all(|part| part.content == Content::Swap));
}

fn find(disk: &Contents, firmware: &Firmware) -> Found {
    let view = look_at(disk);
    swap_is_whole(&view);
    match view.parts.iter().find(|part| matches!(part.kind, Kind::DuffOs(_))) {
        None => Found::Nothing,
        Some(part) => {
            assert!(view.can_start(part.number), "half of it is there");
            assert_eq!(start(disk, Some(firmware)), Ok(VERSION.into()));
            Found::Whole
        }
    }
}

/// Does what a person would do next, and starts the result.
fn go_on(disk: &Contents, session: &Session, firmware: &Firmware) {
    let mut medium = session.medium.clone();
    let view = look_at(disk);
    let plan = match find(disk, &session.firmware) {
        Found::Nothing => {
            let closed = view.closed;
            assert_eq!(closed, None, "it can be installed again");
            beside(&view, &session.load)
        }
        Found::Whole => {
            let root = view.parts.iter().find(|part| matches!(part.kind, Kind::DuffOs(_))).unwrap().number;
            repair(disk, root, Some(&session.load)).unwrap_or_else(|why| panic!("{}", english(&why)))
        }
    };
    let mut firmware = firmware.clone();
    let after = installed(disk, &plan, &mut medium, &mut firmware);
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
    others_are_untouched(&session.before, &after, true);
}

/// Cuts an installation beside other systems short everywhere.
fn beside_others(session: &Session, pace: Pace) {
    let mut seen = Vec::new();
    let mut cuts = 0;
    let old_firmware = Firmware::with_windows();
    each_cut(&session.before, &session.events, &pace.ways(), |event, lost, medium| {
        others_are_untouched(&session.before, &medium, true);
        let found = find(&medium, &session.firmware);
        // What the disk has got further with does not go back.
        if lost == Lost::Everything {
            assert!(seen.last().is_none_or(|last| *last <= found), "{event}: {found:?} after {seen:?}");
            seen.push(found);
        }
        cuts += 1;
        if cuts % pace.again == 0 {
            go_on(&medium, session, &old_firmware);
        }
    });
    seen.dedup();
    assert_eq!(seen, [Found::Nothing, Found::Whole]);
    assert!(cuts > 400, "{cuts}");
}

fn windows_session() -> Session {
    windows_session_on(VolumeKind::Duff)
}

/// The same, with one of the two file systems for DuffOS.
fn windows_session_on(kind: VolumeKind) -> Session {
    session(windows(16, 14, 512), Firmware::with_windows(), |disk, load| beside_on(&look_at(disk), load, kind))
}

/// FAT32 has no journal. It comes through a power cut as well as it can only if
/// the disk has each write before the next one, so there is a flush in between.
#[test]
fn the_efi_partition_of_windows_is_written_to_one_thing_at_a_time() {
    let session = windows_session();
    let efi = look_at(&session.before).part(1).unwrap().run;
    let is_there = |event: &Event| matches!(event, Event::Write { lba, .. } if (efi.first..efi.end()).contains(lba));
    let writes = session.events.iter().filter(|event| is_there(event)).count();
    assert!(writes > 30, "{writes}");
    assert!(session.events.windows(2).all(|pair| !is_there(&pair[0]) || matches!(pair[1], Event::Flush)));
}

/// The same where the EFI partition of Windows cannot be used.
fn second_efi_session(mut before: Contents) -> Session {
    let efi = partition(&mut before, 1).first_lba;
    mark(&mut before, efi, 65, &[1]);
    session(before, Firmware::with_windows(), |disk, load| {
        let view = look_at(disk);
        let run = view.largest_free().unwrap();
        let wish = Wish { swap: Some(1 << 30), ..wish(Way::Beside(run)) };
        plan(&view, &wish, Some(load), &ours()).unwrap()
    })
}

#[test]
fn a_power_cut_beside_windows() {
    for kind in KINDS {
        beside_others(&windows_session_on(kind), QUICK);
    }
}

#[test]
#[ignore = "minutes; run it after a change to the order of the writes"]
fn many_power_cuts_beside_windows() {
    for kind in KINDS {
        beside_others(&windows_session_on(kind), SLOW);
    }
    let linux = session(linux(5), Firmware::default(), |disk, load| beside(&look_at(disk), load));
    beside_others(&linux, SLOW);
}

/// The same with a volume that is encrypted: there is one more file on the EFI partition.
#[test]
fn a_power_cut_beside_windows_with_a_volume_that_is_encrypted() {
    let encrypted = session(windows(16, 14, 512), Firmware::with_windows(), |disk, load| {
        let view = look_at(disk);
        let wish = Wish { is_encrypted: true, ..wish(Way::Beside(view.largest_free().unwrap())) };
        plan(&view, &wish, Some(load), &ours()).unwrap()
    });
    // Whoever finds it whole does not repair it, for it is encrypted.
    beside_others(&encrypted, Pace { again: usize::MAX, ..QUICK });
}

/// With an EFI partition of its own DuffOS is there all at once.
fn with_second_efi(session: &Session, pace: Pace) {
    let mut seen = Vec::new();
    let mut cuts = 0;
    each_cut(&session.before, &session.events, &pace.ways(), |_, lost, medium| {
        others_are_untouched(&session.before, &medium, false);
        let found = find(&medium, &session.firmware);
        if lost == Lost::Everything {
            seen.push(found);
        }
        cuts += 1;
        if cuts % pace.again == 0 && found == Found::Nothing && look_at(&medium).closed.is_none() {
            go_on(&medium, session, &Firmware::with_windows());
        }
    });
    seen.dedup();
    assert_eq!(seen, [Found::Nothing, Found::Whole]);
}

#[test]
fn a_power_cut_with_an_efi_partition_of_its_own() {
    with_second_efi(&second_efi_session(windows(16, 14, 512)), QUICK);
}

#[test]
#[ignore = "minutes; run it after a change to the order of the writes"]
fn many_power_cuts_with_an_efi_partition_of_its_own() {
    with_second_efi(&second_efi_session(windows(16, 14, 512)), SLOW);
}

/// A disk that is erased: what was there is there as long as nothing is
/// written, then nothing is, then DuffOS is there and starts.
fn erased(before: Contents, pace: Pace) {
    let session = session(before, Firmware::default(), |disk, load| {
        plan(&look_at(disk), &Wish { swap: Some(1 << 30), ..wish(Way::Erase) }, Some(load), &ours()).unwrap()
    });
    let was = look_at(&session.before).parts;
    let (mut whole, mut is_safe) = (0, false);
    let mut cuts = 0;
    each_cut(&session.before, &session.events, &pace.ways(), |event, lost, medium| {
        let view = look_at(&medium);
        let is_there = view.parts.iter().any(|part| part.name == "DuffOS" && !was.iter().any(|old| old.id == part.id));
        if is_there {
            swap_is_whole(&view);
            assert!(view.can_start(2), "{event} {lost:?}");
            if view.division == Division::Gpt {
                assert_eq!(start(&medium, Some(&session.firmware)), Ok(VERSION.into()), "{event} {lost:?}");
            }
            assert_eq!(start(&medium, None), Ok(VERSION.into()), "{event} {lost:?}");
            whole += 1;
        } else {
            // The old table with everything it speaks of, or none.
            assert!(view.parts.is_empty() || view.parts.len() == was.len(), "{event} {lost:?}: {:?}", view.parts);
            for part in &view.parts {
                let run = part.run;
                assert_eq!(session.before.differences(&medium, run.first, run.sectors), [0u64; 0], "{event} {lost:?}: {part:?}");
            }
            assert!(!is_safe, "{event} {lost:?}");
        }
        // What is there when everything since the last flush is lost stays.
        is_safe |= is_there && lost == Lost::Everything;
        cuts += 1;
        if cuts % pace.again == 0 {
            let wish = Wish { swap: Some(1 << 30), ..wish(Way::Erase) };
            let plan = plan(&view, &wish, Some(&session.load), &ours()).unwrap();
            let after = installed(&medium, &plan, &mut session.medium.clone(), &mut Firmware::default());
            assert_eq!(start(&after, None), Ok(VERSION.into()));
            assert!(after.all_differences(&session.after, 0, MIB).len() < 40);
        }
    });
    assert!(whole > 5 && cuts > 400, "{whole} of {cuts}");
}

#[test]
fn a_power_cut_while_a_disk_is_erased() {
    erased(windows(16, 14, 512), QUICK);
}

#[test]
#[ignore = "minutes; run it after a change to the order of the writes"]
fn many_power_cuts_while_disks_are_erased() {
    for before in [windows(16, 14, 512), linux(8), older_duffos(8), old_table(true), Contents::new(8 * GIB, 512)] {
        // Every sixth or so is installed again: a whole disk takes its time.
        erased(before, Pace { again: 7, ..SLOW });
    }
}

/// Whichever of the last writes is missing although the later ones are there:
/// what the partition table speaks of is whole.
#[test]
fn a_single_write_that_is_missing_at_the_end() {
    let erase = session(Contents::new(16 * GIB, 512), Firmware::default(), |disk, load| {
        plan(&look_at(disk), &Wish { swap: Some(1 << 30), ..wish(Way::Erase) }, Some(load), &ours()).unwrap()
    });
    for session in [erase, second_efi_session(windows(64, 40, 512))] {
        // From some flush on, all before it is on the medium.
        let late = session.events.len() - 60;
        let is_flush = |event: &Event| matches!(event, Event::Flush);
        let from = late - session.events[..late].iter().rev().position(is_flush).unwrap();
        let mut disk = session.before.clone();
        for event in &session.events[..from] {
            if let Event::Write { lba, data } = event {
                disk.write(*lba, data).unwrap();
            }
        }
        let ways: Vec<Lost> = (0..60).map(Lost::One).collect();
        let (mut cuts, mut whole) = (0, 0);
        each_cut(&disk, &session.events[from..], &ways, |_, _, medium| {
            let view = look_at(&medium);
            cuts += 1;
            if let Some(root) = view.parts.iter().find(|part| matches!(part.kind, Kind::DuffOs(_))) {
                assert!(view.can_start(root.number));
                assert!(view.parts.iter().any(|part| part.kind == Kind::DuffOsSwap));
                swap_is_whole(&view);
                whole += 1;
            }
        });
        assert!(whole > 0 && cuts > 100, "{whole} of {cuts}");
    }
}

/// Every write and every flush of an installation fails: once, for good, or
/// because the disk is taken out. Returns what a person can be left with.
fn every_failure(
    before: &Contents,
    firmware: &Firmware,
    plan_it: impl Fn(&Contents, &Load) -> Plan,
    step: usize,
    see: impl Fn(&Contents, &Failed),
) -> Vec<Left> {
    let mut medium = Medium::new(VERSION);
    let load = medium.load(false);
    let plan = plan_it(before, &load);
    let mut disk = Recorder::new(before.clone());
    install_on(&mut disk, &plan, &mut medium, &mut firmware.clone()).unwrap();
    let (writes, flushes) = (disk.writes(), disk.flushes());
    let mut fails = Vec::new();
    for write in (0..writes).step_by(step) {
        fails.extend([Fails::Once(write), Fails::FromThen(write), Fails::Removed(write)]);
    }
    fails.extend((0..flushes).map(Fails::Flush));
    let mut kinds = Vec::new();
    for fail in fails {
        let mut disk = Recorder::failing(before.clone(), fail);
        let mut firmware = firmware.clone();
        match install_on(&mut disk, &plan, &mut medium, &mut firmware) {
            // Only what is written after the entry was made may fail without a
            // word: that there is an entry is asked for once more.
            Ok(_) => assert_eq!(start(&disk.contents, Some(&firmware)), Ok(VERSION.into())),
            Err(failed) => {
                assert_ne!(failed.left, Left::Untouched);
                see(&disk.contents, &failed);
                if !kinds.contains(&failed.left) {
                    kinds.push(failed.left);
                }
            }
        }
    }
    kinds
}

fn failures_beside(step: usize) {
    let session = windows_session();
    let old_firmware = Firmware::with_windows();
    let left = every_failure(&session.before, &old_firmware, |disk, load| beside(&look_at(disk), load), step, |disk, failed| {
        others_are_untouched(&session.before, disk, true);
        assert_eq!(failed.left, Left::NothingLost);
        // The first sector is not written to here, so it is not to blame.
        assert!(!matches!(failed.why, Why::Disk { sector: 0, .. }), "{failed}");
        go_on(disk, &session, &old_firmware);
    });
    assert_eq!(left, [Left::NothingLost]);
}

#[test]
fn a_disk_that_fails_beside_windows() {
    failures_beside(7);
}

#[test]
#[ignore = "minutes; run it after a change to the order of the writes"]
fn a_disk_that_fails_beside_windows_at_every_write() {
    failures_beside(1);
}

fn failures_while_erasing(step: usize) {
    let erase = |disk: &Contents, load: &Load| plan(&look_at(disk), &wish(Way::Erase), Some(load), &ours()).unwrap();
    let left = every_failure(&linux(8), &Firmware::default(), erase, step, |disk, _| {
        let mut medium = Medium::new(VERSION);
        let plan = erase(disk, &medium.load(false));
        let after = installed(disk, &plan, &mut medium, &mut Firmware::default());
        assert_eq!(start(&after, None), Ok(VERSION.into()));
    });
    assert_eq!(left, [Left::Erased]);
}

#[test]
fn a_disk_that_fails_while_it_is_erased() {
    failures_while_erasing(9);
}

#[test]
#[ignore = "minutes; run it after a change to the order of the writes"]
fn a_disk_that_fails_while_it_is_erased_at_every_write() {
    failures_while_erasing(1);
}

/// An older DuffOS that becomes this one: whatever happens, what people have
/// on it stays, and the repair can be done again.
fn cut_repair(kind: VolumeKind, pace: Pace) {
    let session = session(older_duffos_on(8, kind), Firmware::default(), |disk, load| repair(disk, 2, Some(load)).unwrap());
    let kept = ["/home/documents/letter.txt", "/apps/draughts/draughts.app", "/system/registry/system.txt", "/docs/shell.txt"];
    let old = files_on(&session.before, 2);
    let new = files_on(&session.after, 2);
    let mut cuts = 0;
    each_cut(&session.before, &session.events, &pace.ways(), |event, lost, medium| {
        let files = files_on(&medium, 2);
        for path in kept {
            assert_eq!(files.get(path), old.get(path), "{event} {lost:?} {path}");
        }
        // Every program is the old one or the new one and no half of either:
        // until the boot files are there the old system starts.
        for (path, contents) in files.iter().filter(|(path, _)| path.starts_with("/system/apps/") && path.ends_with(".app")) {
            assert!([old.get(path), new.get(path)].contains(&Some(contents)), "{event} {lost:?} {path}");
        }
        let view = look_at(&medium);
        let Kind::DuffOs(root) = &view.part(2).unwrap().kind else { panic!() };
        // It says that it is the new one only when it is.
        if root.version.is_some() {
            for path in session.medium.copied(false).iter().filter(|path| path.starts_with("/System/")) {
                assert_eq!(files.get(&path.to_lowercase()), Some(&session.medium.files[*path]), "{event} {lost:?} {path}");
            }
        }
        // There is always something the firmware can start.
        assert!(files_on(&medium, 1).contains_key("/efi/boot/bootx64.efi"), "{event} {lost:?}");
        cuts += 1;
        if cuts % pace.again == 0 {
            let plan = repair(&medium, 2, Some(&session.load)).unwrap_or_else(|why| panic!("{event} {lost:?}: {}", english(&why)));
            let after = installed(&medium, &plan, &mut session.medium.clone(), &mut Firmware::default());
            assert_eq!(start(&after, None), Ok(VERSION.into()));
        }
    });
    assert!(cuts > 200, "{cuts}");
}

#[test]
fn a_power_cut_while_an_older_duffos_is_replaced() {
    for kind in KINDS {
        cut_repair(kind, QUICK);
    }
}

#[test]
#[ignore = "minutes; run it after a change to the order of the writes"]
fn many_power_cuts_while_an_older_duffos_is_replaced() {
    for kind in KINDS {
        cut_repair(kind, SLOW);
    }
}

#[test]
fn a_power_cut_while_boot_files_are_put_back() {
    let (mut disk, ..) = both();
    change(&mut disk, 1, |efi| {
        efi.remove(duffos_boot::volume::BOOT_MANAGER).unwrap();
        efi.remove(duffos_boot::volume::RECORD).unwrap();
    });
    let plan = repair(&disk, 5, None).unwrap();
    let mut recorder = Recorder::new(disk.clone());
    let mut firmware = Firmware::with_windows();
    install_on(&mut recorder, &plan, &mut NoSource, &mut firmware).unwrap();
    each_cut(&disk, &recorder.events, &SLOW.ways(), |_, _, medium| {
        others_are_untouched(&disk, &medium, true);
        if look_at(&medium).can_start(5) {
            assert_eq!(start(&medium, Some(&firmware)), Ok(VERSION.into()));
        }
        let plan = repair(&medium, 5, None).unwrap();
        let mut again = Recorder::new(medium.clone());
        install_on(&mut again, &plan, &mut NoSource, &mut Firmware::with_windows()).unwrap();
        assert!(look_at(&again.contents).can_start(5));
    });
}

/// The EFI partition that is made anew is of no use until it is finished, as
/// before. It can be made anew again after every cut.
#[test]
fn a_power_cut_while_an_efi_partition_is_made_anew() {
    let mut medium = Medium::new(VERSION);
    let erase = plan(&look_at(&Contents::new(8 * GIB, 512)), &wish(Way::Erase), Some(&medium.load(false)), &ours()).unwrap();
    let mut firmware = Firmware::default();
    let mut disk = installed(&Contents::new(8 * GIB, 512), &erase, &mut medium, &mut firmware);
    let efi = look_at(&disk).part(1).unwrap().run;
    for lba in 0..64 {
        disk.put_sector(efi.first + lba, &[0xEE; 512]);
    }
    let mend = |disk: &Contents| {
        let plan = repair(disk, 2, None).unwrap_or_else(|why| panic!("{}", english(&why)));
        let mut recorder = Recorder::new(disk.clone());
        install_on(&mut recorder, &plan, &mut NoSource, &mut Firmware::default()).unwrap();
        assert_eq!(start(&recorder.contents, None), Ok(VERSION.into()));
        recorder
    };
    let root = look_at(&disk).part(2).unwrap().run;
    let mut cuts = 0;
    each_cut(&disk, &mend(&disk).events, &FEW, |event, lost, medium| {
        assert_eq!(disk.differences(&medium, root.first, root.sectors), [0u64; 0], "{event} {lost:?}");
        if look_at(&medium).can_start(2) {
            assert_eq!(start(&medium, Some(&firmware)), Ok(VERSION.into()), "{event} {lost:?}");
        }
        cuts += 1;
        if cuts % 3 == 0 {
            mend(&medium);
        }
    });
    assert!(cuts > 50, "{cuts}");
}

/// The installation is cut short while one copy of the table is written, and
/// the disk is looked at with the other one.
#[test]
fn half_a_partition_table() {
    let session = windows_session();
    let mut damaged = 0;
    let old = gpt::read(&mut session.before.clone()).unwrap().partitions;
    each_cut(&session.before, &session.events, &SLOW.ways(), |_, _, medium| {
        let view = look_at(&medium);
        if view.division != Division::Damaged {
            return;
        }
        assert_eq!(view.closed, Some(Closed::Damaged));
        // The second copy has everything, DuffOS too.
        assert_eq!(view.parts.len(), old.len() + 1);
        go_on(&medium, &session, &Firmware::with_windows());
        damaged += 1;
    });
    assert!(damaged > 0);
}

#[test]
fn a_test_that_finds_nothing_wrong_would_find_something() {
    // As if the table came first, and the volume it speaks of never.
    let session = windows_session();
    let mut early = session.before.clone();
    for event in &session.events {
        if let Event::Write { lba, data } = event
            && (*lba < 34 || *lba >= early.sectors - 33)
        {
            early.write(*lba, data).unwrap();
        }
    }
    let gpt = gpt::read(&mut early.clone()).unwrap();
    assert!(gpt.partitions.iter().any(|part| part.type_guid == Guid::DUFFOS_DATA && part.name == "DuffOS"));
    assert!(start(&early, Some(&session.firmware)).is_err());
    assert!(!look_at(&early).can_start(5));
    // A sector of the volume of Windows that is another one.
    let volume: Run = look_at(&session.before).part(3).unwrap().run;
    let mut touched = session.after.clone();
    mark(&mut touched, volume.first + 5, 17, b"!");
    assert!(std::panic::catch_unwind(|| others_are_untouched(&session.before, &touched, true)).is_err());
}
