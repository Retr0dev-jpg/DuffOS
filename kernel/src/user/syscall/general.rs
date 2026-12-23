//! Calls 128 to 143: what came to the calls every program needs once their
//! group was full. Random numbers, universal time, and the level of a program.

use alloc::sync::Arc;

use duffos_abi::{Error, call, random as limits};

use super::Outcome;
use crate::user::Process;
use crate::user::access::{check, copy_out, length, unused};
use crate::user::{level, tasks};
use crate::{net, random};

/// How long a program waits for random numbers, if there is not enough yet to
/// make them from.
const RANDOM_WAIT_MS: u64 = 3_000;

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::RANDOM => unused(&a[2..]).and_then(|()| random_numbers(process, a[0], a[1])),
        // The clock is there or it is not; the program can do nothing about it.
        call::CLOCK_UTC => unused(&a).and_then(|()| net::clock::utc().ok_or(Error::NotOffered)),
        call::PROGRAM_LEVEL => unused(&a[2..]).and_then(|()| {
            tasks::system_only(process)?;
            let program = u32::try_from(a[0]).map_err(|_| Error::NotFound)?;
            level::set_of_program(program, level::named(a[1])?).map(|before| before as u64)
        }),
        _ => Err(Error::BadCall),
    };
    result.into()
}

fn random_numbers(process: &Process, address: u64, bytes: u64) -> Result<u64, Error> {
    let bytes = length(bytes)?;
    if bytes > limits::MAX_BYTES {
        return Err(Error::BadArgument);
    }
    check(process, address, bytes, true)?;
    if !random::wait_until_ready(RANDOM_WAIT_MS, &|| process.is_killed()) {
        return Err(if process.is_killed() { Error::Interrupted } else { Error::TimedOut });
    }
    // A piece at a time, so that interrupts are not kept waiting for all of
    // it.
    let mut piece = [0; 256];
    let mut done = 0;
    while done < bytes {
        let count = (bytes - done).min(piece.len());
        random::fill(&mut piece[..count]);
        copy_out(process, address + done as u64, &piece[..count])?;
        done += count;
    }
    Ok(0)
}
