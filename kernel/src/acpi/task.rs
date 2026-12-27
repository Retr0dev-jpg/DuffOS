//! The task `power`: what is done when the firmware says that something has happened.
//!
//! For most events there is a method in the tables, `\_GPE._L1D` for number 0x1d. It
//! finds out what it was and says so with a notification about a device: the button
//! was pressed, the lid has moved, the battery has changed. What the numbers in those
//! mean is in [`duffos_aml::meaning`]. The power button of most computers is an event of
//! its own and takes no method.
//!
//! The embedded controller of a laptop has an event as well. Its method, if there is one, is
//! not run: the controller is asked what has happened, and answers with the number of
//! a method of its own ([`super::ec`]).
//!
//! The same task looks after what has to be asked again and again, whether or not the
//! firmware reports anything: the battery, the plug and the temperatures
//! ([`super::devices`]).
//!
//! What the button and the lid do is for the user to say (`system/power` in the
//! registry). Switching the computer off goes the same way as in the Menu: programs with
//! work that is not saved ask about it first.
//!
//! A method runs with the level of an ordinary program, not with that of the kernel:
//! what the firmware wants done is never more urgent than what the user does.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_aml::{Error, Happened, NodeId, Role, Trigger, Wake, Why, meaning};
use duffos_kcore::acpi_events::{Annoyance, PM1_POWER_BUTTON, Patience, pm1_bit};

use super::devices::{self, Devices, is_closed};
use super::ec::{self, News};
use super::events;
use super::interpreter::{Firmware, ask};
use crate::irq::Interrupts;
use crate::klog::{log_info, log_warn};
use crate::power::{self, Action};
use crate::settings::{self, PowerAction};
use crate::{economy, task, time};

/// How long the task waits when the firmware interrupts: only so that it notices when
/// it does not any more.
const QUIET_MS: u64 = 5_000;
/// How often the registers are looked at if there is no interrupt.
const LOOK_MS: u64 = 500;
/// A button is let through again after so long. Nobody presses one twice in that time,
/// but its contact may tremble.
const BUTTON_REST_MS: u64 = 50;
/// The value that a lid says it has moved with.
const LID_HAS_MOVED: u32 = 0x80;
/// So many different things the firmware may say that nothing is done with, each of them
/// once in the log.
const MOST_TOLD: usize = 64;

/// The events that the tables have a method for, and what becomes of them.
#[derive(Default)]
pub struct Methods {
    /// Those that are listened to.
    pub listened: BTreeMap<u16, Trigger>,
    /// How many are only there to wake the computer when it sleeps.
    pub waking: usize,
    /// The event of the embedded controller.
    pub controller: Option<u16>,
}

/// Asks the tables for them. There are none if nobody runs the tables.
pub fn methods() -> Methods {
    let asked = ask(|Firmware { machine, host, .. }| {
        let can_wake: Vec<NodeId> = machine.devices().filter(|&device| machine.child(device, "_PRW").is_some()).collect();
        // The buttons and the lid use one event for both; with the others it would say
        // that the computer is to wake when it does not sleep.
        let (mut always, mut waking) = (BTreeSet::new(), BTreeSet::new());
        for device in can_wake {
            if let Ok(Some(Wake { event, block: None, .. })) = machine.wake(host, device) {
                match machine.role(host, device) {
                    Role::PowerButton | Role::SleepButton | Role::Lid => always.insert(event),
                    _ => waking.insert(event),
                };
            }
        }
        let controller = ec::event(host);
        let (mut listened, mut only_waking) = (BTreeMap::new(), 0);
        for (number, trigger) in machine.event_methods() {
            if controller == Some(number) {
                continue;
            }
            if waking.contains(&number) && !always.contains(&number) {
                only_waking += 1;
            } else {
                listened.entry(number).or_insert(trigger);
            }
        }
        // What was said while the devices were started is what they are like now.
        machine.take_notifications();
        Methods { listened, waking: only_waking, controller }
    });
    asked.unwrap_or_default()
}

/// An event that has a method.
struct Listener {
    trigger: Trigger,
    patience: Patience,
    /// Whether the log says already that its method fails.
    fails: bool,
}

/// Something that a table has said about a device.
struct Report {
    device: NodeId,
    path: String,
    role: Role,
    value: u32,
    /// Of a lid that has moved: whether it is closed now, if it knows.
    closed: Option<bool>,
}

/// What has come of an event of the embedded controller.
struct Answer {
    /// `None` if it had nothing to say.
    news: Option<News>,
    /// There is more, and no event tells of it again.
    more: bool,
    /// It does not answer any more.
    given_up: bool,
}

struct Power {
    devices: Devices,
    listeners: BTreeMap<u16, Listener>,
    /// The event of the embedded controller.
    controller: Option<(u16, Patience)>,
    /// How long the buttons are put up with.
    buttons: BTreeMap<u16, Patience>,
    /// Whether the lid was closed when it last moved. It can be so at the start, as with a
    /// laptop that stands on a desk with a screen of its own.
    lid_closed: bool,
    /// What the log was told of what nothing is done with.
    told: BTreeSet<(String, u32)>,
    /// What the embedded controller has said that nothing came of.
    answers: BTreeSet<u8>,
    /// How long it is put up with that the tables have something to say, and whether the
    /// log says that it was too much.
    reports: Patience,
    is_slowed: bool,
}

/// What the task does, until the events are [stopped](events::stop).
pub fn run(interrupts: Interrupts, methods: Methods, devices: Devices) {
    let listener = |(number, trigger)| (number, Listener { trigger, patience: Patience::new(), fails: false });
    let mut power = Power {
        lid_closed: devices.lid_is_closed(),
        devices,
        listeners: methods.listened.into_iter().map(listener).collect(),
        controller: methods.controller.map(|number| (number, Patience::with_controller())),
        buttons: BTreeMap::new(),
        told: BTreeSet::new(),
        answers: BTreeSet::new(),
        reports: Patience::with_controller(),
        is_slowed: false,
    };
    // It may have something to say since the start, and says so only once.
    if let Some(number) = methods.controller {
        events::raise(number);
    }
    devices::set_at_work(true);
    while events::are_wanted() {
        // It can be over with the line at any moment.
        let interrupted = interrupts.arrive();
        events::wait(power.devices.due_in_ms().min(if interrupted { QUIET_MS } else { LOOK_MS }));
        if !interrupted {
            events::look();
        }
        while let Some(number) = events::next() {
            match pm1_bit(number) {
                Some(bit) => power.button(number, bit),
                None if methods.controller == Some(number) => power.controller(number),
                None => power.event(number),
            }
            power.hear();
        }
        // Somebody else may have asked the tables something, and they said so.
        power.hear();
        power.devices.look();
    }
    devices::set_at_work(false);
}

impl Power {
    /// A button that is an event of its own.
    fn button(&mut self, number: u16, bit: u16) {
        if self.buttons.entry(number).or_default().came(time::uptime_ms()).is_some() {
            let name = if bit == PM1_POWER_BUTTON { "power" } else { "sleep" };
            log_warn!("The {name} button — it was pressed {}; it is not listened to any more", times(Patience::MOST));
            events::ignore(number);
        } else {
            events::count();
            if bit == PM1_POWER_BUTTON { power_button() } else { sleep_button() }
        }
        task::sleep_ms(BUTTON_REST_MS);
        events::forget(number);
        events::done_with(number);
    }

    /// An event of the firmware: runs its method.
    fn event(&mut self, number: u16) {
        if let Some(listener) = self.listeners.get_mut(&number) {
            let mut annoyance = listener.patience.came(time::uptime_ms());
            if annoyance.is_none() {
                events::count();
                let trigger = listener.trigger;
                // What an edge stands for is over, and the next one is another event. A
                // level is there until the method has done away with the reason for it.
                if trigger == Trigger::Edge {
                    events::forget(number);
                }
                let outcome = run_method(number, trigger);
                if trigger == Trigger::Level {
                    events::forget(number);
                }
                annoyance = listener.patience.dealt_with(is_cut_off(&outcome));
                if let Err(error) = outcome
                    && !core::mem::replace(&mut listener.fails, true)
                {
                    log_warn!("ACPI event {number:#04x} — {error}");
                }
            }
            if let Some(annoyance) = annoyance {
                match annoyance {
                    Annoyance::TooOften => log_warn!("ACPI event {number:#04x} — it came {} and is switched off", times(Patience::MOST)),
                    Annoyance::NeverEnds => log_warn!(
                        "ACPI event {number:#04x} — its method was cut off {} times in a row; it is switched off",
                        Patience::CUT_OFF
                    ),
                }
                events::ignore(number);
            }
        }
        events::done_with(number);
    }

    /// The event of the embedded controller: asks it what has happened, once. If there is
    /// more, the others have their turn before it is asked again.
    fn controller(&mut self, number: u16) {
        let Some((_, patience)) = &mut self.controller else { return };
        let mut annoyance = patience.came(time::uptime_ms());
        let mut more = false;
        if annoyance.is_none() {
            // It also raises it for reasons of its own, a moment after it was asked something
            // for one, and has nothing to say then. First forgotten, then looked at.
            events::forget(number);
            let answer = ask_controller();
            more = answer.more;
            if answer.given_up {
                events::ignore(number);
            }
            if let Some(News { number: what, outcome }) = answer.news {
                events::count();
                annoyance = patience.dealt_with(is_cut_off(&outcome));
                match outcome {
                    Ok(true) => {}
                    _ if !self.answers.insert(what) => {}
                    Ok(false) => log_info!("The embedded controller reports {what:#04x}, which the firmware has no method for"),
                    Err(error) => log_warn!("Embedded controller, event {what:#04x} — {error}"),
                }
            }
        }
        if let Some(annoyance) = annoyance {
            match annoyance {
                Annoyance::TooOften => log_warn!(
                    "Embedded controller — it had something to say {}; it is not listened to any more, and only asked",
                    times(Patience::MOST_OF_CONTROLLER)
                ),
                Annoyance::NeverEnds => log_warn!(
                    "Embedded controller — its methods were cut off {} times in a row; it is not listened to any more, and only asked",
                    Patience::CUT_OFF
                ),
            }
            events::ignore(number);
        }
        events::done_with(number);
        if more {
            events::raise(number);
        }
    }

    /// Does what the tables have asked for, if they have said something. Otherwise they are
    /// left alone: another task may have them for a while, and a button does not wait for
    /// that.
    fn hear(&mut self) {
        if !events::was_told() {
            return;
        }
        // To find out what it was, the tables are asked, and they can say it again then.
        if self.reports.came(time::uptime_ms()).is_some() {
            if !core::mem::replace(&mut self.is_slowed, true) {
                log_warn!(
                    "The tables of the firmware — they had something to say {}; they are heard once a second when it is too much",
                    times(Patience::MOST_OF_CONTROLLER)
                );
            }
            task::sleep_ms(1_000);
        }
        let mut rests_changed = false;
        for report in reports() {
            match meaning(report.role, report.value) {
                // Every processor says so by itself, one after the other.
                Happened::RestsChanged => rests_changed = true,
                Happened::Pressed if report.role == Role::PowerButton => power_button(),
                Happened::Pressed => sleep_button(),
                Happened::LidMoved => self.lid(report.device, report.closed),
                what if self.devices.hear(what, report.device) => {}
                _ => self.tell(report),
            }
        }
        if rests_changed {
            economy::rests_have_changed();
        }
    }

    fn lid(&mut self, lid: NodeId, closed: Option<bool>) {
        let Some(closed) = closed else { return };
        self.devices.lid_moved(lid, closed);
        // Some say so more than once.
        if core::mem::replace(&mut self.lid_closed, closed) == closed {
            return;
        }
        if !closed {
            log_info!("The lid was opened");
            return;
        }
        match settings::get().lid {
            PowerAction::ShutDown => shut_down("The lid was closed"),
            PowerAction::Nothing => log_info!("The lid was closed (nothing is done: system/power/lid)"),
        }
    }

    /// Something that nobody here has a use for.
    fn tell(&mut self, Report { path, value, .. }: Report) {
        let what = match value {
            0 => String::from("bus check"),
            1 => String::from("device check"),
            3 => String::from("it is to be taken out"),
            value => format!("{value:#x}"),
        };
        if self.told.len() < MOST_TOLD && self.told.insert((path.clone(), value)) {
            log_info!("The firmware reports {path} ({what}); DuffOS does nothing with it");
        }
    }
}

/// How often is too often, for the log.
fn times(most: u32) -> String {
    format!("{most} times in {} s", Patience::WITHIN_MS / 1000)
}

fn power_button() {
    match settings::get().power_button {
        PowerAction::ShutDown => shut_down("The power button was pressed"),
        PowerAction::Nothing => log_info!("The power button was pressed (nothing is done: system/power/power button)"),
    }
}

/// There is nothing it could do before the computer can sleep.
fn sleep_button() {
    log_info!("The sleep button was pressed; DuffOS does nothing with it");
}

/// Switches the computer off, which `why` is the reason for. While a program asks what
/// to do with the work in it, the shutdown is on its way, and another press changes
/// nothing about it.
fn shut_down(why: &str) {
    if power::is_requested() {
        log_info!("{why}; the system is being shut down already");
        return;
    }
    log_info!("{why} (it shuts the computer down)");
    power::request(Action::PowerOff);
}

/// Runs the method of an event.
fn run_method(number: u16, trigger: Trigger) -> Result<(), Error> {
    let kind = match trigger {
        Trigger::Level => 'L',
        Trigger::Edge => 'E',
    };
    let path = format!("\\_GPE._{kind}{number:02X}");
    ask(move |Firmware { machine, host, .. }| machine.evaluate(host, &path, &[]).map(|_| ())).unwrap_or(Ok(()))
}

/// Whether a method came to no end by itself.
fn is_cut_off<T>(outcome: &Result<T, Error>) -> bool {
    matches!(outcome, Err(Error { why: Why::TooManySteps | Why::TooLong, .. }))
}

/// Asks the embedded controller what has happened, and runs the method for that.
fn ask_controller() -> Answer {
    let asked = ask(|Firmware { machine, host, .. }| {
        let news = ec::hear(machine, host);
        Answer { news, more: ec::has_news(host), given_up: ec::event(host).is_none() }
    });
    asked.unwrap_or(Answer { news: None, more: false, given_up: true })
}

/// What the tables have said about their devices since the last time.
fn reports() -> Vec<Report> {
    let asked = ask(|Firmware { machine, host, .. }| {
        let said = machine.take_notifications();
        let mut reports = Vec::with_capacity(said.len());
        for (device, value) in said {
            let role = machine.role(host, device);
            let mut closed = None;
            if role == Role::Lid && value == LID_HAS_MOVED {
                closed = is_closed(machine, host, device);
            }
            reports.push(Report { device, path: machine.path(device).to_string(), role, value, closed });
        }
        reports
    });
    asked.unwrap_or_default()
}
