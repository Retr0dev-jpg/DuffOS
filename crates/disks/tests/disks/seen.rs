//! What a person sees of a disk, and what he is asked.

use duffos_disks::{Change, Known, Name, Piece, Wish, Writing, can, is_not_ours, is_the_word, pieces};
use duffos_fs::VolumeKind;
use duffos_fs::probe::Content;
use duffos_lang::said;
use duffos_setup::{MIB, Owner, Run};

use super::changes::stick;
use super::disk::Contents;
use super::systems::*;
use super::{plan, volume};

/// What the kernel says of the three partitions of the stick.
fn known(disk: &Contents) -> Vec<Known> {
    let of = |(number, name): (u32, &str)| {
        let part = partition(&mut disk.clone(), number);
        Known {
            partition: number,
            run: Run { first: part.first_lba, sectors: part.sectors() },
            content: if number == 2 { Content::Fat32 } else { Content::Unknown },
            name: name.into(),
            is_system: false,
            free_bytes: (number == 2).then_some(5 << 20),
            state: (number == 2).then(|| said!("Can only be read")),
        }
    };
    [(1, "Disk 1 partition 1"), (2, "PHOTOS"), (3, "Disk 1 partition 3")].map(of).into()
}

fn lines(pieces: &[Piece]) -> Vec<String> {
    let line = |piece: &Piece| {
        let of = |words: &dyn duffos_lang::Say| english(words);
        let number = piece.number.map_or("-".into(), |number| number.to_string());
        let format = piece.format.as_ref().map_or("-".into(), |format| of(format));
        format!("{number} {} {format} {} {:?}", of(&piece.name), piece.run.sectors / MIB, piece.owner)
    };
    pieces.iter().map(line).collect()
}

#[test]
fn everybody_sees_the_same_pieces() {
    let disk = stick(512);
    let view = look_at(&disk);
    let known = known(&disk);
    let whole = pieces(disk.sectors, Some(&view), &known);
    assert_eq!(
        lines(&whole),
        ["1 ONE Unknown 400 Other", "2 PHOTOS FAT32 600 Other", "3 THREE Unknown 300 Other", "- free - 2795 Nobody"]
    );
    assert_eq!((whole[1].free_bytes, whole[1].state.is_some()), (Some(5 << 20), true));
    // Without the table nobody knows what the others are called, or that the last mebibyte
    // belongs to it.
    let less = pieces(disk.sectors, None, &known);
    assert_eq!(lines(&less)[1], lines(&whole)[1]);
    assert_eq!(lines(&less)[0], "1 something that DuffOS does not know Unknown 400 Other");
    assert_eq!(less.iter().map(|piece| (piece.number, piece.run)).collect::<Vec<_>>(), whole.iter().map(|piece| (piece.number, piece.run)).collect::<Vec<_>>());
    // Nobody knows anything but how large it is.
    assert_eq!(lines(&pieces(GIB, None, &[])), ["- free - 1024 Nobody"]);

    let windows = windows(16, 14, 512);
    let view = look_at(&windows);
    let all = pieces(windows.sectors, Some(&view), &[]);
    assert_eq!(all[0].owner, Owner::Efi);
    assert_eq!(english(&all[0].name), "EFI partition");
    assert!(all.iter().any(|piece| piece.owner == Owner::Windows && matches!(piece.name, Name::Own(_))), "{:?}", lines(&all));
}

#[test]
fn what_is_not_ours_is_known_before_the_disk_was_read() {
    for disk in [windows(16, 14, 512), linux(24)] {
        let view = look_at(&disk);
        // As the system tells everybody of them: it knows what is there, and not whose.
        let of = |part: &duffos_setup::Part| Known {
            partition: part.number,
            run: part.run,
            content: part.content,
            name: String::new(),
            is_system: matches!(part.kind, duffos_setup::Kind::Efi(_)),
            free_bytes: None,
            state: None,
        };
        let known: Vec<Known> = view.parts.iter().map(of).collect();
        let mut seen = 0;
        for piece in pieces(disk.sectors, None, &known) {
            let Some(why) = is_not_ours(&piece) else {
                continue;
            };
            assert_eq!(can(&view, None, Wish::Format(piece.number.unwrap())), Err(why));
            seen += 1;
        }
        assert!(seen >= 2, "{seen}");
    }
    let disk = stick(512);
    assert!(pieces(disk.sectors, None, &known(&disk)).iter().all(|piece| is_not_ours(piece).is_none()));
}

#[test]
fn a_question_names_the_disk_and_what_is_lost() {
    let disk = stick(512);
    let view = look_at(&disk);
    let pieces = pieces(disk.sectors, Some(&view), &known(&disk));
    let ask = |change: Change| {
        plan(&disk, change).question("KINGSTON DataTraveler (4.0 GB)", &pieces).map(|question| question.to_string())
    };
    let new = || volume(VolumeKind::Fat32, "x");
    assert_eq!(
        ask(Change::Format { number: 2, volume: new() }).unwrap(),
        "Format partition 2 \"PHOTOS\" (600 MB) of KINGSTON DataTraveler (4.0 GB)? Everything on it is lost."
    );
    assert_eq!(
        ask(Change::Delete { number: 3 }).unwrap(),
        "Delete partition 3 \"THREE\" (300 MB) of KINGSTON DataTraveler (4.0 GB)? Everything on it is lost."
    );
    assert_eq!(
        ask(Change::Table { volume: None }).unwrap(),
        "Make a new partition table on KINGSTON DataTraveler (4.0 GB)? Everything on it is lost: PHOTOS (600 MB), ONE (400 MB), THREE (300 MB)."
    );
    let run = Run { first: view.free[0].first, sectors: 100 * MIB };
    assert_eq!(ask(Change::New { run, volume: new() }), None);
    assert_eq!(
        ask(Change::Mend).unwrap(),
        "Repair the partition table of KINGSTON DataTraveler (4.0 GB)? The partitions that are shown here stay, with everything on them."
    );
    assert!(plan(&disk, Change::Table { volume: None }).erases_the_disk());
    assert!(!plan(&disk, Change::Delete { number: 3 }).erases_the_disk());

    let writing = Writing::new(&view, None, (3 << 20, duffos_disks::Contents::Gpt(512))).unwrap();
    assert_eq!(
        writing.question("KINGSTON", "live.img", &pieces).to_string(),
        "Write live.img (3.0 MB) to KINGSTON? Everything on it is lost: PHOTOS (600 MB), ONE (400 MB), THREE (300 MB)."
    );
    assert!(is_the_word("erase") && is_the_word(" Erase ") && !is_the_word("") && !is_the_word("eras"));
}

#[test]
fn what_is_lost_has_the_name_that_people_know() {
    let ask = |disk: &Contents, pieces: &[Piece]| {
        plan(disk, Change::Table { volume: None }).question("KINGSTON", pieces).unwrap().to_string()
    };
    let volume = |partition: u32, run: Run, content: Content, name: &str| Known {
        partition,
        run,
        content,
        name: name.into(),
        is_system: false,
        free_bytes: None,
        state: None,
    };
    // An older table has no names, and a disk that is one volume has no table.
    let mut old = Contents::new(GIB, 512);
    let mut sector = [0; 512];
    let run = Run { first: MIB, sectors: 500 * MIB };
    sector[450] = 0x0C;
    sector[454..458].copy_from_slice(&(run.first as u32).to_le_bytes());
    sector[458..462].copy_from_slice(&(run.sectors as u32).to_le_bytes());
    sector[510..].copy_from_slice(&[0x55, 0xAA]);
    old.put_sector(0, &sector);
    scatter(&mut old, run.first, run.sectors);
    let view = look_at(&old);
    let seen = pieces(old.sectors, Some(&view), &[volume(1, run, Content::Fat32, "MUSIC")]);
    let all = "Make a new partition table on KINGSTON? Everything on it is lost: ";
    assert_eq!(ask(&old, &seen), format!("{all}MUSIC (500 MB)."));
    assert_eq!(ask(&old, &[]), format!("{all}something that DuffOS does not know (500 MB)."));

    let mut whole = Contents::new(GIB, 512);
    duffos_fs::fat32::format(
        &mut whole,
        &duffos_fs::fat32::Format { label: "WHOLE", serial: 1, hidden_sectors: 0, cluster_bytes: None, made: NOW },
        &mut |_, _| {},
    )
    .unwrap();
    let view = look_at(&whole);
    let known = [volume(0, Run { first: 0, sectors: whole.sectors }, Content::Fat32, "WHOLE")];
    let seen = pieces(whole.sectors, Some(&view), &known);
    assert_eq!(ask(&whole, &seen), format!("{all}WHOLE (1.0 GB)."));
    assert_eq!(ask(&whole, &[]), format!("{all}one volume (FAT32)."));
}
