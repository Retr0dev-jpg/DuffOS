//! Time: how long the system has run, the clock of the computer, and
//! waiting.

use alloc::string::String;

pub use duffos_abi::DateTime;
use duffos_abi::{Error, call};
pub use duffos_net::clock::TimeZone;
pub use duffos_net::places::{PLACES, Place};
pub use duffos_net::time::{Date, Zone};

use crate::lang::{Moment, locale, tf, tr};
use crate::{registry, sys};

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
/// the second. Without one it is what the clock of the computer shows, less
/// what that is ahead of universal time: where a place is chosen the system
/// has kept that in mind (`system/clock/ahead`), and otherwise it goes by the
/// zone that is set. If none is set it is wrong by the zone.
pub fn utc() -> Option<u64> {
    sys::ask_plain(call::CLOCK_UTC, [0; 6]).ok()
}

/// The zone the clock of the computer goes by, for what is written down in
/// universal time and shown by the clock. Universal time itself if that is not
/// known. It is what holds now: where there is summer time another day may have another one
/// ([`time_zone`]).
pub fn zone() -> Zone {
    let local = now().and_then(|now| {
        let DateTime { year, month, day, hour, minute, second, .. } = now;
        Date { year, month, day, hour, minute, second }.to_seconds()
    });
    local.zip(utc()).and_then(|(local, utc)| Zone::between(local, utc as i64)).unwrap_or(Zone::UTC)
}

/// What the clocks go by where the computer stands, for dates of other days than today
/// ([`TimeZone::zone_at`]): the place that the user has chosen, with its summer time, or else a zone
/// that is the same all year ([`zone`]).
pub fn time_zone() -> TimeZone {
    match registry::read_text(registry::network::TIME_ZONE).and_then(|chosen| TimeZone::parse(&chosen)) {
        Some(TimeZone::Place(place)) => TimeZone::Place(place),
        _ => TimeZone::Fixed(zone()),
    }
}

/// When the clocks are changed next in a place, as a sentence for whoever chooses it.
pub fn about_summer_time(place: &Place) -> String {
    let next = utc().and_then(|utc| place.next_change_day(utc as i64));
    let Some((Date { year, month, day, .. }, begins)) = next else {
        return String::from(tr("The clocks are not changed there."));
    };
    let date = locale().date_long(&Moment { year, month, day, hour: 0, minute: 0 });
    if begins {
        tf!("Summer time begins on {date}.", date = date)
    } else {
        tf!("Summer time ends on {date}.", date = date)
    }
}

/// Sets the clock of the computer to a date and a time of day of the place it
/// stands in. For programs of the system. [`Error::NotAllowed`] while the clock
/// goes by the time from the network, [`Error::BadArgument`] for a date there is
/// not or a year outside of 2000 to 2099, [`Error::NotOffered`] if the computer
/// has no clock that keeps what it is told.
pub fn set(time: &DateTime) -> Result<(), Error> {
    // SAFETY: the kernel only reads the `DateTime`, which is the caller's.
    unsafe { sys::ask(call::CLOCK_SET, [core::ptr::from_ref(time) as u64, 0, 0, 0, 0, 0]) }.map(|_| ())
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
