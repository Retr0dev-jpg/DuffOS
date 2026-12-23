//! Calls 144 to 159: the threads of a program. It has one so far, with which it was
//! started, and which has the number 1.

use alloc::sync::Arc;

use duffos_abi::{Error, call};

use super::Outcome;
use crate::user::access::unused;
use crate::user::{Process, level};

/// The calling thread, whatever its number is.
const CALLING: u64 = 0;
/// The thread that a program is started with.
const FIRST: u64 = 1;

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::THREAD_LEVEL => unused(&a[2..]).and_then(|()| set_level(process, a[0], a[1])),
        _ => Err(Error::BadCall),
    };
    result.into()
}

fn set_level(process: &Process, thread: u64, number: u64) -> Result<u64, Error> {
    let level = level::named(number)?;
    if !matches!(thread, CALLING | FIRST) {
        return Err(Error::NotFound);
    }
    level::set_of_thread(process, level).map(|before| before as u64)
}
