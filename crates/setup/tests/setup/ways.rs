//! Installing: what the plan says, and what is on the disk afterwards.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use duffos_fs::access::on_a_new_system;
use duffos_fs::block::{BlockDevice, BlockError};
use duffos_fs::fat32::Clock;
use duffos_fs::findings::Findings;
use duffos_fs::gpt::{self, GptPartition, Guid};
use duffos_fs::probe::Content;
use duffos_fs::{Access, FileSystem, FsError, Metadata, VolumeKind};
use duffos_pack::{SUMS_FILE, Sums};
use duffos_setup::{
    Closed, Entry, Failed, KERNEL_FILE, Kind, Left, MANAGER_FILE, MIB, NewVolume, Obstacle, Owner, Room, Run, Step, Stripe,
    System, SystemVolumes, Tools, Volumes, Way, Why, Wish, least_beside, look, plan, survey, version_file,
};

use super::disk::{Contents, Fails, Recorder, Rng};
use super::looks::lose_a_file;
use super::repairs::{change, repair};
use super::systems::*;

/// Everything in every partition that was there before is as it was, byte by
/// byte, and the table still has them as they were. The EFI partition may have
/// changed if `shared`; the files of others on it have not.
pub fn others_are_untouched(before: &Contents, after: &Contents, shared: bool) {
    let old = gpt::read(&mut before.clone()).unwrap().partitions;
    let new = gpt::read(&mut after.clone()).unwrap().partitions;
    for part in &old {
        assert!(new.contains(part), "{part:?} is not in the table as it was");
        if part.type_guid == Guid::EFI_SYSTEM && shared {
            let (before, after) = (files_on(before, part.number), files_on(after, part.number));
            for (path, contents) in before.iter().filter(|(path, _)| !path.starts_with("/efi/duffos/")) {
                assert_eq!(after.get(path), Some(contents), "{path}");
            }
            let added: Vec<&String> = after.keys().filter(|path| !before.contains_key(*path)).collect();
            let known = ["/efi/boot/bootx64.efi", "/duffos/settings.txt"];
            assert!(added.iter().all(|path| path.starts_with("/efi/duffos/") || known.contains(&path.as_str())), "{added:?}");
        } else {
            assert_eq!(before.differences(after, part.first_lba, part.sectors()), [0u64; 0], "{part:?}");
        }
    }
    // What lies before the partitions belongs to whoever divided the disk: the
    // program of an older kind of start, for example.
    assert_eq!(before.sector(0), after.sector(0));
}

fn new_partitions(before: &Contents, after: &Contents) -> Vec<GptPartition> {
    let old = gpt::read(&mut before.clone()).unwrap().partitions;
    gpt::read(&mut after.clone()).unwrap().partitions.into_iter().filter(|part| !old.contains(part)).collect()
}

/// The volume with the system has exactly what it should have.
fn has_the_system(disk: &Contents, number: u32, medium: &Medium, along: bool) {
    let found = files_on(disk, number);
    let mut wanted: BTreeMap<String, &[u8]> =
        medium.copied(along).iter().map(|path| (path.to_lowercase(), medium.files[*path].as_slice())).collect();
    for folder in ["apps", "libraries", "languages", "fonts"] {
        wanted.insert(format!("/system/{folder}/version.txt"), b"0.7.0\n");
    }
    let registry = wanted.remove("/system/registry/system.txt");
    assert_eq!(registry.is_some(), along);
    for (path, contents) in &wanted {
        assert_eq!(found.get(path).map(Vec::as_slice), Some(*contents), "{path}");
    }
    let text = String::from_utf8(found["/system/registry/system.txt"].clone()).unwrap();
    // Whoever takes along what he has set has answered already what the guide asks.
    assert_eq!(text.contains("\nfirst start = everything\n"), !along, "{text}");
    // What it takes to read, to type and to know the time is there in any case.
    for line in ["language = it", "keyboard/layout = it", "network/time zone = Rome"] {
        assert!(text.contains(&format!("\n{line}\n")), "{line}: {text}");
    }
    assert_eq!(text.contains("\nmouse/speed = 7\n"), along, "{text}");
    let more: Vec<&String> = found.keys().filter(|path| !wanted.contains_key(*path)).collect();
    assert_eq!(more, ["/system/registry/system.txt"]);

    let mut disk = disk.clone();
    let part = partition(&mut disk, number);
    let mut whole = duffos_fs::block::Whole::new(&mut disk).unwrap();
    let mut volume = mounted(&mut whole, &part).unwrap();
    let mut folder = |path: &str| volume.list(path).map(|entries| entries.into_iter().map(|entry| entry.name).collect::<Vec<_>>());
    assert_eq!(folder("/tmp").unwrap(), [""; 0]);
    let mut home = folder("/Home").unwrap();
    home.sort();
    // The first start makes the folder of the desktop, with its icons.
    let wanted: &[&str] = if along { &["Desktop", "Documents", "Pictures"] } else { &["Documents", "Pictures"] };
    assert_eq!(home, wanted);
}

#[test]
fn beside_windows_everything_of_windows_stays() {
    for sector_bytes in [512, 4096] {
        for along in [false, true] {
            let before = windows(64, 40, sector_bytes);
            let mut medium = Medium::new(VERSION);
            let load = medium.load(along);
            let plan = beside(&look_at(&before), &load);
            let mut firmware = Firmware::with_windows();
            let mut disk = Recorder::new(before.clone());
            let done = install_on(&mut disk, &plan, &mut medium, &mut firmware).unwrap();
            let after = disk.contents;
            assert_eq!((done.files, &done.entry), (load.files, &Entry::Made(1)));

            others_are_untouched(&before, &after, true);
            let new = new_partitions(&before, &after);
            assert_eq!(new.len(), 1);
            assert_eq!((new[0].name.as_str(), new[0].type_guid, new[0].number), ("DuffOS", Guid::DUFFOS_DATA, 5));
            assert!(new[0].first_lba.is_multiple_of(MIB) && (new[0].last_lba + 1).is_multiple_of(MIB));
            has_the_system(&after, 5, &medium, along);

            // DuffOS starts, and so does Windows: its files are the same, its
            // entry is, and it is the next in the order.
            assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
            let entries = firmware.entries();
            let names: Vec<&str> = entries.iter().map(|entry| entry.description.as_str()).collect();
            assert_eq!(names, ["DuffOS", "Windows Boot Manager"]);
            assert_eq!(entries[1..], Firmware::with_windows().entries());
            // What the firmware starts without an entry belongs to Windows.
            assert_eq!(files_on(&after, 1)["/efi/boot/bootx64.efi"], b"MZ plays the Windows Boot Manager");

            let view = look_at(&after);
            assert!(view.can_start(5));
            assert_eq!(view.in_words().to_string(), "Windows, DuffOS 0.7.0, 3 more partitions");
            let Kind::Efi(efi) = &view.part(1).unwrap().kind else { panic!() };
            let record = efi.own.as_ref().unwrap().record.as_ref().unwrap();
            assert_eq!((record.wait(), record.is_entry_wanted()), (5, false));
        }
    }
}

#[test]
fn nothing_outside_of_what_the_plan_names_is_written() {
    let before = windows(64, 40, 512);
    let mut medium = Medium::new(VERSION);
    let view = look_at(&before);
    let plan = beside(&view, &medium.load(true));
    let after = installed(&before, &plan, &mut medium, &mut Firmware::with_windows());
    let writes = plan.writes();
    for lba in before.differences(&after, 0, before.sectors) {
        assert!(writes.iter().any(|run| run.first <= lba && lba < run.end()), "sector {lba}");
    }
    // The EFI partition, the two copies of the table, and the free room. Not
    // the first sector.
    let efi = view.part(1).unwrap().run;
    assert_eq!(writes, [efi, Run::between(1, 34), Run::between(64 * GIB - 33, 64 * GIB), view.largest_free().unwrap()]);
}

#[test]
fn the_plan_beside_windows_in_words() {
    let view = look_at(&windows(64, 40, 512));
    let load = Medium::new(VERSION).load(false);
    assert_eq!(
        all_english(&beside(&view, &load).in_words()),
        "DuffOS goes into the free room of 23.0 GB.\n\
         Every partition that is on the disk stays as it is, with all its files.\n\
         The files that start DuffOS go to the EFI partition that is there. Nothing else on it changes.\n\
         A new partition of 23.0 GB is made for DuffOS 0.7.0 and your files.\n\
         The new DuffOS begins without your files and settings. The language, the keyboard and the time zone are those of this one.\n\
         The computer starts DuffOS first from then on.\n\
         At every start you have 5 seconds to choose another system (Windows).\n\
         Windows must not be asleep now. If you have turned the computer off in Windows, start it once more and choose Restart there.\n"
    );

    let run = Run { first: view.largest_free().unwrap().first, sectors: 10 * GIB };
    let words = Wish { way: Way::Beside(run), swap: Some(4 << 30), ..wish(Way::Erase) };
    let along = Medium::new(VERSION).load(true);
    assert_eq!(
        all_english(&plan(&view, &words, Some(&along), &ours()).unwrap().in_words()),
        "DuffOS goes into the free room of 10.0 GB.\n\
         Every partition that is on the disk stays as it is, with all its files.\n\
         The files that start DuffOS go to the EFI partition that is there. Nothing else on it changes.\n\
         A new partition of 9.0 GB is made for DuffOS 0.7.0 and your files.\n\
         A new partition of 1.0 GB is made for memory that is not in use for a while.\n\
         Your files, your programs and your settings are taken along.\n\
         The computer starts DuffOS first from then on.\n\
         At every start you have 5 seconds to choose another system (Windows).\n\
         Windows must not be asleep now. If you have turned the computer off in Windows, start it once more and choose Restart there.\n"
    );
}

/// Windows with its volume encrypted by BitLocker.
fn locked_windows() -> Contents {
    let mut locked = windows(64, 40, 512);
    let volume = partition(&mut locked, 3).first_lba;
    mark(&mut locked, volume, 3, b"-FVE-FS-");
    locked
}

#[test]
fn nothing_goes_beside_what_bitlocker_has_encrypted() {
    let load = Medium::new(VERSION).load(false);
    let locked = look_at(&locked_windows());
    let refused = plan(&locked, &wish(Way::Beside(locked.largest_free().unwrap())), Some(&load), &ours());
    assert_eq!(refused, Err(Obstacle::BitLocker));
    assert_eq!(
        english(&refused.unwrap_err()),
        "A part of this disk is encrypted with BitLocker, and Windows can ask for the recovery key when another system starts first. \
         Turn BitLocker off in Windows, and install DuffOS when Windows has finished decrypting."
    );
    // Whoever gives the whole disk to DuffOS needs no key any more. Somebody with
    // such a Windows on another disk does.
    const KEY: &str = "Have the recovery key of BitLocker at hand: when another system starts first, Windows can ask for it.\n";
    let words = all_english(&plan(&locked, &wish(Way::Erase), Some(&load), &ours()).unwrap().in_words());
    assert!(!words.contains(KEY), "{words}");
    let empty = look_at(&Contents::new(64 * GIB, 512));
    let words = Wish { others: &[locked], ..wish(Way::Erase) };
    let words = all_english(&plan(&empty, &words, Some(&load), &ours()).unwrap().in_words());
    assert!(words.ends_with(KEY), "{words}");
}

#[test]
fn a_disk_that_windows_uses_together_with_others_is_left_alone() {
    /// The partition with the notes about all of them, and one with volumes.
    const NOTES: Guid = Guid::from_fields(0x5808C8AA, 0x7E8F, 0x42E0, [0x85, 0xD2, 0xE1, 0xE9, 0x04, 0x34, 0xCF, 0xB3]);
    const VOLUMES: Guid = Guid::from_fields(0xAF9B60A0, 0x1431, 0x4F62, [0xBC, 0x68, 0x33, 0x11, 0x71, 0x4A, 0x69, 0xAD]);
    const POOL: Guid = Guid::from_fields(0xE75CAF8F, 0xF680, 0x4CEE, [0xAF, 0xA3, 0xB0, 0x01, 0xE5, 0x6E, 0xFC, 0x2D]);
    let load = Medium::new(VERSION).load(false);
    let mut disks = Vec::new();
    for parts in [&[(NOTES, MIB, "LDM metadata partition"), (VOLUMES, 4 * GIB, "LDM data partition")][..], &[(POOL, 4 * GIB, "")]] {
        let mut disk = Contents::new(8 * GIB, 512);
        divide(&mut disk, parts);
        disks.push(disk);
    }
    // In a table of the older kind it is one partition for all of the disk, or one for
    // each volume. Windows can start from it.
    for active in [false, true] {
        let mut older = old_table(active);
        let mut sector = older.sector(0);
        sector[446 + 4] = 0x42;
        sector[446 + 16..][..16].fill(0);
        older.put_sector(0, &sector);
        disks.push(older);
    }
    for disk in &disks {
        let view = look_at(disk);
        assert_eq!((view.closed, view.free.len(), view.has_windows()), (Some(Closed::Spread), 0, true));
        for way in [Way::Erase, Way::Beside(Run { first: 6 * GIB, sectors: GIB }), Way::Repair(1)] {
            assert_eq!(plan(&view, &wish(way), Some(&load), &ours()), Err(Obstacle::Closed(Closed::Spread)), "{way:?}");
        }
    }
    assert_eq!(
        english(&Obstacle::Closed(Closed::Spread)),
        "Windows uses this disk as a dynamic disk or for a storage space. \
         What is on it can be spread over several disks, so DuffOS leaves it alone."
    );
}

#[test]
fn erasing_a_part_of_a_raid_says_what_else_can_be_lost() {
    /// A partition that is a part of a RAID, and one with room for volumes (LVM).
    const RAID: Guid = Guid::from_fields(0xA19D880F, 0x05FC, 0x4D3B, [0xA0, 0x06, 0x74, 0x3F, 0x0F, 0x84, 0x91, 0x1E]);
    const LVM: Guid = Guid::from_fields(0xE6D6D379, 0xF507, 0x44C2, [0xA2, 0x3C, 0x23, 0x8F, 0x2A, 0x3D, 0xF9, 0x28]);
    const OTHERS: &str = "Linux can use this disk together with others (RAID or LVM). What is on those can be lost as well.\n";
    let load = Medium::new(VERSION).load(false);
    let mut disks = Vec::new();
    for kind in [RAID, LVM] {
        let mut disk = Contents::new(8 * GIB, 512);
        divide(&mut disk, &[(Guid::EFI_SYSTEM, 100 * MIB, ""), (kind, 4 * GIB, "")]);
        disks.push(disk);
    }
    for kind in [0x8E, 0xFD] {
        let mut older = old_table(false);
        let mut sector = older.sector(0);
        sector[446 + 16 + 4] = kind;
        older.put_sector(0, &sector);
        disks.push(older);
    }
    for (place, disk) in disks.iter().enumerate() {
        let view = look_at(disk);
        assert_eq!(view.systems(), [System::Linux], "{place}");
        assert!(view.losses().unwrap().to_string().starts_with("part of a RAID or LVM of Linux ("), "{place}");
        let words = plan(&view, &wish(Way::Erase), Some(&load), &ours()).unwrap().in_words();
        assert!(all_english(&words[..1]).starts_with("Everything on this disk is erased: "), "{place}");
        assert_eq!(all_english(&words[1..2]), OTHERS, "{place}");
        // Going beside it takes nothing from anybody, and is as good as beside any other.
        if place < 2 {
            assert_eq!(view.closed, None);
            let run = view.largest_free().unwrap();
            let words = all_english(&plan(&view, &wish(Way::Beside(run)), Some(&load), &ours()).unwrap().in_words());
            assert!(!words.contains(OTHERS), "{words}");
        }
    }
    let words = all_english(&plan(&look_at(&linux(16)), &wish(Way::Erase), Some(&load), &ours()).unwrap().in_words());
    assert!(!words.contains(OTHERS), "{words}");
}

#[test]
fn the_size_that_was_chosen_is_the_size_that_is_used() {
    for before in [windows(64, 40, 512), windows(64, 40, 4096)] {
        let mut medium = Medium::new(VERSION);
        let load = medium.load(true);
        let view = look_at(&before);
        let free = view.largest_free().unwrap();
        // The smallest there can be, at the end of the free room, and one that is
        // smaller still.
        let least = least_beside(&view, &wish(Way::Erase), &load);
        let run = Run { first: free.end() - least, sectors: least };
        let less = Run { first: run.first, sectors: least - MIB };
        assert!(matches!(plan(&view, &wish(Way::Beside(less)), Some(&load), &ours()), Err(Obstacle::PieceTooSmall { .. })));
        let plan = plan(&view, &wish(Way::Beside(run)), Some(&load), &ours()).unwrap();
        let mut firmware = Firmware::with_windows();
        let after = installed(&before, &plan, &mut medium, &mut firmware);
        others_are_untouched(&before, &after, true);
        // What was not chosen is still free, in one piece.
        assert!(look_at(&after).free.contains(&Run::between(free.first, run.first)));
        assert_eq!(before.differences(&after, free.first, free.sectors - least), [0u64; 0]);
        assert_eq!(start(&after, Some(&firmware)).as_deref(), Ok(VERSION));
    }
}

#[test]
fn a_whole_disk_whatever_was_on_it() {
    let mut full = Contents::new(8 * GIB, 512);
    scatter(&mut full, 0, 8 * GIB);
    let mut damaged = windows(16, 8, 512);
    mark(&mut damaged, 2, 40, b"!");
    let disks = [
        Contents::new(8 * GIB, 512),
        Contents::new(GIB / 2, 512),
        Contents::new(8 * GIB, 4096),
        full,
        windows(64, 40, 512),
        windows(64, 40, 4096),
        linux(8),
        older_duffos(8),
        old_table(true),
        damaged,
    ];
    for before in disks {
        let mut medium = Medium::new(VERSION);
        let view = look_at(&before);
        let words = Wish { swap: Some(1 << 30), ..wish(Way::Erase) };
        let plan = plan(&view, &words, Some(&medium.load(false)), &ours()).unwrap();
        let mut firmware = Firmware::default();
        let after = installed(&before, &plan, &mut medium, &mut firmware);

        let gpt = gpt::read(&mut after.clone()).unwrap();
        assert!(!gpt.from_backup && gpt.sector_bytes == before.sector_bytes);
        let names: Vec<&str> = gpt.partitions.iter().map(|part| part.name.as_str()).collect();
        let swap = before.sectors >= 8 * GIB;
        assert_eq!(names, if swap { &["EFI System", "DuffOS", "DuffOS swap"][..] } else { &["EFI System", "DuffOS"] });
        // Everything up to the end is used, and nothing overlaps.
        assert_eq!(gpt.partitions[0].first_lba, MIB);
        assert_eq!(gpt.partitions.last().unwrap().last_lba, before.sectors - MIB - 1);
        for pair in gpt.partitions.windows(2) {
            assert_eq!(pair[0].last_lba + 1, pair[1].first_lba);
        }
        has_the_system(&after, 2, &medium, false);
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
        // The firmware finds DuffOS without an entry as well.
        assert_eq!(start(&after, None), Ok(VERSION.into()));

        let view = look_at(&after);
        assert_eq!(view.closed, None);
        assert!(view.can_start(2));
        assert_eq!(view.systems(), look_at(&after).systems());
        if swap {
            assert_eq!(view.part(3).unwrap().content, Content::Swap);
            assert_eq!(view.part(3).unwrap().kind, Kind::DuffOsSwap);
        }
        // Nothing of what was there is left where somebody would look for it.
        assert!(!view.has_windows());
    }
}

/// The names of the pieces of a disk in a picture of it.
fn pieces(stripes: &[Stripe]) -> Vec<String> {
    stripes.iter().map(|stripe| format!("{}{}", if stripe.is_new { "new " } else { "" }, stripe.name)).collect()
}

#[test]
fn a_disk_as_a_picture_shows_it() {
    let view = look_at(&windows(64, 40, 512));
    let stripes = view.stripes();
    assert_eq!(
        pieces(&stripes),
        ["EFI partition", "volume of Windows", "volume of Windows", "free", "volume of Windows", "free"]
    );
    let owners: Vec<Owner> = stripes.iter().map(|stripe| stripe.owner).collect();
    use Owner::{Efi, Nobody, Windows};
    assert_eq!(owners, [Efi, Windows, Windows, Nobody, Windows, Nobody]);
    // Half of the free room for DuffOS.
    let load = Medium::new(VERSION).load(false);
    let mut room = Room::new(view.largest_free().unwrap(), least_beside(&view, &wish(Way::Erase), &load)).unwrap();
    room.go_to(1, 2);
    let after = plan(&view, &wish(Way::Beside(room.run())), Some(&load), &ours()).unwrap().after();
    assert_eq!(
        pieces(&after),
        [
            "EFI partition",
            "volume of Windows",
            "volume of Windows",
            "new DuffOS 0.7.0",
            "free",
            "volume of Windows",
            "free"
        ]
    );
    assert!(after.windows(2).all(|pair| pair[0].run.end() <= pair[1].run.first));
    // Disks that are not divided, or whose table is damaged.
    assert_eq!(pieces(&look_at(&Contents::new(GIB, 512)).stripes()), ["free"]);
    let mut volume = Contents::new(GIB, 512);
    mark(&mut volume, 0, 0, b"\xEB\x52\x90NTFS    ");
    assert_eq!(pieces(&look_at(&volume).stripes()), ["NTFS"]);
    let mut damaged = windows(16, 8, 512);
    for lba in [2, 16 * GIB - 33] {
        mark(&mut damaged, lba, 40, b"!");
    }
    assert_eq!(pieces(&look_at(&damaged).stripes()), ["a damaged partition table"]);
}

#[test]
fn erasing_in_words() {
    let load = Medium::new(VERSION).load(false);
    let view = look_at(&windows(64, 40, 512));
    assert_eq!(
        all_english(&plan(&view, &wish(Way::Erase), Some(&load), &ours()).unwrap().in_words()),
        "Everything on this disk is erased: volume of Windows (40.0 GB), volume of Windows (512 MB), EFI partition (100 MB), 1 more partition.\n\
         A new EFI partition of 200 MB is made for the files that start DuffOS.\n\
         A new partition of 63.8 GB is made for DuffOS 0.7.0 and your files.\n\
         The new DuffOS begins without your files and settings. The language, the keyboard and the time zone are those of this one.\n\
         The computer starts DuffOS first from then on.\n"
    );

    // A disk larger than FAT32 can be, beside one with Windows.
    let empty = look_at(&Contents::new(4096 * GIB, 512));
    let others = [view];
    let words = Wish { others: &others, kind: VolumeKind::Fat32, ..wish(Way::Erase) };
    let large = plan(&empty, &words, Some(&load), &ours()).unwrap();
    assert_eq!(
        all_english(&large.in_words()),
        "This disk is empty, so nothing is lost.\n\
         A new EFI partition of 200 MB is made for the files that start DuffOS.\n\
         A new partition of 2048 GB is made for DuffOS 0.7.0 and your files.\n\
         It gets the file system FAT32, which other systems can read. If the power goes while files are written, more can be lost than with the one DuffOS has of its own.\n\
         2048 GB stay unused, because the volume cannot be larger than 2048 GB.\n\
         The new DuffOS begins without your files and settings. The language, the keyboard and the time zone are those of this one.\n\
         The computer starts DuffOS first from then on.\n\
         At every start you have 5 seconds to choose another system (Windows).\n"
    );
    let after = large.after();
    assert_eq!(pieces(&after), ["new EFI partition", "new DuffOS 0.7.0", "free"]);

    // DuffFS numbers its blocks of 4 KiB with 32 bits, and has one less than
    // there are numbers.
    let empty = look_at(&Contents::new(17 * 1024 * GIB, 512));
    let after = plan(&empty, &wish(Way::Erase), Some(&load), &ours()).unwrap().after();
    assert_eq!(after[1].run.sectors / 8, (1 << 32) - 256);
}

#[test]
fn a_clock_that_windows_shares_is_read_as_windows_sets_it() {
    let has_local_clock = |disk: &Contents, number| {
        let files = files_on(disk, number);
        String::from_utf8_lossy(&files["/system/registry/system.txt"]).contains("\nclock/hardware = local\n")
    };
    let mut medium = Medium::new(VERSION);
    let load = medium.load(false);
    let before = windows(64, 40, 512);
    let after = installed(&before, &beside(&look_at(&before), &load), &mut medium, &mut Firmware::default());
    assert!(has_local_clock(&after, 5));
    let before = linux(8);
    let after = installed(&before, &beside(&look_at(&before), &load), &mut medium, &mut Firmware::default());
    assert!(!has_local_clock(&after, 4));

    // On a disk of its own, with Windows on the other one, and without.
    let empty = Contents::new(8 * GIB, 512);
    let others = [look_at(&windows(64, 40, 512))];
    for (others, is_local) in [(&others[..], true), (&[], false)] {
        let plan = plan(&look_at(&empty), &Wish { others, ..wish(Way::Erase) }, Some(&load), &ours()).unwrap();
        assert_eq!(has_local_clock(&installed(&empty, &plan, &mut medium, &mut Firmware::default()), 2), is_local);
    }
}

/// Not every system has partitions of a kind that is known here. What the
/// firmware starts from the disk says that there is one.
#[test]
fn a_system_that_nobody_knows_can_be_chosen_as_well() {
    const FREEBSD: Guid = Guid::from_fields(0x516E7CBA, 0x6ECF, 0x11D6, [0x8F, 0xF8, 0x00, 0x02, 0x2D, 0x09, 0x71, 0x2B]);
    let mut before = Contents::new(8 * GIB, 512);
    divide(&mut before, &[(Guid::EFI_SYSTEM, 260 * MIB, "efiboot0"), (FREEBSD, 4 * GIB, "ufs0")]);
    let before = fat_volume(before, 1, b"EFISYS     ", &[("EFI/BOOT/BOOTX64.EFI", b"MZ plays loader.efi")]);
    let mut medium = Medium::new(VERSION);
    let plan = beside(&look_at(&before), &medium.load(false));
    let words = all_english(&plan.in_words());
    assert!(words.ends_with("\nAt every start you have 5 seconds to choose another system.\n"), "{words}");
    let after = installed(&before, &plan, &mut medium, &mut Firmware::default());
    let view = look_at(&after);
    let Kind::Efi(efi) = &view.part(1).unwrap().kind else { panic!() };
    assert_eq!(efi.own.as_ref().unwrap().record.as_ref().unwrap().wait(), 5);

    // Nobody else is there: a disk for files, and one that is erased.
    let mut files = Contents::new(8 * GIB, 512);
    divide(&mut files, &[(Guid::BASIC_DATA, 4 * GIB, "Films")]);
    let load = medium.load(false);
    for plan in [beside(&look_at(&files), &load), duffos_setup::plan(&view, &wish(Way::Erase), Some(&load), &ours()).unwrap()] {
        assert!(!all_english(&plan.in_words()).contains("At every start"));
    }
}

#[test]
fn a_second_efi_partition_where_the_first_cannot_be_used() {
    // Marked as not closed, as Linux does it: in the first sector.
    let mut before = windows(64, 40, 512);
    let first = partition(&mut before, 1).first_lba;
    mark(&mut before, first, 65, &[1]);
    let mut medium = Medium::new(VERSION);
    let plan = beside(&look_at(&before), &medium.load(false));
    let words = all_english(&plan.in_words());
    assert!(
        words.contains("The one that is there is left alone: another system has not closed it."),
        "{words}"
    );
    let mut firmware = Firmware::with_windows();
    let after = installed(&before, &plan, &mut medium, &mut firmware);
    others_are_untouched(&before, &after, false);
    // Of one that is damaged and can still be read, not a byte changes either.
    let mut half = windows(64, 40, 512);
    lose_a_file(&mut half, 1, 0);
    let plan = beside(&look_at(&half), &medium.load(false));
    others_are_untouched(&half, &installed(&half, &plan, &mut medium, &mut Firmware::with_windows()), false);

    let new = new_partitions(&before, &after);
    assert_eq!(new.iter().map(|part| part.name.as_str()).collect::<Vec<_>>(), ["EFI System", "DuffOS"]);
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));

    // Where another DuffOS starts from.
    let before = after;
    let mut medium = Medium::new("0.8.0");
    let run = Run { first: 0, sectors: 0 };
    let view = look_at(&before);
    assert!(matches!(
        duffos_setup::plan(&view, &wish(Way::Beside(run)), Some(&medium.load(false)), &ours()),
        Err(Obstacle::NoRoom { .. })
    ));
    let mut smaller = windows(64, 20, 512);
    let first = partition(&mut smaller, 1).first_lba;
    mark(&mut smaller, first, 65, &[1]);
    let view = look_at(&smaller);
    let half = Run { first: view.largest_free().unwrap().first, sectors: 10 * GIB };
    let one = duffos_setup::plan(&view, &wish(Way::Beside(half)), Some(&medium.load(false)), &ours()).unwrap();
    let with_one = installed(&smaller, &one, &mut medium, &mut firmware);
    let two = beside(&look_at(&with_one), &medium.load(false));
    let words = all_english(&two.in_words());
    assert!(words.contains("The one that is there starts another DuffOS."), "{words}");
    let with_two = installed(&with_one, &two, &mut medium, &mut firmware);
    others_are_untouched(&with_one, &with_two, false);
    assert_eq!(look_at(&with_two).systems().len(), 2);
}

#[test]
fn what_is_left_of_a_duffos_that_is_gone_is_replaced() {
    let before = windows(64, 40, 512);
    let mut medium = Medium::new("0.6.5");
    let first = installed(&before, &beside(&look_at(&before), &medium.load(false)), &mut medium, &mut Firmware::default());
    // Somebody has removed the partition, and nothing else.
    let mut table = gpt::Table::read(&mut first.clone()).unwrap();
    table.remove(5).unwrap();
    let mut without = first.clone();
    table.write(&mut without).unwrap();

    let mut medium = Medium::new(VERSION);
    let view = look_at(&without);
    assert_eq!(view.systems(), [duffos_setup::System::Windows]);
    let plan = beside(&view, &medium.load(false));
    let words = all_english(&plan.in_words());
    assert!(words.contains("What is left there of a DuffOS that is not on this computer any more is replaced."), "{words}");
    let mut firmware = Firmware::with_windows();
    let after = installed(&without, &plan, &mut medium, &mut firmware);
    others_are_untouched(&without, &after, true);
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
    let files = files_on(&after, 1);
    let own: Vec<&String> = files.keys().filter(|path| path.starts_with("/efi/duffos/")).collect();
    assert_eq!(own, ["/efi/duffos/bootmgr.efi", "/efi/duffos/kernel-0.7.0.efi", "/efi/duffos/start.txt"]);

    // The volume of the old one is on another disk of the computer: it is not
    // gone.
    let elsewhere = [look_at(&first)];
    let run = view.largest_free().unwrap();
    let load = medium.load(false);
    let plan = duffos_setup::plan(&view, &Wish { others: &elsewhere, ..wish(Way::Beside(run)) }, Some(&load), &ours()).unwrap();
    assert!(all_english(&plan.in_words()).contains("starts another DuffOS"));
}

#[test]
fn why_something_cannot_be_done() {
    let mut medium = Medium::new(VERSION);
    let load = medium.load(false);
    let refused = |disk: &Contents, wish: Wish<'_>, load| match plan(&look_at(disk), &wish, load, &ours()) {
        Err(why) => why,
        Ok(plan) => panic!("{}", all_english(&plan.in_words())),
    };
    let somewhere = Way::Beside(Run { first: MIB, sectors: GIB });

    let small = Contents::new(511 * MIB, 512);
    assert_eq!(
        english(&refused(&small, wish(Way::Erase), Some(&load))),
        "The disk is too small. DuffOS needs 512 MB."
    );
    assert_eq!(refused(&small, wish(Way::Erase), None), Obstacle::NothingToInstall);
    assert_eq!(
        english(&refused(&old_table(true), wish(somewhere), Some(&load))),
        "The disk has a partition table of the older kind (MBR), which DuffOS cannot start from. \
         DuffOS can only be installed on it if everything on it is erased."
    );
    assert_eq!(refused(&small, wish(somewhere), Some(&load)), Obstacle::Closed(Closed::Undivided));

    // Windows has all of the disk but a little.
    let full = windows(64, 63, 512);
    let run = look_at(&full).largest_free().unwrap();
    let why = refused(&full, wish(Way::Beside(run)), Some(&load));
    assert_eq!(why, Obstacle::NoRoom { needed: 512 << 20, largest: 394 << 20 });
    assert!(english(&why).starts_with("DuffOS needs 512 MB that belong to no partition, in one piece, and the largest piece has 394 MB."));

    // Too little of a piece that would be large enough.
    let little = Run { sectors: 400 * MIB, ..look_at(&windows(64, 40, 512)).largest_free().unwrap() };
    assert_eq!(
        english(&refused(&windows(64, 40, 512), wish(Way::Beside(little)), Some(&load))),
        "DuffOS needs 512 MB, and that part of the disk has 400 MB. There is a larger one."
    );

    // A place that is not free, not on a mebibyte, or in use.
    let disk = windows(64, 40, 512);
    let free = look_at(&disk).largest_free().unwrap();
    for run in [
        Run { first: free.first - MIB, sectors: GIB },
        Run { first: free.first + 1, sectors: GIB },
        Run { first: free.first, sectors: GIB + 1 },
        Run { first: free.first, sectors: free.sectors + MIB },
    ] {
        assert_eq!(refused(&disk, wish(Way::Beside(run)), Some(&load)), Obstacle::NotFree, "{run:?}");
    }
    let used = [Run { first: 5000, sectors: 1 }];
    assert_eq!(refused(&disk, Wish { in_use: &used, ..wish(Way::Erase) }, Some(&load)), Obstacle::InUse);
    // Beside it can go, but not to the EFI partition that is in use.
    let plan = plan(&look_at(&disk), &Wish { in_use: &used, ..wish(Way::Beside(free)) }, Some(&load), &ours()).unwrap();
    assert!(all_english(&plan.in_words()).contains("The one that is there is in use."));

    // What does not fit into the volume, and what cannot be made here.
    let huge = duffos_setup::Load { largest: ("/Home/film.mkv".into(), 5 << 30), ..load.clone() };
    let on_fat32 = Wish { kind: VolumeKind::Fat32, ..wish(Way::Beside(free)) };
    assert_eq!(
        english(&refused(&disk, on_fat32, Some(&huge))),
        "/Home/film.mkv is larger than 4 GB, which the new volume cannot hold."
    );
    assert!(duffos_setup::plan(&look_at(&disk), &wish(Way::Beside(free)), Some(&huge), &ours()).is_ok());
    let named = duffos_setup::Load { longest: ("/Home/a letter".into(), 256), ..load.clone() };
    assert_eq!(
        english(&refused(&disk, wish(Way::Beside(free)), Some(&named))),
        "The name of /Home/a letter is too long for the new volume. Give it a shorter one, or choose FAT32."
    );
    assert!(duffos_setup::plan(&look_at(&disk), &on_fat32, Some(&named), &ours()).is_ok());
    let misnamed = duffos_setup::Load { misnamed: Some("/Home/ a".into()), ..load.clone() };
    assert_eq!(
        english(&refused(&disk, wish(Way::Beside(free)), Some(&misnamed))),
        "DuffOS cannot copy /Home/ a: another system has given it a name that DuffOS does not allow. Give it another one."
    );
    let overfull = duffos_setup::Load { overfull: Some("/Home/Pictures".into()), ..load.clone() };
    assert_eq!(
        english(&refused(&disk, on_fat32, Some(&overfull))),
        "There is more in /Home/Pictures than a folder can have with FAT32. Move a part of it to another folder, or do not choose FAT32."
    );
    let just_fits = duffos_setup::Load { longest: ("/Home/a letter".into(), 255), ..load.clone() };
    assert!(duffos_setup::plan(&look_at(&disk), &wish(Way::Beside(free)), Some(&just_fits), &ours()).is_ok());
    let large = duffos_setup::Load { boot: 40 << 20, ..load.clone() };
    let plan = duffos_setup::plan(&look_at(&disk), &wish(Way::Beside(free)), Some(&large), &ours()).unwrap();
    assert!(all_english(&plan.in_words()).contains("is left alone: only 98.5 MB are free on it."), "{}", all_english(&plan.in_words()));
    let much = duffos_setup::Load { bytes: 100 << 30, ..load.clone() };
    assert!(matches!(refused(&disk, wish(Way::Beside(free)), Some(&much)), Obstacle::NoRoom { .. }));
    assert!(matches!(refused(&disk, wish(Way::Erase), Some(&much)), Obstacle::DiskTooSmall(_)));
    assert_eq!(duffos_setup::plan(&look_at(&disk), &wish(Way::Erase), Some(&load), &OnlyFat32(ours())), Err(Obstacle::NoSuchVolume));
}

#[test]
fn a_disk_that_has_changed_since_is_refused() {
    let before = windows(64, 40, 512);
    let mut medium = Medium::new(VERSION);
    let load = medium.load(false);
    let beside = beside(&look_at(&before), &load);
    let erase = plan(&look_at(&before), &wish(Way::Erase), Some(&load), &ours()).unwrap();

    let mut partitioned = before.clone();
    let mut table = gpt::Table::read(&mut partitioned).unwrap();
    let free = look_at(&before).largest_free().unwrap();
    let new = GptPartition {
        number: 0,
        type_guid: Guid::BASIC_DATA,
        unique_guid: guid(0x77),
        first_lba: free.first,
        last_lba: free.first + GIB - 1,
        name: "Basic data partition".into(),
    };
    table.add(&new).unwrap();
    table.write(&mut partitioned).unwrap();
    let written_to = fat_volume(before.clone(), 1, b"SYSTEM     ", &WINDOWS_FILES[..3]);
    for changed in [partitioned, written_to, linux(64), Contents::new(64 * GIB, 512)] {
        for plan in [&beside, &erase] {
            let mut disk = Recorder::new(changed.clone());
            let failed = install_on(&mut disk, plan, &mut medium, &mut Firmware::default()).unwrap_err();
            assert_eq!(failed, Failed { why: Why::Changed, left: Left::Untouched, repaired: None });
            assert_eq!((disk.writes(), disk.flushes()), (0, 0));
            assert_eq!(failed.to_string(), "The disk has changed since the plan was made. Nothing on the disk was changed.");
        }
    }
}

#[test]
fn a_medium_that_cannot_be_read() {
    let before = windows(64, 40, 512);
    let mut medium = Medium::new(VERSION);
    let plan = beside(&look_at(&before), &medium.load(false));

    // The boot files are read before anything is written, everything else after
    // that.
    for (path, left) in [
        ("/System/Versions/0.7.0/kernel.efi", Left::Untouched),
        ("/System/Apps/files.app", Left::NothingLost),
        ("/docs/shell.txt", Left::NothingLost),
    ] {
        medium.broken = Some((path.into(), 0));
        let mut disk = Recorder::new(before.clone());
        let mut firmware = Firmware::with_windows();
        let failed = install_on(&mut disk, &plan, &mut medium, &mut firmware).unwrap_err();
        assert_eq!(failed.left, left, "{path}");
        assert!(failed.to_string().contains(&format!("{path} cannot be read: disk error (device reported an error).")), "{failed}");
        others_are_untouched(&before, &disk.contents, false);
        assert_eq!(new_partitions(&before, &disk.contents), []);
        assert_eq!(firmware.variables, Firmware::with_windows().variables);
        // And once more, with a medium that can be read.
        medium.broken = None;
        let plan = beside(&look_at(&disk.contents), &medium.load(false));
        let after = installed(&disk.contents, &plan, &mut medium, &mut firmware);
        assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
    }

    // Nothing to install from at all.
    let mut nothing = Medium::new(VERSION);
    nothing.files.insert("/System/Versions/0.7.0/bootmgr.efi".into(), b"no program".to_vec());
    let why = survey(&mut nothing, VERSION, false).unwrap_err();
    assert_eq!(english(&why), "/System/Versions/0.7.0/bootmgr.efi is not a program that can start the computer");
    let why = survey(&mut nothing, "0.9.0", false).unwrap_err();
    assert!(english(&why).starts_with("/System/Versions/0.9.0/kernel.efi cannot be read: "), "{why:?}");
}

#[test]
fn a_boot_file_that_is_damaged_is_not_installed() {
    let mut medium = Medium::new(VERSION);
    let file = |name: &str| version_file(VERSION, name);
    let mut sums = Sums::default();
    for name in [KERNEL_FILE, MANAGER_FILE] {
        sums.add(name, &medium.files[&file(name)]);
    }
    medium.files.insert(file(SUMS_FILE), sums.text().into_bytes());
    assert!(survey(&mut medium, VERSION, false).is_ok());
    for (name, wrong) in [(KERNEL_FILE, 3), (MANAGER_FILE, 3), (SUMS_FILE, 64)] {
        let before = medium.files[&file(name)].clone();
        medium.files.get_mut(&file(name)).unwrap()[wrong] ^= 1;
        let why = survey(&mut medium, VERSION, false).unwrap_err();
        assert_eq!(english(&why), format!("{} is damaged", file(name)));
        medium.files.insert(file(name), before);
    }
}

/// A folder that is in itself, as a damaged volume can have it, is given up and
/// not followed until there is no memory left.
#[test]
fn a_folder_without_an_end_is_an_error() {
    struct Circle(Medium);
    impl duffos_setup::Source for Circle {
        fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError> {
            if folder.ends_with("/again") {
                return Ok(vec![Metadata { name: "again".into(), is_dir: true, size: 0, modified: None }]);
            }
            duffos_setup::Source::list(&mut self.0, folder)
        }
        fn read(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, FsError> {
            duffos_setup::Source::read(&mut self.0, path, at, into)
        }
    }
    let mut medium = Medium::new(VERSION);
    medium.empty.push("/System/Fonts/again".into());
    let why = survey(&mut Circle(medium), VERSION, false).unwrap_err();
    assert!(matches!(&why, duffos_setup::NoLoad::Unread(_, FsError::NameTooLong)), "{why:?}");
}

#[test]
fn a_firmware_that_takes_no_entry_does_not_stop_anything() {
    let before = windows(64, 40, 512);
    let mut medium = Medium::new(VERSION);
    let plan = beside(&look_at(&before), &medium.load(false));
    let mut disk = Recorder::new(before.clone());
    let mut firmware = Firmware { refuses: true, ..Firmware::with_windows() };
    let done = install_on(&mut disk, &plan, &mut medium, &mut firmware).unwrap();
    assert_eq!(
        all_english(&done.in_words()),
        "DuffOS is on this disk now.\n\
         The firmware did not take the entry that starts DuffOS: it refused to change Boot0001 (WRITE_PROTECTED).\n\
         If the computer does not start DuffOS by itself, choose \"Boot from file\" in the setup of the computer: \\EFI\\DUFFOS\\bootmgr.efi\n"
    );
    // The boot manager makes the entry when it runs.
    let view = look_at(&disk.contents);
    let Kind::Efi(efi) = &view.part(1).unwrap().kind else { panic!() };
    assert!(efi.own.as_ref().unwrap().record.as_ref().unwrap().is_entry_wanted());
    assert!(view.can_start(5));

    // The same without a way to the firmware.
    let mut disk = Recorder::new(before);
    let (mut volumes, mut random) = (ours(), || [0x5A; 16]);
    let mut tools = Tools { volumes: &mut volumes, random: &mut random, lock: None, firmware: None, say: &mut |_, _, _| {}, stop: &mut || false };
    let done = duffos_setup::install(&mut disk, &plan, &mut medium, &mut tools).unwrap();
    assert_eq!(done.entry, Entry::NotOffered);
}

#[test]
fn entries_for_a_duffos_that_was_erased_are_taken_away() {
    let mut medium = Medium::new("0.6.5");
    let load = medium.load(false);
    let empty = Contents::new(8 * GIB, 512);
    let mut firmware = Firmware::with_windows();
    let first = plan(&look_at(&empty), &wish(Way::Erase), Some(&load), &ours()).unwrap();
    let old = installed(&empty, &first, &mut medium, &mut firmware);
    let mut medium = Medium::new(VERSION);
    let second = plan(&look_at(&old), &wish(Way::Erase), Some(&medium.load(false)), &ours()).unwrap();
    let mut disk = Recorder::new(old);
    let (mut volumes, mut rng) = (ours(), Rng::new(3));
    let mut random = || rng.bytes(16).try_into().unwrap();
    let mut tools = Tools { volumes: &mut volumes, random: &mut random, lock: None, firmware: Some(&mut firmware), say: &mut |_, _, _| {}, stop: &mut || false };
    duffos_setup::install(&mut disk, &second, &mut medium, &mut tools).unwrap();
    let names: Vec<String> = firmware.entries().into_iter().map(|entry| entry.description).collect();
    assert_eq!(names, ["DuffOS", "Windows Boot Manager"]);
    assert_eq!(start(&disk.contents, Some(&firmware)), Ok(VERSION.into()));
}

#[test]
fn identifiers_that_are_not_random_are_refused() {
    let before = Contents::new(8 * GIB, 512);
    let mut medium = Medium::new(VERSION);
    let plan = plan(&look_at(&before), &wish(Way::Erase), Some(&medium.load(false)), &ours()).unwrap();
    for number in [0, 0x5A] {
        let mut disk = Recorder::new(before.clone());
        let (mut volumes, mut random) = (ours(), || [number; 16]);
        let mut tools = Tools { volumes: &mut volumes, random: &mut random, lock: None, firmware: None, say: &mut |_, _, _| {}, stop: &mut || false };
        let failed = duffos_setup::install(&mut disk, &plan, &mut medium, &mut tools).unwrap_err();
        assert_eq!((failed, disk.writes()), (Failed { why: Why::NoRandom, left: Left::Untouched, repaired: None }, 0));
    }
}

#[test]
fn a_disk_that_gives_back_something_else_is_not_trusted() {
    /// Changes one bit in every sector with a certain text.
    struct Forgetful(Contents);
    impl BlockDevice for Forgetful {
        fn sector_count(&self) -> u64 {
            self.0.sectors
        }
        fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
            self.0.read(lba, buffer)
        }
        fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
            let mut data = data.to_vec();
            if let Some(at) = data.windows(22).position(|text| text == b"the Notepad of 0.7.0\0\0") {
                data[at] ^= 1;
            }
            self.0.write(lba, &data)
        }
        fn flush(&mut self) -> Result<(), BlockError> {
            Ok(())
        }
    }
    let before = windows(64, 40, 512);
    let mut medium = Medium::new(VERSION);
    let plan = beside(&look_at(&before), &medium.load(false));
    let mut disk = Forgetful(before.clone());
    let (mut volumes, mut rng) = (ours(), Rng::new(1));
    let mut random = || rng.bytes(16).try_into().unwrap();
    let mut tools = Tools { volumes: &mut volumes, random: &mut random, lock: None, firmware: None, say: &mut |_, _, _| {}, stop: &mut || false };
    let failed = duffos_setup::install(&mut disk, &plan, &mut medium, &mut tools).unwrap_err();
    assert_eq!(failed, Failed { why: Why::Differs("/System/Apps/notepad.app".into()), left: Left::NothingLost, repaired: None });
    others_are_untouched(&before, &disk.0, false);
}

#[test]
fn a_real_volume_is_a_source_too() {
    let mut volume = volume_of(&Medium::new(VERSION), 128 * MIB);
    let load = survey(&mut volume, VERSION, true).unwrap();
    assert_eq!(load, Medium::new(VERSION).load(true));
    let before = windows(64, 40, 512);
    let mut disk = Recorder::new(before.clone());
    let mut firmware = Firmware::with_windows();
    install_on(&mut disk, &beside(&look_at(&before), &load), &mut volume, &mut firmware).unwrap();
    has_the_system(&disk.contents, 5, &Medium::new(VERSION), true);
}

/// FAT32 has room for 255 characters in a name, and DuffFS for 255 bytes. What does not fit
/// is known before the disk is erased for it.
#[test]
fn names_that_the_new_volume_cannot_hold_are_found_before_anything_is_erased() {
    let empty = Contents::new(8 * GIB, 512);
    let with_letters = |letters: usize| format!("/Home/{}.txt", "\u{438}".repeat(letters));
    let mut medium = Medium::new(VERSION);
    let fits = format!("/Home/{}.text", "\u{438}".repeat(125));
    medium.files.insert(fits.clone(), b"mine".to_vec());
    let erase = |kind| Wish { kind, ..wish(Way::Erase) };
    let new = plan(&look_at(&empty), &erase(VolumeKind::Duff), Some(&medium.load(true)), &ours()).unwrap();
    let disk = installed(&empty, &new, &mut medium, &mut Firmware::default());
    assert_eq!(files_on(&disk, 2)[&fits.to_lowercase()], b"mine");

    // It is not the longest path that counts, and a folder has a name as well.
    medium.files.insert(format!("/Home/{0}/{0}/{0}/letter.txt", "a".repeat(200)), b"mine".to_vec());
    for too_long in [with_letters(126), format!("{}/letter.txt", with_letters(200))] {
        let mut medium = Medium { files: medium.files.clone(), empty: medium.empty.clone(), broken: None, has_owners: true };
        medium.files.insert(too_long.clone(), b"mine".to_vec());
        let load = medium.load(true);
        let refused = plan(&look_at(&empty), &erase(VolumeKind::Duff), Some(&load), &ours());
        let named = too_long.strip_suffix("/letter.txt").unwrap_or(&too_long);
        assert_eq!(refused, Err(Obstacle::NameTooLong(named.into())));
        let new = plan(&look_at(&empty), &erase(VolumeKind::Fat32), Some(&load), &ours()).unwrap();
        let disk = installed(&empty, &new, &mut medium, &mut Firmware::default());
        assert_eq!(files_on(&disk, 2)[&too_long.to_lowercase()], b"mine");
        // Without what people have there is nothing with such a name.
        assert!(plan(&look_at(&empty), &erase(VolumeKind::Duff), Some(&medium.load(false)), &ours()).is_ok());
    }
}

/// Other systems put names on a volume with FAT32 that this one gives to nothing. It reads
/// such a file, and writes none.
#[test]
fn names_that_no_new_volume_takes_are_found_before_anything_is_erased() {
    let empty = Contents::new(8 * GIB, 512);
    for (file, named) in [("/Home/ letter.txt", "/Home/ letter.txt"), ("/Home/ mine/letter.txt", "/Home/ mine")] {
        let mut medium = Medium::new(VERSION);
        medium.files.insert(file.into(), b"mine".to_vec());
        let load = medium.load(true);
        for kind in [VolumeKind::Duff, VolumeKind::Fat32] {
            let refused = plan(&look_at(&empty), &Wish { kind, ..wish(Way::Erase) }, Some(&load), &ours());
            assert_eq!(refused, Err(Obstacle::Misnamed(named.into())), "{kind:?}");
        }
        assert!(plan(&look_at(&empty), &wish(Way::Erase), Some(&medium.load(false)), &ours()).is_ok());
        // What becomes of the disk if nobody asks.
        let unasked = duffos_setup::Load { misnamed: None, ..load };
        let unasked = plan(&look_at(&empty), &wish(Way::Erase), Some(&unasked), &ours()).unwrap();
        let failed = install_on(&mut Recorder::new(empty.clone()), &unasked, &mut medium, &mut Firmware::default()).unwrap_err();
        assert_eq!((failed.why, failed.left), (Why::To(named.into(), FsError::InvalidName), Left::Erased));
    }
}

/// A folder has no end on DuffFS, and one on FAT32: three entries for each of these names,
/// and 65,536 of them at most.
#[test]
fn a_folder_that_is_too_full_for_fat32_is_found_before_anything_is_erased() {
    let empty = Contents::new(64 * GIB, 512);
    let on_fat32 = Wish { kind: VolumeKind::Fat32, ..wish(Way::Erase) };
    let mut medium = Medium::new(VERSION);
    // As many again elsewhere are in nobody's way.
    for (folder, count) in [("2025", 21_844), ("2026", 21_844)] {
        for number in 0..count {
            medium.files.insert(format!("/Home/Pictures/{folder}/IMG_20261224_{number:06}.jpg"), Vec::new());
        }
    }
    assert!(plan(&look_at(&empty), &on_fat32, Some(&medium.load(true)), &ours()).is_ok());
    medium.files.insert("/Home/Pictures/2026/IMG_20261225_000000.jpg".into(), Vec::new());
    let load = medium.load(true);
    let refused = plan(&look_at(&empty), &on_fat32, Some(&load), &ours());
    assert_eq!(refused, Err(Obstacle::Overfull("/Home/Pictures/2026".into())));
    assert!(plan(&look_at(&empty), &wish(Way::Erase), Some(&load), &ours()).is_ok());
}

/// How many files a volume with DuffFS can have is settled when it is made. A disk that is
/// large enough for the plan has room for all of them, however small they are.
#[test]
fn very_many_small_files_go_onto_the_smallest_disk_that_the_plan_takes() {
    const FILES: usize = 100_000;
    let mut medium = Medium::new(VERSION);
    for number in 0..FILES {
        medium.files.insert(format!("/Home/{}/{number}.txt", number / 1000), Vec::new());
    }
    let load = medium.load(true);
    let refused = plan(&look_at(&Contents::new(6 * GIB, 512)), &wish(Way::Erase), Some(&load), &ours());
    let Err(Obstacle::DiskTooSmall(needed)) = refused else { panic!("{refused:?}") };
    let smallest = Contents::new(needed / 512, 512);
    let new = plan(&look_at(&smallest), &wish(Way::Erase), Some(&load), &ours()).unwrap();
    let disk = installed(&smallest, &new, &mut medium, &mut Firmware::default());
    let mut disk = disk.clone();
    let part = partition(&mut disk, 2);
    let mut root = mounted(&mut disk, &part).unwrap();
    assert_eq!(root.list("/Home/99").unwrap().len(), 1000);
    root.write("/Home/one more.txt", b"mine", duffos_fs::WriteMode::Replace).unwrap();
    // On FAT32 the clusters decide, and those are fewer.
    let on_fat32 = Wish { kind: VolumeKind::Fat32, ..wish(Way::Erase) };
    assert!(plan(&look_at(&Contents::new(7 * GIB, 512)), &on_fat32, Some(&load), &ours()).is_ok());
}

/// A system that does not have DuffFS, for these tests.
pub struct OnlyFat32(pub SystemVolumes);

impl Volumes for OnlyFat32 {
    fn clock(&self) -> Clock {
        self.0.clock()
    }
    fn partition_type(&self, kind: VolumeKind) -> Option<Guid> {
        self.0.partition_type(kind).filter(|_| kind == VolumeKind::Fat32)
    }
    fn make(&mut self, disk: &mut dyn BlockDevice, new: &NewVolume, say: &mut dyn FnMut(u64, u64)) -> Result<(), FsError> {
        self.0.make(disk, new, say)
    }
    fn mend(&mut self, volume: &mut dyn FileSystem) -> Result<Findings, FsError> {
        self.0.mend(volume)
    }
    fn open<'a>(&mut self, disk: Box<dyn BlockDevice + 'a>, kind: VolumeKind) -> Result<Box<dyn FileSystem + 'a>, FsError> {
        if kind != VolumeKind::Fat32 {
            return Err(FsError::Unsupported(duffos_fs::words::FORMAT_NOT_READ));
        }
        self.0.open(disk, kind)
    }
}

#[test]
fn the_volume_is_of_the_kind_that_was_wished_and_a_repair_leaves_it_so() {
    let before = windows(64, 40, 512);
    let mut medium = Medium::new(VERSION);
    let load = medium.load(true);
    for (kind, type_guid, content) in [
        (VolumeKind::Fat32, Guid::BASIC_DATA, Content::Fat32),
        (VolumeKind::Duff, Guid::DUFFOS_DATA, Content::Duff),
    ] {
        let mut firmware = Firmware::with_windows();
        let plan_for_it = beside_on(&look_at(&before), &load, kind);
        // Whoever has chosen the other one reads what that means.
        let is_said = plan_for_it.in_words().iter().any(|words| words.to_string().starts_with("It gets the file system FAT32, "));
        assert_eq!(is_said, kind == VolumeKind::Fat32);
        let after = installed(&before, &plan_for_it, &mut medium, &mut firmware);
        let is_there = |disk: &Contents, firmware: &Firmware| {
            others_are_untouched(&before, disk, true);
            has_the_system(disk, 5, &Medium::new(VERSION), true);
            assert_eq!(start(disk, Some(firmware)), Ok(VERSION.into()));
            let part = partition(&mut disk.clone(), 5);
            assert_eq!((part.name.as_str(), part.type_guid), ("DuffOS", type_guid));
            let view = look_at(disk);
            let part = view.part(5).unwrap();
            assert_eq!((part.content, part.in_words().to_string()), (content, "DuffOS 0.7.0 (23.0 GB)".into()));
            assert!(view.can_start(5));
            // Versions from before DuffFS are not to start with a volume that has it.
            let record = String::from_utf8(files_on(disk, 1)["/efi/duffos/start.txt"].clone()).unwrap();
            let oldest = if kind == VolumeKind::Duff { "\noldest = 0.7.0\n" } else { "\noldest =\n" };
            assert!(record.contains(oldest), "{record}");
        };
        is_there(&after, &firmware);

        // The wish of whoever repairs is for a new one.
        let mut damaged = after.clone();
        change(&mut damaged, 5, |root| root.remove("/System/Apps/files.app").unwrap());
        change(&mut damaged, 1, |efi| efi.remove(duffos_boot::volume::BOOT_MANAGER).unwrap());
        let other = if kind == VolumeKind::Duff { VolumeKind::Fat32 } else { VolumeKind::Duff };
        let mend = plan(&look_at(&damaged), &Wish { kind: other, ..wish(Way::Repair(5)) }, Some(&load), &ours()).unwrap();
        is_there(&installed(&damaged, &mend, &mut medium, &mut firmware), &firmware);
    }

    // Whoever has no such file system sees the partition and leaves it alone.
    let after = installed(&before, &beside(&look_at(&before), &load), &mut medium, &mut Firmware::with_windows());
    let view = look(&mut after.clone(), &mut OnlyFat32(ours())).unwrap();
    let Kind::DuffOs(root) = &view.part(5).unwrap().kind else { panic!() };
    assert!(root.trouble.is_some());
    let refused = plan(&view, &wish(Way::Repair(5)), Some(&load), &OnlyFat32(ours()));
    assert!(matches!(refused, Err(Obstacle::Damaged(Some(VolumeKind::Duff), _))), "{refused:?}");
}

/// Whose a file on the volume of the system is.
fn access_on(disk: &Contents, number: u32, path: &str) -> Option<Access> {
    let mut disk = disk.clone();
    let part = partition(&mut disk, number);
    let mut root = mounted(&mut disk, &part).unwrap();
    root.access(path).ok()
}

/// What one person has is not open to the others after it was copied, and it is
/// still that person's.
#[test]
fn files_stay_with_whom_they_belong_to() {
    let empty = Contents::new(8 * GIB, 512);
    let mut medium = Medium::new(VERSION);
    let load = medium.load(true);
    let new = plan(&look_at(&empty), &wish(Way::Erase), Some(&load), &ours()).unwrap();
    let mut disk = installed(&empty, &new, &mut medium, &mut Firmware::default());
    let of = |path: &str| duffos_setup::Source::access(&mut Medium::new(VERSION), path);
    for path in medium.copied(true).into_iter().chain(["/Home", "/Home/Documents", "/System/Users/anna", "/System"]) {
        assert_eq!(access_on(&disk, 2, path), of(path), "{path}");
    }
    assert_eq!(access_on(&disk, 2, "/Home/Pictures/cat.bmp"), Some(Access { owner: 1, mode: 3 }));

    // The same for a file that a repair puts back.
    change(&mut disk, 2, |root| root.remove("/System/Apps/files.app").unwrap());
    let mend = repair(&disk, 2, Some(&load)).unwrap();
    let disk = installed(&disk, &mend, &mut medium, &mut Firmware::default());
    assert_eq!(access_on(&disk, 2, "/System/Apps/files.app"), of("/System/Apps/files.app"));
}

/// A medium with FAT32 does not say whose anything is. What the system is made of is the
/// system's all the same, and the rest has its rights from the folder it is put into.
#[test]
fn a_medium_that_knows_no_owners_leaves_the_system_its_own() {
    let empty = Contents::new(8 * GIB, 512);
    let mut medium = Medium { has_owners: false, ..Medium::new(VERSION) };
    let new = plan(&look_at(&empty), &wish(Way::Erase), Some(&medium.load(true)), &ours()).unwrap();
    let disk = installed(&empty, &new, &mut medium, &mut Firmware::default());
    let of_the_system = Access { owner: 0, mode: 7 };
    assert_eq!(on_a_new_system("/System"), Some(of_the_system));
    let of_the_disk = access_on(&disk, 2, "/").unwrap();
    assert_ne!(of_the_disk, of_the_system);
    for path in medium.copied(true).into_iter().chain(["/Home", "/Home/Documents", "/System/Users/anna", "/System"]) {
        let is_of_the_system = ["/System", "/Apps"].iter().any(|folder| path.starts_with(folder));
        let expected = if is_of_the_system { of_the_system } else { of_the_disk };
        assert_eq!(access_on(&disk, 2, path), Some(expected), "{path}");
    }
}

#[test]
fn a_disk_that_is_taken_out() {
    let before = windows(64, 40, 512);
    let mut medium = Medium::new(VERSION);
    let plan = beside(&look_at(&before), &medium.load(false));
    let mut disk = Recorder::failing(before, Fails::Removed(10));
    let failed = install_on(&mut disk, &plan, &mut medium, &mut Firmware::default()).unwrap_err();
    assert!(matches!(failed.why, Why::Disk { error: BlockError::Removed, .. }), "{failed}");
    let text = failed.to_string();
    assert!(text.starts_with("The disk failed at sector ") && text.contains(": device is no longer connected. Nothing that was on the disk is lost."), "{text}");
}

/// Writes disks to files, for tools that have nothing to do with DuffOS:
/// `sgdisk -v`, `fsck.vfat -n`, or a virtual machine. `sgdisk` takes the sectors
/// of a file for 512 bytes: it finds no table on the ones with 4096, and nothing
/// wrong with that. They need `losetup --sector-size 4096` first.
#[test]
#[ignore = "for a person; the folder goes into DUFFOS_SETUP_IMAGES"]
fn images_for_other_tools() {
    let folder = std::path::PathBuf::from(std::env::var("DUFFOS_SETUP_IMAGES").expect("DUFFOS_SETUP_IMAGES names a folder"));
    let mut medium = Medium::new(VERSION);
    let load = medium.load(false);
    for (name, before) in [("windows", windows(16, 14, 512)), ("windows-4096", windows(16, 14, 4096)), ("linux", linux(8))] {
        let view = look_at(&before);
        before.save(&folder.join(format!("{name}-before.img"))).unwrap();
        let wish = Wish { swap: Some(1 << 30), ..wish(Way::Erase) };
        for (way, plan) in [("beside", beside(&view, &load)), ("erased", plan(&view, &wish, Some(&load), &ours()).unwrap())] {
            let after = installed(&before, &plan, &mut medium, &mut Firmware::with_windows());
            after.save(&folder.join(format!("{name}-{way}.img"))).unwrap();
            if way == "erased" {
                let mut damaged = after;
                let efi = partition(&mut damaged, 1).first_lba;
                (0..64).for_each(|lba| damaged.put_sector(efi + lba, &[0xEE; 512]));
                let plan = repair(&damaged, 2, None).unwrap();
                let anew = installed(&damaged, &plan, &mut medium, &mut Firmware::default());
                anew.save(&folder.join(format!("{name}-anew.img"))).unwrap();
            }
        }
    }
}

/// Installs beside what is on a disk that other tools have made, and saves what
/// comes out as `after.img` in the folder for the images.
#[test]
#[ignore = "for a person; DUFFOS_SETUP_DISK names a file with a disk, DUFFOS_SETUP_IMAGES a folder"]
fn a_disk_that_other_tools_have_made() {
    let path = |name: &str| std::path::PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set")));
    let before = Contents::load(&path("DUFFOS_SETUP_DISK")).unwrap();
    let view = look_at(&before);
    println!("{}", view.in_words());
    let mut medium = Medium::new(VERSION);
    let plan = beside(&view, &medium.load(false));
    print!("{}", all_english(&plan.in_words()));
    let mut firmware = Firmware::default();
    let after = installed(&before, &plan, &mut medium, &mut firmware);
    others_are_untouched(&before, &after, true);
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));
    after.save(&path("DUFFOS_SETUP_IMAGES").join("after.img")).unwrap();
}

/// A system on which people go on working while it is copied: this happens when a piece
/// of a file is read that begins at a certain byte or behind it.
struct Busy<F: FnMut(&mut Medium)> {
    medium: Medium,
    path: &'static str,
    at: u64,
    then: F,
}

impl<F: FnMut(&mut Medium)> duffos_setup::Source for Busy<F> {
    fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError> {
        duffos_setup::Source::list(&mut self.medium, folder)
    }

    fn read(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, FsError> {
        if path == self.path && at >= self.at {
            (self.then)(&mut self.medium);
        }
        duffos_setup::Source::read(&mut self.medium, path, at, into)
    }
}

const FILM: &str = "/Home/film.mov";

#[test]
fn a_large_file_can_be_stopped_and_shows_how_far_it_is() {
    const SIZE: u64 = 5 << 20;
    let mut medium = Medium::new(VERSION);
    medium.files.insert(FILM.into(), Rng::new(4).bytes(SIZE as usize));
    let load = medium.load(true);
    let before = windows(64, 40, 512);
    let plan = beside(&look_at(&before), &load);
    // How far it was each time it asked whether to go on, for one step.
    let run = |stop_at: Option<(Step, u64)>| {
        let (seen, now) = (RefCell::new(Vec::new()), Cell::new((Step::Prepare, 0)));
        let (mut volumes, mut rng) = (ours(), Rng::new(1));
        let mut random = || rng.bytes(16).try_into().unwrap();
        let mut tools = Tools {
            volumes: &mut volumes,
            random: &mut random,
            lock: None,
            firmware: None,
            say: &mut |step, done, all| {
                assert!(done <= all);
                now.set((step, done));
            },
            stop: &mut || {
                seen.borrow_mut().push(now.get());
                stop_at.is_some_and(|(step, done)| now.get().0 == step && now.get().1 >= done)
            },
        };
        let result = duffos_setup::install(&mut Recorder::new(before.clone()), &plan, &mut medium.clone(), &mut tools);
        (result, seen.into_inner())
    };
    let (done, seen) = run(None);
    assert_eq!(done.unwrap().files, load.files);
    for step in [Step::Copy, Step::Compare] {
        let of_step: Vec<u64> = seen.iter().filter(|(now, _)| *now == step).map(|(_, done)| *done).collect();
        assert!(of_step.is_sorted(), "{step:?}: {of_step:?}");
        // No more than two pieces lie between two questions.
        assert!(of_step.windows(2).all(|pair| pair[1] - pair[0] <= 512 * 1024), "{step:?}: {of_step:?}");
        // Somebody who stops in the middle of it does not wait for the rest.
        let half = SIZE / 2;
        let (stopped, seen) = run(Some((step, half)));
        assert_eq!(stopped, Err(Failed { why: Why::Stopped, left: Left::NothingLost, repaired: None }));
        let last = *seen.last().unwrap();
        assert!(last.0 == step && last.1 < half + 512 * 1024, "{step:?}: {last:?}");
    }
}

#[test]
fn a_file_that_somebody_removes_or_makes_longer_meanwhile() {
    let mut medium = Medium::new(VERSION);
    medium.files.insert(FILM.into(), Rng::new(4).bytes(1 << 20));
    let load = medium.load(true);
    let before = windows(64, 40, 512);
    let plan = beside(&look_at(&before), &load);
    // It is removed when half of it is copied, and that half goes as well.
    let mut busy = Busy { medium: medium.clone(), path: FILM, at: 512 * 1024, then: |medium| drop(medium.files.remove(FILM)) };
    let after = installed_from(&before, &plan, &mut busy);
    let found = files_on(&after, 5);
    assert!(!found.contains_key("/home/film.mov") && found.contains_key("/home/pictures/cat.bmp"));
    // It grows while it is copied: what is there is what was read.
    let longer = |medium: &mut Medium| {
        let film = medium.files.get_mut(FILM).unwrap();
        if film.len() < 3 << 20 {
            film.extend([7; 300_000]);
        }
    };
    let mut busy = Busy { medium, path: FILM, at: 512 * 1024, then: longer };
    let after = installed_from(&before, &plan, &mut busy);
    assert_eq!(files_on(&after, 5)["/home/film.mov"], busy.medium.files[FILM]);
}

/// The disk after an installation from something that is not a [`Medium`].
fn installed_from(before: &Contents, plan: &duffos_setup::Plan, source: &mut dyn duffos_setup::Source) -> Contents {
    let mut disk = Recorder::new(before.clone());
    install_on(&mut disk, plan, source, &mut Firmware::with_windows()).unwrap();
    disk.contents
}

#[test]
fn somebody_who_changes_their_mind() {
    let mut medium = Medium::new(VERSION);
    let load = medium.load(false);
    let (before, empty) = (windows(64, 40, 512), windows(64, 40, 512));
    let view = look_at(&before);
    let run = view.largest_free().unwrap();
    for way in [Way::Beside(run), Way::Erase] {
        let plan = plan(&view, &wish(way), Some(&load), &ours()).unwrap();
        // How often it is asked when nobody stops it.
        let mut asked = 0;
        let mut disk = Recorder::new(empty.clone());
        install_until(&mut disk, &plan, &mut medium, &mut Firmware::with_windows(), &mut || {
            asked += 1;
            false
        })
        .unwrap();
        assert!(asked > 20, "{asked}");
        for at in 1..=asked {
            let mut disk = Recorder::new(before.clone());
            let mut firmware = Firmware::with_windows();
            let mut count = 0;
            let failed = install_until(&mut disk, &plan, &mut medium, &mut firmware, &mut || {
                count += 1;
                count == at
            })
            .unwrap_err();
            let left = match way {
                _ if at == 1 => Left::Untouched,
                Way::Erase => Left::Erased,
                _ => Left::NothingLost,
            };
            assert_eq!(failed, Failed { why: Why::Stopped, left, repaired: None }, "{at}");
            assert_eq!(firmware.variables, Firmware::with_windows().variables);
            if at == 1 {
                assert_eq!(disk.writes(), 0);
            }
            if way != Way::Erase {
                // Nothing but free room was written to, and the disk is seen as
                // it was: the same plan can be carried out after all.
                let changed = before.differences(&disk.contents, 0, before.sectors);
                assert!(changed.iter().all(|lba| run.first <= *lba && *lba < run.end()), "{changed:?}");
                assert_eq!(look_at(&disk.contents), view);
            }
        }
        // A repair asks nobody: what was begun there is finished.
        let installed = installed(&before, &plan, &mut medium, &mut Firmware::with_windows());
        let root = look_at(&installed).parts.iter().find(|part| matches!(part.kind, Kind::DuffOs(_))).unwrap().number;
        let mend = repair(&installed, root, Some(&load)).unwrap();
        install_until(&mut Recorder::new(installed), &mend, &mut medium, &mut Firmware::default(), &mut || panic!("asked")).unwrap();
    }
    assert_eq!(
        Failed { why: Why::Stopped, left: Left::NothingLost, repaired: None }.to_string(),
        "The installation was stopped. Nothing that was on the disk is lost. You can start the installation again."
    );
}
