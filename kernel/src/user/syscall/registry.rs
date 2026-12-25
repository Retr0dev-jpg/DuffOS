//! Calls 48 to 63: the registry. Which program may read and change which key is a matter of
//! [`rights::key`]: each its own, those of the system every key, and some of those only once
//! an administrator has agreed.

use alloc::string::String;
use alloc::sync::Arc;

use duffos_abi::{Error, call};
use duffos_guard::rules::Need;
use duffos_registry::{Change, Value, key as keys};

use super::{Outcome, failed};
use crate::registry::{self, NoChange};
use crate::{rights, room};
use crate::user::Process;
use crate::user::access::{bytes_in, text_in, text_out};

/// The longest text of a value of the registry a call takes: a list of as
/// many items as a list can have, each as long as an item can be and
/// written with every character escaped.
const MAX_VALUE_TEXT_BYTES: usize = 64 * 1024;

/// The least room for the names of the folders that [`call::REGISTRY_RESET`] answers.
const LEAST_BYTES_FOR_FOLDERS: u64 = 1024;

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::REGISTRY_READ => registry_read(process, a[0], a[1], a[2], a[3]),
        call::REGISTRY_WRITE => registry_write(process, a[0], a[1], a[2], a[3]),
        call::REGISTRY_REMOVE => registry_remove(process, a[0], a[1]),
        call::REGISTRY_LIST => registry_list(process, a[0], a[1], a[2], a[3]),
        call::REGISTRY_WATCH => registry_watch(process, a[0], a[1], a[2], a[3]),
        call::REGISTRY_RESET => registry_reset(process, a[0], a[1]),
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// A key that a program has passed, or the beginning of some, in the form the registry works
/// with, if the program may do this with it.
fn key_in(process: &Process, key: u64, key_len: u64, need: Need) -> Result<String, Error> {
    let key = keys::normalize(&text_in(process, key, key_len)?).map_err(|_| Error::BadKey)?;
    rights::key(process, &key, need)?;
    Ok(key)
}

/// The error of the registry as a program sees it.
fn registry_error(error: duffos_registry::Error) -> Error {
    match error {
        duffos_registry::Error::Key(_) => Error::BadKey,
        duffos_registry::Error::Value(_) => Error::BadValue,
        duffos_registry::Error::BranchFull => Error::BranchFull,
    }
}

fn registry_read(process: &Process, key: u64, key_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let key = key_in(process, key, key_len, Need::Read)?;
    let value = registry::read(&key).map_err(|_| Error::BadKey)?.ok_or(Error::NotFound)?;
    text_out(process, &room::text(|text| write!(text, "{value}")).map_err(|_| Error::NoMemory)?, buffer, buffer_len)
}

fn registry_write(process: &Process, key: u64, key_len: u64, value: u64, value_len: u64) -> Result<u64, Error> {
    let key = key_in(process, key, key_len, Need::Write)?;
    let value = String::from_utf8(bytes_in(process, value, value_len, MAX_VALUE_TEXT_BYTES)?).map_err(|_| Error::BadText)?;
    let value = Value::parse(&value).map_err(|_| Error::BadValue)?;
    let written = registry::write(&key, value).map_err(registry_error)?;
    // The value is in use; what failed is the way to the disk.
    written.stored.map_err(|error| failed(process, error))?;
    Ok(u64::from(written.change != Change::Unchanged))
}

fn registry_remove(process: &Process, key: u64, key_len: u64) -> Result<u64, Error> {
    let key = key_in(process, key, key_len, Need::Change)?;
    match registry::remove(&key).map_err(registry_error)? {
        None => Ok(0),
        Some(stored) => {
            stored.map_err(|error| failed(process, error))?;
            Ok(1)
        }
    }
}

fn registry_list(process: &Process, key: u64, key_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let key = text_in(process, key, key_len)?;
    // What it may not read is not there for it.
    let text = rights::with_readable(process, |may_read| registry::lines(&key, may_read))
        .map_err(|_| Error::BadKey)?
        .map_err(|_| Error::NoMemory)?;
    text_out(process, &text, buffer, buffer_len)
}

/// Puts the settings back to those of a new system.
fn registry_reset(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    rights::administrator(process)?;
    // Before anything is done: the answer says where the old settings are.
    if buffer_len < LEAST_BYTES_FOR_FOLDERS {
        return Err(Error::BadArgument);
    }
    let folders = registry::put_back().map_err(|error| failed(process, error))?;
    text_out(process, &folders.join("\n"), buffer, buffer_len)
}

fn registry_watch(process: &Process, key: u64, key_len: u64, since: u64, milliseconds: u64) -> Result<u64, Error> {
    let key = keys::normalize_prefix(&text_in(process, key, key_len)?).map_err(|_| Error::BadKey)?;
    rights::key(process, &key, Need::See)?;
    match registry::wait_for_change(&key, since, milliseconds, &|| process.is_killed()).map_err(|_| Error::BadKey)? {
        Ok(count) => Ok(count),
        Err(NoChange::TimedOut) => Err(Error::TimedOut),
        Err(NoChange::Stopped) => Err(Error::Interrupted),
    }
}
