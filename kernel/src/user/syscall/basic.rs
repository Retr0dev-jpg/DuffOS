//! Calls 0 to 15: what every program needs. Its end, its output, the time, and
//! memory.

use alloc::sync::Arc;

use duffos_abi::{DateTime, Error, MemoryInfo, call};

use super::Outcome;
use crate::mm::memmap::PAGE_SIZE;
use crate::user::Process;
use crate::user::access::{check, copy_in, copy_out, length};
use crate::user::process::{OUTPUT_BYTES, Pipe, WAIT_STEP_MS};
use crate::{task, time};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        // The code is the low half of the register, as a signed number.
        call::EXIT => return Outcome::Exit(a[0] as i32),
        call::WRITE => write(process, a[0], a[1]),
        call::UPTIME => Ok(time::uptime_ms()),
        call::CLOCK => clock(process, a[0]),
        call::SLEEP => sleep(process, a[0]),
        call::YIELD => {
            task::yield_now();
            Ok(0)
        }
        call::MEMORY_MAP => process.with_memory(|memory| memory.map(a[0])),
        call::MEMORY_UNMAP => process.with_memory(|memory| memory.unmap(a[0], a[1])).map(|()| 0),
        call::MEMORY_INFO => memory_info(process, a[0]),
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// Puts as much of `bytes` into the pipe as there is room for, and waits
/// for room for the rest. Returns `false` if the program is being ended
/// before all of it was taken.
fn pipe_write(process: &Process, pipe: &Pipe, mut bytes: &[u8]) -> bool {
    let all_taken = loop {
        pipe.writers.enter();
        if pipe.abandoned.load(core::sync::atomic::Ordering::Acquire) {
            // Nobody reads any more.
            break true;
        }
        let taken = {
            let mut data = pipe.data.lock();
            let taken = OUTPUT_BYTES.saturating_sub(data.len()).min(bytes.len());
            // Room for this much was set aside when the pipe was made.
            data.extend(&bytes[..taken]);
            taken
        };
        bytes = &bytes[taken..];
        if taken > 0 {
            process.watchers.wake_all_soon();
        }
        if bytes.is_empty() {
            break true;
        }
        if process.is_killed() {
            break false;
        }
        task::wait_timeout(WAIT_STEP_MS);
    };
    pipe.writers.leave();
    all_taken
}

fn write(process: &Process, address: u64, length: u64) -> Result<u64, Error> {
    let length = self::length(length)?;
    check(process, address, length, false)?;
    let mut buffer = [0u8; 512];
    let mut done = 0;
    while done < length {
        let piece = (length - done).min(buffer.len());
        copy_in(process, address + done as u64, &mut buffer[..piece])?;
        // Without a reader the bytes go nowhere.
        if let Some(pipe) = &process.output
            && !pipe_write(process, pipe, &buffer[..piece])
        {
            break;
        }
        done += piece;
    }
    Ok(done as u64)
}

fn clock(process: &Process, address: u64) -> Result<u64, Error> {
    let now = match crate::net::clock::now() {
        Ok(now) => DateTime {
            year: now.year,
            month: now.month,
            day: now.day,
            hour: now.hour,
            minute: now.minute,
            second: now.second,
            valid: 1,
        },
        Err(_) => DateTime::default(),
    };
    copy_out(process, address, duffos_abi::bytes_of(&now))?;
    Ok(0)
}

fn sleep(process: &Process, milliseconds: u64) -> Result<u64, Error> {
    // One more tick, because the current one has already begun.
    let end = time::ticks().saturating_add((milliseconds / time::MS_PER_TICK).saturating_add(2));
    loop {
        if process.is_killed() {
            return Err(Error::Interrupted);
        }
        let now = time::ticks();
        if now >= end {
            return Ok(0);
        }
        task::wait_timeout(((end - now).saturating_mul(time::MS_PER_TICK)).min(1000));
    }
}

fn memory_info(process: &Process, address: u64) -> Result<u64, Error> {
    let info = process.with_memory(|memory| {
        Ok(MemoryInfo {
            used: memory.space.pages() as u64 * PAGE_SIZE,
            limit: memory.space.limit_pages() as u64 * PAGE_SIZE,
        })
    })?;
    copy_out(process, address, duffos_abi::bytes_of(&info))?;
    Ok(0)
}
