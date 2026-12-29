//! Calls 128 to 143: what came to the calls every program needs once their
//! group was full. Random numbers, universal time and setting the clock, what the
//! system does its work with, the level of a program, and libraries.

use alloc::sync::Arc;

use duffos_abi::{DateTime, Error, SystemState, call, library as abi, random as limits};
use duffos_secrets::Zeroizing;

use super::{Outcome, programs};
use crate::arch::percpu;
use crate::drivers::rtc;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::{self, heap, keeper, large, phys, swap};
use crate::net::clock::{self, SetError};
use crate::user::Process;
use crate::user::access::{check, copy_in, copy_out, length, record_out, text_in, unused};
use crate::user::{level, library, tasks};
use crate::{acpi, random, rights, task, touchpad};

/// How long a program waits for random numbers, if there is not enough yet to
/// make them from.
const RANDOM_WAIT_MS: u64 = 3_000;

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::RANDOM => unused(&a[2..]).and_then(|()| random_numbers(process, a[0], a[1])),
        // The clock is there or it is not; the program can do nothing about it.
        call::CLOCK_UTC => unused(&a).and_then(|()| clock::utc().ok_or(Error::NotOffered)),
        call::SYSTEM_STATE => unused(&a[2..]).and_then(|()| record_out(process, &state(), a[0], a[1])),
        call::PROGRAM_LEVEL => unused(&a[2..]).and_then(|()| {
            tasks::system_only(process)?;
            let program = u32::try_from(a[0]).map_err(|_| Error::NotFound)?;
            level::set_of_program(program, level::named(a[1])?).map(|before| before as u64)
        }),
        call::CLOCK_SET => unused(&a[1..]).and_then(|()| set_clock(process, a[0])),
        call::LIBRARY_OPEN => unused(&a[3..]).and_then(|()| open_library(process, a[0], a[1], a[2])),
        call::PROGRAM_START => unused(&a[2..]).and_then(|()| programs::start(process, a[0], a[1])),
        call::PROGRAM_ENVIRONMENT => unused(&a[2..]).and_then(|()| environment_out(process, a[0], a[1])),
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
    // it. It may become a key, so nothing of it stays behind here.
    let mut piece = Zeroizing::new([0; 256]);
    let mut done = 0;
    while done < bytes {
        let count = (bytes - done).min(piece.len());
        random::fill(&mut piece[..count]);
        copy_out(process, address + done as u64, &piece[..count])?;
        done += count;
    }
    Ok(0)
}

/// Puts a library into the memory of the program, and answers where the table of its functions is.
fn open_library(process: &Process, name: u64, name_len: u64, interface: u64) -> Result<u64, Error> {
    if name_len > abi::MAX_NAME_BYTES as u64 {
        return Err(Error::BadArgument);
    }
    let name = text_in(process, name, name_len)?;
    // Nothing from an earlier call is to be taken for the reason of this one.
    process.set_detail(format_args!(""));
    library::open(process, &name, u32::try_from(interface).map_err(|_| Error::WrongVersion)?)
}

/// Hands the program the environment that it was started with, if its buffer holds all of it. Answers how long
/// that is.
fn environment_out(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let environment = process.environment.as_ref().map_or(&[][..], |environment| environment.as_slice());
    if environment.len() as u64 <= buffer_len {
        copy_out(process, buffer, environment)?;
    }
    Ok(environment.len() as u64)
}

/// What the system does its work with.
fn state() -> SystemState {
    let in_use = percpu::running_count();
    let present = acpi::get().and_then(|acpi| acpi.madt.as_ref()).map_or(1, |madt| madt.enabled_cpus);
    let (free, tracked) = phys::frame_counts();
    let bytes = |pages: usize| pages as u64 * PAGE_SIZE;
    let swap = swap::state();
    SystemState {
        // The table of the firmware may leave out the one that runs this.
        processors: present.max(in_use) as u32,
        processors_in_use: in_use as u32,
        memory_bytes: bytes(tracked),
        memory_free: bytes(free),
        kept_back: bytes(mm::user::kept_back()),
        kernel_heap: heap::usage().0 as u64 + large::usage().1,
        programs_ended_for_memory: keeper::programs_ended(),
        swap_off: swap.is_off.into(),
        swap_bytes: swap.bytes,
        swap_free: swap.free,
        swapped_out: swap.moved_out,
        swapped_in: swap.moved_in,
        touchpads: touchpad::count(),
        threads: task::threads_of_programs() as u32,
        most_threads: task::MAX_PROGRAM_TASKS as u32,
        reserved_behind: 0,
    }
}

/// Sets the clock of the computer to what a program of the system has from the
/// user. It is everybody's clock, so with accounts this takes an administrator.
fn set_clock(process: &Process, address: u64) -> Result<u64, Error> {
    rights::administrator(process)?;
    let mut bytes = [0; size_of::<DateTime>()];
    copy_in(process, address, &mut bytes)?;
    let wanted: DateTime = duffos_abi::from_bytes(&bytes).ok_or(Error::BadArgument)?;
    let time = rtc::DateTime {
        year: wanted.year,
        month: wanted.month,
        day: wanted.day,
        hour: wanted.hour,
        minute: wanted.minute,
        second: wanted.second,
    };
    match clock::set(&time) {
        Ok(()) => Ok(0),
        Err(SetError::FromNetwork) => Err(Error::NotAllowed),
        Err(SetError::NoSuchDate) => Err(Error::BadArgument),
        Err(SetError::NoClock) => Err(Error::NotOffered),
    }
}
