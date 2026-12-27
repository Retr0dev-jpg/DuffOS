//! The lock of an encrypted volume, made and opened as the system does it.

use std::sync::OnceLock;

use duffos_crypt::Encrypted;
use duffos_fs::block::{BlockDevice, Partition, SECTOR_SIZE};
use duffos_fs::gpt::GptPartition;
use duffos_fs::probe::{self, Content};
use duffos_fs::{FileSystem, VolumeKind};
use duffos_secrets::keyarea::{AREA_BYTES, COPIES, KeyArea, Kind, SLOT_RANDOM, Slot, VolumeKey, places};
use duffos_secrets::password::{Block, STEPS};
use duffos_setup::Lock;

use super::systems::checked;

pub const PASSWORD: &str = "Quark-7-Zebra";

pub fn key() -> VolumeKey {
    let mut key = VolumeKey::empty();
    for (number, byte) in key.iter_mut().enumerate() {
        *byte = number as u8 * 3 + 1;
    }
    key
}

/// What the volume in a partition of so many bytes is encrypted with, as the system makes it when
/// it has asked for the password.
pub fn lock(bytes: u64) -> Lock {
    Lock::new(key(), bytes, &area(bytes)).unwrap()
}

pub fn area(bytes: u64) -> Vec<u8> {
    const STRENGTH: duffos_secrets::password::Strength = STEPS[STEPS.len() - 1];
    /// The slot is the same whatever the size, and takes its time.
    static MADE: OnceLock<(u64, Vec<u8>)> = OnceLock::new();
    let make = || {
        let mut area = KeyArea::new([0xD1; 16], bytes).unwrap();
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
    let bytes = part.sectors() * SECTOR_SIZE as u64;
    let mut copies = [[0; AREA_BYTES]; COPIES];
    for (copy, at) in copies.iter_mut().zip(places(bytes).ok_or("there is no room for a key area")?) {
        partition.read(at / SECTOR_SIZE as u64, copy).map_err(|error| error.to_string())?;
    }
    if copies[0] != copies[1] {
        return Err("the two copies of the key area differ".into());
    }
    let area = KeyArea::read(bytes, &copies[0], &copies[1]).map_err(|error| error.to_string())?;
    // The right password opens it, which takes its time, so it is typed once for each area.
    static TYPED: OnceLock<([u8; AREA_BYTES], [u8; 64])> = OnceLock::new();
    let open = || {
        let memory = |bytes| Some(vec![Block::default(); bytes / size_of::<Block>()]);
        let (_, key) = area.open(PASSWORD.as_bytes(), Kind::Password, memory).unwrap();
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
