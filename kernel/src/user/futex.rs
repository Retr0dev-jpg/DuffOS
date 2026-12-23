//! Waiting until somebody changes a number in the memory of a program.
//!
//! Two threads share a number, a lock for example. As long as it is free nobody asks the
//! kernel. The one that finds it taken comes here and says what it has seen, and waits,
//! unless something else is there by now. Whoever changes the number afterwards says so. Why
//! no change is missed that way stands in [`duffos_kcore::futex`].

use duffos_abi::Error;

use super::Process;
use super::thread::Until;
use crate::task;

/// The numbers have 32 bits, and lie where a processor reads one in one piece.
fn check(address: u64) -> Result<(), Error> {
    if address.is_multiple_of(4) { Ok(()) } else { Err(Error::BadArgument) }
}

/// Waits until [`wake`] is called for the address. Answers 0 then, and 1 at once if the number
/// there is not the `expected` one.
pub(super) fn wait(process: &Process, address: u64, expected: u64, milliseconds: u64) -> Result<u64, Error> {
    check(address)?;
    let expected = u32::try_from(expected).map_err(|_| Error::BadArgument)?;
    let until = Until::after(milliseconds);
    let me = task::current().index();
    // There is room for every thread that the program can have.
    process.waiters.lock().enter(address, me);
    // First the list, then the number.
    let found = process.with_memory(|memory| memory.space.read_number(address).ok_or(Error::BadAddress));
    let ends = match found {
        Err(error) => Err(error),
        Ok(number) if number != expected => Ok(1),
        Ok(_) => loop {
            if !process.waiters.lock().waits(me) {
                return Ok(0);
            }
            if process.is_killed() {
                break Err(Error::Interrupted);
            }
            if !until.wait() {
                break Err(Error::TimedOut);
            }
        },
    };
    // Whoever has woken it in the meantime counts on it.
    if process.waiters.lock().leave(me) { ends } else { Ok(0) }
}

/// Wakes `count` threads of the program at most that wait at the address, those first that
/// have waited longest. Answers how many.
pub(super) fn wake(process: &Process, address: u64, count: u64) -> Result<u64, Error> {
    check(address)?;
    let woken = process.waiters.lock().wake(address, count);
    // Nobody has to make room for them at once: whoever lets go of a lock mostly wants it
    // again in a moment, and would find it taken each time.
    task::wake_all_soon(woken);
    Ok(woken.len() as u64)
}
