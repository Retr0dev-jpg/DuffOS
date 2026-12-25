//! Disks that say anything at all: whatever is on one, somebody looks at it
//! before a word is known about it.

use std::collections::BTreeMap;

use duffos_fs::block::{Partition, SECTOR_SIZE};
use duffos_fs::crc::crc32;
use duffos_fs::fat32::Fat32;
use duffos_fs::gpt::{self, Guid};
use duffos_fs::{FileSystem, VolumeKind};
use duffos_setup::{DiskView, Kind, NoSource, Run, Unusable, Way, Wish, WithoutEntry, plan};

use super::disk::{Contents, Recorder, Rng};
use super::repairs::{both, both_on};
use super::systems::*;

/// Changes some bytes of a sector to others.
fn spoil(disk: &mut Contents, rng: &mut Rng, lba: u64) {
    let mut sector = disk.sector(lba);
    match rng.next() % 8 {
        0 => sector.fill(0),
        1 => sector.copy_from_slice(&rng.bytes(SECTOR_SIZE)),
        _ => {
            for _ in 0..1 + rng.next() % 6 {
                let at = (rng.next() % SECTOR_SIZE as u64) as usize;
                let value = [0, 0xFF, 0x80, 1, (rng.next() >> 9) as u8][(rng.next() % 5) as usize];
                sector[at] = value;
            }
        }
    }
    disk.put_sector(lba, &sector);
}

/// Changes what a copy of the table says, and its sums with it: a table made by
/// somebody who thinks of nothing.
fn retell(disk: &mut Contents, rng: &mut Rng, header: u64) {
    let mut sector = disk.sector(header);
    let entries = u64::from_le_bytes(sector[72..80].try_into().unwrap());
    let numbers = [0, 1, 2, 33, 34, disk.sectors - 34, disk.sectors - 1, disk.sectors, u64::MAX, rng.next() % disk.sectors];
    let mut number = || numbers[(rng.next() % numbers.len() as u64) as usize].to_le_bytes();
    for _ in 0..2 {
        let one = number();
        let which = u64::from_le_bytes(number());
        if which.is_multiple_of(3) {
            sector[24 + (which % 4) as usize * 8..][..8].copy_from_slice(&one);
        } else {
            let mut entry = disk.sector(entries);
            entry[(which % 4) as usize * 128 + 32 + (which / 7 % 2) as usize * 8..][..8].copy_from_slice(&one);
            disk.put_sector(entries, &entry);
        }
    }
    let array: Vec<u8> = (0..32).flat_map(|at| disk.sector(entries + at)).collect();
    sector[88..92].copy_from_slice(&crc32(&array).to_le_bytes());
    sector[16..20].fill(0);
    let sum = crc32(&sector[..92]);
    sector[16..20].copy_from_slice(&sum.to_le_bytes());
    disk.put_sector(header, &sector);
}

/// The files on a volume that do not belong to DuffOS, as whoever checks it first
/// reads them; `also` is one that does. `None` if it is damaged.
fn files_of_others(disk: &Contents, run: Run, also: &str) -> Option<BTreeMap<String, Vec<u8>>> {
    let mut disk = disk.clone();
    let partition = Partition::new(&mut disk, run.first, run.sectors).unwrap();
    let (mut volume, _) = Fat32::open(partition, clock).ok()?;
    if volume.check().ok()?.damage.is_some() {
        return None;
    }
    let mut found = BTreeMap::new();
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        for entry in FileSystem::list(&mut volume, if folder.is_empty() { "/" } else { &folder }).ok()? {
            let path = format!("{folder}/{}", entry.name);
            let lower = path.to_lowercase();
            // The name of the first folder may be spoiled and found all the same,
            // by its short one.
            let is_own = lower.split('/').count() == 3 && lower.ends_with("/duffos");
            if is_own || lower.ends_with("/bootx64.new") || (!also.is_empty() && lower.ends_with(also)) {
                continue;
            }
            if entry.is_dir {
                folders.push(path);
            } else {
                found.insert(lower, contents(&mut volume, &path).ok()?);
            }
        }
    }
    Some(found)
}

fn everything_said(view: &DiskView, plan: Option<&duffos_setup::Plan>) {
    let _ = (view.in_words().to_string(), view.losses().map(|said| said.to_string()), view.systems(), view.has_bitlocker());
    for part in &view.parts {
        let _ = (part.in_words().to_string(), view.can_start(part.number));
    }
    if let Some(plan) = plan {
        let _ = (all_english(&plan.in_words()), plan.after(), view.stripes());
        // Of a partition it writes to all or to nothing.
        for run in plan.writes().iter().filter(|_| plan.way() != Way::Erase) {
            let touches = |part: &&duffos_setup::Part| part.run.first < run.end() && run.first < part.run.end();
            assert!(view.parts.iter().filter(touches).all(|part| part.run == *run), "{run:?} {:?}", view.parts);
        }
    }
}

fn some_odd_disks(from: u64, to: u64) {
    let (both, mut medium, _) = both();
    let empty = Contents::new(8 * GIB, 512);
    let erase = plan(&look_at(&empty), &wish(Way::Erase), Some(&medium.load(false)), &ours()).unwrap();
    let alone = installed(&empty, &erase, &mut medium, &mut Firmware::default());
    let (on_fat32, ..) = both_on(VolumeKind::Fat32);
    let whole = [windows(16, 14, 512), both, linux(8), older_duffos(8), old_table(true), alone, on_fat32];
    let others = [look_at(&whole[1])];
    let (mut all_done, mut plans) = (0, 0);
    for seed in from..to {
        let mut rng = Rng::new(seed);
        let mut disk = whole[(rng.next() % whole.len() as u64) as usize].clone();
        let parts = gpt::read(&mut disk).map(|gpt| gpt.partitions).unwrap_or_default();
        for _ in 0..1 + rng.next() % 3 {
            let last = disk.sectors - 1;
            let lba = match rng.next() % 8 {
                0 => rng.next() % 6,
                1 => last - rng.next() % 34,
                2 if !parts.is_empty() => {
                    let header = if rng.next().is_multiple_of(3) { last } else { 1 };
                    if disk.sector(header).starts_with(b"EFI PART") {
                        retell(&mut disk, &mut rng, header);
                    }
                    continue;
                }
                _ if !parts.is_empty() => {
                    // The beginning of a volume: its first sectors, its FAT and
                    // its first folders, or what DuffFS has there.
                    let part = &parts[[0, parts.len() - 1, 1][(rng.next() % 3) as usize]];
                    let first = part.first_lba;
                    let boot = disk.sector(first);
                    let number = |at: usize| u32::from_le_bytes(boot[at..at + 4].try_into().unwrap()) as u64;
                    let near = if kind_on(part) == VolumeKind::Duff {
                        let (nodes, contents) = (number(52) * 8, number(60) * 8);
                        [rng.next() % 32, nodes + rng.next() % 64, contents + rng.next() % 64][(rng.next() % 3) as usize]
                    } else {
                        let (reserved, fat) = (number(14) & 0xFFFF, number(36));
                        match rng.next() % 4 {
                            0 => rng.next() % 8,
                            1 => reserved + rng.next() % 2,
                            _ => reserved + 2 * fat + rng.next() % 40,
                        }
                    };
                    first + near % part.sectors()
                }
                _ => rng.next() % 64,
            };
            spoil(&mut disk, &mut rng, lba);
        }

        let result = std::panic::catch_unwind(|| {
            let mut disk = disk.clone();
            let Ok(view) = duffos_setup::look(&mut disk, &mut ours()) else { return (0, 0) };
            everything_said(&view, None);
            let load = medium.clone().load(false);
            let mut ways = vec![Way::Erase];
            ways.extend(view.free.iter().map(|&run| Way::Beside(run)));
            ways.extend(view.parts.iter().map(|part| Way::Repair(part.number)));
            let (mut done, mut plans) = (0, 0);
            for way in ways {
                for load in [Some(&load), None] {
                    let wish = Wish { way, others: if seed % 2 == 0 { &others } else { &[] }, swap: Some(1 << 30), ..wish(way) };
                    let Ok(plan) = plan(&view, &wish, load, &ours()) else { continue };
                    everything_said(&view, Some(&plan));
                    plans += 1;
                    if way == Way::Erase || (seed + plans) % 4 != 0 {
                        continue;
                    }
                    let mut after = Recorder::new(disk.clone());
                    let mut medium = medium.clone();
                    let source: &mut dyn duffos_setup::Source = if load.is_some() { &mut medium } else { &mut NoSource };
                    let result = install_on(&mut after, &plan, source, &mut Firmware::with_windows());
                    let mine = match way {
                        Way::Repair(number) => Some(number),
                        _ => None,
                    };
                    for part in view.parts.iter().filter(|part| Some(part.number) != mine) {
                        if !matches!(part.kind, Kind::Efi(_)) {
                            let changed = disk.differences(&after.contents, part.run.first, part.run.sectors);
                            assert_eq!(changed, [0u64; 0], "{way:?} {part:?}");
                        }
                    }
                    let new = gpt::read(&mut after.contents).unwrap();
                    for part in &view.parts {
                        assert!(new.partitions.iter().any(|new| Some(new.unique_guid) == part.id && new.first_lba == part.run.first));
                    }
                    // What others have on an EFI partition that could be read
                    // can still be read, and is the same.
                    for part in &view.parts {
                        let Kind::Efi(efi) = &part.kind else { continue };
                        if all_english(&plan.in_words()).contains("is made anew") {
                            let is_ours = |part: &duffos_setup::Part| matches!(part.kind, Kind::Efi(_) | Kind::DuffOs(_) | Kind::DuffOsSwap);
                            assert!(view.parts.iter().all(is_ours) && !efi.windows && efi.unusable.is_some());
                            continue;
                        }
                        if !matches!(efi.unusable, None | Some(Unusable::Full(_))) {
                            let changed = disk.differences(&after.contents, part.run.first, part.run.sectors);
                            assert_eq!(changed, [0u64; 0], "{way:?} {part:?}");
                            continue;
                        }
                        let also = if efi.without_entry == WithoutEntry::Another { "" } else { "ootx64.efi" };
                        let old = files_of_others(&disk, part.run, also);
                        assert!(files_of_others(&after.contents, part.run, also) == old, "{way:?} {part:?}");
                    }
                    if result.is_ok() {
                        done += 1;
                        let is_new = |id: Guid| view.parts.iter().all(|old| old.id != Some(id));
                        let root = new.partitions.iter().find(|part| part.name == "DuffOS" && is_new(part.unique_guid));
                        let number = mine.or(root.map(|root| root.number)).unwrap();
                        assert!(look_at(&after.contents).can_start(number), "{way:?}");
                    }
                }
            }
            (done, plans)
        });
        match result {
            Ok((done, made)) => {
                all_done += done;
                plans += made;
            }
            Err(_) => panic!("the disk with number {seed}"),
        }
    }
    println!("{all_done} installed of {plans} plans");
}

#[test]
fn a_few_odd_disks() {
    some_odd_disks(0, 150);
}

#[test]
#[ignore = "minutes; run it after a change to what is read of a disk"]
fn many_odd_disks() {
    let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    some_odd_disks(number("FROM", 150), number("TO", 5000));
}
