//! Batteries: what `_BIX`, `_BIF` and `_BST` answer.
//!
//! What a battery says comes through several hands, and each of them can get it
//! wrong. So every number here can be "not known", and one that is not known
//! takes nothing with it but what is made from it.

use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{Error, Why};
use crate::host::Host;
use crate::machine::Machine;
use crate::namespace::NodeId;
use crate::value::Value;

/// A number that a table gives. `None` if it is none, or if it is the one that
/// stands for "not known", which has all its bits set.
pub(crate) fn known(value: &Value) -> Option<u32> {
    u32::try_from(value.integer()?).ok().filter(|&number| number != u32::MAX)
}

/// The same for one that stands somewhere in a package, or does not.
pub(crate) fn known_at(elements: &[Value], at: usize) -> Option<u32> {
    known(elements.get(at)?)
}

/// What a battery is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Charge {
    #[default]
    Unknown,
    Discharging,
    Charging,
    Full,
    /// It is plugged in and does neither: many stop below 100 % to last longer.
    Holding,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Battery {
    /// What the tables call it: `BAT0`.
    pub name: String,
    /// What it says itself; empty if it says nothing.
    pub model: String,
    pub maker: String,
    /// There can be a place for a battery with none in it. Nothing below is
    /// known then.
    pub present: bool,
    pub state: Charge,
    /// The firmware itself says that it is nearly empty.
    pub critical: bool,
    pub percent: Option<u8>,
    /// How fast it is filled or emptied.
    pub rate_mw: Option<u32>,
    pub remaining_mwh: Option<u32>,
    /// What it holds today when it is full, and what it held when it was new.
    pub full_mwh: Option<u32>,
    pub design_mwh: Option<u32>,
    pub voltage_mv: Option<u32>,
    /// How often it was charged.
    pub cycles: Option<u32>,
    /// The firmware's own ideas of when the user should be warned.
    pub warning_mwh: Option<u32>,
    pub low_mwh: Option<u32>,
    pub(crate) facts: Facts,
}

/// What it says about itself in its own unit. It stays the same until the
/// battery is exchanged.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Facts {
    /// The amounts are ampere-hours and amperes: `Some(true)`; or they are
    /// watt-hours and watts.
    amperes: Option<bool>,
    design: Option<u32>,
    full: Option<u32>,
    warning: Option<u32>,
    low: Option<u32>,
    voltage_mv: Option<u32>,
}

/// At which places of a package things are.
struct Places {
    unit: usize,
    design: usize,
    full: usize,
    voltage: usize,
    warning: usize,
    low: usize,
    cycles: Option<usize>,
    model: usize,
    maker: usize,
}

const BIX: Places = Places { unit: 1, design: 2, full: 3, voltage: 5, warning: 6, low: 7, cycles: Some(8), model: 16, maker: 19 };
const BIF: Places = Places { unit: 0, design: 1, full: 2, voltage: 4, warning: 5, low: 6, cycles: None, model: 9, maker: 12 };

/// Zero is no voltage and no capacity: it stands where nothing was filled in.
fn some(number: Option<u32>) -> Option<u32> {
    number.filter(|&number| number > 0)
}

impl Battery {
    /// Takes over what `_BIX` or `_BIF` says. `false` if that is not enough to
    /// know how much goes in.
    fn describe(&mut self, elements: &[Value], places: &Places) -> bool {
        self.facts = Facts {
            amperes: known_at(elements, places.unit).filter(|&unit| unit < 2).map(|unit| unit == 1),
            design: some(known_at(elements, places.design)),
            full: some(known_at(elements, places.full)),
            warning: known_at(elements, places.warning),
            low: known_at(elements, places.low),
            voltage_mv: some(known_at(elements, places.voltage)),
        };
        self.cycles = places.cycles.and_then(|at| known_at(elements, at));
        self.model = words(elements.get(places.model));
        self.maker = words(elements.get(places.maker));
        self.facts.design.or(self.facts.full).is_some()
    }

    /// Takes over what `_BST` says.
    fn measure(&mut self, elements: &[Value]) {
        let facts = self.facts.clone();
        self.voltage_mv = some(known_at(elements, 3));
        // The voltage goes up and down with the charge; the one it was made
        // for is what the amounts of energy are meant with.
        let voltage = facts.voltage_mv.or(self.voltage_mv);
        let energy = |amount: Option<u32>| match facts.amperes? {
            false => amount,
            true => u32::try_from(u64::from(amount?) * u64::from(voltage?) / 1000).ok(),
        };
        let full = facts.full.or(facts.design);
        // More than full is full.
        let remaining = known_at(elements, 2).map(|remaining| full.map_or(remaining, |full| remaining.min(full)));
        self.design_mwh = energy(facts.design);
        self.full_mwh = energy(full);
        self.remaining_mwh = energy(remaining);
        self.warning_mwh = energy(facts.warning);
        self.low_mwh = energy(facts.low);
        self.rate_mw = energy(known_at(elements, 1).map(|rate| positive(rate, facts.amperes == Some(true))));
        self.percent = remaining.zip(full).map(|(remaining, full)| (u64::from(remaining) * 100 / u64::from(full)) as u8);
        let state = known_at(elements, 0);
        self.critical = state.is_some_and(|state| state & 4 != 0);
        self.state = match state.map(|state| state & 3) {
            None => Charge::Unknown,
            Some(0) if self.percent == Some(100) => Charge::Full,
            Some(0) => Charge::Holding,
            Some(2) => Charge::Charging,
            Some(_) => Charge::Discharging,
        };
    }
}

/// A rate without its sign. Some say with a number below 0 that a battery is
/// being emptied, and some of those have measured it with 16 bits.
fn positive(rate: u32, amperes: bool) -> u32 {
    match rate {
        // No battery gives more than 32 amperes. Watts it can be.
        0x8000..=0xffff if amperes => 0x1_0000 - rate,
        rate => (rate as i32).unsigned_abs(),
    }
}

/// A text as it can be shown: some firmware fills it up with spaces or zeros
/// or sends it as a buffer.
fn words(value: Option<&Value>) -> String {
    const LONGEST: usize = 32;
    let bytes: &[u8] = match value {
        Some(Value::Text(bytes) | Value::Buffer(bytes)) => bytes,
        _ => return String::new(),
    };
    let end = bytes.iter().position(|&letter| letter == 0).unwrap_or(bytes.len());
    let shown: Vec<u8> = bytes[..end].iter().copied().filter(|letter| (b' '..=b'~').contains(letter)).take(LONGEST).collect();
    shown.trim_ascii().iter().map(|&letter| char::from(letter)).collect()
}

impl Machine {
    /// Everything about a battery. Reading it goes through the embedded
    /// controller of most laptops and can take a good part of a second.
    pub fn battery(&mut self, host: &mut dyn Host, node: NodeId) -> Result<Battery, Error> {
        let name = self.path(node).segs.last().map(|seg| alloc::format!("{seg}")).unwrap_or_default();
        let mut battery = Battery { name, ..Battery::default() };
        self.measure_battery(host, node, &mut battery)?;
        Ok(battery)
    }

    /// Only what changes all the time: how full it is, and what it is doing.
    /// One that was away before is asked for everything, and so is one that
    /// nobody could say so far how much goes into. If it was exchanged in
    /// between, which the firmware reports, [`Machine::battery`] has to be
    /// asked again.
    pub fn measure_battery(&mut self, host: &mut dyn Host, node: NodeId, battery: &mut Battery) -> Result<(), Error> {
        // What was measured before is not true any more, whatever comes now.
        battery.measure(&[]);
        if !self.battery_is_there(host, node)? {
            *battery = Battery { name: core::mem::take(&mut battery.name), ..Battery::default() };
            return Ok(());
        }
        let before = core::mem::replace(&mut battery.present, true);
        if !before || battery.facts.full.or(battery.facts.design).is_none() {
            self.describe_battery(host, node, battery)?;
        }
        battery.measure(&self.package(host, node, "_BST")?.unwrap_or_default());
        Ok(())
    }

    /// Bit 4 of the state is for this alone. Without a state it is there. If
    /// nobody can say now, it has not gone for that.
    fn battery_is_there(&mut self, host: &mut dyn Host, node: NodeId) -> Result<bool, Error> {
        let status = self.evaluate_at(host, node, "_STA", &[])?;
        Ok(status.is_none() || self.status_of(status) & 0x10 != 0)
    }

    /// `_BIX` says more than `_BIF`; if it says nothing of use, the other one
    /// may.
    fn describe_battery(&mut self, host: &mut dyn Host, node: NodeId, battery: &mut Battery) -> Result<(), Error> {
        let mut fault = None;
        for (name, places) in [("_BIX", BIX), ("_BIF", BIF)] {
            match self.package(host, node, name) {
                Ok(Some(elements)) if battery.describe(&elements, &places) => return Ok(()),
                Ok(_) => {}
                Err(error) => fault = Some(error),
            }
        }
        fault.map_or(Ok(()), Err)
    }

    /// An answer that is a package; `None` if nobody gives it.
    pub(crate) fn package(&mut self, host: &mut dyn Host, node: NodeId, name: &str) -> Result<Option<Vec<Value>>, Error> {
        match self.evaluate_at(host, node, name, &[])? {
            None => Ok(None),
            Some(Value::Package(elements)) => Ok(Some(elements)),
            Some(other) => Err(Why::WrongKind { wanted: "a package", found: other.words() }.into()),
        }
    }
}

/// All batteries of a computer as one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Total {
    pub percent: Option<u8>,
    pub state: Charge,
    /// Until it is empty, or until it is full. Above an hour in steps of five:
    /// nobody knows it better.
    pub minutes: Option<u32>,
}

pub fn together(batteries: &[Battery]) -> Total {
    let there = || batteries.iter().filter(|battery| battery.present);
    let is = |state| there().any(|battery| battery.state == state);
    let state = [Charge::Discharging, Charge::Charging, Charge::Holding, Charge::Full].into_iter().find(|&state| is(state)).unwrap_or_default();
    let amounts = || there().filter_map(|battery| Some((u64::from(battery.remaining_mwh?), u64::from(battery.full_mwh?))));
    let remaining: u64 = amounts().map(|(remaining, _)| remaining).sum();
    let full: u64 = amounts().map(|(_, full)| full).sum();
    let counted: Vec<u64> = there().filter_map(|battery| battery.percent.map(u64::from)).collect();
    let percent = if counted.len() > 1 && amounts().count() == counted.len() && full > 0 {
        Some(remaining * 100 / full)
    } else {
        // Without the energy of all of them, each counts the same. One alone
        // has the number that it shows itself.
        counted.iter().sum::<u64>().checked_div(counted.len() as u64)
    };
    let missing = match state {
        Charge::Discharging => Some(remaining),
        Charge::Charging => Some(full.saturating_sub(remaining)),
        _ => None,
    };
    let rate: u64 = there().filter(|battery| battery.state == state).filter_map(|battery| battery.rate_mw).map(u64::from).sum();
    let minutes = missing.filter(|&missing| missing > 0).and_then(|missing| (missing * 60).checked_div(rate)).filter(|&minutes| minutes < 6000);
    Total {
        percent: percent.map(|percent| percent as u8),
        state,
        minutes: minutes.map(|minutes| if minutes > 60 { (minutes + 2) / 5 * 5 } else { minutes } as u32),
    }
}

impl Total {
    /// The same after the plug was asked, if there is one that says something. Without it
    /// the computer lives on its batteries, whatever they say: some give and take nothing
    /// for a while after it was pulled, and some say so all the time. And with it a battery
    /// that does not say what it does is not being emptied.
    pub fn with_plug(self, plug: Option<bool>) -> Total {
        let state = match (plug, self.state) {
            (_, state) if self.percent.is_none() => state,
            (Some(false), Charge::Holding | Charge::Full | Charge::Unknown) => Charge::Discharging,
            (Some(true), Charge::Unknown) => Charge::Holding,
            (_, state) => state,
        };
        Total { state, ..self }
    }
}

/// What the user has to hear when a battery comes to its end, from what can
/// wait to what cannot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LowBattery {
    /// At 10 %.
    Low,
    /// At 5 %.
    AlmostEmpty,
    /// At 3 %: the computer is to be shut down, and may ask about work that is
    /// not saved.
    ShutDown,
    /// At 1 %: at once.
    ShutDownNow,
}

/// Remembers what the user has heard already: each thing once, until the
/// computer is plugged in again.
#[derive(Debug, Clone, Copy, Default)]
pub struct BatteryWatch {
    told: Option<LowBattery>,
    before: Option<LowBattery>,
}

impl BatteryWatch {
    /// Has to be called with each new measurement; says what is to be told now.
    /// One wrong number must not shut a computer down, so it counts when two
    /// measurements in a row say so.
    pub fn step(&mut self, total: &Total) -> Option<LowBattery> {
        if matches!(total.state, Charge::Charging | Charge::Full | Charge::Holding) {
            *self = BatteryWatch::default();
            return None;
        }
        let now = match total.percent? {
            0..=1 => Some(LowBattery::ShutDownNow),
            2..=3 => Some(LowBattery::ShutDown),
            4..=5 => Some(LowBattery::AlmostEmpty),
            6..=10 => Some(LowBattery::Low),
            _ => None,
        };
        let sure = now.min(self.before);
        self.before = now;
        if sure <= self.told {
            return None;
        }
        self.told = sure;
        sure
    }
}
