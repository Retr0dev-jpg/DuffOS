//! Calls 160 to 175: volumes, and more about files.

use alloc::sync::Arc;

use duffos_abi::{Error, call};

use super::Outcome;
use super::files::{failed, may_change};
use crate::fs;
use crate::user::Process;
use crate::user::access::path_in;

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::FS_SYNC => fs_sync(process, a[0], a[1]),
        call::FS_REPLACE => fs_replace(process, a[0], a[1], a[2], a[3]),
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// The path says which volume is meant. So far there is one, and every path
/// is on it, whether something is there or not. Any program may ask for this:
/// it changes nothing.
fn fs_sync(process: &Process, path: u64, path_len: u64) -> Result<u64, Error> {
    path_in(process, path, path_len)?;
    fs::sync().map_err(|error| failed(process, error))?;
    Ok(0)
}

fn fs_replace(process: &Process, from: u64, from_len: u64, to: u64, to_len: u64) -> Result<u64, Error> {
    let from = path_in(process, from, from_len)?;
    let to = path_in(process, to, to_len)?;
    may_change(process, &from)?;
    may_change(process, &to)?;
    fs::replace(&from, &to).map_err(|error| failed(process, error))?;
    Ok(0)
}
