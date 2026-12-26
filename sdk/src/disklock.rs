//! The encryption of the disk, for the programs of the system: what opens the disk, and the lock
//! of a new one that DuffOS is installed on.
//!
//! No password comes by here. Where one is needed the system asks for it itself, in a panel over
//! everything else, and the call returns when it has an answer ([`Error::Cancelled`] if somebody
//! leaves the question). A recovery key is made by the program ([`new_recovery_key`]), which
//! shows it so that it is written down, and asks for it again: a key that nobody has is
//! worse than none.

use core::mem::offset_of;

use alloc::string::String;

use duffos_abi::{DiskLockInfo, Error, NewDiskLock, call, disk_lock};
use duffos_secrets::keyarea::VolumeKey;
use duffos_lang::{tf, tr};
use duffos_secrets::recovery::{self, BadKey, KEY_BYTES};
use duffos_secrets::Secret;
pub use duffos_secrets::Zeroizing;

use crate::{random, sys};

/// What opens the disk of this system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lock {
    /// How many passwords there are for it.
    pub passwords: u32,
    pub has_recovery_key: bool,
}

/// What opens the disk of this system. `None` if it is not encrypted.
pub fn of_this_system() -> Result<Option<Lock>, Error> {
    let mut info = DiskLockInfo { flags: 0, passwords: 0 };
    // SAFETY: the kernel writes at most as many bytes as it is told there is room for, to the
    // record of this function.
    unsafe { sys::ask(call::DISK_LOCK_INFO, [&raw mut info as u64, size_of::<DiskLockInfo>() as u64, 0, 0, 0, 0]) }?;
    Ok((info.flags & disk_lock::ENCRYPTED != 0).then_some(Lock {
        passwords: info.passwords,
        has_recovery_key: info.flags & disk_lock::HAS_RECOVERY_KEY != 0,
    }))
}

/// Has the system ask for another password of the disk.
pub fn change_password() -> Result<(), Error> {
    sys::ask_plain(call::DISK_LOCK_CHANGE, [disk_lock::PASSWORD, 0, 0, 0, 0, 0]).map(|_| ())
}

/// A new recovery key, as it is written down. It opens nothing yet.
pub fn new_recovery_key() -> Result<Zeroizing<String>, Error> {
    let mut key = Secret::<KEY_BYTES>::empty();
    random::fill(&mut key[..])?;
    Ok(recovery::to_text(&key))
}

/// Looks whether what somebody has typed is this recovery key, however he has written it. The
/// error is a sentence in the language in use that says what is wrong with it.
pub fn compare(key: &str, typed: &str) -> Result<(), String> {
    match (recovery::from_text(typed), recovery::from_text(key)) {
        (Ok(typed), Ok(key)) if typed[..] == key[..] => Ok(()),
        (Ok(_), _) => Err(tr("That is another recovery key than the one that was shown.").into()),
        (Err(BadKey::Sign(sign)), _) => Err(tf!("The key that was shown has no {sign} in it.", sign = sign)),
        (Err(BadKey::Length(signs)), _) => {
            Err(tf!("These are {count} letters and digits, and the key has 40.", count = signs))
        }
        (Err(BadKey::Mistyped), _) => Err(tr("One letter or digit is not the one that was shown.").into()),
    }
}

/// The bytes of a recovery key for the system, with zeros behind them.
fn for_the_system(key: &str) -> Result<Secret<{ disk_lock::RECOVERY_TEXT_BYTES }>, Error> {
    let mut bytes = Secret::empty();
    bytes.get_mut(..key.len()).ok_or(Error::BadText)?.copy_from_slice(key.as_bytes());
    Ok(bytes)
}

/// Has this recovery key open the disk of this system, in the place of the one there was. The
/// system asks for the password of the disk.
pub fn set_recovery_key(key: &str) -> Result<(), Error> {
    let bytes = for_the_system(key)?;
    // SAFETY: the kernel only reads the bytes.
    unsafe { sys::ask(call::DISK_LOCK_CHANGE, [disk_lock::RECOVERY_KEY, bytes.as_ptr() as u64, 0, 0, 0, 0]) }.map(|_| ())
}

/// The lock of a new disk.
pub struct NewLock {
    /// What everything on the disk is encrypted with.
    pub key: VolumeKey,
    /// The bytes that are to be written in front of the volume and behind it
    /// ([`duffos_secrets::keyarea::places`]).
    pub area: [u8; disk_lock::AREA_BYTES],
}

/// Makes the lock of a volume in a partition of `bytes` bytes, which this recovery key opens. The system asks
/// for its password. Only for whoever installs DuffOS: an administrator has to have allowed it
/// ([`crate::rights`]).
pub fn create(bytes: u64, recovery_key: &str) -> Result<NewLock, Error> {
    const LENGTH: usize = size_of::<NewDiskLock>();
    // The whole record lies where it is wiped: there is a key in it afterwards.
    let mut record = Secret::<LENGTH>::empty();
    let (recovery, key, area) =
        (offset_of!(NewDiskLock, recovery), offset_of!(NewDiskLock, key), offset_of!(NewDiskLock, area));
    record[offset_of!(NewDiskLock, bytes)..][..size_of::<u64>()].copy_from_slice(&bytes.to_le_bytes());
    record[recovery..key].copy_from_slice(&for_the_system(recovery_key)?[..]);
    // SAFETY: the kernel writes to the record of this function and knows its length.
    unsafe { sys::ask(call::DISK_LOCK_CREATE, [record.as_mut_ptr() as u64, LENGTH as u64, 0, 0, 0, 0]) }?;
    let mut lock = NewLock { key: VolumeKey::empty(), area: [0; disk_lock::AREA_BYTES] };
    lock.key.copy_from_slice(&record[key..area]);
    lock.area.copy_from_slice(&record[area..]);
    Ok(lock)
}
