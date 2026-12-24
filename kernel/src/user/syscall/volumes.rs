//! Calls 160 to 175: volumes, and more about files.

use alloc::sync::Arc;

use duffos_abi::{Error, call};

use super::Outcome;
use super::files::{failed, take_to};
use crate::fs;
use crate::user::Process;
use crate::user::access::path_in;

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::FS_SYNC => fs_sync(process, a[0], a[1]),
        call::FS_REPLACE => take_to(process, [a[0], a[1], a[2], a[3]], fs::replace),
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
