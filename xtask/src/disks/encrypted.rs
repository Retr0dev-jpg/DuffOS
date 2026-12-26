//! Volumes that are encrypted, as DuffOS has them: a key area in the first MiB of the partition, a
//! copy of it at the end, and between them the volume. They are made here for the scenarios, and
//! read again.
//!
//! What looks at a volume after a machine has ended does not know a password. So the key of
//! every volume that was encrypted here, or opened with its password ([`unlock`]), is kept
//! under the number the volume has in its key area, as long as this program runs.

use std::collections::BTreeMap;
use std::hash::{BuildHasher, RandomState};
use std::ops::Range;
use std::sync::{Mutex, PoisonError};

use duffos_crypt::Encrypted;
use duffos_fs::block::{BlockDevice, MemoryDisk, SECTOR_SIZE};
use duffos_fs::probe::{self, Content};
use duffos_secrets::keyarea::{AREA_BYTES, COPIES, DATA_START, KeyArea, Kind, SLOT_RANDOM, Slot, VolumeKey, places};
use duffos_secrets::password::{Block, STEPS, Strength};
use duffos_secrets::recovery;
use duffos_setup::Lock;

use crate::Result;

/// The number of a volume, as its key area has it.
type Number = [u8; 16];

static KEYS: Mutex<BTreeMap<Number, [u8; 64]>> = Mutex::new(BTreeMap::new());

/// How many sectors a volume has that is to be encrypted in a partition of `partition` sectors.
pub fn sectors_in(partition: u64) -> Result<u64> {
    let [_, end] = places(partition * SECTOR_SIZE as u64).ok_or("the partition is too small to be encrypted")?;
    Ok((end - DATA_START) / SECTOR_SIZE as u64)
}

/// The bytes of a partition of `partition` sectors in which such a volume lies where [`encrypt`]
/// takes it.
pub fn around(volume: Vec<u8>, partition: u64) -> Vec<u8> {
    let mut bytes = vec![0; DATA_START as usize];
    bytes.extend(volume);
    bytes.resize(partition as usize * SECTOR_SIZE, 0);
    bytes
}

/// How much work a guess is on these volumes: the least there is, since most machines of the
/// scenarios are emulated.
const STRENGTH: Strength = STEPS[STEPS.len() - 1];

/// What opens a volume that is encrypted here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Secrets {
    pub password: String,
    /// The recovery key as it is written down, if there is to be one.
    pub recovery_key: Option<String>,
    /// How many MiB of memory it takes to try the password, if it is not to be the least there
    /// is: the disk of a computer that has much more of it.
    pub password_mib: Option<u32>,
}

/// The user whose password it is: his number and his name.
pub type Whose<'a> = Option<(u8, &'a str)>;

/// The key of an encrypted volume, and where its data are.
pub struct Key {
    bytes: [u8; 64],
    /// In bytes from the start of the partition.
    data: Range<u64>,
}

impl Key {
    /// The first sector of the data, counted from the start of the partition.
    pub fn first(&self) -> u64 {
        self.data.start / SECTOR_SIZE as u64
    }

    /// Where the data are among the bytes of the partition.
    pub fn range(&self) -> Range<usize> {
        self.data.start as usize..self.data.end as usize
    }

    /// The volume on a device that holds its partition.
    pub fn volume<D: BlockDevice>(&self, partition: D) -> Result<Encrypted<D>> {
        Encrypted::open(partition, &self.bytes, self.data.clone()).map_err(|e| e.to_string().into())
    }

    /// The volume on a device that holds only the data.
    pub fn volume_of_data<D: BlockDevice>(&self, data: D) -> Result<Encrypted<D>> {
        Encrypted::open(data, &self.bytes, 0..self.data.end - self.data.start).map_err(|e| e.to_string().into())
    }
}

/// Bytes that are others each time.
fn random<const LENGTH: usize>() -> [u8; LENGTH] {
    let seed = RandomState::new();
    let mut bytes = [0; LENGTH];
    for (index, piece) in bytes.chunks_mut(8).enumerate() {
        piece.copy_from_slice(&seed.hash_one(index).to_le_bytes()[..piece.len()]);
    }
    bytes
}

/// Encrypts the volume that lies in `partition`, all of its bytes ([`around`]), and puts the key
/// area in its places, with a slot for each of the `secrets`.
pub fn encrypt(partition: &mut [u8], label: &str, secrets: &Secrets, whose: Whose<'_>) -> Result<()> {
    let (mut area, key) = new_area(partition.len() as u64, label, secrets, whose)?;
    let mut data = key.volume_of_data(MemoryDisk::new((key.range().len() / SECTOR_SIZE) as u64))?;
    data.write(0, &partition[key.range()]).map_err(|e| e.to_string())?;
    let mut raw = vec![0; key.range().len()];
    data.into_inner().read(0, &mut raw).map_err(|e| e.to_string())?;
    partition[key.range()].copy_from_slice(&raw);
    partition[..DATA_START as usize].fill(0);
    area.write(|at, copy| {
        partition[at as usize..][..AREA_BYTES].copy_from_slice(copy);
        Ok::<_, String>(())
    })
    .map_err(Into::into)
}

/// What the installation needs for a volume that is encrypted, in a partition of `partition`
/// bytes, with a slot for each of the `secrets`.
pub fn lock(partition: u64, label: &str, secrets: &Secrets, whose: Whose<'_>) -> Result<Lock> {
    let (mut area, key) = new_area(partition, label, secrets, whose)?;
    let mut copy = [0; AREA_BYTES];
    area.write(|_, bytes| {
        copy = *bytes;
        Ok::<_, String>(())
    })?;
    let mut bytes = VolumeKey::empty();
    bytes.copy_from_slice(&key.bytes);
    Lock::new(bytes, partition, &copy).map_err(|e| e.to_string().into())
}

/// A key for a volume in a partition of `partition` bytes, and the key area with a slot for each
/// of the `secrets`.
fn new_area(partition: u64, label: &str, secrets: &Secrets, whose: Whose<'_>) -> Result<(KeyArea, Key)> {
    let (number, bytes) = (random::<16>(), random::<64>());
    let mut area = KeyArea::new(number, partition).map_err(|e| e.to_string())?;
    area.set_label(label);
    let mut key = VolumeKey::empty();
    key.copy_from_slice(&bytes);
    let mut add = |slot, secret: &[u8], strength: Strength| {
        let mut memory = vec![Block::default(); strength.memory_bytes() / size_of::<Block>()];
        area.add(slot, secret, &key, &random::<SLOT_RANDOM>(), strength, &mut memory).map(drop).map_err(|e| e.to_string())
    };
    let (user, name) = whose.unwrap_or((0, ""));
    let strength = secrets.password_mib.map_or(STRENGTH, |mib| Strength { memory_kib: mib * 1024, rounds: 1 });
    add(Slot { kind: Kind::Password, user, name }, secrets.password.as_bytes(), strength)?;
    if let Some(written) = &secrets.recovery_key {
        let bytes = recovery::from_text(written).map_err(|e| format!("{written:?}: {e}"))?;
        add(Slot { kind: Kind::RecoveryKey, user: 0, name: "" }, &bytes[..], STRENGTH)?;
    }

    keep(number, bytes);
    let data = area.data();
    Ok((area, Key { bytes, data }))
}

fn keep(number: Number, key: [u8; 64]) {
    KEYS.lock().unwrap_or_else(PoisonError::into_inner).insert(number, key);
}

/// The keys of all volumes that were encrypted or opened here.
pub fn known_keys() -> Vec<[u8; 64]> {
    KEYS.lock().unwrap_or_else(PoisonError::into_inner).values().copied().collect()
}

/// Reads the key area of a partition. `None` if what is in it is not encrypted.
fn area_of(partition: &mut dyn BlockDevice) -> Result<Option<KeyArea>> {
    let mut partition = partition;
    if !matches!(probe::look(&mut partition), Ok(Content::Encrypted)) {
        return Ok(None);
    }
    let bytes = partition.sector_count() * SECTOR_SIZE as u64;
    let mut copies = [[0; AREA_BYTES]; COPIES];
    for (copy, at) in copies.iter_mut().zip(places(bytes).ok_or("the partition is too small to be encrypted")?) {
        partition.read(at / SECTOR_SIZE as u64, copy).map_err(|e| e.to_string())?;
    }
    Ok(Some(KeyArea::read(bytes, &copies[0], &copies[1]).map_err(|e| e.to_string())?))
}

/// The key of the volume in a partition. `None` if that is not encrypted, and an error if it is
/// and nobody has said its password.
pub fn key_of(partition: &mut dyn BlockDevice) -> Result<Option<Key>> {
    let Some(area) = area_of(partition)? else {
        return Ok(None);
    };
    let keys = KEYS.lock().unwrap_or_else(PoisonError::into_inner);
    let bytes = *keys.get(&area.volume()).ok_or("the volume is encrypted, and nobody has said its password")?;
    Ok(Some(Key { bytes, data: area.data() }))
}

/// Opens the volume in a partition with a password, or with its recovery key, and keeps the key
/// for whoever reads it from now on. The answer is whether either of them fits.
pub fn unlock(partition: &mut dyn BlockDevice, typed: &str) -> Result<bool> {
    let area = area_of(partition)?.ok_or("the volume is not encrypted")?;
    let memory = |bytes| Some(vec![Block::default(); bytes / size_of::<Block>()]);
    let open = |secret: &[u8], kind| area.open(secret, kind, memory).ok();
    let by_key = || open(&recovery::from_text(typed).ok()?[..], Kind::RecoveryKey);
    let Some((_, key)) = open(typed.as_bytes(), Kind::Password).or_else(by_key) else {
        return Ok(false);
    };
    keep(area.volume(), *key);
    Ok(true)
}

/// The volume in a partition, all of whose bytes are here, as the system reads it.
pub fn decrypted(partition: Vec<u8>) -> Result<Vec<u8>> {
    let mut disk = MemoryDisk::from_vec(partition);
    let Some(key) = key_of(&mut disk)? else {
        return Ok(disk.into_vec());
    };
    let mut plain = vec![0; key.range().len()];
    key.volume(disk)?.read(0, &mut plain).map_err(|e| e.to_string())?;
    Ok(plain)
}

/// Puts a volume that [`decrypted`] has read, and somebody has changed, back among the bytes of
/// its partition.
pub fn encrypted_again(partition: Vec<u8>, volume: Vec<u8>) -> Result<Vec<u8>> {
    let mut disk = MemoryDisk::from_vec(partition);
    let Some(key) = key_of(&mut disk)? else {
        return Ok(volume);
    };
    let mut disk = key.volume(disk)?;
    disk.write(0, &volume).map_err(|e| e.to_string())?;
    Ok(disk.into_inner().into_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the partition has: 4 MiB, the 4096 bytes for the copy, and a sector more.
    const SECTORS: u64 = 4 * 2048 + 8 + 1;

    /// A partition with a volume that begins with some text.
    fn partition() -> Vec<u8> {
        let mut volume = vec![0; sectors_in(SECTORS).unwrap() as usize * SECTOR_SIZE];
        volume[..11].copy_from_slice(b"Dear Bruno,");
        around(volume, SECTORS)
    }

    /// A recovery key that the scenarios have as well.
    const WRITTEN: &str = "HPTMP-X9ZA6-J1VSY-MQJ0C-4E7PN-8F7X3-MVJW7-3571E";

    fn secrets() -> Secrets {
        Secrets { password: "seven crows".into(), recovery_key: Some(WRITTEN.into()), password_mib: None }
    }

    #[test]
    fn what_was_encrypted_is_read_again_and_changed() {
        let mut encrypted = partition();
        encrypt(&mut encrypted, "LETTERS", &secrets(), None).unwrap();
        assert!(!encrypted.windows(11).any(|bytes| bytes == b"Dear Bruno,"));
        let mut plain = decrypted(encrypted.clone()).unwrap();
        assert_eq!((&plain[..11], plain.len()), (&b"Dear Bruno,"[..], 3 * 1024 * 1024));
        plain[5..10].copy_from_slice(b"Anna,");
        let changed = encrypted_again(encrypted.clone(), plain.clone()).unwrap();
        assert_eq!(decrypted(changed.clone()).unwrap(), plain);
        // Only the unit with the text is another one.
        let differ: Vec<usize> = changed.iter().zip(&encrypted).enumerate().filter(|(_, (a, b))| a != b).map(|(at, _)| at).collect();
        assert!(differ.iter().all(|at| (DATA_START as usize..DATA_START as usize + 16).contains(at)), "{differ:?}");
        // What is not encrypted is passed on.
        assert_eq!(decrypted(partition()).unwrap(), partition());
        assert_eq!(encrypted_again(partition(), vec![7]).unwrap(), [7]);
    }

    #[test]
    fn a_password_opens_what_somebody_else_has_encrypted() {
        let mut encrypted = partition();
        encrypt(&mut encrypted, "LETTERS", &secrets(), Some((1, "Anna"))).unwrap();
        // Only this one: other tests have keys of their own there.
        let area = area_of(&mut MemoryDisk::from_vec(encrypted.clone())).unwrap().unwrap();
        KEYS.lock().unwrap().remove(&area.volume());
        assert!(decrypted(encrypted.clone()).unwrap_err().to_string().contains("nobody has said its password"));
        let mut disk = MemoryDisk::from_vec(encrypted.clone());
        assert!(!unlock(&mut disk, "eight crows").unwrap());
        assert!(unlock(&mut disk, &WRITTEN.to_lowercase()).unwrap());
        assert!(unlock(&mut disk, "seven crows").unwrap());
        assert!(decrypted(encrypted).unwrap().starts_with(b"Dear Bruno,"));
        assert!(unlock(&mut MemoryDisk::from_vec(partition()), "x").is_err());
    }
}
