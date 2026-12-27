//! The brightness of the screen, how a processor rests, how the computer
//! sleeps and what wakes it, and what the firmware means when it reports
//! something.

use alloc::vec::Vec;

use crate::battery::{known, known_at};
use crate::error::Error;
use crate::host::Host;
use crate::machine::{Ids, Machine};
use crate::namespace::{Kind, NodeId};
use crate::resource::register;
use crate::value::Value;

/// How bright a screen can be: what `_BCL` answers, from dark to bright.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brightness {
    /// At least two, each once, in the numbers that `_BCM` takes and `_BQC`
    /// answers with.
    levels: Vec<u32>,
}

impl Brightness {
    /// `None` if there is nothing to choose from.
    fn read(list: &[Value]) -> Option<Brightness> {
        // The first two are what the firmware takes with and without the
        // plug. They have to be among the others as well, and where they are
        // not it was forgotten that there should be these two.
        let mut levels: Vec<u32> = list.iter().filter_map(known).collect();
        levels.sort_unstable();
        levels.dedup();
        (levels.len() > 1).then_some(Brightness { levels })
    }

    pub fn levels(&self) -> &[u32] {
        &self.levels
    }

    fn brightest(&self) -> u32 {
        self.levels.last().copied().unwrap_or(0)
    }

    /// Per cent of the brightest. The levels are meant to be per cent already,
    /// but some tables simply count them.
    pub fn percent(&self, level: u32) -> u8 {
        let brightest = u64::from(self.brightest()).max(1);
        ((u64::from(level) * 100 + brightest / 2) / brightest).min(100) as u8
    }

    /// The level that is nearest to so many per cent.
    pub fn nearest(&self, percent: u8) -> u32 {
        let near = |&&level: &&u32| self.percent(level).abs_diff(percent);
        self.levels.iter().min_by_key(near).copied().unwrap_or(0)
    }

    /// The next level, for the keys. At the end it stays as it is.
    pub fn next(&self, level: u32, brighter: bool) -> u32 {
        let next = if brighter {
            self.levels.iter().find(|&&other| other > level).or(self.levels.last())
        } else {
            self.levels.iter().rev().find(|&&other| other < level).or(self.levels.first())
        };
        next.copied().unwrap_or(level)
    }
}

/// How a processor is sent to rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enter {
    /// `hlt`.
    Halt,
    /// `mwait` with this in `eax`.
    Mwait(u32),
    /// By reading from this port.
    Port(u16),
}

/// A way for a processor to rest, out of `_CST`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdleState {
    pub enter: Enter,
    /// 1 to 3, as in C1 to C3: from 2 on its clock may stop, and in 3 its
    /// caches are not kept up to date.
    pub depth: u8,
    /// How long it takes to get back to work, at worst.
    pub latency_us: u32,
}

/// What is always there.
const HALT: IdleState = IdleState { enter: Enter::Halt, depth: 1, latency_us: 1 };

/// The states of a list, from the quickest to the deepest. One that says
/// something strange is left out; the first one is always there.
fn idle_states(list: &[Value]) -> Vec<IdleState> {
    // How many there are stands at the beginning, and is not always right.
    let mut states: Vec<IdleState> = list.iter().filter_map(Value::elements).filter_map(idle_state).collect();
    states.sort_by_key(|state| (state.latency_us, state.depth));
    if states.iter().all(|state| state.depth != 1) {
        states.insert(0, HALT);
    }
    states
}

fn idle_state(state: &[Value]) -> Option<IdleState> {
    const FIXED_HARDWARE: u8 = 0x7f;
    let register = register(state.first()?.buffer()?)?;
    let depth = known_at(state, 1).filter(|depth| (1..=3).contains(depth))? as u8;
    // A deep one that costs nothing would be taken all the time.
    let latency_us = known_at(state, 2).filter(|&latency| latency > 0 || depth == 1)?;
    let enter = match register.space {
        1 => Enter::Port(u16::try_from(register.address).ok().filter(|&port| port != 0)?),
        // Where the bits begin stands for something else here: 2 is `mwait`.
        FIXED_HARDWARE if register.first_bit == 2 => Enter::Mwait(u32::try_from(register.address).ok()?),
        FIXED_HARDWARE if depth == 1 => Enter::Halt,
        _ => return None,
    };
    Some(IdleState { enter, depth, latency_us })
}

/// What a device needs to wake the computer: `_PRW`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wake {
    /// The event that wakes it, and whose it is if it is not one of those the
    /// FADT describes.
    pub event: u16,
    pub block: Option<NodeId>,
    /// The deepest sleep it wakes the computer from.
    pub deepest: u8,
    /// What has to be switched on for that, in this order.
    pub resources: Vec<NodeId>,
}

fn wake(list: &[Value]) -> Option<Wake> {
    let (block, event) = match list.first()? {
        Value::Package(event) => match event.first()? {
            &Value::Name(block) => (Some(block), known_at(event, 1)?),
            _ => return None,
        },
        _ => (None, known_at(list, 0)?),
    };
    let resources = list.iter().skip(2).filter_map(|resource| match resource {
        &Value::Name(resource) => Some(resource),
        _ => None,
    });
    Some(Wake { event: event.try_into().ok()?, block, deepest: known_at(list, 1).filter(|&deepest| deepest <= 5)? as u8, resources: resources.collect() })
}

/// What is written into the two registers that send the computer to sleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SleepType {
    pub a: u8,
    pub b: u8,
}

fn sleep_type(list: &[Value]) -> Option<SleepType> {
    let first = known_at(list, 0)?;
    // Some have one number with both.
    let (a, b) = if list.len() == 1 { (first & 0xff, first >> 8) } else { (first, known_at(list, 1)?) };
    // There are three bits for it.
    (a < 8 && b < 8).then_some(SleepType { a: a as u8, b: b as u8 })
}

/// What a device is to whoever looks after the power.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    PowerButton,
    SleepButton,
    Lid,
    Battery,
    /// The plug.
    Adapter,
    Thermal,
    /// A screen whose brightness the firmware can change.
    Backlight,
    /// The embedded controller.
    Controller,
    Processor,
    /// Nothing to do with the power: a touchpad, a keyboard or the like on an I2C bus. Whoever
    /// goes through all devices once sees those as well.
    Input,
    Other,
}

/// What a notification says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Happened {
    Pressed,
    LidMoved,
    BatteryChanged,
    BatteryReplaced,
    AdapterChanged,
    ThermalChanged,
    /// The limits have changed, or which fans are there.
    ThermalLimitsChanged,
    BrighterKey,
    DarkerKey,
    BrightnessCycle,
    /// A processor can rest in other ways than before.
    RestsChanged,
    /// A device has come or gone, or wants to go.
    DeviceCheck,
    Nothing,
}

/// What it means when the firmware reports `value` about a device.
pub fn meaning(role: Role, value: u32) -> Happened {
    match (role, value) {
        // Whatever is said about these two, looking again does no harm. The
        // small numbers say that something was put in or taken out.
        (Role::Battery, 0 | 1 | 3 | 0x81) => Happened::BatteryReplaced,
        (Role::Battery, _) => Happened::BatteryChanged,
        (Role::Adapter, _) => Happened::AdapterChanged,
        (_, 0 | 1 | 3) => Happened::DeviceCheck,
        // 2 is that the button has woken the computer: nobody wants it to be
        // switched off for that.
        (Role::PowerButton | Role::SleepButton, 0x80) => Happened::Pressed,
        (Role::Lid, 0x80) => Happened::LidMoved,
        (Role::Thermal, 0x80) => Happened::ThermalChanged,
        (Role::Thermal, 0x81 | 0x82) => Happened::ThermalLimitsChanged,
        (Role::Backlight, 0x85) => Happened::BrightnessCycle,
        (Role::Backlight, 0x86) => Happened::BrighterKey,
        (Role::Backlight, 0x87) => Happened::DarkerKey,
        (Role::Processor, 0x81) => Happened::RestsChanged,
        _ => Happened::Nothing,
    }
}

fn role_by_id(ids: &Ids) -> Role {
    const KNOWN: [(&str, Role); 9] = [
        ("PNP0C0C", Role::PowerButton),
        ("PNP0C0E", Role::SleepButton),
        ("PNP0C0D", Role::Lid),
        ("PNP0C0A", Role::Battery),
        ("ACPI0003", Role::Adapter),
        ("PNP0C09", Role::Controller),
        ("ACPI0007", Role::Processor),
        ("PNP0C50", Role::Input),
        ("ACPI0C50", Role::Input),
    ];
    KNOWN.into_iter().find(|(id, _)| ids.has(id)).map_or(Role::Other, |(_, role)| role)
}

impl Machine {
    /// What a device is, as far as power goes.
    pub fn role(&mut self, host: &mut dyn Host, device: NodeId) -> Role {
        match self.kind(device) {
            Some(Kind::ThermalZone) => Role::Thermal,
            Some(Kind::Processor { .. }) => Role::Processor,
            _ if self.child(device, "_BCL").is_some() => Role::Backlight,
            _ => role_by_id(&self.ids(host, device)),
        }
    }

    /// How bright a screen can be. `None` if it cannot be changed here.
    pub fn brightness(&mut self, host: &mut dyn Host, screen: NodeId) -> Result<Option<Brightness>, Error> {
        if self.child(screen, "_BCM").is_none() {
            return Ok(None);
        }
        Ok(self.package(host, screen, "_BCL")?.and_then(|list| Brightness::read(&list)))
    }

    /// How a processor can rest, from the quickest to the deepest. There is
    /// always a first one. Without [`Machine::tell_processor`] before it the
    /// firmware may keep the better ones to itself.
    pub fn idle_states(&mut self, host: &mut dyn Host, processor: NodeId) -> Result<Vec<IdleState>, Error> {
        Ok(idle_states(&self.package(host, processor, "_CST")?.unwrap_or_default()))
    }

    /// How a device wakes the computer; `None` if it does not, or if nobody
    /// understands how.
    pub fn wake(&mut self, host: &mut dyn Host, device: NodeId) -> Result<Option<Wake>, Error> {
        Ok(self.package(host, device, "_PRW")?.and_then(|list| wake(&list)))
    }

    /// What sends the computer to sleep, 1 to 4, or switches it off, 5. `None`
    /// if it does not have that.
    pub fn sleep_type(&mut self, host: &mut dyn Host, state: u8) -> Result<Option<SleepType>, Error> {
        const NAMES: [&str; 6] = ["_S0", "_S1", "_S2", "_S3", "_S4", "_S5"];
        let Some(name) = NAMES.get(usize::from(state)) else { return Ok(None) };
        Ok(self.package(host, crate::ROOT, name)?.and_then(|list| sleep_type(&list)))
    }
}
