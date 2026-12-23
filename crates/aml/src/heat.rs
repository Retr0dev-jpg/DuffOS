//! Thermal zones: places in the computer that must not get too hot.
//!
//! A zone says how hot it is and at which temperatures something has to be
//! done. All of these are tenths of a kelvin, as the tables have them.

use crate::battery::known;
use crate::error::Error;
use crate::host::Host;
use crate::machine::Machine;
use crate::namespace::NodeId;

/// 0 degrees Celsius. The half that is missing is missing in all tables.
const FREEZING: u32 = 2732;

/// What can be believed: -40 to 150 degrees.
const POSSIBLE: core::ops::RangeInclusive<u32> = FREEZING - 400..=FREEZING + 1500;

/// How far below its limit a zone has to be until what was done about it ends:
/// 3 degrees. Without that a fan would go on and off all the time.
const COOLER: u32 = 30;

/// Tenths of a degree Celsius.
pub fn celsius(tenths_kelvin: u32) -> i32 {
    i32::try_from(tenths_kelvin).unwrap_or(i32::MAX) - FREEZING as i32
}

/// The temperatures at which something has to be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ZoneLimits {
    /// The computer has to be switched off.
    pub critical: Option<u32>,
    /// It has to go to sleep, if it can.
    pub hot: Option<u32>,
    /// The processor has to be slower.
    pub passive: Option<u32>,
    /// A fan has to run, the first being the fastest and the last to come.
    pub active: [Option<u32>; 10],
}

/// What has to be done about a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cooling {
    pub critical: bool,
    pub hot: bool,
    pub slower: bool,
    /// Which of the ten fans have to run, a bit for each: bit 0 for those in
    /// `_AL0`.
    pub fans: u16,
}

/// A thermal zone, and what is being done about it.
#[derive(Debug, Clone, Default)]
pub struct Zone {
    pub limits: ZoneLimits,
    cooling: Cooling,
    critical_before: bool,
}

impl Zone {
    pub fn new(limits: ZoneLimits) -> Zone {
        Zone { limits, ..Zone::default() }
    }

    /// What has to be done now that the zone is so hot. Without a temperature
    /// it is what had to be done before.
    ///
    /// One wrong number must not switch a computer off: `critical` comes when
    /// two in a row say so. Whoever sees the first one should ask again soon.
    pub fn step(&mut self, temperature: Option<u32>) -> Cooling {
        let Some(now) = temperature else { return self.cooling };
        let over = |limit: Option<u32>, before: bool| limit.is_some_and(|limit| now >= limit || before && now + COOLER > limit);
        let before = self.cooling;
        let critical = over(self.limits.critical, false);
        let fans = self.limits.active.iter().enumerate().filter(|&(fan, &limit)| over(limit, before.fans >> fan & 1 != 0));
        self.cooling = Cooling {
            critical: critical && self.critical_before,
            hot: over(self.limits.hot, before.hot),
            slower: over(self.limits.passive, before.slower),
            fans: fans.fold(0, |fans, (fan, _)| fans | 1 << fan),
        };
        self.critical_before = critical;
        self.cooling
    }
}

impl Machine {
    /// How hot a zone is; `None` if what it says cannot be true.
    pub fn temperature(&mut self, host: &mut dyn Host, zone: NodeId) -> Result<Option<u32>, Error> {
        let temperature = self.evaluate_at(host, zone, "_TMP", &[])?;
        Ok(temperature.as_ref().and_then(known).filter(|temperature| POSSIBLE.contains(temperature)))
    }

    /// At which temperatures a zone needs something. They can change, and then
    /// the firmware says so. A limit that is not above 0 degrees was never
    /// filled in: taken seriously it would switch the computer off at once. One
    /// whose method fails is missing like one that is not there, so a zone
    /// without a critical one should be asked again when it is measured.
    pub fn zone_limits(&mut self, host: &mut dyn Host, zone: NodeId) -> ZoneLimits {
        const ACTIVE: [&str; 10] = ["_AC0", "_AC1", "_AC2", "_AC3", "_AC4", "_AC5", "_AC6", "_AC7", "_AC8", "_AC9"];
        let mut limit = |name| {
            let limit = self.evaluate_at(host, zone, name, &[]).ok()??;
            known(&limit).filter(|limit| *limit > FREEZING && POSSIBLE.contains(limit))
        };
        ZoneLimits { critical: limit("_CRT"), hot: limit("_HOT"), passive: limit("_PSV"), active: ACTIVE.map(limit) }
    }

    /// After how many milliseconds the temperature has to be asked for again:
    /// ten seconds, if a zone does not say.
    pub fn zone_period_ms(&mut self, host: &mut dyn Host, zone: NodeId) -> u32 {
        let period = self.evaluate_at(host, zone, "_TZP", &[]).ok().flatten();
        match period.as_ref().and_then(known) {
            None | Some(0) => 10_000,
            // It is in tenths of a second. Five minutes are the most that the
            // specification allows.
            Some(period) => period.saturating_mul(100).clamp(2_000, 300_000),
        }
    }
}
