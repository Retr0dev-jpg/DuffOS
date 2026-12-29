//! Test builds only: the call that lets a program of the system bring the
//! kernel down on purpose, or prepare it for a test.
//!
//! The Command Prompt of a test build has a command `crash` for each of
//! these. What they show is what the kernel does when its own code fails:
//! the panic screen, the guard page under a stack, the end of memory, a lock
//! that is taken twice or out of order, the ways of turning the machine off
//! one after the other. A program cannot
//! do any of that to the kernel by itself, which is the point of running
//! it in ring 3; so the kernel does it to itself, when asked. Two of them do
//! no harm and are there to show that: the kernel uses the vector registers of
//! the program that asks, and it keeps all processors busy with each other
//! (`stress_test.rs`). One more asks the user what the system asks about passwords and
//! permissions, for the pictures of it (`gui/desktop/guard/trial.rs`).

use alloc::boxed::Box;
use alloc::vec;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_abi::{Error, test};
use duffos_fs::WriteMode;
use duffos_guard::rules::Need;

use super::access::{copy_out, path_in, text_in};
use super::{Process, stress_test};
use crate::arch::fpu;
use crate::gui::desktop::guard::trial;
#[cfg(feature = "test-mirror")]
use crate::gui::timing;
use crate::mm::{heap, large, phys, refusals, scarce};
use crate::sync::{Mutex, SpinLock};
use crate::klog::log_warn;
use crate::{acpi, crash, economy, firmware, fs, klog, power, rights, task, time, users};

/// Megabytes taken by [`test::TAKE_MEMORY`] so far.
static TAKEN: AtomicU64 = AtomicU64::new(0);

pub fn call(process: &Process, what: u64, a: u64, b: u64) -> Result<u64, Error> {
    if !process.is_system() {
        return Err(Error::NotAllowed);
    }
    match what {
        test::PANIC => match a {
            test::PANIC_PLAIN => panic!("crash requested at the command prompt"),
            test::PANIC_SPIN_LOCK_TWICE => Ok(take_spin_lock_twice()),
            test::PANIC_MUTEX_TWICE => Ok(take_mutex_twice()),
            test::PANIC_LOCK_ORDER => Ok(take_locks_in_both_orders()),
            test::PANIC_IN_A_LINE => klog::panic_in_a_line(),
            test::PANIC_IN_A_REQUEST => {
                crash::test_hooks::disk().ok_or(Error::NotOffered)?.panic_in_a_request();
                Err(Error::Unknown)
            }
            test::PANIC_WHILE_WRITING => panic_while_writing(),
            test::PANIC_IN_THE_SCHEDULER => task::panic_in_the_scheduler().map(|()| 0).map_err(|_| Error::NoMemory),
            _ => Err(Error::BadArgument),
        },
        test::FAULT => {
            // SAFETY: not safe at all, on purpose: the address is not
            // mapped, so the write raises a page fault inside the kernel.
            unsafe { core::ptr::write_volatile(0x0000_7FFF_DEAD_B000 as *mut u8, 0) };
            Ok(0)
        }
        test::STACK => Ok(use_up_the_stack(0)),
        test::TAKE_MEMORY => {
            // A megabyte at a time, and none of it is given back.
            for _ in 0..a {
                Box::leak(vec![0u8; 1 << 20].into_boxed_slice());
                TAKEN.fetch_add(1, Ordering::Relaxed);
            }
            Ok(TAKEN.load(Ordering::Relaxed))
        }
        test::SKIP_POWER_METHODS => {
            let count = u8::try_from(a).map_err(|_| Error::BadArgument)?;
            power::test_hooks::skip_methods(count);
            Ok(0)
        }
        test::LEAVE_ACPI => Ok(power::test_hooks::leave_acpi_mode() as u64),
        test::WRITE_TEST_PROGRAM => {
            let path = path_in(process, a, b)?;
            let file = super::test_program().ok_or(Error::NoMemory)?;
            rights::with_files(process, |judge| judge.files().write(&judge.file(&path, Need::Write)?, &file, WriteMode::Replace))?;
            Ok(file.len() as u64)
        }
        test::MEMORY => {
            let (free_frames, _) = phys::frame_counts();
            // What the heap has grown by it keeps, and a large piece is only there while it is used.
            let heap_bytes = heap::usage().0 as u64 + large::usage().1;
            let mut record = [0u8; 16];
            record[..8].copy_from_slice(&(free_frames as u64).to_le_bytes());
            record[8..].copy_from_slice(&heap_bytes.to_le_bytes());
            copy_out(process, a, &record)?;
            Ok(0)
        }
        test::LEND_REGISTERS => {
            fpu::lend(fpu::spoil);
            Ok(0)
        }
        test::GUARD_QUESTIONS => trial::show(process, a),
        test::PROCESSORS => match a {
            test::PROCESSORS_PRETEND => {
                economy::test_hooks::pretend_speed();
                Ok(0)
            }
            test::PROCESSORS_TIMERS => Ok(time::interrupt_count()),
            test::PROCESSORS_COUNTER => time::counter_ms().ok_or(Error::Busy),
            _ => Err(Error::BadArgument),
        },
        test::POWER_CUT => {
            users::test_hooks::stop_after(a, b);
            Ok(0)
        }
        #[cfg(feature = "test-mirror")]
        test::WAYS_TO_THE_SCREEN => {
            timing::report_ways();
            Ok(0)
        }
        test::REPORT_PLACE => {
            let done = match a {
                test::REPORT_PLACE_DAMAGED => crash::test_hooks::damage(),
                test::REPORT_PLACE_WRONG => crash::test_hooks::mislead(),
                _ => return Err(Error::BadArgument),
            };
            if done { Ok(0) } else { Err(Error::NotOffered) }
        }
        test::FIRMWARE => {
            let done = match a {
                test::FIRMWARE_CRASHES => firmware::test_hooks::spoil_next_write(false),
                test::FIRMWARE_HANGS => firmware::test_hooks::spoil_next_write(true),
                test::FIRMWARE_WRITTEN_TO => firmware::test_hooks::write_to_its_code(),
                test::FIRMWARE_OUTSIDE => firmware::test_hooks::run_it_outside(),
                _ => return Err(Error::BadArgument),
            };
            done.map(|()| 0).ok_or(Error::NotOffered)
        }
        test::ACPI_RESOURCES => {
            let name = text_in(process, a, b)?;
            acpi::firmware::test_hooks::report(&name).map_err(|error| {
                log_warn!("Devices of the firmware — {error}");
                Error::Unknown
            })
        }
        test::ACPI_EVENT => {
            let number = u8::try_from(a).map_err(|_| Error::BadArgument)?;
            if acpi::events::test_hooks::raise(number.into(), b) { Ok(0) } else { Err(Error::NotFound) }
        }
        test::GATE => super::gate_test::call(process, a, b),
        test::REFUSE_MEMORY => {
            let per_mille = u32::try_from(a).ok().filter(|&per_mille| per_mille <= 1000).ok_or(Error::BadArgument)?;
            let [small, larger] = refusals::begin(per_mille, b);
            Ok(u64::from(larger) << 32 | u64::from(small))
        }
        test::TAKE_THE_MOST => scarce::take_the_most(a).map(|pages| pages as u64).ok_or(Error::NoMemory),
        test::TAKE_TOO_MUCH => {
            let missing = usize::try_from(a).map_err(|_| Error::BadArgument)?;
            scarce::take_too_much(missing, b).map(|pages| pages as u64).ok_or(Error::NoMemory)
        }
        test::STRESS => {
            let small = |number: u64| u16::try_from(number).map(u64::from).map_err(|_| Error::BadArgument);
            stress_test::run(small(a)?, small(b)?)
        }
        _ => Err(Error::BadArgument),
    }
}

/// Wants a spin lock that this processor holds.
fn take_spin_lock_twice() -> u64 {
    static LOCK: SpinLock<u64> = SpinLock::new("crash-test spin lock", 0);
    let first = LOCK.lock();
    let second = LOCK.lock();
    *first + *second
}

/// Wants a mutex that this task holds.
fn take_mutex_twice() -> u64 {
    static LOCK: Mutex<u64> = Mutex::new("crash-test mutex", 0);
    let first = LOCK.lock();
    let second = LOCK.lock();
    *first + *second
}

/// Takes two locks in one order and then in the other. With one task that is
/// no harm; with two at the same time each could hold what the other wants.
fn take_locks_in_both_orders() -> u64 {
    static OUTER: Mutex<u64> = Mutex::new("crash-test outer", 0);
    static INNER: Mutex<u64> = Mutex::new("crash-test inner", 0);
    let sum = {
        let outer = OUTER.lock();
        let inner = INNER.lock();
        *outer + *inner
    };
    let inner = INNER.lock();
    let outer = OUTER.lock();
    sum + *outer + *inner
}

/// Panics at a moment when another task is in the middle of a request to the disk,
/// on another processor if there is one, for a file that it writes over and over.
fn panic_while_writing() -> Result<u64, Error> {
    /// The file, and how much is written to it each time.
    const PATH: &str = "/crash-test.bin";
    const BYTES: usize = 512 * 1024;
    /// How often the disk is found free before this is given up.
    const LOOKS: u32 = 10_000;
    let disk = crash::test_hooks::disk().ok_or(Error::NotOffered)?;
    task::spawn("crash-test", || {
        let contents = vec![0x5A; BYTES];
        while fs::write(PATH, &contents, WriteMode::Replace).is_ok() {}
    })
    .map_err(|_| Error::NoMemory)?;
    // Not the first request that comes along: the file system is to be busy too.
    task::sleep_ms(200);
    for _ in 0..LOOKS {
        if disk.is_busy() {
            panic!("crash requested while another task writes to the disk");
        }
        task::yield_now();
    }
    Err(Error::TimedOut)
}

/// Calls itself until the stack of the task is used up.
#[allow(unconditional_recursion)]
#[inline(never)]
fn use_up_the_stack(depth: u64) -> u64 {
    // Something on the stack that the compiler cannot optimize away.
    let mut ballast = [depth; 32];
    core::hint::black_box(&mut ballast);
    use_up_the_stack(depth + 1) + ballast[0]
}
