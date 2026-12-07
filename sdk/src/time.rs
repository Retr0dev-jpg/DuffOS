//! Time: how long the system has run, the clock of the computer, and
//! waiting.

pub use duffos_abi::DateTime;
use duffos_abi::{Error, call};

use crate::sys;

/// Milliseconds since the system started.
pub fn uptime_ms() -> u64 {
    sys::ask_plain(call::UPTIME, [0; 6]).unwrap_or(0)
}

/// The date and the time of the clock of the computer, if it can be read.
pub fn now() -> Option<DateTime> {
    let mut now = DateTime::default();
    // SAFETY: the kernel writes one `DateTime` to the address, which is
    // that of a `DateTime` of this function.
    let answer = unsafe { sys::ask(call::CLOCK, [(&raw mut now) as u64, 0, 0, 0, 0, 0]) };
    (answer.is_ok() && now.valid != 0).then_some(now)
}

/// Gives the processor up for at least this long. Returns early, with
/// [`Error::Interrupted`], if the program is being ended.
pub fn sleep_ms(milliseconds: u64) -> Result<(), Error> {
    sys::ask_plain(call::SLEEP, [milliseconds, 0, 0, 0, 0, 0]).map(|_| ())
}

/// Lets the other tasks run that are ready.
pub fn yield_now() {
    let _ = sys::ask_plain(call::YIELD, [0; 6]);
}
