//! The batteries and the plug.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;
use core::sync::atomic::Ordering;

use duffos_abi::BatteryInfo;
use duffos_aml::{self as aml, BatteryWatch, LowBattery, Machine, NodeId, Total, together};
use duffos_desk::notices::Kind;
use duffos_lang::{tf, tr};
use duffos_power::{Battery, Charge, Contents, MadeBy, Minutes, Status};

use super::{BATTERIES_READ, KernelHost, name_of};
use crate::acpi::interpreter::{Firmware, ask};
use crate::gui::desktop::{self, Notification};
use crate::klog::{log_info, log_ok, log_warn};
use crate::power::{self, Action};
use crate::time;

/// How often the batteries are asked.
const EVERY_MS: u64 = 30_000;
/// After something was reported they are asked at once, and once more after this time: some
/// say that the plug was pulled before they have noticed it themselves.
const ONCE_MORE_MS: u64 = 3_000;
/// How soon one is asked again that has given no answer, or that comes to its end.
const SOON_MS: u64 = 1_000;
/// So often in a row a battery may give no usable answer before the last one that it gave is
/// not shown any more.
const PATIENCE: u8 = 3;
/// How long a battery that gives none keeps the user from being warned about the others, and
/// the computer from being shut down for them. One that was put in at the last moment needs a
/// while before it says how full it is. One that never says it must not be the reason why
/// the computer goes off without a word.
const SILENCE_MS: u64 = 60_000;
/// From here on the batteries are asked all the time: there are minutes left.
const NEARLY_EMPTY: u8 = 3;

/// A place for a battery.
struct Place {
    device: NodeId,
    /// What was read last, and what of that can be shown.
    read: aml::Battery,
    shown: aml::Battery,
    /// Why the last answer was of no use, if it was not.
    fault: Option<String>,
    /// How many of those there were in a row, and when the first of them came.
    faults: u8,
    silent_since: Option<u64>,
    /// The log knows of it.
    is_told: bool,
    /// Another battery may be in the place: what goes into it has to be asked, too.
    is_replaced: bool,
}

impl Place {
    fn read(&mut self, machine: &mut Machine, host: &mut KernelHost) {
        if self.is_replaced {
            // Nothing that was known of the one before is true of this one. It is asked for
            // everything, as one that was not there.
            let name = core::mem::take(&mut self.read.name);
            self.read = aml::Battery::default();
            self.read.name = name;
        }
        self.fault = match machine.measure_battery(host, self.device, &mut self.read) {
            Err(error) => Some(error.to_string()),
            Ok(()) if self.read.present && self.read.percent.is_none() => Some("it does not say how full it is".into()),
            Ok(()) => None,
        };
        // Whoever has not answered is asked for everything once more.
        self.is_replaced &= self.fault.is_some();
    }

    /// Whether the others have to wait for what it says.
    fn is_waited_for(&self, now: u64) -> bool {
        self.silent_since.is_some_and(|since| now.saturating_sub(since) < SILENCE_MS)
    }

    /// Takes over what was read at `now`, and writes to the log what is new about it.
    fn take(&mut self, now: u64) {
        let name = &self.read.name;
        if let Some(fault) = &self.fault {
            self.faults = self.faults.saturating_add(1);
            self.silent_since.get_or_insert(now);
            // It may have been busy. Nobody has to see that.
            let is_known = self.shown.present && self.shown.percent.is_some();
            if is_known && self.faults < PATIENCE {
                return;
            }
            if !core::mem::replace(&mut self.is_told, true) {
                log_warn!("Battery {name} — it gives no usable values ({fault})");
            }
            self.shown = self.read.clone();
            return;
        }
        (self.faults, self.silent_since) = (0, None);
        let was_present = self.shown.present;
        self.shown = self.read.clone();
        let was_told = core::mem::take(&mut self.is_told);
        if self.shown.present && (!was_present || was_told) {
            self.log_found();
        } else if was_present && !self.shown.present {
            log_info!("Battery {name} was taken out");
        }
    }

    fn log_found(&self) {
        let battery = in_words(&self.shown);
        let mut level = String::new();
        if let Some(percent) = battery.percent {
            let _ = write!(level, "; at {percent} %");
        }
        log_ok!("Found battery {} ({}, {}{level})", battery.name, MadeBy(&battery), Contents(&battery));
    }
}

/// What the tables say about a battery, in the terms that have words.
fn in_words(battery: &aml::Battery) -> Battery {
    Battery {
        name: battery.name.clone(),
        model: battery.model.clone(),
        maker: battery.maker.clone(),
        is_present: battery.present,
        is_critical: battery.critical,
        charge: charge_of(battery.state),
        percent: battery.percent,
        rate_mw: battery.rate_mw,
        remaining_mwh: battery.remaining_mwh,
        full_mwh: battery.full_mwh,
        design_mwh: battery.design_mwh,
        voltage_mv: battery.voltage_mv,
        cycles: battery.cycles,
    }
}

fn charge_of(charge: aml::Charge) -> Charge {
    match charge {
        aml::Charge::Unknown => Charge::Unknown,
        aml::Charge::Discharging => Charge::Discharging,
        aml::Charge::Charging => Charge::Charging,
        aml::Charge::Full => Charge::Full,
        aml::Charge::Holding => Charge::Holding,
    }
}

/// All batteries of the computer, and what it is plugged in with.
#[derive(Default)]
pub(super) struct Batteries {
    places: Vec<Place>,
    adapters: Vec<NodeId>,
    /// What the adapters say; `None` if there is none that says something.
    plug: Option<bool>,
    /// When they are to be asked again, and whether once more soon after that.
    due_ms: u64,
    once_more: bool,
    total: Total,
    /// What of the time that is left can be shown.
    minutes: Minutes,
    minutes_shown: Option<u32>,
    watch: BatteryWatch,
}

impl Batteries {
    pub fn add_battery(&mut self, machine: &mut Machine, host: &mut KernelHost, device: NodeId) {
        let mut read = aml::Battery::default();
        read.name = name_of(machine, device);
        let shown = read.clone();
        let mut place = Place { device, read, shown, fault: None, faults: 0, silent_since: None, is_told: false, is_replaced: false };
        place.read(machine, host);
        self.places.push(place);
    }

    pub fn add_adapter(&mut self, device: NodeId) {
        self.adapters.push(device);
    }

    /// Asks the adapters whether the computer is plugged in. With one of several it is.
    pub fn read_plug(&mut self, machine: &mut Machine, host: &mut KernelHost) {
        let mut plug = None;
        for &adapter in &self.adapters {
            let online = machine.evaluate_at(host, adapter, "_PSR", &[]).ok().flatten().and_then(|online| online.integer());
            if let Some(online) = online {
                plug = Some(plug == Some(true) || online != 0);
            }
        }
        self.plug = plug;
    }

    /// Whether this computer has no place for a battery at all.
    pub fn has_no_place(&self) -> bool {
        self.places.is_empty()
    }

    fn has_battery(&self) -> bool {
        self.places.iter().any(|place| place.shown.present)
    }

    /// After all were found and read once: says so in the log.
    pub fn start(&mut self) {
        self.take();
        if !self.has_battery() {
            log_info!("No battery found; the computer runs from its plug");
        } else {
            self.log_plug();
        }
    }

    /// Whether the computer is plugged in. Without an adapter that says so a battery that is
    /// being emptied does.
    fn is_plugged_in(&self) -> bool {
        self.plug.unwrap_or(self.total.state != aml::Charge::Discharging)
    }

    fn log_plug(&self) {
        let level = self.total.percent.map_or(String::from("no values"), |percent| format!("{percent} %"));
        if self.is_plugged_in() {
            log_info!("The computer is plugged in (its battery is at {level})");
        } else {
            log_info!("The computer runs on its battery ({level})");
        }
    }

    /// The firmware has reported something about the battery `device`. Returns whether it is
    /// one of these.
    pub fn changed(&mut self, device: NodeId, is_replaced: bool) -> bool {
        let Some(place) = self.places.iter_mut().find(|place| place.device == device) else { return false };
        place.is_replaced |= is_replaced;
        self.hurry();
        true
    }

    /// The same about the adapter `device`.
    pub fn plug_changed(&mut self, device: NodeId) -> bool {
        let is_known = self.adapters.contains(&device);
        if is_known {
            self.hurry();
        }
        is_known
    }

    /// They are to be asked now, and once more in a moment.
    pub fn hurry(&mut self) {
        self.due_ms = 0;
        self.once_more = true;
    }

    pub fn due_ms(&self) -> Option<u64> {
        (!self.places.is_empty() || !self.adapters.is_empty()).then_some(self.due_ms)
    }

    /// Asks all of them if it is time to.
    pub fn look(&mut self) {
        if self.due_ms().is_none_or(|due| due > time::uptime_ms()) {
            return;
        }
        let (had_battery, was_plugged_in) = (self.has_battery(), self.is_plugged_in());
        let mut all = core::mem::take(self);
        let read = ask(move |Firmware { machine, host, .. }| {
            all.places.iter_mut().for_each(|place| place.read(machine, host));
            all.read_plug(machine, host);
            all
        });
        let Some(read) = read else { return };
        *self = read;
        self.take();
        if self.has_battery() && (!had_battery || was_plugged_in != self.is_plugged_in()) {
            self.log_plug();
        }
    }

    /// Takes over what was read, and does what has to be done about it.
    fn take(&mut self) {
        BATTERIES_READ.fetch_add(1, Ordering::Relaxed);
        let now = time::uptime_ms();
        self.places.iter_mut().for_each(|place| place.take(now));
        let shown: Vec<aml::Battery> = self.places.iter().map(|place| place.shown.clone()).collect();
        self.total = together(&shown).with_plug(self.plug);
        self.minutes_shown = self.minutes.shown(now, charge_of(self.total.state), self.total.minutes);

        // A number that was kept from the last time is no second one that says the same, and
        // what is missing for a moment only may be the larger part.
        let is_whole = !self.places.iter().any(|place| place.is_waited_for(now));
        if is_whole && let Some(low) = self.watch.step(&self.total) {
            self.warn(low);
        }
        let is_ending = self.total.state == aml::Charge::Discharging && self.total.percent.is_some_and(|percent| percent <= NEARLY_EMPTY);
        let is_asked_again = self.places.iter().any(|place| (1..PATIENCE).contains(&place.faults));
        let once_more = core::mem::take(&mut self.once_more);
        self.due_ms = now
            + if is_ending || is_asked_again {
                SOON_MS
            } else if once_more {
                ONCE_MORE_MS
            } else {
                EVERY_MS
            };
    }

    /// The battery comes to its end: the user is told, or the computer is shut down.
    fn warn(&self, low: LowBattery) {
        let percent = self.total.percent.unwrap_or(0);
        let empty = (Kind::Problem, String::from(tr("The battery is empty")), tr("The computer is shut down."));
        let (kind, title, text) = match low {
            LowBattery::Low => {
                log_warn!("The battery is at {percent} %");
                (Kind::Warning, tf!("The battery is at {percent} %", percent = percent), tr("Plug the computer in."))
            }
            LowBattery::AlmostEmpty => {
                log_warn!("The battery is at {percent} %: it is almost empty");
                (Kind::Warning, tr("The battery is almost empty").into(), tr("Plug the computer in."))
            }
            LowBattery::ShutDown => {
                log_warn!("The battery is at {percent} %: the computer is shut down");
                empty
            }
            LowBattery::ShutDownNow => {
                log_warn!("The battery is at {percent} %: the computer is shut down now, whatever is not saved");
                empty
            }
        };
        desktop::notify_as(kind, Notification { title: &title, text });
        match low {
            LowBattery::Low | LowBattery::AlmostEmpty => {}
            LowBattery::ShutDown => {
                power::request(Action::PowerOff);
            }
            LowBattery::ShutDownNow => power::request_now(Action::PowerOff),
        }
    }

    /// What there is to say about all of them together.
    pub fn status(&self) -> Status {
        let rates = self.places.iter().filter(|place| place.shown.state == self.total.state).filter_map(|place| place.shown.rate_mw);
        Status {
            places: self.places.len() as u32,
            has_battery: self.has_battery(),
            is_plugged_in: self.is_plugged_in(),
            percent: self.total.percent,
            charge: charge_of(self.total.state),
            minutes: self.minutes_shown,
            rate_mw: rates.reduce(u32::saturating_add),
            ..Status::default()
        }
    }

    /// Each of them, as programs are told it.
    pub fn records(&self) -> Vec<BatteryInfo> {
        self.places.iter().map(|place| BatteryInfo::from(&in_words(&place.shown))).collect()
    }
}
