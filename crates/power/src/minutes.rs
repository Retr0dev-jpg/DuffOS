//! When a number can be shown, and when nobody can know it yet.

use crate::status::Charge;

/// How long the time that is left is kept back after the plug was pulled or put
/// in. What a battery gives in the first moments says nothing about the hour
/// after it, and a time that jumps is worse than none.
const SETTLE_MS: u64 = 60_000;

/// The minutes until a battery is empty or full, as far as they can be shown.
#[derive(Clone, Copy, Debug, Default)]
pub struct Minutes {
    charge: Option<Charge>,
    /// Since when a battery is doing what it does; 0 for what it did when the
    /// system started, which it has done for long enough.
    since_ms: u64,
}

impl Minutes {
    /// What can be shown of `minutes`, which were read at `now_ms` with a
    /// battery that does `charge`.
    pub fn shown(&mut self, now_ms: u64, charge: Charge, minutes: Option<u32>) -> Option<u32> {
        match self.charge.replace(charge) {
            None => self.since_ms = 0,
            Some(before) if before != charge => self.since_ms = now_ms,
            Some(_) => {}
        }
        let settled = self.since_ms == 0 || now_ms.saturating_sub(self.since_ms) >= SETTLE_MS;
        minutes.filter(|_| settled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_that_is_left_waits_a_minute_after_a_change() {
        let mut minutes = Minutes::default();
        // What it does at the start it has done for a while.
        assert_eq!(minutes.shown(5_000, Charge::Discharging, Some(200)), Some(200));
        assert_eq!(minutes.shown(35_000, Charge::Discharging, Some(195)), Some(195));
        // Plugged in: nobody knows for a minute.
        assert_eq!(minutes.shown(40_000, Charge::Charging, Some(70)), None);
        assert_eq!(minutes.shown(99_999, Charge::Charging, Some(70)), None);
        assert_eq!(minutes.shown(100_000, Charge::Charging, Some(65)), Some(65));
        // Pulled out and put in again: anew each time.
        assert_eq!(minutes.shown(110_000, Charge::Discharging, Some(600)), None);
        assert_eq!(minutes.shown(120_000, Charge::Charging, Some(60)), None);
        assert_eq!(minutes.shown(179_000, Charge::Charging, Some(60)), None);
        assert_eq!(minutes.shown(180_000, Charge::Charging, None), None);
        assert_eq!(minutes.shown(181_000, Charge::Charging, Some(55)), Some(55));
    }
}
