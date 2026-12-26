//! A volume of the system that is encrypted.

use duffos_boot::settings::StartSettings;
use duffos_boot::volume;
use duffos_fs::VolumeKind;
use duffos_fs::block::{BlockDevice, SECTOR_SIZE};
use duffos_fs::gpt::{self, GptPartition, Guid};
use duffos_fs::probe::Content;
use duffos_secrets::keyarea::DATA_START;
use duffos_setup::{Kind as Part, MIB, Obstacle, Tools, Way, Why, Wish, install, least_beside, plan};

use super::disk::{Contents, Recorder};
use super::locks::{PASSWORD, key, mounted, opened};
use super::repairs::repair;
use super::systems::*;
use super::ways::others_are_untouched;

fn encrypted(way: Way) -> Wish<'static> {
    Wish { is_encrypted: true, ..wish(way) }
}

/// Which of these bytes are anywhere in the partition.
fn found<'a>(disk: &mut Contents, part: &GptPartition, wanted: &[&'a [u8]]) -> Vec<&'a [u8]> {
    const PIECE: usize = 1 << 20;
    let mut found = Vec::new();
    let mut piece = vec![0; PIECE];
    // The pieces have a sector in common, for what lies across.
    for at in (part.first_lba..part.last_lba).step_by(PIECE / SECTOR_SIZE - 1) {
        let sectors = ((PIECE / SECTOR_SIZE) as u64).min(part.last_lba + 1 - at) as usize;
        let bytes = &mut piece[..sectors * SECTOR_SIZE];
        disk.read(at, bytes).unwrap();
        // Most of the disk was never written to.
        if bytes.iter().any(|byte| *byte != 0) {
            found.extend(wanted.iter().filter(|wanted| bytes.windows(wanted.len()).any(|there| there == **wanted)));
        }
    }
    found
}

#[test]
fn a_whole_disk_that_is_encrypted() {
    for (sector_bytes, kind) in [(512, VolumeKind::Duff), (4096, VolumeKind::Duff), (512, VolumeKind::Fat32)] {
        let before = Contents::new(2 * GIB, sector_bytes);
        let mut medium = Medium::new(VERSION);
        medium.files.insert("/Home/Documents/letter.txt".into(), b"Dear Bruno, nobody but you may read this.".to_vec());
        let wish = Wish { kind, ..encrypted(Way::Erase) };
        let plan = plan(&look_at(&before), &wish, Some(&medium.load(true)), &ours()).unwrap();
        let words = all_english(&plan.in_words());
        assert!(words.contains("The new partition is encrypted. The computer asks for a password at every start"), "{words}");
        assert!(!words.contains("is not overwritten at once"), "there was nothing on it: {words}");
        let mut after = installed(&before, &plan, &mut medium, &mut Firmware::default());

        assert_eq!(start(&after, None), Ok(VERSION.into()));
        let root = partition(&mut after, 2);
        assert_eq!((root.name.as_str(), root.type_guid), ("DuffOS", Guid::DUFFOS_DATA));
        assert_eq!(plan.encrypted_bytes(), Some(root.sectors() * 512));
        // The volume has all of it but the first mebibyte and the last 4096 bytes.
        let mut whole = duffos_fs::block::Whole::new(&mut after).unwrap();
        let volume = opened(&mut whole, &root).unwrap();
        assert_eq!(volume.sector_count(), root.sectors() - (DATA_START + 4096) / 512);
        drop(volume);

        // Nothing of what is on it can be found by whoever has the disk, and all of it with the key.
        let secrets = [&b"Dear Bruno"[..], b"language = it", b"LETTER  TXT", b"letter.txt", &key()[..16], PASSWORD.as_bytes()];
        assert_eq!(found(&mut after, &root, &secrets), [b""; 0]);
        let mut whole = duffos_fs::block::Whole::new(&mut after).unwrap();
        let mut volume = mounted(&mut whole, &root).unwrap();
        assert_eq!(volume.kind(), kind);
        let letter = contents(&mut *volume, "/Home/Documents/letter.txt").unwrap();
        assert_eq!(letter, b"Dear Bruno, nobody but you may read this.");
        drop(volume);

        // Before the password there is no registry. The language and the keyboard are beside the kernel.
        let efi = partition(&mut after, 1);
        let mut whole = duffos_fs::block::Whole::new(&mut after).unwrap();
        let mut boot = super::systems::mounted(&mut whole, &efi).unwrap();
        let settings = StartSettings::parse(&contents(&mut *boot, volume::SETTINGS).unwrap()).unwrap();
        assert_eq!((settings.language.tag(), settings.layout.id), ("it", "it"));
        // No version from before there was encryption is offered for going back.
        let mut record = volume::read_record(&mut *boot).unwrap();
        assert!(!record.try_version("0.6.0"));
    }
}

#[test]
fn beside_windows_the_volume_is_encrypted_and_nothing_else() {
    let before = windows(64, 40, 512);
    let mut medium = Medium::new(VERSION);
    let view = look_at(&before);
    let plan = plan(&view, &encrypted(Way::Beside(view.largest_free().unwrap())), Some(&medium.load(true)), &ours()).unwrap();
    let mut firmware = Firmware::with_windows();
    let after = installed(&before, &plan, &mut medium, &mut firmware);
    others_are_untouched(&before, &after, true);
    assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()));

    // Whoever looks at the disk without the password sees that it is there, and no more.
    let view = look_at(&after);
    let part = view.part(5).unwrap();
    assert_eq!(part.content, Content::Encrypted);
    assert!(matches!(&part.kind, Part::DuffOs(root) if root.kind.is_none() && root.version.is_none()));
    assert!(view.can_start(5));
    assert_eq!(repair(&after, 5, Some(&medium.load(true))), Err(Obstacle::Encrypted));
}

#[test]
fn what_was_on_the_disk_is_said_not_to_be_gone_at_once() {
    let words = |is_encrypted| {
        let wish = Wish { is_encrypted, ..wish(Way::Erase) };
        all_english(&plan(&look_at(&windows(64, 40, 512)), &wish, Some(&Medium::new(VERSION).load(false)), &ours()).unwrap().in_words())
    };
    assert!(words(true).contains("What was on the disk before is not overwritten at once"));
    assert!(!words(false).contains("overwritten") && !words(false).contains("encrypted"));
}

/// One copy of the key area is in front of the volume and one behind it, so the partition has a
/// mebibyte more, and one besides if what is copied needs its last 4096 bytes.
#[test]
fn an_encrypted_volume_takes_a_mebibyte_more() {
    let mut medium = Medium::new(VERSION);
    medium.files.insert("/System/large.bin".into(), vec![1; 600 << 20]);
    let load = medium.load(true);
    let view = look_at(&windows(64, 40, 512));
    let way = Way::Beside(view.largest_free().unwrap());
    let plain = least_beside(&view, &wish(way), &load);
    assert_eq!(least_beside(&view, &encrypted(way), &load), plain + MIB);
}

#[test]
fn without_a_key_nothing_is_written_that_was_to_be_encrypted() {
    let before = Contents::new(2 * GIB, 512);
    let mut medium = Medium::new(VERSION);
    let words = encrypted(Way::Erase);
    let plan = plan(&look_at(&before), &words, Some(&medium.load(false)), &ours()).unwrap();
    let mut disk = Recorder::new(before);
    let mut volumes = ours();
    let mut number = 0;
    let mut random = || {
        number += 1;
        [number; 16]
    };
    let mut tools =
        Tools { volumes: &mut volumes, random: &mut random, lock: None, firmware: None, say: &mut |_, _, _| {}, stop: &mut || false };
    let failed = install(&mut disk, &plan, &mut medium, &mut tools).unwrap_err();
    assert_eq!(failed.why, Why::NoLock);
    assert!(gpt::read(&mut disk.contents).is_err());
}
