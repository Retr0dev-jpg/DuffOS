//! The temperatures, and the fans that the tables want for them.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

use duffos_aml::{self as aml, Machine, NodeId, Value, celsius};
use duffos_desk::notices::Kind;
use duffos_lang::tr;

use super::{KernelHost, TEMPERATURES_READ, name_of};
use crate::acpi::interpreter::{Firmware, ask};
use crate::gui::desktop::{self, Notification};
use crate::klog::{log_info, log_ok, log_warn};
use crate::power::{self, Action};
use crate::time;

/// How soon a place is asked again that has said for the first time that it is too hot. One
/// wrong number must not switch a computer off.
const SOON_MS: u64 = 1_000;
/// How long the user may be asked what to do with what is not saved while the computer is
/// too hot.
const STILL_HOT_MS: u64 = 60_000;
/// The levels of cooling with fans that a place can have, from the strongest on.
const FANS: [&str; 10] = ["_AL0", "_AL1", "_AL2", "_AL3", "_AL4", "_AL5", "_AL6", "_AL7", "_AL8", "_AL9"];

/// A place in the computer that must not get too hot.
struct Place {
    device: NodeId,
    name: String,
    zone: aml::Zone,
    /// The fans for each level.
    fans: [Vec<NodeId>; 10],
    /// How hot it was when it was last asked, in tenths of a kelvin.
    now: Option<u32>,
    /// Why it did not say so, if it did not, and whether the log knows.
    fault: Option<String>,
    is_told: bool,
    period_ms: u64,
    due_ms: u64,
    /// The limits have to be asked for again.
    has_other_limits: bool,
}

impl Place {
    fn new(machine: &mut Machine, host: &mut KernelHost, device: NodeId) -> Self {
        let mut place = Self {
            device,
            name: name_of(machine, device),
            zone: aml::Zone::default(),
            fans: Default::default(),
            now: None,
            fault: None,
            is_told: false,
            period_ms: machine.zone_period_ms(host, device).into(),
            due_ms: 0,
            has_other_limits: true,
        };
        place.read(machine, host);
        place
    }

    fn read(&mut self, machine: &mut Machine, host: &mut KernelHost) {
        // One that could not say when it is too hot may have been busy.
        if core::mem::take(&mut self.has_other_limits) || self.zone.limits.critical.is_none() {
            self.zone.limits = machine.zone_limits(host, self.device);
            self.fans = FANS.map(|name| fans(machine, host, self.device, name));
        }
        let temperature = machine.temperature(host, self.device);
        self.fault = match &temperature {
            Ok(Some(_)) => None,
            Ok(None) => Some("it gives no temperature that can be true".into()),
            Err(error) => Some(error.to_string()),
        };
        self.now = temperature.ok().flatten();
    }

    /// How warm it is and when it is too hot, for the log: "41.0 degrees; critical at 100.0".
    fn describe(&self) -> String {
        let degrees = self.now.map_or(String::from("?"), |now| in_degrees(celsius(now)));
        match self.zone.limits.critical {
            Some(critical) => format!("{degrees} degrees; critical at {}", in_degrees(celsius(critical))),
            None => format!("{degrees} degrees"),
        }
    }

    /// Whether it says now that it is too hot. That is only believed when it says so twice.
    fn is_over(&self) -> bool {
        self.now.zip(self.zone.limits.critical).is_some_and(|(now, critical)| now >= critical)
    }
}

/// The fans for a level of a place.
fn fans(machine: &mut Machine, host: &mut KernelHost, place: NodeId, name: &str) -> Vec<NodeId> {
    let Ok(Some(Value::Package(fans))) = machine.evaluate_at(host, place, name, &[]) else { return Vec::new() };
    let nodes = fans.iter().filter_map(|fan| match fan {
        Value::Name(node) => Some(*node),
        _ => None,
    });
    nodes.collect()
}

/// Tenths of a degree with their point.
fn in_degrees(tenths: i32) -> String {
    let sign = if tenths < 0 { "-" } else { "" };
    format!("{sign}{}.{}", tenths.unsigned_abs() / 10, tenths.unsigned_abs() % 10)
}

/// All those places.
#[derive(Default)]
pub(super) struct Heat {
    places: Vec<Place>,
    /// The fans that run because one of the places wants them to.
    running: BTreeSet<NodeId>,
    /// The fans that did not do what they were told, as far as the log knows.
    stuck: BTreeSet<NodeId>,
    /// Since when the computer is too hot, while it is, and whether everything was done
    /// about it that can be.
    critical_since: Option<u64>,
    is_given_up: bool,
    /// One of the places is so hot that the processors are to do less.
    wants_less: bool,
}

impl Heat {
    pub fn add(&mut self, machine: &mut Machine, host: &mut KernelHost, device: NodeId) {
        self.places.push(Place::new(machine, host, device));
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// After all were found and read once: says so in the log.
    pub fn start(&mut self) {
        for place in self.places.iter().filter(|place| place.fault.is_none()) {
            log_ok!("Found thermal zone {} ({})", place.name, place.describe());
        }
        let all: Vec<usize> = (0..self.places.len()).collect();
        self.take(&all);
    }

    /// The firmware has reported something about the place `device`. Returns whether it is
    /// one of these.
    pub fn changed(&mut self, device: NodeId, has_other_limits: bool) -> bool {
        let Some(place) = self.places.iter_mut().find(|place| place.device == device) else { return false };
        place.has_other_limits |= has_other_limits;
        place.due_ms = 0;
        true
    }

    pub fn hurry(&mut self) {
        self.places.iter_mut().for_each(|place| place.due_ms = 0);
    }

    pub fn due_ms(&self) -> Option<u64> {
        self.places.iter().map(|place| place.due_ms).min()
    }

    /// The warmest place, and at which temperature it is too hot: tenths of a degree.
    pub fn warmest(&self) -> (Option<i32>, Option<i32>) {
        let warmest = self.places.iter().filter_map(|place| Some((place.now?, place.zone.limits.critical))).max_by_key(|&(now, _)| now);
        warmest.map_or((None, None), |(now, critical)| (Some(celsius(now)), critical.map(celsius)))
    }

    /// Whether it is so hot somewhere that the processors are to do less.
    pub fn wants_less(&self) -> bool {
        self.wants_less
    }

    /// Asks those that it is time for.
    pub fn look(&mut self) {
        let now = time::uptime_ms();
        let due: Vec<usize> = (0..self.places.len()).filter(|&at| self.places[at].due_ms <= now).collect();
        if due.is_empty() {
            return;
        }
        let mut all = core::mem::take(self);
        let asked = due.clone();
        let read = ask(move |Firmware { machine, host, .. }| {
            for at in asked {
                all.places[at].read(machine, host);
            }
            all
        });
        if let Some(read) = read {
            *self = read;
            self.take(&due);
        }
    }

    /// Takes over what the places `read` have said, and does what has to be done about it.
    fn take(&mut self, read: &[usize]) {
        TEMPERATURES_READ.fetch_add(1, Ordering::Relaxed);
        let now = time::uptime_ms();
        let mut wanted = BTreeSet::new();
        let mut too_hot = None;
        self.wants_less = false;
        for (at, place) in self.places.iter_mut().enumerate() {
            // What nothing was heard of has to be cooled as before.
            let cooling = place.zone.step(place.now.filter(|_| read.contains(&at)));
            let levels = place.fans.iter().enumerate().filter(|(level, _)| cooling.fans >> level & 1 != 0);
            wanted.extend(levels.flat_map(|(_, fans)| fans));
            self.wants_less |= cooling.slower;
            if cooling.critical {
                too_hot = Some(at);
            }
            if !read.contains(&at) {
                continue;
            }
            place.due_ms = now + if place.is_over() { SOON_MS.min(place.period_ms) } else { place.period_ms };
            match &place.fault {
                Some(fault) if !core::mem::replace(&mut place.is_told, true) => log_warn!("Thermal zone {} — {fault}", place.name),
                _ => {}
            }
        }
        self.switch_fans(wanted);
        match too_hot {
            Some(at) => self.is_too_hot(at, now),
            None => (self.critical_since, self.is_given_up) = (None, false),
        }
    }

    /// Switches those fans on that a place wants, and those off that none wants any more.
    /// Whatever the firmware has running by itself is left alone.
    fn switch_fans(&mut self, wanted: BTreeSet<NodeId>) {
        let changes: Vec<NodeId> = wanted.symmetric_difference(&self.running).copied().collect();
        for fan in changes {
            let on = wanted.contains(&fan);
            let switched = ask(move |firmware| {
                let outcome = if on { firmware.switch_on(fan) } else { firmware.switch_off(fan) };
                (name_of(&firmware.machine, fan), outcome)
            });
            match switched {
                Some((name, Ok(()))) => {
                    log_info!("Fan {name} is switched {}", if on { "on" } else { "off" });
                    if on { self.running.insert(fan) } else { self.running.remove(&fan) };
                }
                // It is told again when the temperature is read the next time.
                Some((name, Err(error))) if self.stuck.insert(fan) => log_warn!("Fan {name} — {error}"),
                _ => {}
            }
        }
    }

    /// The computer has to be switched off, or it does so itself. Programs with work that is
    /// not saved ask about it, but not for ever.
    fn is_too_hot(&mut self, at: usize, now: u64) {
        let place = &self.places[at];
        match self.critical_since {
            None => {
                self.critical_since = Some(now);
                log_warn!("Thermal zone {} — it is too hot ({}); the computer is shut down", place.name, place.describe());
                let title = tr("The computer is too hot");
                desktop::notify_as(Kind::Problem, Notification { title, text: tr("The computer is shut down.") });
                power::request(Action::PowerOff);
            }
            Some(since) if now - since >= STILL_HOT_MS && !core::mem::replace(&mut self.is_given_up, true) => {
                log_warn!("Thermal zone {} — it is still too hot; the computer is shut down now, whatever is not saved", place.name);
                power::request_now(Action::PowerOff);
            }
            Some(_) => {}
        }
    }
}
