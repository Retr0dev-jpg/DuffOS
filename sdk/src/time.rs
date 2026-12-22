//! Time: how long the system has run, the clock of the computer, and
//! waiting.

pub use duffos_abi::DateTime;
use duffos_abi::{Error, call};
pub use duffos_net::time::Date;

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

/// The time in universal time, whatever zone the clock of the computer is set
/// to: the seconds since the start of 1970, which [`Date::from_seconds`] makes
/// a date of. `None` if the clock cannot be read.
///
/// It is as good as what the system has to go by. A time server says it to
/// the second; without one it is what the clock of the computer shows, less
/// the zone that is set, and wrong by the zone if none is set.
pub fn utc() -> Option<u64> {
    sys::ask_plain(call::CLOCK_UTC, [0; 6]).ok()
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
