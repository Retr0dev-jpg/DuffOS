//! What a person can choose for a disk, and what is chosen before they have said
//! anything.

use duffos_fs::gpt::Guid;
use duffos_setup::{Closed, Load, MIB, NoLoad, NoSource, Obstacle, Reason, Way, Ways, What, survey, version_on};

use super::disk::Contents;
use super::systems::{
    Firmware, GIB, Medium, VERSION, beside, divide, english, installed, linux, look_at, mark, old_table, older_duffos, ours,
    partition, windows, wish,
};
use super::ways::OnlyFat32;

fn load() -> Load {
    Medium::new(VERSION).load(false)
}

fn ways(disk: &Contents) -> Ways {
    Ways::of(&look_at(disk), &wish(Way::Erase), Ok(&load()), &ours())
}

/// The choices that can be made.
fn possible(ways: &Ways) -> Vec<What> {
    ways.choices().iter().filter(|choice| choice.refused.is_none()).map(|choice| choice.what).collect()
}

#[test]
fn nothing_is_chosen_beforehand_that_takes_something_from_anybody() {
    let with = |at: usize, bytes: &[u8]| {
        let mut disk = Contents::new(GIB, 512);
        mark(&mut disk, 0, at, bytes);
        disk
    };
    let mut locked = windows(64, 40, 512);
    let volume = partition(&mut locked, 3).first_lba;
    mark(&mut locked, volume, 3, b"-FVE-FS-");
    let mut damaged = windows(16, 8, 512);
    for lba in [2, 16 * GIB - 33] {
        mark(&mut damaged, lba, 40, b"!");
    }
    let mut unused = Contents::new(GIB, 512);
    divide(&mut unused, &[(Guid::BASIC_DATA, GIB - 2 * MIB, "")]);
    for (name, disk) in [
        ("no room beside Windows", windows(64, 63, 512)),
        ("BitLocker", locked),
        ("a damaged table", damaged),
        ("a table of the older kind", old_table(true)),
        ("one volume for the whole disk", with(3, b"NTFS    ")),
        ("something nobody knows, such as a disk that is encrypted as a whole", with(100, b"!")),
        ("a partition that was never used", unused),
    ] {
        let ways = ways(&disk);
        assert_eq!((ways.chosen(), ways.way()), (None, None), "{name}");
        assert_eq!(possible(&ways), [What::Erase], "{name}");
    }
    // What takes nothing is, and all of the largest piece is offered.
    let with_room = windows(64, 40, 512);
    let largest = look_at(&with_room).largest_free().unwrap();
    assert_eq!(ways(&with_room).way(), Some(Way::Beside(largest)));
    let empty = ways(&Contents::new(GIB, 512));
    assert_eq!(empty.way(), Some(Way::Erase));
    let refused: Vec<_> = empty.choices().iter().filter_map(|choice| choice.refused.as_ref().map(|why| english(why))).collect();
    assert_eq!(refused, ["There is nothing on this disk.", "There is no DuffOS on this disk."]);
    // A disk with a table and no partition: beside nothing there is room as well.
    let mut divided = Contents::new(GIB, 512);
    divide(&mut divided, &[]);
    assert!(matches!(ways(&divided).way(), Some(Way::Beside(_))));
}

#[test]
fn what_cannot_be_done_cannot_be_chosen() {
    // The disk of Windows without room: only the first of three.
    let mut some = ways(&windows(64, 63, 512));
    assert!(matches!(some.choices()[1].refused, Some(Reason::Obstacle(Obstacle::NoRoom { .. }))));
    assert_eq!(some.choices()[2].refused, Some(Reason::NoDuffOs));
    for place in [1, 2, 3] {
        assert!(!some.choose(place));
    }
    assert_eq!(some.way(), None);
    // The keyboard goes past them, from either end, and stays where there is no other.
    let mut from_below = some.clone();
    assert!(some.step(true) && from_below.step(false));
    assert_eq!((some.way(), from_below.way()), (Some(Way::Erase), Some(Way::Erase)));
    assert!(!some.step(true) && !some.step(false) && !some.choose(0));
    assert_eq!(some.way(), Some(Way::Erase));

    // Too small for anything.
    let mut none = ways(&Contents::new(128 * MIB, 512));
    assert_eq!((possible(&none), none.step(true), none.step(false), none.way()), (vec![], false, false, None));
    assert!(none.room().is_none() && none.room_mut().is_none());

    // Windows uses it with others: not even erasing.
    let mut older = old_table(false);
    let mut sector = older.sector(0);
    sector[446 + 4] = 0x42;
    older.put_sector(0, &sector);
    let spread = Some(Reason::Obstacle(Obstacle::Closed(Closed::Spread)));
    assert_eq!(ways(&older).choices().iter().map(|choice| choice.refused.clone()).collect::<Vec<_>>(), [
        spread.clone(),
        spread,
        Some(Reason::NoDuffOs)
    ]);
}

#[test]
fn a_piece_of_free_room_and_its_size() {
    let mut disk = Contents::new(64 * GIB, 512);
    divide(
        &mut disk,
        &[
            (Guid::EFI_SYSTEM, 100 * MIB, ""),
            (Guid::UNUSED, 4 * GIB, ""),
            (Guid::BASIC_DATA, GIB, ""),
            (Guid::UNUSED, 300 * MIB, ""),
            (Guid::BASIC_DATA, GIB, ""),
        ],
    );
    let mut ways = ways(&disk);
    // The one of 300 MB is not among them.
    assert_eq!(ways.rooms(), 2);
    let sizes = |ways: &Ways| ways.room().map(|room| room.run().sectors / GIB);
    assert_eq!(sizes(&ways), Some(57));
    ways.next_room();
    assert_eq!(sizes(&ways), Some(4));
    ways.room_mut().unwrap().step(-1);
    let Some(Way::Beside(run)) = ways.way() else { panic!("{ways:?}") };
    assert_eq!((run.first, run.sectors), ((1 + 100) * MIB, 4 * GIB - 128 * MIB));
    // It is still that when somebody has looked at the other choice in between.
    assert!(ways.step(false));
    assert_eq!((ways.way(), ways.room()), (Some(Way::Erase), None));
    assert!(ways.step(true));
    assert_eq!(ways.way(), Some(Way::Beside(run)));
    ways.next_room();
    assert_eq!(sizes(&ways), Some(57));
}

#[test]
fn a_duffos_that_is_there_can_be_repaired() {
    let mut medium = Medium::new(VERSION);
    let before = windows(64, 40, 512);
    let plan = beside(&look_at(&before), &medium.load(false));
    let after = installed(&before, &plan, &mut medium, &mut Firmware::with_windows());
    let mut one = ways(&after);
    assert_eq!((one.repairs(), possible(&one)), (1, vec![What::Erase, What::Repair(5)]));
    // Nobody has to have it repaired, and nobody has to erase the disk.
    assert_eq!(one.way(), None);
    assert!(one.step(false));
    assert_eq!(one.way(), Some(Way::Repair(5)));
    assert_eq!(version_on(&look_at(&after), 5).as_deref(), Some(VERSION));
    assert_eq!((version_on(&look_at(&after), 1), version_on(&look_at(&after), 9)), (None, None));

    // A newer system can come to it, and that is said behind the plain repair and not
    // chosen for anybody.
    let of = |version: &str| Ways::of(&look_at(&after), &wish(Way::Erase), Ok(&Medium::new(version).load(false)), &ours());
    let mut newer = of("0.8.0");
    assert_eq!(possible(&newer), [What::Erase, What::Repair(5), What::Bring(5)]);
    let versions: Vec<_> = newer.choices().iter().map(|choice| choice.version.as_deref()).collect();
    assert_eq!(versions, [Some("0.8.0"), None, Some(VERSION), Some("0.8.0")]);
    assert_eq!((newer.way(), newer.repairs()), (None, 1));
    assert!(newer.step(false));
    assert_eq!(newer.way(), Some(Way::Bring(5)));
    assert!(newer.step(false));
    assert_eq!(newer.way(), Some(Way::Repair(5)));
    // An older one has nothing to bring.
    assert_eq!(possible(&of("0.6.0")), [What::Erase, What::Repair(5)]);

    // Without a system to copy a disk that has all it takes can be repaired, and
    // nothing else can be done.
    let gone = survey(&mut NoSource, VERSION, false).unwrap_err();
    assert!(matches!(gone, NoLoad::Boot(_)));
    let view = look_at(&after);
    let without = Ways::of(&view, &wish(Way::Erase), Err(&gone), &ours());
    assert_eq!((possible(&without), without.rooms()), (vec![What::Repair(5)], 0));
    assert_eq!(without.choices()[0].refused, Some(Reason::NoLoad(gone.clone())));
    assert!(english(&Reason::NoLoad(gone)).starts_with("This system cannot be copied. /System/Versions/0.7.0/kernel.efi cannot be read: "));
    // One from before there were versions needs the medium.
    let old = ways(&older_duffos(8));
    assert_eq!((old.repairs(), old.way().is_some()), (1, true));
}

#[test]
fn the_plan_follows_the_wish_of_the_choice() {
    let view = look_at(&linux(16));
    let load = load();
    // FAT32 is all there is here, so every choice that makes a volume is refused.
    let ways = Ways::of(&view, &wish(Way::Erase), Ok(&load), &OnlyFat32(ours()));
    let no_such = Some(Reason::Obstacle(Obstacle::NoSuchVolume));
    assert_eq!((&ways.choices()[0].refused, &ways.choices()[1].refused), (&no_such, &no_such));
    assert_eq!(ways.way(), None);
}
