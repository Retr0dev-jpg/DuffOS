//! Calls 0 to 15: what every program needs. Its end, its output, the time, and
//! memory.

use alloc::sync::Arc;

use duffos_abi::handle::{CURRENT, OUTPUT};
use duffos_abi::{DateTime, Error, FOREVER, MemoryInfo, call};

use super::Outcome;
use crate::mm::memmap::PAGE_SIZE;
use crate::user::{Process, files};
use crate::user::access::copy_out;
use crate::{task, time};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        // The code is the low half of the register, as a signed number.
        call::EXIT => return Outcome::Exit(a[0] as i32),
        // What it is started with goes to handle 1, and waits for as long as it takes.
        call::WRITE => files::write(process, OUTPUT.into(), [a[0], a[1]], CURRENT, FOREVER),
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
        task::wait_timeout(time::ms_of(end - now).min(1000));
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
