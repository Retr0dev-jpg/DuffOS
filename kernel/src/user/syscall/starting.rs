//! Calls 208 to 223: disks as such ([`disks`] does the work), how this system was
//! started and what the next start does, and the variables of the firmware that say what
//! is started. For programs of the system only.

use duffos_abi::{BootInfo, Error, boot, call};
use duffos_boot::next::NextStart;
use duffos_boot::secure::SecureBoot;
use duffos_boot::variables;
use duffos_fs::block::BlockDevice;
use duffos_fs::disk::Place;
use duffos_lang::shown;

use super::Outcome;
use crate::boot::origin;
use crate::drivers::disk;
use crate::esp::NoEsp;
use crate::firmware::{self, Failure};
use crate::{next_start, proof, rights};
use crate::user::access::{bytes_in, copy_out, record_out, text_in, unused};
use crate::user::{Process, disks};

pub(super) fn call(process: &Process, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::DISK_LIST => unused(&a[2..]).and_then(|()| disks::list(process, a[0], a[1])),
        call::DISK_READ => unused(&a[4..]).and_then(|()| disks::read(process, a[0], a[1], a[2], a[3])),
        call::DISK_CLAIM => unused(&a[4..]).and_then(|()| disks::claim(process, a[0], a[1], a[2], a[3])),
        call::DISK_RELEASE => unused(&a[1..]).and_then(|()| disks::release(process, a[0])),
        call::DISK_WRITE => unused(&a[4..]).and_then(|()| disks::write(process, a[0], a[1], a[2], a[3])),
        call::DISK_FLUSH => unused(&a[1..]).and_then(|()| disks::flush(process, a[0])),
        call::BOOT_INFO => unused(&a[2..]).and_then(|()| boot_info(process, a[0], a[1])),
        call::BOOT_NEXT => unused(&a[1..]).and_then(|()| boot_next(process, a[0])),
        call::FIRMWARE_READ => unused(&a[4..]).and_then(|()| read(process, a)),
        call::FIRMWARE_WRITE => unused(&a[4..]).and_then(|()| write(process, a)),
        call::FIRMWARE_AGAIN => unused(&a).and_then(|()| try_the_firmware_again(process)),
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// How this system was started.
fn boot_info(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    if !process.is_system() {
        return Err(Error::NotAllowed);
    }
    let mut info = BootInfo::empty();
    if let Some(root) = origin::root() {
        info.root_disk = root.disk as u32;
        info.root_partition = root.partition;
        info.root_guid = root.guid.0;
        if disk::open(root.disk).is_some_and(|disk| *disk.place() == Place::Memory) {
            info.flags |= boot::LIVE;
        }
    }
    if firmware::is_left_alone() {
        info.flags |= boot::FIRMWARE_LEFT_ALONE;
    }
    if let Some(start) = origin::start() {
        let options = &start.options;
        for (flag, is_set) in [
            (boot::MANAGER, options.manager),
            (boot::SAFE, options.safe),
            (boot::RECOVERY, options.recovery),
            (boot::TRIAL, options.trial.is_some()),
            (boot::ON_TRIAL, proof::goes_back_to().is_some()),
            (boot::WENT_BACK, options.refused.is_some()),
        ] {
            if is_set {
                info.flags |= flag;
            }
        }
        // What did not get to the desktop is known from the beginning if that was the
        // start before this one.
        let refused = options.refused.as_deref().unwrap_or_default();
        let others = proof::others();
        let before = others.and_then(|others| others.before.as_deref()).unwrap_or_default();
        let failed = others.and_then(|others| others.failed.as_deref()).unwrap_or(refused);
        info.set_versions(refused, before, failed);
        info.secure_boot = match start.secure_boot {
            SecureBoot::NotOffered => boot::SECURE_BOOT_NOT_OFFERED,
            SecureBoot::Off => boot::SECURE_BOOT_OFF,
            SecureBoot::On => boot::SECURE_BOOT_ON,
            SecureBoot::SetupMode => boot::SECURE_BOOT_SETUP,
        };
        // The firmware counts in sectors of the disk, so where the partition is can only
        // be said of a disk that was found.
        if let Some(disk) = origin::disk().and_then(disk::open) {
            info.boot_disk = disk.number() as u32;
            if let Some(partition) = start.origin.partition {
                info.boot_partition = partition.number;
                (info.boot_first, info.boot_sectors) = partition.in_units(disk.native_sector_bytes());
                info.boot_guid = partition.guid.map_or([0; 16], |guid| guid.0);
            }
        }
    }
    info.offers = next_start::offers().fold(0, |offers, next| offers | 1 << next.number());
    info.next = next_start::asked().map_or(boot::NEXT_NOTHING, NextStart::number);
    record_out(process, &info, buffer, buffer_len)
}

/// Has the next start do something, or nothing special.
fn boot_next(process: &Process, what: u64) -> Result<u64, Error> {
    rights::administrator(process)?;
    let what = u32::try_from(what).map_err(|_| Error::BadArgument)?;
    let what = match NextStart::from_number(what) {
        None if what != boot::NEXT_NOTHING => return Err(Error::BadArgument),
        what => what,
    };
    next_start::ask(what).map_err(|failure| {
        let error = match &failure {
            next_start::Failure::Not(_) | next_start::Failure::Record | next_start::Failure::Esp(NoEsp::NotFound) => {
                Error::NotOffered
            }
            next_start::Failure::Esp(NoEsp::InUse) => Error::InUse,
            next_start::Failure::Firmware(failure) => return failed(process, failure),
            // It has words of its own only where the error does not say it all.
            next_start::Failure::Esp(NoEsp::Volume(error)) => return super::failed(process, *error),
        };
        process.set_detail(format_args!("{}", shown(&failure)));
        error
    })?;
    Ok(0)
}

/// The error for the program. What the firmware said goes with it, for
/// [`call::ERROR_DETAIL`], in the language of the user.
fn failed(process: &Process, failure: &Failure) -> Error {
    process.set_detail(format_args!("{}", shown(failure)));
    match failure {
        Failure::NotOffered | Failure::Spoiled(_) => Error::NotOffered,
        Failure::NoRoom | Failure::TooLong | Failure::Said { .. } => Error::FirmwareError,
    }
}

/// The error for a variable that is not one of those programs have to do with. It says it all, and
/// the words of an earlier error must not be taken for the reason.
fn none_of_its_business(process: &Process) -> Error {
    process.set_detail(format_args!(""));
    Error::NotAllowed
}

fn read(process: &Process, [name, name_len, buffer, buffer_len, ..]: [u64; 6]) -> Result<u64, Error> {
    let name = text_in(process, name, name_len)?;
    rights::administrator(process)?;
    if !variables::may_read(&name) {
        return Err(none_of_its_business(process));
    }
    let value = firmware::read(&name).map_err(|failure| failed(process, &failure))?.ok_or(Error::NotFound)?;
    if !value.is_empty() && value.len() as u64 <= buffer_len {
        copy_out(process, buffer, &value)?;
    }
    Ok(value.len() as u64)
}

fn write(process: &Process, [name, name_len, data, data_len, ..]: [u64; 6]) -> Result<u64, Error> {
    let name = text_in(process, name, name_len)?;
    rights::administrator(process)?;
    if !variables::may_write(&name) {
        return Err(none_of_its_business(process));
    }
    let data = bytes_in(process, data, data_len, variables::MAX_BYTES)?;
    if !variables::fits(&name, &data) {
        return Err(Error::BadArgument);
    }
    firmware::write(&name, &data).map_err(|failure| failed(process, &failure))?;
    Ok(0)
}

fn try_the_firmware_again(process: &Process) -> Result<u64, Error> {
    rights::administrator(process)?;
    firmware::try_again().map_err(|error| super::failed(process, error))?;
    Ok(0)
}
