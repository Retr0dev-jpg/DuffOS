//! What the registry holds about the clock inside the computer.
//!
//! Two values under `system/clock`, which nobody has to set by hand. Install
//! DuffOS writes the one ([`HARDWARE`]) where another system on the same computer
//! keeps that clock on the time of the place; the system writes the other
//! ([`AHEAD`]) as soon as it knows. What they are good for is said in
//! [`duffos_net::clock`].

use alloc::string::ToString;

use duffos_net::clock::{Clock, TimeZone};
use duffos_net::time::Zone;

use crate::Value;

/// Who looks after the clock of the computer: `local` where another system does, and
/// keeps it on the time of the place. Without it nobody does.
pub const HARDWARE: &str = "system/clock/hardware";
/// The value of [`HARDWARE`] for such a clock.
pub const LOCAL: &str = "local";
/// What the clock of the computer is ahead of universal time, as `+01:00`.
pub const AHEAD: &str = "system/clock/ahead";

/// What the values of the registry say about the clock, for a zone that is chosen.
/// `lookup` gives the value at a key, if one is stored there. What is none of the
/// values above says nothing.
pub fn read(zone: TimeZone, mut lookup: impl FnMut(&str) -> Option<Value>) -> Clock {
    let mut text = |key: &str| lookup(key).map(|value| value.to_string());
    Clock {
        zone,
        keeps_local: text(HARDWARE).is_some_and(|text| text.eq_ignore_ascii_case(LOCAL)),
        ahead: text(AHEAD).and_then(|text| Zone::parse(&text)),
    }
}

/// The value to write for what the clock of the computer is ahead of universal time.
pub fn ahead_value(ahead: Zone) -> (&'static str, Value) {
    (AHEAD, Value::Text(ahead.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_stored_is_read_and_the_rest_says_nothing() {
        let read_from = |hardware: &str, ahead: &str| {
            read(TimeZone::Automatic, |key| {
                Value::parse(if key == HARDWARE { hardware } else { ahead }).ok()
            })
        };
        assert_eq!(read(TimeZone::Automatic, |_| None), Clock::default());
        let clock = read_from("local", "+01:00");
        assert!(clock.keeps_local);
        assert_eq!(clock.ahead, Some(Zone(60)));
        assert_eq!(read_from("Local", "2").ahead, Some(Zone(120)));
        assert_eq!(read_from("universal", "soon"), Clock::default());
        assert_eq!(ahead_value(Zone(-210)), (AHEAD, Value::from("-03:30")));
    }

    #[test]
    fn the_keys_are_ones_the_registry_has() {
        for key in [HARDWARE, AHEAD] {
            assert_eq!(crate::key::normalize(key).as_deref(), Ok(key));
        }
    }
}
