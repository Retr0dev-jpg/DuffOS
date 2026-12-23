//! USB hubs: finds out what has changed on their ports.
//!
//! A hub is a device like any other, with an interrupt endpoint that says which
//! of its ports have changed. [`on_report`] notes them while a controller
//! interrupts, and the USB task goes there ([`Hub::next_news`]): it asks how the
//! port is, and does what `duffos_kcore::usb::hub` decides. That comes down to
//! requests and pauses, which are dealt with here, and now and then a device
//! that came or went, which is a matter for [`super::topology`].
//!
//! While the ports of one hub are looked after, several of them may be waiting:
//! for their power, or for a plug to sit still. That goes on at the same time,
//! so a hub with eight devices is not eight times as slow. Only the reset of a
//! port and the first words with its device are for one after the other.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use duffos_kcore::usb::configuration::Group;
use duffos_kcore::usb::hub::{self as layout, HubPort, HubStatus, HubStep, PortFault, PortMachine, PortSet};
use duffos_kcore::usb::path::Path;
use duffos_kcore::usb::{Kind, Speed, TransferType};
use duffos_kcore::xhci::{HubSetup, completion};

use crate::klog::{log_ok, log_warn};
use crate::sync::SpinLock;
use crate::task;
use crate::time;

use super::class::{Claim, ClassDriver, DeviceInfo, Function, Stage, StartError};
use super::topology::{self, Place};
use super::xhci::{self, DeviceId, EndpointSpec, UsbError};
use super::is_stopping;

/// How often in a row the reports of a hub may fail, or its answers, before the
/// driver does without. The same goes for the rounds in which nothing could be
/// found out about a port.
const MAX_FAILURES: u8 = 3;
/// How many requests in a row the driver waits for in vain while the hub itself
/// still answers. That is seconds each time, and a hub may have 255 ports.
const MAX_TIMEOUTS: u8 = 8;
/// How many failed requests to one hub are written to the log, and how many of its
/// ports that nothing can be found out about.
const LOGGED_FAILURES: u8 = 4;
/// How long the driver waits after a failed request until it asks again.
const ASK_AGAIN_MS: u64 = 10;
/// How long a round of [`Hub::next_news`] goes on at most until the rest of the
/// ports is left for the next one. A port that never finishes its reset takes two
/// seconds, and a hub may say so of 255 of them; the start of the system waits
/// meanwhile, and so do all other devices.
const ROUND_MS: u64 = 30_000;

/// The hub has sent less than an answer has.
const TOO_SHORT: UsbError = UsbError::Transfer(completion::SHORT_PACKET);

/// The driver for hubs.
pub struct Driver;

impl ClassDriver for Driver {
    fn claim(&self, device: &DeviceInfo, group: &Group) -> Option<Claim> {
        let number = group.only_interface()?;
        // A fast hub can have a second setting, in which every port has a
        // translator of its own for slower devices. The first one, with one for
        // all of them, is good enough.
        let interface = device.interface(number)?;
        // Without a way to the ports there is nothing to do with it.
        if interface.header.code.kind() != Kind::Hub || is_last_in_a_row(&device.place.path) {
            return None;
        }
        let endpoint = interface.find_endpoint(TransferType::Interrupt, true)?;
        let endpoint = EndpointSpec::reports(device.speed, &endpoint, endpoint.packet_size() as usize);
        Some(Claim {
            interfaces: vec![number],
            endpoints: vec![endpoint],
            function: Box::new(Hub {
                id: device.id,
                place: device.place,
                above: device.hub,
                endpoint: endpoint.index(),
                super_speed: device.speed == Speed::Super,
                ports: Vec::new(),
                due: PortSet::default(),
                first: None,
                round_began: 0,
                failed: PortSet::default(),
                again: PortSet::default(),
                failures: 0,
                logged: 0,
                lost_ports: 0,
                over_current: false,
                deaf: false,
            }),
        })
    }
}

/// Whether a hub at this place is behind as many others as USB allows, so that
/// nothing behind it can be reached.
pub fn is_last_in_a_row(path: &Path) -> bool {
    path.child(1).is_none()
}

/// What a hub has reported since the USB task last looked.
struct Reports {
    hub: DeviceId,
    changed: PortSet,
    /// Failed reports since the last good one.
    failures: u8,
}

/// The hubs that report. Nothing else is taken while this is held, and nobody
/// is asked for anything: the reports come in with it held.
static REPORTS: SpinLock<Vec<Reports>> = SpinLock::new("usb-hubs", Vec::new());

/// Notes the ports that a hub reports. The USB task looks at them.
fn on_report(id: DeviceId, _endpoint: u8, report: &[u8]) -> bool {
    let mut hubs = REPORTS.lock();
    let Some(reports) = hubs.iter_mut().find(|reports| reports.hub == id) else {
        return false;
    };
    reports.failures = 0;
    reports.changed.extend(PortSet::from_report(report));
    true
}

/// Whether a hub has reported something that nobody has looked at yet.
pub fn has_news() -> bool {
    REPORTS.lock().iter().any(|reports| !reports.changed.is_empty())
}

/// How many hubs are in use.
pub fn count() -> usize {
    REPORTS.lock().len()
}

/// Stops listening to every hub. Returns how many there were.
pub fn stop_all() -> usize {
    core::mem::take(&mut *REPORTS.lock()).len()
}

/// How a port of a hub is.
fn port_status(hub: DeviceId, port: u8, super_speed: bool) -> Result<HubPort, UsbError> {
    let mut answer = [0u8; 4];
    match xhci::control(hub, layout::get_port_status(port), &[], &mut answer)? {
        4 => Ok(HubPort::parse(answer, super_speed)),
        _ => Err(TOO_SHORT),
    }
}

/// Whether the device that was on a port of a hub is still there.
pub fn still_connected(hub: DeviceId, port: u8) -> bool {
    // The two kinds of hubs say it in the same way.
    port_status(hub, port, false).is_ok_and(HubPort::still_connected)
}

/// What the USB task has to do about a port.
pub enum News {
    /// Set up the device, which has just been reset and has this speed. If that
    /// fails, [`Hub::set_up_failed`] wants to know.
    Attach(Speed),
    /// The device is gone.
    Detach,
    /// The device is left alone.
    GiveUp(PortFault),
}

/// A port of a hub.
struct Port {
    machine: PortMachine,
    /// Rounds in a row in which nothing could be found out about it.
    failures: u8,
}

/// A hub in use.
pub struct Hub {
    id: DeviceId,
    place: Place,
    /// The hub it is connected to; `None` for a port of the controller.
    above: Option<DeviceId>,
    /// The interrupt endpoint, as the controller driver names it.
    endpoint: u8,
    super_speed: bool,
    /// Its ports, the one with the number one first. None before it was
    /// started, and after it was given up.
    ports: Vec<Port>,
    /// The ports that have to be looked at.
    due: PortSet,
    /// The port that was in the news last. It is looked at before the others: if
    /// its device was not put to use, it may still answer to the address zero.
    first: Option<u8>,
    round_began: u64,
    /// The ports about which a request has failed in this round, and those that
    /// have to be looked at in the next one because of that.
    failed: PortSet,
    again: PortSet,
    /// Requests that failed since the last good one.
    failures: u8,
    /// How many failed requests were written to the log.
    logged: u8,
    /// How many ports there are that nothing can be found out about.
    lost_ports: u8,
    /// Everything behind the hub together draws too much current.
    over_current: bool,
    /// Its reports fail, so all its ports are looked at all the time.
    deaf: bool,
}

impl Hub {
    /// What the controller driver knows it by.
    pub fn id(&self) -> DeviceId {
        self.id
    }

    /// Begins a round of [`Self::next_news`]: takes the ports that the hub has
    /// reported, and those that wanted to be looked at by now.
    pub fn begin_round(&mut self) {
        let reported = REPORTS
            .lock()
            .iter_mut()
            .find(|reports| reports.hub == self.id)
            .map(|reports| core::mem::take(&mut reports.changed));
        self.due.extend(reported.unwrap_or_default());
        self.due.extend(core::mem::take(&mut self.again));
        self.failed = PortSet::default();
        if self.deaf {
            self.due.extend(PortSet::all(self.ports.len() as u8));
            // The number zero is the hub itself.
            self.due.insert(0);
        }
        let now = time::uptime_ms();
        self.round_began = now;
        for (index, port) in self.ports.iter().enumerate() {
            if port.machine.wants_a_look_at().is_some_and(|time| time <= now) {
                self.due.insert(index as u8 + 1);
            }
        }
        if self.due.contains(0) {
            self.due.remove(0);
            self.look_at_all_of_it();
        }
    }

    /// Looks after the ports until there is something to do that is not a matter
    /// between the hub and its driver. `None` if nothing is left in this round.
    pub fn next_news(&mut self) -> Option<(u8, News)> {
        while !self.due.is_empty() {
            let mut pause = u64::MAX;
            let first = self.first.take();
            for number in first.into_iter().chain(self.due.iter()) {
                if first != Some(number) && time::uptime_ms() - self.round_began >= ROUND_MS {
                    self.again.extend(self.due);
                    self.due = PortSet::default();
                    return None;
                }
                // A report about a port that is not there, or one that nothing can
                // be found out about.
                if self.ports.get(number as usize - 1).is_none_or(|port| port.failures >= MAX_FAILURES) {
                    self.due.remove(number);
                    continue;
                }
                while self.due.contains(number) {
                    if is_stopping() || !topology::is_still_there(self.place, None) {
                        // The hub is about to go, and so is everything behind it.
                        self.due = PortSet::default();
                        return None;
                    }
                    let news = match self.step(number) {
                        HubStep::Send(_) => continue,
                        // The next port has to wait: two devices that were reset
                        // and have no address yet would both answer.
                        HubStep::Wait(ms) if self.machine(number).is_resetting() => {
                            task::sleep_ms(ms);
                            continue;
                        }
                        HubStep::Wait(ms) => {
                            pause = pause.min(ms);
                            break;
                        }
                        HubStep::SwitchedOff { for_good } => {
                            self.say_switched_off(number, for_good);
                            continue;
                        }
                        HubStep::Nothing => {
                            self.due.remove(number);
                            continue;
                        }
                        HubStep::Attach(speed) => News::Attach(speed),
                        HubStep::Detach => News::Detach,
                        HubStep::GiveUp(fault) => News::GiveUp(fault),
                    };
                    self.first = Some(number);
                    return Some((number, news));
                }
            }
            if !self.due.is_empty() {
                task::sleep_ms(pause);
            }
        }
        None
    }

    fn machine(&mut self, port: u8) -> &mut PortMachine {
        &mut self.ports[port as usize - 1].machine
    }

    /// The device on a port is in use. If something has changed there since, the
    /// hub reports it, and the next round is soon enough for it.
    pub fn set_up_done(&mut self, port: u8) {
        self.due.remove(port);
    }

    /// The device on a port was set up, but there is no use for it.
    pub fn leave_alone(&mut self, port: u8) {
        self.machine(port).leave_alone();
    }

    /// The device on a port could not be set up. It gets another chance, or else
    /// [`News::GiveUp`] follows.
    pub fn set_up_failed(&mut self, port: u8) {
        self.machine(port).set_up_failed();
    }

    /// Asks the hub how a port is and what to do about it, and sends it the
    /// request if that is what it is.
    fn step(&mut self, number: u8) -> HubStep {
        let result = port_status(self.id, number, self.super_speed).and_then(|status| {
            let status = if self.over_current { status.with_over_current() } else { status };
            let step = self.machine(number).next(status, time::uptime_ms());
            let HubStep::Send(setup) = step else {
                return Ok(step);
            };
            match xhci::control(self.id, setup, &[], &mut []) {
                // What came of a request that the hub refuses shows when it is
                // asked how the port is.
                Ok(_) | Err(UsbError::Stall) => Ok(step),
                Err(error) => {
                    self.machine(number).request_lost();
                    Err(error)
                }
            }
        });
        match result {
            Ok(step) => {
                self.failures = 0;
                self.ports[number as usize - 1].failures = 0;
                step
            }
            Err(error) => self.failed(number, error),
        }
    }

    /// A request about a port has failed. Says what to do then: ask once more, for
    /// the hub does not report a request that it never got, and if that fails too,
    /// go on with the other ports and come back to this one in the next round. That
    /// ends if nothing comes of it: with a hub that takes its time to fail, the
    /// USB task would do nothing else.
    fn failed(&mut self, port: u8, error: UsbError) -> HubStep {
        if matches!(error, UsbError::Removed | UsbError::Controller)
            || !topology::is_still_there(self.place, self.above)
        {
            // Unplugged; it is taken out of use when its port is looked at. If the
            // hub before it has only failed to say so, this goes on then.
            self.again.extend(self.due);
            self.due = PortSet::default();
            return HubStep::Nothing;
        }
        self.failures = self.failures.saturating_add(1);
        let is_too_slow = error == UsbError::Timeout && self.failures >= MAX_TIMEOUTS;
        // It may be this one port that cannot be asked about.
        if is_too_slow || self.failures >= MAX_FAILURES && self.ask_how_it_is().is_err() {
            log_warn!(
                "USB hub on port {} — it does not answer any more ({error}); what changes on its ports goes unnoticed",
                self.place
            );
            self.ports.clear();
            self.due = PortSet::default();
            self.deaf = false;
            xhci::stop_listening(self.id, self.endpoint);
            return HubStep::Nothing;
        }
        if self.logged < LOGGED_FAILURES {
            self.logged += 1;
            log_warn!("USB hub on port {} — a request about its port {port} failed: {error}", self.place);
        }
        if !self.failed.contains(port) {
            self.failed.insert(port);
            return HubStep::Wait(ASK_AGAIN_MS);
        }
        let failures = &mut self.ports[port as usize - 1].failures;
        *failures += 1;
        if *failures < MAX_FAILURES {
            self.again.insert(port);
            return HubStep::Nothing;
        }
        // There are no more than 255.
        self.lost_ports += 1;
        if self.lost_ports <= LOGGED_FAILURES {
            log_warn!(
                "USB hub on port {} — nothing can be found out about its port {port} ({error}); what changes there goes unnoticed",
                self.place
            );
        }
        HubStep::Nothing
    }

    /// Asks the hub how it is as a whole.
    fn ask_how_it_is(&self) -> Result<HubStatus, UsbError> {
        let mut answer = [0u8; 4];
        match xhci::control(self.id, layout::get_hub_status(), &[], &mut answer)? {
            4 => Ok(HubStatus::parse(answer)),
            _ => Err(TOO_SHORT),
        }
    }

    fn say_switched_off(&self, port: u8, for_good: bool) {
        if for_good {
            log_warn!(
                "USB hub on port {} — port {port} stays switched off: too much current was drawn twice",
                self.place
            );
        } else if !self.over_current {
            // One line is enough if it is not a single port.
            log_warn!(
                "USB hub on port {} — port {port} draws too much current and was switched off for a few seconds",
                self.place
            );
        }
    }

    /// Looks at what the hub reports about itself: its own supply came or went,
    /// or everything behind it together draws too much current.
    fn look_at_all_of_it(&mut self) {
        let Ok(status) = self.ask_how_it_is() else {
            // It says so again with its next report.
            return;
        };
        let mut changed = status.over_current() != self.over_current;
        for acknowledgement in status.acknowledgements() {
            changed = true;
            let _ = xhci::control(self.id, acknowledgement, &[], &mut []);
        }
        if !changed {
            return;
        }
        if status.over_current() && !self.over_current {
            log_warn!(
                "USB hub on port {} — the devices behind it draw too much current and were switched off",
                self.place
            );
        }
        self.over_current = status.over_current();
        // Either way its ports may be without power now.
        self.ports.iter_mut().for_each(|port| port.machine.power_changed());
        self.due.extend(PortSet::all(self.ports.len() as u8));
    }
}

impl Function for Hub {
    fn description(&self) -> &'static str {
        "hub"
    }

    fn stage(&self) -> Stage {
        Stage::Bus
    }

    /// Gets the hub ready. Its ports are switched on when they are first looked
    /// at, which comes right after this.
    fn start(&mut self, device: &DeviceInfo) -> Result<(), StartError> {
        let id = self.id;
        let above = device.place.path.hubs();
        if self.super_speed {
            xhci::control(id, layout::set_hub_depth(above as u8), &[], &mut [])
                .map_err(|error| StartError::Failed(format!("it could not be told where it is: {error}")))?;
        }
        let mut raw = [0u8; 71];
        let bytes = xhci::control(id, layout::get_hub_descriptor(self.super_speed), &[], &mut raw)
            .map_err(|error| StartError::Failed(format!("it did not say how many ports it has: {error}")))?;
        let hub = layout::parse_hub_descriptor(&raw[..bytes.min(raw.len())])
            .map_err(|error| StartError::Failed(format!("what it says about its ports cannot be used: {error}")))?;
        if hub.ports == 0 {
            return Err(StartError::NotUsed("it has no ports".into()));
        }
        let think_time = if device.speed == Speed::High { hub.think_time } else { 0 };
        xhci::set_hub(id, HubSetup { ports: hub.ports, think_time })
            .map_err(|error| StartError::Failed(format!("the controller does not take it for one: {error}")))?;
        REPORTS.lock().push(Reports {
            hub: id,
            changed: PortSet::all(hub.ports),
            failures: 0,
        });
        if let Err(error) = xhci::listen(id, self.endpoint, on_report) {
            forget(id);
            return Err(StartError::Failed(format!("its reports cannot be asked for: {error}")));
        }
        self.ports = (1..=hub.ports)
            .map(|port| Port { machine: PortMachine::new(port, hub.power_good_ms), failures: 0 })
            .collect();
        log_ok!(
            "Started USB hub on port {} ({} {}, tier {})",
            device.place,
            hub.ports,
            if hub.ports == 1 { "port" } else { "ports" },
            above + 1
        );
        Ok(())
    }

    /// Puts the endpoint back into use if a report has failed.
    fn service(&mut self, _device: &DeviceInfo) {
        if self.deaf || self.ports.is_empty() {
            return;
        }
        let Ok(Some(code)) = xhci::report_failure(self.id, self.endpoint) else {
            return;
        };
        if !topology::is_still_there(self.place, self.above) {
            return;
        }
        let failures = REPORTS.lock().iter_mut().find(|reports| reports.hub == self.id).map(|reports| {
            reports.failures += 1;
            reports.failures
        });
        let reason = completion::name(code);
        let restored = if failures.is_some_and(|failures| failures <= MAX_FAILURES) {
            xhci::restore_endpoint(self.id, self.endpoint)
                .and_then(|()| xhci::listen(self.id, self.endpoint, on_report))
        } else {
            Err(UsbError::Endpoint)
        };
        match restored {
            Ok(()) => {
                log_warn!("USB hub on port {} — a report failed ({reason}); asking for the next one", self.place);
            }
            Err(UsbError::Removed | UsbError::Controller) => {}
            Err(_) => {
                self.deaf = true;
                log_warn!(
                    "USB hub on port {} — its reports fail ({reason}); its ports are looked at once a second instead",
                    self.place
                );
            }
        }
    }

    fn as_hub(&mut self) -> Option<&mut Hub> {
        Some(self)
    }

    fn removed(&mut self, _device: &DeviceInfo) {
        forget(self.id);
    }
}

fn forget(id: DeviceId) {
    REPORTS.lock().retain(|reports| reports.hub != id);
}
