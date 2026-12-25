//! What comes of each change, and what cannot be done.

use duffos_disks::{Change, Failed, Left, NewVolume, Obstacle, Plan, Step, Tools, Why, Wish, can, carry_out, least_sectors};
use duffos_fs::block::{BlockDevice, Partition};
use duffos_fs::duff::Duff;
use duffos_fs::fat32::Fat32;
use duffos_fs::gpt::{self, GptPartition, Guid};
use duffos_fs::probe::{self, Content};
use duffos_fs::{FileSystem, VolumeKind};
use duffos_setup::{Closed, Division, Kind, MIB, Refused, Run};

use super::disk::{Contents, Recorder};
use super::systems::*;
use super::{change, changed, plan, volume, with_tools};

const KINDS: [VolumeKind; 2] = [VolumeKind::Fat32, VolumeKind::Duff];

/// A disk for files with three partitions and room behind them, as somebody has divided it.
pub fn stick(sector_bytes: u32) -> Contents {
    let mut disk = Contents::new(4 * GIB, sector_bytes);
    let parts =
        [(Guid::BASIC_DATA, 400 * MIB, "ONE"), (Guid::BASIC_DATA, 600 * MIB, "TWO"), (Guid::BASIC_DATA, 300 * MIB, "THREE")];
    divide(&mut disk, &parts);
    for number in 1..=3 {
        let part = partition(&mut disk, number);
        scatter(&mut disk, part.first_lba, part.sectors());
    }
    fat_volume(disk, 2, b"PHOTOS     ", &[("summer/sea.jpg", b"blue"), ("list.txt", b"one two")])
}

pub fn partitions(disk: &Contents) -> Vec<GptPartition> {
    gpt::read(&mut disk.clone()).unwrap().partitions
}

/// Both copies of the table are in order.
fn table_is_whole(disk: &Contents) {
    let view = look_at(disk);
    assert_eq!((view.division, view.closed), (Division::Gpt, None));
    // Without the first copy the second one says the same.
    let mut second = disk.clone();
    let sector = second.sector_bytes as usize;
    second.write(sector as u64 / 512, &vec![0; sector]).unwrap();
    let copy = gpt::read(&mut second).unwrap();
    assert!(copy.from_backup);
    assert_eq!(copy.partitions, partitions(disk));
}

/// The partition has a volume of this kind and of this name, with nothing on it, that a check
/// finds in order, and files can be put there.
pub fn is_new(disk: &Contents, part: &GptPartition, wanted: &NewVolume) {
    let mut disk = disk.clone();
    let label = if wanted.kind == VolumeKind::Fat32 { wanted.name.to_uppercase() } else { wanted.name.clone() };
    let found = duffos_fs::parts::find(&mut disk).unwrap().into_iter().find(|found| found.partition == part.number);
    assert!(found.is_some_and(|found| found.label.trim_end_matches("NO NAME") == label && !found.is_system));
    let mut place = Partition::new(&mut disk, part.first_lba, part.sectors()).unwrap();
    match wanted.kind {
        VolumeKind::Fat32 => {
            assert_eq!(probe::look(&mut place), Ok(Content::Fat32));
            let mut volume = Fat32::mount(place, clock).unwrap();
            assert!(volume.check().unwrap().damage.is_none());
            is_empty_and_takes_files(&mut volume);
        }
        VolumeKind::Duff => {
            assert_eq!(probe::look(&mut place), Ok(Content::Duff));
            let mut volume = Duff::mount(place, clock).unwrap();
            assert_eq!(volume.check(false, &mut |_| {}).unwrap().damage, None);
            is_empty_and_takes_files(&mut volume);
        }
    }
}

fn is_empty_and_takes_files(volume: &mut dyn FileSystem) {
    assert_eq!(volume.list("/").unwrap(), []);
    volume.write("/notes.txt", b"of Anna", duffos_fs::WriteMode::Replace).unwrap();
    assert_eq!(volume.metadata("/notes.txt").unwrap().size, 7);
}

/// The bytes of these partitions are what they were.
pub fn are_untouched(before: &Contents, after: &Contents, parts: &[GptPartition]) {
    for part in parts {
        assert_eq!(before.differences(after, part.first_lba, part.sectors()), [0u64; 0], "{part:?}");
    }
}

#[test]
fn a_partition_is_formatted_and_the_others_stay() {
    for sector_bytes in [512, 4096] {
        let before = stick(sector_bytes);
        let old = partitions(&before);
        for kind in KINDS {
            let wanted = volume(kind, "Letters");
            let after = changed(&before, Change::Format { number: 2, volume: wanted.clone() });
            table_is_whole(&after);
            let new = partitions(&after);
            assert_eq!([&new[0], &new[2]], [&old[0], &old[2]]);
            assert_eq!((new[1].number, new[1].first_lba, new[1].last_lba), (2, old[1].first_lba, old[1].last_lba));
            // Whoever knew the old volume does not take the new one for it.
            assert_ne!(new[1].unique_guid, old[1].unique_guid);
            let (type_guid, name) =
                if kind == VolumeKind::Fat32 { (Guid::BASIC_DATA, "LETTERS") } else { (Guid::DUFFOS_DATA, "Letters") };
            assert_eq!((new[1].type_guid, new[1].name.as_str()), (type_guid, name));
            is_new(&after, &new[1], &wanted);
            are_untouched(&before, &after, &[old[0].clone(), old[2].clone()]);
            // It is a volume for files, and not a DuffOS.
            let view = look_at(&after);
            assert_eq!(view.part(2).unwrap().kind, Kind::Other);
            assert_eq!(view.systems(), []);
        }
    }
}

#[test]
fn a_partition_goes_and_another_one_comes_in_its_place() {
    for sector_bytes in [512, 4096] {
        let before = stick(sector_bytes);
        let old = partitions(&before);
        let deleted = changed(&before, Change::Delete { number: 2 });
        table_is_whole(&deleted);
        assert_eq!(partitions(&deleted), [old[0].clone(), old[2].clone()]);
        // Nothing but the table was written.
        let parts = [&old[0], &old[1], &old[2]].map(Clone::clone);
        are_untouched(&before, &deleted, &parts);

        let free = look_at(&deleted).free;
        assert_eq!(free[0], Run { first: old[1].first_lba, sectors: 600 * MIB });
        for kind in KINDS {
            let run = Run { first: free[0].first, sectors: 300 * MIB };
            let wanted = volume(kind, "x");
            let after = changed(&deleted, Change::New { run, volume: wanted.clone() });
            table_is_whole(&after);
            let new = partitions(&after);
            assert_eq!([&new[0], &new[2]], [&old[0], &old[2]]);
            assert_eq!((new[1].number, new[1].first_lba, new[1].sectors()), (2, run.first, run.sectors));
            is_new(&after, &new[1], &wanted);
            are_untouched(&before, &after, &[old[0].clone(), old[2].clone()]);
        }
        // Behind the last partition as well.
        let last = *free.last().unwrap();
        let after = changed(&deleted, Change::New { run: last, volume: volume(VolumeKind::Fat32, "") });
        let new = partitions(&after);
        assert_eq!((new.len(), new[1].number, new[1].first_lba), (3, 2, last.first));
        assert_eq!(new[1].name, "Basic data partition");
        assert_eq!(look_at(&after).largest_free().unwrap().sectors, 600 * MIB);
    }
}

#[test]
fn any_disk_gets_a_new_table() {
    let mut whole = Contents::new(GIB, 512);
    let mut damaged = stick(512);
    damaged.write(1, &[7; 512]).unwrap();
    duffos_fs::fat32::format(
        &mut whole,
        &duffos_fs::fat32::Format { label: "WHOLE", serial: 1, hidden_sectors: 0, cluster_bytes: None, made: NOW },
        &mut |_, _| {},
    )
    .unwrap();
    let disks = [
        ("empty", Contents::new(GIB, 512)),
        ("empty, 4096", Contents::new(GIB, 4096)),
        ("one volume", whole),
        ("divided", stick(512)),
        ("divided, 4096", stick(4096)),
        ("damaged", damaged),
        ("older table", old_table(false)),
        ("Windows", windows(16, 14, 512)),
    ];
    for (what, before) in disks {
        for wanted in [None, Some(volume(VolumeKind::Fat32, "Stick")), Some(volume(VolumeKind::Duff, "Stick"))] {
            let after = changed(&before, Change::Table { volume: wanted.clone() });
            table_is_whole(&after);
            let new = partitions(&after);
            match &wanted {
                None => {
                    assert_eq!(new, [], "{what}");
                    let free = look_at(&after).largest_free().unwrap();
                    assert!(free.first == MIB && free.end() + 2 * MIB > after.sectors, "{what}: {free:?}");
                }
                Some(wanted) => {
                    assert_eq!((new.len(), new[0].first_lba), (1, MIB), "{what}");
                    assert!(new[0].last_lba + 2 * MIB > after.sectors, "{what}");
                    is_new(&after, &new[0], wanted);
                }
            }
            // The next change can be made to it.
            let view = look_at(&after);
            assert_eq!(can(&view, None, new.first().map_or(Wish::New(view.free.first().copied().unwrap_or(Run { first: MIB, sectors: 0 })), |_| Wish::Format(1))), Ok(()), "{what}");
        }
    }
}

#[test]
fn a_volume_is_never_taken_for_the_system() {
    let before = stick(512);
    let named = |kind, name: &str| {
        let after = changed(&before, Change::Format { number: 1, volume: volume(kind, name) });
        assert_eq!(look_at(&after).systems(), [], "{name}");
        partitions(&after)[0].name.clone()
    };
    assert_eq!(named(VolumeKind::Duff, "DuffOS"), "DuffOS files");
    assert_eq!(named(VolumeKind::Fat32, "DuffOS"), "DUFFOS");
    // What has no room in the table is left out there. The volume has all of it.
    assert_eq!(named(VolumeKind::Duff, &"\u{1F600}".repeat(16)), "\u{1F600}".repeat(16));
    assert_eq!(named(VolumeKind::Duff, &"ab ".repeat(20).trim_end().to_string()), "ab ".repeat(12).trim_end());
}

#[test]
fn what_is_not_ours_is_only_deleted() {
    let disk = windows(16, 14, 512);
    let view = look_at(&disk);
    let mut seen = 0;
    for part in &view.parts {
        let format = can(&view, None, Wish::Format(part.number));
        let wanted = if matches!(part.kind, Kind::Efi(_)) { Obstacle::Starts } else { Obstacle::Foreign };
        assert_eq!(format, Err(wanted), "{part:?}");
        assert_eq!(can(&view, None, Wish::Delete(part.number)), Ok(()));
        let plan = plan(&disk, Change::Delete { number: part.number });
        // Of files that are lost the question speaks already.
        assert_eq!(plan.warnings().len(), usize::from(part.kind != Kind::Other), "{part:?}");
        seen += 1;
    }
    assert!(seen >= 4);
    let linux = linux(24);
    let view = look_at(&linux);
    let part = view.parts.iter().find(|part| part.kind == Kind::Linux).unwrap();
    assert_eq!(can(&view, None, Wish::Format(part.number)), Err(Obstacle::Foreign));
    let after = changed(&linux, Change::Delete { number: part.number });
    let others: Vec<GptPartition> = partitions(&linux).into_iter().filter(|other| other.number != part.number).collect();
    assert_eq!(partitions(&after), others);
    are_untouched(&linux, &after, &partitions(&linux));
    // Another DuffOS is one of ours, and whoever wants its place has it.
    let older = older_duffos(8);
    let view = look_at(&older);
    assert_eq!(can(&view, None, Wish::Format(2)), Ok(()));
    let question = plan(&older, Change::Format { number: 2, volume: volume(VolumeKind::Fat32, "x") });
    assert_eq!(all_english(&question.warnings()), "The DuffOS on it does not start any more.\n");
}

#[test]
fn what_cannot_be_done_is_said() {
    let disk = stick(512);
    let view = look_at(&disk);
    let fat = |name: &str| volume(VolumeKind::Fat32, name);
    let why = |change| Plan::new(&view, None, change).unwrap_err();
    let free = view.largest_free().unwrap();

    for refused in [Refused::Running, Refused::StartedFrom, Refused::Spread] {
        for wish in [Wish::Format(1), Wish::Delete(1), Wish::New(free), Wish::Table] {
            assert_eq!(can(&view, Some(refused), wish), Err(Obstacle::Refused(refused)));
        }
    }
    assert_eq!(why(Change::Delete { number: 9 }), Obstacle::NoPartition);
    assert_eq!(why(Change::Format { number: 0, volume: fat("") }), Obstacle::NoPartition);
    assert_eq!(why(Change::Format { number: 1, volume: fat("a:b") }), Obstacle::BadName(VolumeKind::Fat32));
    let long = volume(VolumeKind::Duff, &"x".repeat(65));
    assert_eq!(why(Change::Table { volume: Some(long) }), Obstacle::BadName(VolumeKind::Duff));

    let new = |first, sectors| why(Change::New { run: Run { first, sectors }, volume: fat("") });
    // Within a partition, half in one, at an odd place, and nothing at all.
    assert_eq!(new(2 * MIB, 100 * MIB), Obstacle::NotFree);
    assert_eq!(new(free.first - MIB, 100 * MIB), Obstacle::NotFree);
    assert_eq!(new(free.first + 8, 100 * MIB), Obstacle::NotFree);
    assert_eq!(new(free.first, free.sectors + MIB), Obstacle::NotFree);
    assert_eq!(new(free.first, 0), Obstacle::NotFree);
    let least = least_sectors(VolumeKind::Fat32, 512);
    assert_eq!(least, 33 * MIB);
    let needed = Run { first: 0, sectors: least }.bytes();
    assert_eq!(new(free.first, least - MIB), Obstacle::TooSmall { kind: VolumeKind::Fat32, needed });
    assert_eq!(
        english(&Obstacle::TooSmall { kind: VolumeKind::Fat32, needed }),
        "FAT32 needs 33.0 MB on this disk."
    );
    assert_eq!((least_sectors(VolumeKind::Duff, 512), least_sectors(VolumeKind::Duff, 4096)), (8 * MIB, 8 * MIB));
    assert!(least_sectors(VolumeKind::Fat32, 4096) > 256 * MIB);
    assert!(Plan::new(&view, None, Change::New { run: Run { first: free.first, sectors: least }, volume: fat("") }).is_ok());

    // A disk whose table is of no use gets a new one or nothing.
    let older = look_at(&old_table(true));
    assert_eq!(can(&older, None, Wish::Delete(1)), Err(Obstacle::Closed(Closed::OldTable)));
    assert_eq!(can(&older, None, Wish::Table), Ok(()));
    let empty = look_at(&Contents::new(GIB, 512));
    assert_eq!(can(&empty, None, Wish::New(Run { first: MIB, sectors: MIB })), Err(Obstacle::Closed(Closed::Undivided)));
    // One with no room for a volume.
    let tiny = look_at(&Contents::new(6 * MIB, 512));
    let duff = Change::Table { volume: Some(volume(VolumeKind::Duff, "")) };
    assert!(matches!(Plan::new(&tiny, None, duff), Err(Obstacle::TooSmall { .. })));
    assert!(Plan::new(&tiny, None, Change::Table { volume: None }).is_ok());
}

#[test]
fn a_disk_that_has_changed_is_left_alone() {
    let before = stick(512);
    let format = plan(&before, Change::Format { number: 2, volume: volume(VolumeKind::Fat32, "x") });
    let other = changed(&before, Change::Delete { number: 3 });
    let mut disk = Recorder::new(other.clone());
    assert_eq!(change(&mut disk, &format), Err(Failed { why: Why::Changed, left: Left::Untouched }));
    assert_eq!(disk.writes(), 0);
    // So is one of which somebody thinks better in the last moment.
    let mut disk = Recorder::new(before);
    let (result, steps) = with_tools(&mut || true, |tools| carry_out(&mut disk, &format, tools));
    assert_eq!(result, Err(Failed { why: Why::Stopped, left: Left::Untouched }));
    assert_eq!((disk.writes(), steps), (0, vec![Step::Prepare]));
}

#[test]
fn without_random_numbers_nothing_is_written() {
    let before = stick(512);
    let format = plan(&before, Change::Format { number: 2, volume: volume(VolumeKind::Fat32, "x") });
    let mut disk = Recorder::new(before);
    let (result, _) = with_tools(&mut || false, |tools| {
        let Tools { volumes, say, stop, .. } = tools;
        carry_out(&mut disk, &format, &mut Tools { volumes: *volumes, random: &mut || [0; 16], say: *say, stop: *stop })
    });
    assert_eq!(result, Err(Failed { why: Why::NoRandom, left: Left::Untouched }));
    assert_eq!(disk.writes(), 0);
}

/// A stick that says it is larger than it is: what is written behind its end is gone.
struct Fake(Contents, u64);

impl BlockDevice for Fake {
    fn sector_count(&self) -> u64 {
        self.0.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), duffos_fs::block::BlockError> {
        self.0.read(lba, buffer)?;
        let there = self.1.saturating_sub(lba).min(buffer.len() as u64 / 512) as usize * 512;
        buffer[there..].fill(0xFF);
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), duffos_fs::block::BlockError> {
        self.0.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), duffos_fs::block::BlockError> {
        Ok(())
    }
}

#[test]
fn a_stick_that_is_smaller_than_it_says_is_found_out() {
    let mut fake = Fake(Contents::new(4 * GIB, 512), GIB);
    let view = duffos_setup::look(&mut fake, &mut fat()).unwrap();
    let wanted = Change::Table { volume: Some(volume(VolumeKind::Duff, "x")) };
    let plan = Plan::new(&view, None, wanted).unwrap();
    let failed = change(&mut fake, &plan).unwrap_err();
    assert_eq!(failed.left, Left::Erased);
    assert!(matches!(failed.why, Why::Differs { .. } | Why::Volume(_) | Why::Table), "{failed}");
}
