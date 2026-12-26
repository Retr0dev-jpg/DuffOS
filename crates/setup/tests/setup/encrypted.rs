//! A volume of the system that is encrypted.

use std::sync::OnceLock;

use duffos_boot::settings::StartSettings;
use duffos_boot::volume;
use duffos_crypt::Encrypted;
use duffos_fs::{FileSystem, VolumeKind};
use duffos_fs::block::{BlockDevice, Partition, SECTOR_SIZE};
use duffos_fs::gpt::{self, GptPartition, Guid};
use duffos_fs::probe::{self, Content};
use duffos_secrets::keyarea::{AREA_BYTES, COPIES, DATA_START, KeyArea, Kind, SLOT_RANDOM, Slot, VolumeKey};
use duffos_secrets::password::{Block, STEPS};
use duffos_setup::{Kind as Part, Lock, MIB, Obstacle, Tools, Way, Why, Wish, install, least_beside, plan};

use super::disk::{Contents, Recorder};
use super::repairs::repair;
use super::systems::*;
use super::ways::others_are_untouched;

const PASSWORD: &str = "Quark-7-Zebra";

fn key() -> VolumeKey {
    let mut key = VolumeKey::empty();
    for (number, byte) in key.iter_mut().enumerate() {
        *byte = number as u8 * 3 + 1;
    }
    key
}

/// What a volume of so many bytes is encrypted with, as the system makes it when it has asked for
/// the password.
pub fn lock(bytes: u64) -> Lock {
    Lock::new(key(), &area(bytes)).unwrap()
}

fn area(bytes: u64) -> Vec<u8> {
    const STRENGTH: duffos_secrets::password::Strength = STEPS[STEPS.len() - 1];
    /// The slot is the same whatever the size, and takes its time.
    static MADE: OnceLock<(u64, Vec<u8>)> = OnceLock::new();
    let make = || {
        let mut area = KeyArea::new([0xD1; 16], DATA_START..DATA_START + bytes).unwrap();
        let mut memory = vec![Block::default(); STRENGTH.memory_bytes() / size_of::<Block>()];
        let slot = Slot { kind: Kind::Password, user: 1, name: "" };
        area.add(slot, PASSWORD.as_bytes(), &key(), &[5; SLOT_RANDOM], STRENGTH, &mut memory).unwrap();
        let mut copy = Vec::new();
        area.write(|_, bytes| {
            copy = bytes.to_vec();
            Ok::<(), ()>(())
        })
        .unwrap();
        copy
    };
    let (size, copy) = MADE.get_or_init(|| (bytes, make()));
    if *size == bytes { copy.clone() } else { make() }
}

/// Opens the volume the way the kernel does, for somebody who types the password.
pub fn opened<'a>(disk: &'a mut dyn BlockDevice, part: &GptPartition) -> Result<Encrypted<Partition<&'a mut dyn BlockDevice>>, String> {
    let mut partition = Partition::new(disk, part.first_lba, part.sectors()).map_err(|error| error.to_string())?;
    let mut copies = [[0; AREA_BYTES]; COPIES.len()];
    for (copy, at) in copies.iter_mut().zip(COPIES) {
        partition.read(at / SECTOR_SIZE as u64, copy).map_err(|error| error.to_string())?;
    }
    if copies[0] != copies[1] {
        return Err("the two copies of the key area differ".into());
    }
    let area = KeyArea::read(&copies[0], &copies[1]).map_err(|error| error.to_string())?;
    // The right password opens it, which takes its time, so it is typed once for each area.
    static TYPED: OnceLock<([u8; AREA_BYTES], [u8; 64])> = OnceLock::new();
    let open = || {
        let mut memory = vec![Block::default(); area.memory_needed(Kind::Password) / size_of::<Block>()];
        let (_, key) = area.open(PASSWORD.as_bytes(), Kind::Password, &mut memory).unwrap();
        let mut bytes = [0; 64];
        bytes.copy_from_slice(&key[..]);
        bytes
    };
    let (known, opens) = TYPED.get_or_init(|| (copies[0], open()));
    let key = if *known == copies[0] { *opens } else { open() };
    Encrypted::open(partition, &key, area.data()).map_err(|error| error.to_string())
}

/// Whether a partition has an encrypted volume.
pub fn is_there(disk: &mut dyn BlockDevice, part: &GptPartition) -> bool {
    let mut partition = Partition::new(disk, part.first_lba, part.sectors()).unwrap();
    probe::look(&mut partition) == Ok(Content::Encrypted)
}

/// Mounts the volume in it the way a start does that knows the password, and checks it.
pub fn mounted<'a>(disk: &'a mut dyn BlockDevice, part: &GptPartition) -> Result<Box<dyn FileSystem + 'a>, String> {
    let mut volume = opened(disk, part)?;
    let kind = match probe::look(&mut volume) {
        Ok(Content::Duff) => VolumeKind::Duff,
        Ok(Content::Fat32) => VolumeKind::Fat32,
        found => return Err(format!("it holds {found:?}")),
    };
    checked(Box::new(volume), kind)
}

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
        assert_eq!(plan.encrypted_bytes(), Some(root.sectors() * 512 - DATA_START));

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

/// The key area is in front of the volume, so the partition has a mebibyte more.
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
