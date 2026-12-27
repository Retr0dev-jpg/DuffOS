//! Calls 233 to 235: the lock of an encrypted disk. For programs of the system only. What they
//! do is in [`crate::disklock`]. The password the guard asks for: no program ever sees it.

use core::mem::{offset_of, size_of};

use duffos_abi::{DiskLockInfo, Error, NewDiskLock, call, disk_lock};
use duffos_secrets::Secret;

use crate::disklock;
use crate::user::Process;
use crate::user::access::{check, copy_in, copy_out, record_out, unused};

pub(super) fn call(process: &Process, number: u64, [first, second, ..]: [u64; 6]) -> Result<u64, Error> {
    match number {
        call::DISK_LOCK_CREATE => create(process, first, second).map(|()| 0),
        call::DISK_LOCK_CHANGE => change(process, first, second).map(|()| 0),
        call::DISK_LOCK_INFO => {
            let mut info = DiskLockInfo { flags: 0, passwords: 0 };
            if let Some((passwords, has_recovery_key)) = disklock::root_opens_with() {
                info.passwords = passwords as u32;
                info.flags = disk_lock::ENCRYPTED | if has_recovery_key { disk_lock::HAS_RECOVERY_KEY } else { 0 };
            }
            record_out(process, &info, first, second)
        }
        _ => Err(Error::BadCall),
    }
}

/// Does something with the recovery key that stands at an address of the program, with zeros
/// behind it. It is wiped here afterwards.
fn with_recovery_key<T>(process: &Process, address: u64, what: impl FnOnce(&str) -> Result<T, Error>) -> Result<T, Error> {
    let mut bytes = Secret::<{ disk_lock::RECOVERY_TEXT_BYTES }>::empty();
    copy_in(process, address, &mut bytes[..])?;
    let text = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
    what(str::from_utf8(text).map_err(|_| Error::BadText)?)
}

fn create(process: &Process, record: u64, length: u64) -> Result<(), Error> {
    if length != size_of::<NewDiskLock>() as u64 {
        return Err(Error::BadArgument);
    }
    // Nobody is to think of a password for something that cannot be handed over.
    check(process, record, size_of::<NewDiskLock>(), true)?;
    let mut bytes = [0; size_of::<u64>()];
    copy_in(process, record, &mut bytes)?;
    let (key, area) = with_recovery_key(process, record + offset_of!(NewDiskLock, recovery) as u64, |text| {
        disklock::create(process, u64::from_le_bytes(bytes), text)
    })?;
    copy_out(process, record + offset_of!(NewDiskLock, key) as u64, &key[..])?;
    copy_out(process, record + offset_of!(NewDiskLock, area) as u64, &area)
}

fn change(process: &Process, what: u64, value: u64) -> Result<(), Error> {
    match what {
        disk_lock::PASSWORD => {
            unused(&[value])?;
            disklock::set_password(process)
        }
        disk_lock::RECOVERY_KEY => with_recovery_key(process, value, |text| disklock::set_recovery_key(process, text)),
        _ => Err(Error::BadArgument),
    }
}
