//! The power goes, or the disk fails, at every single write of a change.
//!
//! What has to hold: the partitions a change is not about have every byte they had, at
//! every moment one of the two tables can be read (but for a whole disk that is erased),
//! and a partition that is new has a volume that is whole. And after any cut the same can
//! be begun once more.

use duffos_disks::{Change, Failed, Left, Plan, Why, carry_out};
use duffos_fs::VolumeKind;
use duffos_fs::block::BlockError;
use duffos_fs::gpt::{self, GptPartition};
use duffos_fs::probe::Content;
use duffos_setup::{Division, MIB};

use super::changes::{are_untouched, is_new, partitions, stick};
use super::disk::{Contents, Event, Fails, Lost, Recorder, each_cut};
use super::systems::*;
use super::{change, changed, plan, volume, with_tools};

const WAYS: [Lost; 8] = [
    Lost::Nothing,
    Lost::Everything,
    Lost::Last,
    Lost::One(0),
    Lost::One(1),
    Lost::Some(1),
    Lost::Some(2),
    Lost::Some(3),
];

/// What the disk is told while a change is made that goes well.
fn events(before: &Contents, plan: &Plan) -> (Contents, Vec<Event>) {
    let mut disk = Recorder::new(before.clone());
    change(&mut disk, plan).unwrap();
    (disk.contents, disk.events)
}

/// The changes that leave the other partitions, on a disk with sectors of both sizes.
fn beside(sector_bytes: u32) -> Vec<(Contents, Change)> {
    let full = stick(sector_bytes);
    let free = look_at(&full).largest_free().unwrap();
    let run = duffos_setup::Run { first: free.first, sectors: 300 * MIB };
    let mut all = vec![(full.clone(), Change::Delete { number: 2 })];
    for kind in [VolumeKind::Fat32, VolumeKind::Duff] {
        all.push((full.clone(), Change::Format { number: 2, volume: volume(kind, "New") }));
        all.push((full.clone(), Change::New { run, volume: volume(kind, "New") }));
    }
    all
}

/// What has to be so whenever such a change ends too early. Returns whether the new table is
/// there.
fn holds(before: &Contents, wanted: &Change, after: &[GptPartition], medium: &Contents) -> bool {
    let old = partitions(before);
    // One of the two copies can be read, whatever has become of the other one.
    let found = partitions(medium);
    let is_done = found == after;
    assert!(is_done || found == old, "{found:?}");
    let others: Vec<GptPartition> = match wanted {
        Change::Format { number, .. } => old.into_iter().filter(|part| part.number != *number).collect(),
        _ => old,
    };
    are_untouched(before, medium, &others);
    if is_done && let Some(volume) = wanted.volume() {
        let part = after.iter().find(|part| !partitions(before).contains(part)).unwrap();
        is_new(medium, part, volume);
    }
    is_done
}

#[test]
fn a_power_cut_costs_nothing_but_what_was_agreed_to() {
    for (before, wanted) in [512, 4096].into_iter().flat_map(beside) {
        let plan = plan(&before, wanted.clone());
        let (whole, events) = events(&before, &plan);
        let after = partitions(&whole);
        let (mut cuts, mut done) = (0, 0);
        each_cut(&before, &events, &WAYS, |_, _, medium| {
            cuts += 1;
            done += usize::from(holds(&before, &wanted, &after, &medium));
        });
        assert!(done > 0 && done < cuts, "{wanted:?}: {done} of {cuts}");
    }
}

#[test]
fn after_a_power_cut_the_same_can_be_begun_once_more() {
    for (before, wanted) in beside(512) {
        let (_, events) = events(&before, &plan(&before, wanted.clone()));
        let old = partitions(&before);
        each_cut(&before, &events, &[Lost::Some(5)], |event, _, medium| {
            let view = look_at(&medium);
            if partitions(&medium) != old {
                return;
            }
            // Only while the table is written can one of its copies be damaged. Then the disk
            // says so, and the other one is what counts.
            if view.closed.is_some() {
                assert_eq!(view.division, Division::Damaged, "{event}");
                return;
            }
            let after = changed(&medium, wanted.clone());
            are_untouched(&before, &after, &[old[0].clone(), old[2].clone()]);
        });
    }
}

#[test]
fn a_disk_that_is_erased_has_all_of_the_old_or_nothing() {
    for (before, sector_bytes) in [(stick(512), 512), (stick(4096), 4096), (windows(16, 14, 512), 512)] {
        let old = partitions(&before);
        for wanted in [None, Some(volume(VolumeKind::Fat32, "New")), Some(volume(VolumeKind::Duff, "New"))] {
            let (whole, events) = events(&before, &plan(&before, Change::Table { volume: wanted.clone() }));
            let after = partitions(&whole);
            let mut seen = [0; 3];
            each_cut(&before, &events, &WAYS, |event, lost, medium| {
                let found = gpt::read(&mut medium.clone()).map(|gpt| gpt.partitions).ok();
                let place = match &found {
                    Some(found) if *found == after => {
                        if let Some(volume) = &wanted {
                            is_new(&medium, &found[0], volume);
                        }
                        2
                    }
                    Some(found) => {
                        // Then nothing was written but where the tables are.
                        assert_eq!(*found, old, "{event} {lost:?}");
                        let inside = medium.sectors - 2 * MIB;
                        assert_eq!(before.differences(&medium, MIB, inside), [0u64; 0], "{event} {lost:?}");
                        0
                    }
                    None => 1,
                };
                seen[place] += 1;
                // Whatever there is, it gets a new table when somebody wants one.
                if event % 16 == 0 {
                    changed(&medium, Change::Table { volume: None });
                }
            });
            assert!(seen.iter().all(|&count| count > 0), "{sector_bytes} {wanted:?}: {seen:?}");
        }
    }
}

#[test]
fn a_disk_that_fails_says_what_it_is_like_now() {
    let mut told = Vec::new();
    for (before, wanted) in beside(512) {
        let plan = plan(&before, wanted.clone());
        let (whole, events) = events(&before, &plan);
        let after = partitions(&whole);
        let writes = events.iter().filter(|event| matches!(event, Event::Write { .. })).count();
        let flushes = events.len() - writes;
        let fails = (0..writes).flat_map(|at| [Fails::Once(at), Fails::FromThen(at), Fails::Removed(at)]);
        for fails in fails.chain((0..flushes).map(Fails::Flush)) {
            let mut disk = Recorder::failing(before.clone(), fails);
            let (result, _) = with_tools(&mut || false, |tools| carry_out(&mut disk, &plan, tools));
            let Err(Failed { why, left }) = result else {
                panic!("{fails:?} was not noticed");
            };
            assert!(matches!(why, Why::Disk { .. }), "{fails:?}: {why:?}");
            if matches!(fails, Fails::Removed(_)) {
                assert!(matches!(why, Why::Disk { error: BlockError::Removed, .. }));
            }
            let is_done = holds(&before, &wanted, &after, &disk.contents);
            // What is said is so.
            let content = look_at(&disk.contents).part(2).map(|part| part.content);
            match (&wanted, left) {
                (_, Left::Untouched) => assert_eq!(disk.writes(), 0),
                (Change::Format { .. }, Left::Emptied) => assert!(!is_done),
                (Change::Format { volume, .. }, Left::NotNamed) => {
                    let wanted = if volume.kind == VolumeKind::Fat32 { Content::Fat32 } else { Content::Duff };
                    assert_eq!(content, Some(wanted));
                }
                (Change::New { .. }, Left::NotMade) => assert!(!is_done),
                (Change::New { .. } | Change::Delete { .. }, Left::EitherTable) => {}
                (wanted, left) => panic!("{wanted:?} has left {left:?}"),
            }
            if !told.contains(&left) {
                told.push(left);
            }
        }
    }
    for left in [Left::Emptied, Left::NotNamed, Left::NotMade, Left::EitherTable] {
        assert!(told.contains(&left), "{left:?}");
    }

    let before = stick(512);
    let plan = plan(&before, Change::Table { volume: Some(volume(VolumeKind::Fat32, "New")) });
    let (_, events) = events(&before, &plan);
    let writes = events.iter().filter(|event| matches!(event, Event::Write { .. })).count();
    for at in 0..writes {
        let failed = change(&mut Recorder::failing(before.clone(), Fails::Removed(at)), &plan).unwrap_err();
        assert_eq!(failed.left, if at == 0 { Left::Erased } else { failed.left });
        assert_eq!(failed.left, Left::Erased);
    }
}
