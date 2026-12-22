//! Calls 48 to 63: the registry.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;

use duffos_abi::{Error, call};
use duffos_registry::{Change, Value, Who};

use super::{Outcome, failed};
use crate::registry::{self, NoChange};
use crate::user::Process;
use crate::user::access::{bytes_in, text_in, text_out};

/// The longest text of a value of the registry a call takes: a list of as
/// many items as a list can have, each as long as an item can be and
/// written with every character escaped.
const MAX_VALUE_TEXT_BYTES: usize = 64 * 1024;

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::REGISTRY_READ => registry_read(process, a[0], a[1], a[2], a[3]),
        call::REGISTRY_WRITE => registry_write(process, a[0], a[1], a[2], a[3]),
        call::REGISTRY_REMOVE => registry_remove(process, a[0], a[1]),
        call::REGISTRY_LIST => registry_list(process, a[0], a[1], a[2], a[3]),
        call::REGISTRY_WATCH => registry_watch(process, a[0], a[1], a[2], a[3]),
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// Who the program is to the registry: a program of the system may change
/// every key, any other one the keys of its own branch.
fn registry_who(process: &Process) -> Who<'_> {
    if process.is_system() { Who::System } else { Who::Program(process.registry_id()) }
}

/// The error of the registry as a program sees it.
fn registry_error(error: duffos_registry::Error) -> Error {
    match error {
        duffos_registry::Error::Key(_) => Error::BadKey,
        duffos_registry::Error::Value(_) => Error::BadValue,
        duffos_registry::Error::BranchFull => Error::BranchFull,
        duffos_registry::Error::NotAllowed => Error::NotAllowed,
    }
}

fn registry_read(process: &Process, key: u64, key_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let key = text_in(process, key, key_len)?;
    let value = registry::read(&key).map_err(|_| Error::BadKey)?.ok_or(Error::NotFound)?;
    text_out(process, &format!("{value}"), buffer, buffer_len)
}

fn registry_write(process: &Process, key: u64, key_len: u64, value: u64, value_len: u64) -> Result<u64, Error> {
    let key = text_in(process, key, key_len)?;
    let value = String::from_utf8(bytes_in(process, value, value_len, MAX_VALUE_TEXT_BYTES)?).map_err(|_| Error::BadText)?;
    let value = Value::parse(&value).map_err(|_| Error::BadValue)?;
    let written = registry::write(&key, value, registry_who(process)).map_err(registry_error)?;
    // The value is in use; what failed is the way to the disk.
    written.stored.map_err(|error| failed(process, error))?;
    Ok(u64::from(written.change != Change::Unchanged))
}

fn registry_remove(process: &Process, key: u64, key_len: u64) -> Result<u64, Error> {
    let key = text_in(process, key, key_len)?;
    match registry::remove(&key, registry_who(process)).map_err(registry_error)? {
        None => Ok(0),
        Some(stored) => {
            stored.map_err(|error| failed(process, error))?;
            Ok(1)
        }
    }
}

fn registry_list(process: &Process, key: u64, key_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let key = text_in(process, key, key_len)?;
    let entries = registry::list(&key).map_err(|_| Error::BadKey)?;
    let mut text = String::new();
    for entry in entries {
        text.push_str(&format!("{} = {}\n", entry.key, entry.value));
    }
    text_out(process, &text, buffer, buffer_len)
}

fn registry_watch(process: &Process, key: u64, key_len: u64, since: u64, milliseconds: u64) -> Result<u64, Error> {
    let key = text_in(process, key, key_len)?;
    match registry::wait_for_change(&key, since, milliseconds, &|| process.is_killed()).map_err(|_| Error::BadKey)? {
        Ok(count) => Ok(count),
        Err(NoChange::TimedOut) => Err(Error::TimedOut),
        Err(NoChange::Stopped) => Err(Error::Interrupted),
    }
}
