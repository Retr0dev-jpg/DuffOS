//! Hubs: what one says about itself and its ports, and what there is to do
//! about a port.
//!
//! A hub is a device that has ports for further devices. It says by itself which
//! of its ports have changed ([`PortSet`]). Everything else goes by requests: how
//! a port is ([`HubPort`]), and what is to happen to it. So a port of a hub is
//! asked and told in questions and answers that take time, where one of the
//! controller is a register.
//!
//! What to do next about a port follows from how it is, from what was done
//! before, and from the time. [`PortMachine`] decides that and does nothing
//! itself, so every plug that is pulled at the wrong moment can be tried without
//! a hub. How long a hub is asked that does not answer as it should is for
//! [`Patience`] to say.
//!
//! Hubs of USB 2 and of USB 3 do the same and say it with other bits. A USB 3
//! hub is two hubs in one box, one of each kind, on two ports of the
//! controller. Everything follows the USB 2.0 specification, chapter 11, and the
//! USB 3.2 specification, chapter 10.

use super::{DIRECTION_IN, DescriptorError, REQUEST_CLEAR_FEATURE, REQUEST_GET_DESCRIPTOR, Setup, Speed, TYPE_CLASS};

/// `request_type`: the request is for a port of the hub.
const RECIPIENT_PORT: u8 = 0x03;

const REQUEST_GET_STATUS: u8 = 0;
const REQUEST_SET_FEATURE: u8 = 3;
const REQUEST_CLEAR_TT_BUFFER: u8 = 8;
const REQUEST_SET_HUB_DEPTH: u8 = 12;

/// Types of the descriptor of a hub, for USB 2 and USB 3.
const HUB_DESCRIPTOR: u8 = 0x29;
const SUPER_SPEED_HUB_DESCRIPTOR: u8 = 0x2A;
/// The longest descriptor a USB 2 hub can have, with 255 ports, and the one
/// length that all USB 3 hubs have.
const HUB_DESCRIPTOR_BYTES: u16 = 71;
const SUPER_SPEED_HUB_DESCRIPTOR_BYTES: u16 = 12;
/// The part of the descriptor that the driver needs.
const HUB_DESCRIPTOR_HEADER_BYTES: usize = 7;

/// Features of a port that are set or cleared.
const PORT_ENABLE: u16 = 1;
const PORT_RESET: u16 = 4;
const PORT_POWER: u16 = 8;
const WARM_PORT_RESET: u16 = 28;

/// Bits of the status of a port. The two kinds of hubs have some of them in
/// different places.
const CONNECTED: u16 = 1 << 0;
const ENABLED: u16 = 1 << 1;
const OVER_CURRENT: u16 = 1 << 3;
const RESETTING: u16 = 1 << 4;
const POWERED: u16 = 1 << 8;
const LOW_SPEED: u16 = 1 << 9;
const HIGH_SPEED: u16 = 1 << 10;
const SUPER_SPEED_POWERED: u16 = 1 << 9;

/// What can have changed at a port: the bit that says so, and the feature
/// that is cleared to acknowledge it.
struct Change {
    bit: u16,
    feature: u16,
}

const CONNECTION_CHANGE: u16 = 1 << 0;
const ENABLE_CHANGE: u16 = 1 << 1;
const OVER_CURRENT_CHANGE: u16 = 1 << 3;
const RESET_CHANGE: u16 = 1 << 4;
const WARM_RESET_CHANGE: u16 = 1 << 5;

const CHANGES: [Change; 5] = [
    Change { bit: CONNECTION_CHANGE, feature: 16 },
    Change { bit: ENABLE_CHANGE, feature: 17 },
    // The port was suspended or woken up, which nobody asks for.
    Change { bit: 1 << 2, feature: 18 },
    Change { bit: OVER_CURRENT_CHANGE, feature: 19 },
    Change { bit: RESET_CHANGE, feature: 20 },
];

const SUPER_SPEED_CHANGES: [Change; 6] = [
    Change { bit: CONNECTION_CHANGE, feature: 16 },
    Change { bit: OVER_CURRENT_CHANGE, feature: 19 },
    Change { bit: RESET_CHANGE, feature: 20 },
    Change { bit: WARM_RESET_CHANGE, feature: 29 },
    // The state of the link, and that the two ends could not agree.
    Change { bit: 1 << 6, feature: 25 },
    Change { bit: 1 << 7, feature: 26 },
];

/// Link states of a USB 3 port that only a warm reset ends: the link is dead,
/// or it sends a test pattern.
const LINK_INACTIVE: u16 = 6;
const LINK_COMPLIANCE: u16 = 10;

/// A request to a hub as a whole.
const fn hub_request(to_host: bool, request: u8, value: u16, length: u16) -> Setup {
    Setup {
        request_type: if to_host { DIRECTION_IN } else { 0 } | TYPE_CLASS,
        request,
        value,
        index: 0,
        length,
    }
}

const fn port_request(request: u8, feature: u16, port: u8) -> Setup {
    Setup {
        request_type: TYPE_CLASS | RECIPIENT_PORT,
        request,
        value: feature,
        index: port as u16,
        length: 0,
    }
}

/// Asks a hub for its descriptor.
pub const fn get_hub_descriptor(super_speed: bool) -> Setup {
    let (kind, length) = if super_speed {
        (SUPER_SPEED_HUB_DESCRIPTOR, SUPER_SPEED_HUB_DESCRIPTOR_BYTES)
    } else {
        (HUB_DESCRIPTOR, HUB_DESCRIPTOR_BYTES)
    };
    hub_request(true, REQUEST_GET_DESCRIPTOR, (kind as u16) << 8, length)
}

/// Tells a USB 3 hub how many hubs there are between it and the controller. It
/// has to know which part of a route is about its own ports.
pub const fn set_hub_depth(depth: u8) -> Setup {
    hub_request(false, REQUEST_SET_HUB_DEPTH, depth as u16, 0)
}

/// Asks how the hub as a whole is, see [`HubStatus`].
pub const fn get_hub_status() -> Setup {
    hub_request(true, REQUEST_GET_STATUS, 0, 4)
}

/// Asks how a port is, see [`HubPort`].
pub const fn get_port_status(port: u8) -> Setup {
    Setup {
        request_type: DIRECTION_IN | TYPE_CLASS | RECIPIENT_PORT,
        request: REQUEST_GET_STATUS,
        value: 0,
        index: port as u16,
        length: 4,
    }
}

/// Tells a high-speed hub to forget the transactions with a slower device behind
/// it that failed. The hub carries them out by itself and keeps the outcome for
/// whoever asks for it, which would be the next transfer (USB 2.0, section
/// 11.17.5). `address` is that of the device on the bus, `endpoint` the address
/// of one of its bulk endpoints; `None` is the control endpoint. That one works
/// in both directions, and the hub keeps something for each of them.
pub fn clear_translator_buffer(address: u8, endpoint: Option<u8>) -> impl Iterator<Item = Setup> {
    let (one, other) = match endpoint {
        Some(endpoint) => (forget_transaction(address, endpoint, 2), None),
        None => (forget_transaction(address, 0, 0), Some(forget_transaction(address, DIRECTION_IN, 0))),
    };
    core::iter::once(one).chain(other)
}

/// One request of [`clear_translator_buffer`]. `kind` is that of the endpoint, as
/// its descriptor numbers it.
const fn forget_transaction(address: u8, endpoint: u8, kind: u16) -> Setup {
    let number = (endpoint & 0x0F) as u16;
    let to_host = (endpoint >> 7) as u16;
    Setup {
        request_type: TYPE_CLASS | RECIPIENT_PORT,
        request: REQUEST_CLEAR_TT_BUFFER,
        value: number | (address as u16 & 0x7F) << 4 | kind << 11 | to_host << 15,
        // All ports share one translator, which goes by the number one.
        index: 1,
        length: 0,
    }
}

/// What a hub says about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HubDescriptor {
    pub ports: u8,
    /// Time a port needs until its device has power, in milliseconds.
    pub power_good_ms: u16,
    /// The time a high-speed hub needs between two transactions with slower
    /// devices, as the controller wants to know it: 0 to 3.
    pub think_time: u8,
}

/// Reads the descriptor of a hub.
pub fn parse_hub_descriptor(bytes: &[u8]) -> Result<HubDescriptor, DescriptorError> {
    let &[length, kind, ports, characteristics, _, power_good, _, ..] = bytes else {
        return Err(DescriptorError::TooShort);
    };
    let super_speed = match kind {
        HUB_DESCRIPTOR => false,
        SUPER_SPEED_HUB_DESCRIPTOR => true,
        other => return Err(DescriptorError::WrongType(other)),
    };
    if (length as usize) < HUB_DESCRIPTOR_HEADER_BYTES {
        return Err(DescriptorError::BadLength);
    }
    Ok(HubDescriptor {
        ports,
        power_good_ms: power_good as u16 * 2,
        // A USB 3 hub has no slower devices behind it.
        think_time: if super_speed { 0 } else { characteristics >> 5 & 0x3 },
    })
}

/// How a hub as a whole is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HubStatus {
    status: u16,
    changes: u16,
}

impl HubStatus {
    /// Reads the answer to [`get_hub_status`].
    pub fn parse(bytes: [u8; 4]) -> Self {
        Self {
            status: u16::from_le_bytes([bytes[0], bytes[1]]),
            changes: u16::from_le_bytes([bytes[2], bytes[3]]),
        }
    }

    /// Everything behind the hub together draws more current than it can give.
    /// It has switched its ports off.
    pub fn over_current(self) -> bool {
        self.status & (1 << 1) != 0
    }

    /// The requests that acknowledge what has changed.
    pub fn acknowledgements(self) -> impl Iterator<Item = Setup> {
        // Its own supply came or went, and the current.
        (0..2)
            .filter(move |bit| self.changes & (1 << bit) != 0)
            .map(|feature| hub_request(false, REQUEST_CLEAR_FEATURE, feature, 0))
    }
}

/// How a port of a hub is, and what has changed there since somebody last
/// acknowledged it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HubPort {
    super_speed: bool,
    /// Everything behind the hub together draws too much current.
    hub_over_current: bool,
    status: u16,
    changes: u16,
}

impl HubPort {
    /// Reads the answer to [`get_port_status`].
    pub fn parse(bytes: [u8; 4], super_speed: bool) -> Self {
        Self {
            super_speed,
            hub_over_current: false,
            status: u16::from_le_bytes([bytes[0], bytes[1]]),
            changes: u16::from_le_bytes([bytes[2], bytes[3]]),
        }
    }

    /// The same port of a hub that has switched off all of its ports.
    pub fn with_over_current(self) -> Self {
        Self {
            hub_over_current: true,
            ..self
        }
    }

    pub fn connected(self) -> bool {
        self.status & CONNECTED != 0
    }

    /// Whether the device that was there is there still: one is, and it is not
    /// said that the plug was pulled in the meantime.
    pub fn still_connected(self) -> bool {
        self.connected() && self.changes & CONNECTION_CHANGE == 0
    }

    pub fn enabled(self) -> bool {
        self.status & ENABLED != 0
    }

    fn resetting(self) -> bool {
        self.status & RESETTING != 0
    }

    fn powered(self) -> bool {
        self.status & if self.super_speed { SUPER_SPEED_POWERED } else { POWERED } != 0
    }

    fn over_current(self) -> bool {
        self.hub_over_current || self.status & OVER_CURRENT != 0
    }

    /// The speed of the device. Before the reset of the port, a high-speed
    /// device still says that it is a full-speed one.
    pub fn speed(self) -> Speed {
        match self.status {
            _ if self.super_speed => Speed::Super,
            status if status & LOW_SPEED != 0 => Speed::Low,
            status if status & HIGH_SPEED != 0 => Speed::High,
            _ => Speed::Full,
        }
    }

    /// Whether the link to a USB 3 device has broken down. The hub may then say
    /// that nothing is connected.
    fn is_link_dead(self) -> bool {
        self.super_speed && matches!(self.status >> 5 & 0xF, LINK_INACTIVE | LINK_COMPLIANCE)
    }

    /// Whether there is something on the port, if only one that cannot be
    /// talked to.
    fn present(self) -> bool {
        self.connected() || self.is_link_dead()
    }

    /// The first change that is not in `known`, with the request that
    /// acknowledges it.
    fn change_beside(self, known: u16, port: u8) -> Option<(u16, Setup)> {
        let changes: &[Change] = if self.super_speed { &SUPER_SPEED_CHANGES } else { &CHANGES };
        let change = changes.iter().find(|change| self.changes & !known & change.bit != 0)?;
        Some((change.bit, port_request(REQUEST_CLEAR_FEATURE, change.feature, port)))
    }
}

/// Some ports of a hub, by their numbers. The number zero is the hub itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PortSet([u64; 4]);

impl PortSet {
    /// Reads a report of a hub, which has a bit for the hub and one for each
    /// port that has changed.
    pub fn from_report(report: &[u8]) -> Self {
        let mut set = Self::default();
        for (index, &byte) in report.iter().take(size_of::<Self>()).enumerate() {
            set.0[index / 8] |= (byte as u64) << (index % 8 * 8);
        }
        set
    }

    /// Every port of a hub with this many of them.
    pub fn all(ports: u8) -> Self {
        let mut set = Self::default();
        (1..=ports).for_each(|port| set.insert(port));
        set
    }

    pub fn insert(&mut self, number: u8) {
        self.0[number as usize / 64] |= 1 << (number % 64);
    }

    pub fn remove(&mut self, number: u8) {
        self.0[number as usize / 64] &= !(1 << (number % 64));
    }

    pub fn contains(&self, number: u8) -> bool {
        self.0[number as usize / 64] & 1 << (number % 64) != 0
    }

    /// Takes the others in as well.
    pub fn extend(&mut self, others: Self) {
        self.0.iter_mut().zip(others.0).for_each(|(word, other)| *word |= other);
    }

    pub fn is_empty(&self) -> bool {
        self.0 == [0; 4]
    }

    pub fn iter(self) -> impl Iterator<Item = u8> {
        (0..=u8::MAX).filter(move |&number| self.contains(number))
    }
}

/// Time a contact has to last before the device is talked to, how often the
/// port is asked meanwhile, and how long that goes on at most.
const DEBOUNCE_MS: u64 = 100;
const DEBOUNCE_STEP_MS: u64 = 25;
const DEBOUNCE_LIMIT_MS: u64 = 2_000;
/// Time a port gets to finish a reset, and how often it is asked.
const RESET_TIMEOUT_MS: u64 = 1_000;
const RESET_STEP_MS: u64 = 10;
/// Time a device gets after the reset before it is addressed.
const RESET_RECOVERY_MS: u64 = 20;
/// Some devices get it right the second time only.
const MAX_RESETS: u8 = 2;
/// The least time a port is given until it has power.
const POWER_GOOD_MS: u64 = 100;
/// How long a port stays switched off after too much current was drawn, and how
/// often that may happen.
const OVER_CURRENT_PAUSE_MS: u64 = 5_000;
const MAX_OVER_CURRENTS: u8 = 2;

/// Why a device on a port is left alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortFault {
    /// The port did not finish the reset.
    Reset,
    /// The port was reset and is not enabled.
    NotEnabled,
    /// The device could not be set up, as [`PortMachine::set_up_failed`] said.
    Device,
}

/// What there is to do about a port next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubStep {
    /// Send the hub this request, then ask how the port is.
    Send(Setup),
    /// Ask again how the port is after this many milliseconds.
    Wait(u64),
    /// Set up the device on the port, which has just been reset.
    Attach(Speed),
    /// Take the device that was on the port out of use: it is gone.
    Detach,
    /// Say that the device on the port is not used, and why.
    GiveUp(PortFault),
    /// Say that the port was switched off, because too much current is drawn
    /// from it, and whether it stays so. Then ask how the port is.
    SwitchedOff { for_good: bool },
    /// Wait until the hub says that something has changed.
    Nothing,
}

/// Where a port is on the way from a plug that is pushed in to a device in use.
/// The times are those of [`PortMachine::next`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Empty,
    /// The port was switched on and has its power at this time.
    PoweringUp { until: u64 },
    /// Something is there since `began`, and has been without a break since
    /// `since`.
    Settling { began: u64, since: u64 },
    Resetting { since: u64 },
    /// The device comes to itself after the reset.
    Recovering { until: u64 },
    /// The device was handed over.
    InUse,
    /// The device was handed over and could not be set up.
    Failed,
    /// Nothing is done about the device until it is unplugged. `told`: the hub
    /// was told to pass nothing on to it. `just_now`: that was during this visit.
    LeftAlone { told: bool, just_now: bool },
    /// Too much current was drawn. `None`: the port stays off.
    Off { until: Option<u64>, told: bool },
}

/// Decides what is done about one port of a hub, from the moment the hub is
/// started until it is unplugged.
///
/// Whoever looks after the hub asks how the port is, gives the answer to
/// [`Self::next`], does what that says, and asks again, until there is nothing
/// left to do or a device is in use. That begins when the hub is started,
/// whenever it reports the port, and at the time [`Self::wants_a_look_at`]
/// gives. Every such visit ends, whatever the hub says: what it still has to
/// report then, it reports again.
#[derive(Debug)]
pub struct PortMachine {
    port: u8,
    power_good_ms: u64,
    state: State,
    /// Whether the port has to be switched on when nothing else goes on there.
    wants_power: bool,
    /// What the hub said has changed and nothing was made of yet.
    noted: u16,
    /// The changes that were acknowledged since time last went by. One that is
    /// there again at once is not acknowledged another time.
    acknowledged: u16,
    /// The changes that are still there after they were acknowledged. A hub that
    /// does not take back what it has said once says nothing new with it: until
    /// such a change is gone, it does not count.
    stale: u16,
    /// Whether the last visit has left something for the next one.
    unfinished: bool,
    /// Resets of the device that is there.
    resets: u8,
    over_currents: u8,
}

impl PortMachine {
    /// For the port with this number of a hub that was just started and gives
    /// its ports `power_good_ms` milliseconds until they have power.
    pub fn new(port: u8, power_good_ms: u16) -> Self {
        Self {
            port,
            power_good_ms: (power_good_ms as u64).max(POWER_GOOD_MS),
            state: State::Empty,
            wants_power: true,
            noted: 0,
            acknowledged: 0,
            stale: 0,
            unfinished: false,
            resets: 0,
            over_currents: 0,
        }
    }

    /// Whether the port is being reset, or its device comes to itself after that.
    /// From then on until it has its address, the device answers to the address
    /// zero. No second one on the bus may do so at the same time.
    pub fn is_resetting(&self) -> bool {
        matches!(self.state, State::Resetting { .. } | State::Recovering { .. })
    }

    /// When the port wants to be looked at, also if the hub reports nothing.
    pub fn wants_a_look_at(&self) -> Option<u64> {
        match self.state {
            State::Off { until, .. } => until,
            // At once.
            _ => self.unfinished.then_some(0),
        }
    }

    /// The supply of the hub came or went, so the port may have to be switched
    /// on again.
    pub fn power_changed(&mut self) {
        self.wants_power = true;
    }

    /// Whoever was to set up the device could not do it.
    pub fn set_up_failed(&mut self) {
        self.state = State::Failed;
    }

    /// The device was set up, and there is no use for it.
    pub fn leave_alone(&mut self) {
        self.state = State::LeftAlone { told: false, just_now: true };
    }

    /// The request that [`Self::next`] has asked for did not get to the hub. A
    /// reset that never came is tried again when its time is over, and a change
    /// that was not acknowledged is reported again. The rest nobody would miss.
    pub fn request_lost(&mut self) {
        match &mut self.state {
            State::PoweringUp { .. } => self.wants_power = true,
            State::Off { told, .. } | State::LeftAlone { told, .. } => *told = false,
            _ => {}
        }
    }

    /// What to do now. `port` is how the port is at this moment.
    pub fn next(&mut self, port: HubPort, now_ms: u64) -> HubStep {
        // What has changed is acknowledged first: until then the hub reports it
        // again and again, and does not say when it changes once more.
        self.unfinished = false;
        self.stale = port.changes & (self.stale | self.acknowledged);
        self.noted |= port.changes & !self.stale;
        if let Some((change, acknowledgement)) = port.change_beside(self.acknowledged, self.port) {
            self.acknowledged |= change;
            return HubStep::Send(acknowledgement);
        }
        let step = self.decide(port, now_ms);
        if !matches!(step, HubStep::Send(_)) {
            self.acknowledged = 0;
        }
        step
    }

    fn decide(&mut self, port: HubPort, now: u64) -> HubStep {
        let changed = core::mem::take(&mut self.noted);
        let replugged = changed & CONNECTION_CHANGE != 0;

        // The hub may switch the port off by itself, and the current is gone
        // with it by the time somebody asks. What it says about a port that was
        // not switched on yet is an old story, from the firmware perhaps.
        let is_on = self.state != State::Empty || !self.wants_power;
        let switched_off = changed & OVER_CURRENT_CHANGE != 0 && !port.powered() && is_on;
        if (port.over_current() || switched_off) && !matches!(self.state, State::Off { .. }) {
            if matches!(self.state, State::InUse | State::LeftAlone { .. }) {
                self.state = State::Empty;
                self.noted = changed;
                // Not at once, whatever there was with the supply before.
                self.wants_power = false;
                return HubStep::Detach;
            }
            self.over_currents += 1;
            let for_good = self.over_currents >= MAX_OVER_CURRENTS;
            self.state = State::Off {
                until: (!for_good).then_some(now + OVER_CURRENT_PAUSE_MS),
                told: false,
            };
            return HubStep::SwitchedOff { for_good };
        }

        loop {
            match self.state {
                State::Off { until, told } => {
                    if !told && port.powered() {
                        self.state = State::Off { until, told: true };
                        return HubStep::Send(port_request(REQUEST_CLEAR_FEATURE, PORT_POWER, self.port));
                    }
                    // As long as the hub as a whole gives no current there is no
                    // sense in trying.
                    if port.hub_over_current || until.is_none_or(|until| now < until) {
                        return HubStep::Nothing;
                    }
                    self.wants_power = true;
                    self.state = State::Empty;
                }
                State::Empty if self.wants_power => {
                    self.wants_power = false;
                    self.state = State::PoweringUp { until: now + self.power_good_ms };
                    return HubStep::Send(port_request(REQUEST_SET_FEATURE, PORT_POWER, self.port));
                }
                State::PoweringUp { until } => {
                    if now < until {
                        return HubStep::Wait(until - now);
                    }
                    self.state = State::Empty;
                }
                State::Empty => {
                    self.resets = 0;
                    if !port.present() {
                        return HubStep::Nothing;
                    }
                    self.state = State::Settling { began: now, since: now };
                    return HubStep::Wait(DEBOUNCE_STEP_MS);
                }
                State::Settling { .. } if !port.present() => self.state = State::Empty,
                State::Settling { began, since } => {
                    // Also if it did so again before anybody could look.
                    let moved = replugged || port.changes & CONNECTION_CHANGE != 0;
                    let since = if moved { now } else { since };
                    // One that never holds still is tried in the end; it is
                    // left alone if that comes to nothing.
                    if now - since >= DEBOUNCE_MS || now - began >= DEBOUNCE_LIMIT_MS {
                        return self.try_reset(PortFault::Device, port, now);
                    }
                    self.state = State::Settling { began, since };
                    return HubStep::Wait(DEBOUNCE_STEP_MS);
                }
                State::Resetting { since } => {
                    let finished = (changed | port.changes) & (RESET_CHANGE | WARM_RESET_CHANGE) != 0;
                    if finished && !port.resetting() {
                        self.state = State::Recovering { until: now + RESET_RECOVERY_MS };
                        return HubStep::Wait(RESET_RECOVERY_MS);
                    }
                    if !port.resetting() && !port.present() {
                        self.state = State::Empty;
                        continue;
                    }
                    if now - since >= RESET_TIMEOUT_MS {
                        return self.try_reset(PortFault::Reset, port, now);
                    }
                    self.noted = changed & (RESET_CHANGE | WARM_RESET_CHANGE);
                    return HubStep::Wait(RESET_STEP_MS);
                }
                State::Recovering { until } => {
                    if now < until {
                        return HubStep::Wait(until - now);
                    }
                    if !port.present() {
                        self.state = State::Empty;
                    } else if port.enabled() && !port.is_link_dead() {
                        self.state = State::InUse;
                        return HubStep::Attach(port.speed());
                    } else {
                        return self.try_reset(PortFault::NotEnabled, port, now);
                    }
                }
                State::Failed if port.connected() && !replugged => {
                    return self.try_reset(PortFault::Device, port, now);
                }
                // Another one, or none. The resets are not counted anew: this
                // could go on for ever otherwise.
                State::Failed if port.present() => self.state = State::Settling { began: now, since: now },
                State::Failed => self.state = State::Empty,
                State::InUse | State::LeftAlone { .. } => {
                    let broken = self.state == State::InUse
                        && (port.is_link_dead() || changed & ENABLE_CHANGE != 0 && !port.enabled());
                    if port.present() && !replugged && !broken {
                        return self.keep_quiet(port);
                    }
                    // One that was given up a moment ago and is another one by now
                    // may go on like that, and this visit would never end.
                    if let State::LeftAlone { told, just_now: true } = self.state {
                        self.state = State::LeftAlone { told, just_now: false };
                        self.noted = changed;
                        self.unfinished = true;
                        return HubStep::Nothing;
                    }
                    self.state = State::Empty;
                    return HubStep::Detach;
                }
            }
        }
    }

    /// Sees to it that a device that is left alone does not get anything any more.
    /// It may still answer to the address zero, which the next device has after its
    /// reset, or to one that the controller gives to another device by now; and a
    /// USB 2 hub passes everything on to all of its ports. (A USB 3 hub only to
    /// the one that is meant.)
    fn keep_quiet(&mut self, port: HubPort) -> HubStep {
        let State::LeftAlone { told, just_now } = self.state else {
            return HubStep::Nothing;
        };
        // A reset that the port did not finish in time may still enable it later.
        let must_be_told = port.enabled() && !port.super_speed;
        if must_be_told && !told {
            self.state = State::LeftAlone { told: true, just_now };
            return HubStep::Send(port_request(REQUEST_CLEAR_FEATURE, PORT_ENABLE, self.port));
        }
        self.state = State::LeftAlone { told: must_be_told, just_now: false };
        HubStep::Nothing
    }

    /// Resets the port, which begins the device anew, and its address with it. If
    /// that was done often enough, the device is left alone because of `fault`.
    fn try_reset(&mut self, fault: PortFault, port: HubPort, now: u64) -> HubStep {
        if self.resets >= MAX_RESETS {
            self.leave_alone();
            return HubStep::GiveUp(fault);
        }
        self.resets += 1;
        self.state = State::Resetting { since: now };
        let feature = if port.is_link_dead() { WARM_PORT_RESET } else { PORT_RESET };
        HubStep::Send(port_request(REQUEST_SET_FEATURE, feature, self.port))
    }
}

/// How many requests to a hub may fail in a row until the hub itself is asked
/// whether it still answers, and in how many rounds in a row nothing can be found
/// out about a port until it is left out.
const MAX_FAILURES: u8 = 3;
/// How many requests in a row are waited for in vain while the hub itself still
/// answers. That is seconds each time, and a hub may have 255 ports.
const MAX_TIMEOUTS: u8 = 8;

/// What to do after a request about a port of a hub has failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterFailure {
    /// Ask once more: the hub does not report a request that it never got.
    AskAgain,
    /// Go on with the other ports. This one is among those that
    /// [`Patience::begin_round`] gives next time.
    NextRound,
    /// Nothing can be found out about this port. It is not to be asked about any
    /// more.
    LeaveOut,
    /// The hub does not answer any more, or takes too long to do so.
    GiveUpHub,
}

/// Counts the failed requests to a hub, and decides how long it goes on being
/// asked. It has rounds: in each one, whoever looks after the hub goes through the
/// ports that have something to report. Every port gets a few rounds and the hub a
/// few seconds, so that a bad port does not cost the good ones their hub, and a bad
/// hub does not keep everything else waiting.
#[derive(Debug)]
pub struct Patience {
    /// Failed requests since the last good one.
    in_a_row: u8,
    /// The ports about which a request has failed in this round.
    failed: PortSet,
    /// The ports to look at in the next round, also if the hub does not report them.
    again: PortSet,
    /// For each port: the rounds in a row in which nothing could be found out.
    bad_rounds: [u8; 256],
}

impl Patience {
    pub const fn new() -> Self {
        Self {
            in_a_row: 0,
            failed: PortSet([0; 4]),
            again: PortSet([0; 4]),
            bad_rounds: [0; 256],
        }
    }

    /// Begins a round. Returns the ports that are left from the last one.
    pub fn begin_round(&mut self) -> PortSet {
        self.failed = PortSet::default();
        core::mem::take(&mut self.again)
    }

    /// Leaves ports for the next round.
    pub fn postpone(&mut self, ports: PortSet) {
        self.again.extend(ports);
    }

    /// Whether nothing can be found out about a port, so that it is not asked about.
    pub fn is_left_out(&self, port: u8) -> bool {
        self.bad_rounds[port as usize] >= MAX_FAILURES
    }

    /// The hub has answered a request about a port.
    pub fn answered(&mut self, port: u8) {
        self.in_a_row = 0;
        self.bad_rounds[port as usize] = 0;
    }

    /// A request about a port has failed. `timed_out`: after a long time in which
    /// there was no answer. `hub_answers` asks the hub about something else, if
    /// that has to be known.
    pub fn failed(&mut self, port: u8, timed_out: bool, hub_answers: impl FnOnce() -> bool) -> AfterFailure {
        self.in_a_row = self.in_a_row.saturating_add(1);
        let takes_too_long = timed_out && self.in_a_row >= MAX_TIMEOUTS;
        if takes_too_long || self.in_a_row >= MAX_FAILURES && !hub_answers() {
            return AfterFailure::GiveUpHub;
        }
        if !self.failed.contains(port) {
            self.failed.insert(port);
            return AfterFailure::AskAgain;
        }
        let bad_rounds = &mut self.bad_rounds[port as usize];
        *bad_rounds = bad_rounds.saturating_add(1);
        if *bad_rounds < MAX_FAILURES {
            self.again.insert(port);
            AfterFailure::NextRound
        } else {
            AfterFailure::LeaveOut
        }
    }
}

impl Default for Patience {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(setup: Setup) -> [u8; 8] {
        setup.to_u64().to_le_bytes()
    }

    #[test]
    fn requests_are_encoded_as_the_specifications_say() {
        assert_eq!(bytes(get_hub_descriptor(false)), [0xA0, 6, 0, 0x29, 0, 0, 71, 0]);
        assert_eq!(bytes(get_hub_descriptor(true)), [0xA0, 6, 0, 0x2A, 0, 0, 12, 0]);
        assert_eq!(bytes(set_hub_depth(2)), [0x20, 12, 2, 0, 0, 0, 0, 0]);
        assert_eq!(bytes(get_hub_status()), [0xA0, 0, 0, 0, 0, 0, 4, 0]);
        assert_eq!(bytes(get_port_status(3)), [0xA3, 0, 0, 0, 3, 0, 4, 0]);
        assert_eq!(bytes(port_request(REQUEST_SET_FEATURE, PORT_RESET, 3)), [0x23, 3, 4, 0, 3, 0, 0, 0]);
        assert_eq!(bytes(port_request(REQUEST_CLEAR_FEATURE, 16, 1)), [0x23, 1, 16, 0, 1, 0, 0, 0]);
        // Endpoint 2 IN of device 5, endpoint 1 OUT of device 1, and the control
        // endpoint of device 127 in both directions.
        let sent = |address, endpoint| clear_translator_buffer(address, endpoint).map(bytes).collect::<Vec<_>>();
        assert_eq!(sent(5, Some(0x82)), [[0x23, 8, 0x52, 0x90, 1, 0, 0, 0]]);
        assert_eq!(sent(1, Some(0x01)), [[0x23, 8, 0x11, 0x10, 1, 0, 0, 0]]);
        assert_eq!(sent(127, None), [[0x23, 8, 0xF0, 0x07, 1, 0, 0, 0], [0x23, 8, 0xF0, 0x87, 1, 0, 0, 0]]);
    }

    #[test]
    fn hub_descriptors() {
        // The hub of QEMU: eight ports, power after 2 ms.
        let qemu = [0x0B, 0x29, 8, 0x0A, 0x00, 1, 0, 0, 0, 0xFF, 0xFF];
        let hub = HubDescriptor { ports: 8, power_good_ms: 2, think_time: 0 };
        assert_eq!(parse_hub_descriptor(&qemu), Ok(hub));
        // A high-speed hub with four ports, 100 ms and the longest think time.
        let fast = [9, 0x29, 4, 0xE9, 0x00, 50, 100, 0, 0xFF];
        assert_eq!(parse_hub_descriptor(&fast), Ok(HubDescriptor { ports: 4, power_good_ms: 100, think_time: 3 }));
        // A USB 3 hub, where the same bits mean nothing.
        let usb3 = [12, 0x2A, 4, 0x69, 0x00, 255, 0, 4, 0, 0, 0, 0];
        assert_eq!(parse_hub_descriptor(&usb3), Ok(HubDescriptor { ports: 4, power_good_ms: 510, think_time: 0 }));

        assert_eq!(parse_hub_descriptor(&qemu[..6]), Err(DescriptorError::TooShort));
        assert_eq!(parse_hub_descriptor(&[]), Err(DescriptorError::TooShort));
        assert_eq!(parse_hub_descriptor(&[9, 2, 4, 0, 0, 0, 0]), Err(DescriptorError::WrongType(2)));
        assert_eq!(parse_hub_descriptor(&[6, 0x29, 4, 0, 0, 0, 0]), Err(DescriptorError::BadLength));
    }

    #[test]
    fn the_status_of_a_hub() {
        let quiet = HubStatus::parse([0, 0, 0, 0]);
        assert!(!quiet.over_current());
        assert_eq!(quiet.acknowledgements().count(), 0);
        let both = HubStatus::parse([2, 0, 3, 0]);
        assert!(both.over_current());
        let sent: Vec<[u8; 8]> = both.acknowledgements().map(bytes).collect();
        assert_eq!(sent, [[0x20, 1, 0, 0, 0, 0, 0, 0], [0x20, 1, 1, 0, 0, 0, 0, 0]]);
    }

    #[test]
    fn the_status_of_a_port() {
        // Connected, enabled, powered, with a high-speed device that was
        // plugged in.
        let port = HubPort::parse([0x03, 0x05, 0x01, 0x00], false);
        assert!(port.connected() && port.enabled() && port.powered() && !port.resetting() && !port.over_current());
        assert!(!port.still_connected());
        assert_eq!(port.speed(), Speed::High);
        assert_eq!(HubPort::parse([0x01, 0x01, 0, 0], false).speed(), Speed::Full);
        assert_eq!(HubPort::parse([0x01, 0x03, 0, 0], false).speed(), Speed::Low);
        assert!(HubPort::parse([0x01, 0x01, 0, 0], false).still_connected());
        assert!(HubPort::parse([0x08, 0x00, 0, 0], false).over_current());
        assert!(HubPort::parse([0x01, 0x01, 0, 0], false).with_over_current().over_current());

        // USB 3 has the power elsewhere, and the state of the link.
        let port = HubPort::parse([0x03, 0x02, 0, 0], true);
        assert!(port.connected() && port.enabled() && port.powered() && !port.is_link_dead());
        assert_eq!(port.speed(), Speed::Super);
        assert!(!HubPort::parse([0x03, 0x01, 0, 0], true).powered());
        // The link is in the states 6 and 10.
        assert!(HubPort::parse([0xC0, 0x02, 0, 0], true).is_link_dead());
        assert!(HubPort::parse([0x40, 0x03, 0, 0], true).is_link_dead());
        assert!(!HubPort::parse([0xC0, 0x02, 0, 0], false).is_link_dead());
    }

    #[test]
    fn sets_of_ports() {
        let report = PortSet::from_report(&[0b0000_1001, 0b1]);
        assert_eq!(report.iter().collect::<Vec<_>>(), [0, 3, 8]);
        assert!(report.contains(8) && !report.contains(1));
        assert!(PortSet::from_report(&[]).is_empty());
        assert_eq!(PortSet::from_report(&[0xFF; 64]).iter().count(), 256);
        assert_eq!(PortSet::all(4).iter().collect::<Vec<_>>(), [1, 2, 3, 4]);
        assert_eq!(PortSet::all(255).iter().count(), 255);
        assert!(PortSet::all(0).is_empty());
        let mut set = PortSet::default();
        set.insert(255);
        set.insert(64);
        set.extend(report);
        set.remove(64);
        set.remove(5);
        assert_eq!(set.iter().collect::<Vec<_>>(), [0, 3, 8, 255]);
    }

    /// A port of a hub that behaves as the specifications say, and the hand
    /// that does something to it.
    #[derive(Debug, Default)]
    struct Hub {
        super_speed: bool,
        now: u64,
        powered: bool,
        plugged: bool,
        connected: bool,
        enabled: bool,
        link_dead: bool,
        /// The time at which the reset that is under way is over.
        reset_ends: Option<u64>,
        over_current: bool,
        /// The same of the whole hub.
        hub_over_current: bool,
        changes: u16,
        /// It never ends a reset, or never enables the port after it.
        stuck: bool,
        deaf: bool,
        /// Changes it reports again and again.
        insists: u16,
        warm_resets: u32,
        resets: u32,
    }

    impl Hub {
        fn new(super_speed: bool) -> Self {
            Self { super_speed, ..Self::default() }
        }

        fn update(&mut self) {
            let connected = self.powered && self.plugged && !self.link_dead;
            if connected != self.connected {
                self.connected = connected;
                self.changes |= CONNECTION_CHANGE;
                // A USB 3 link is there as soon as the two ends have found
                // each other.
                self.enabled = connected && self.super_speed;
            }
        }

        fn plug(&mut self, plugged: bool) {
            self.plugged = plugged;
            self.link_dead &= plugged;
            self.update();
        }

        fn overload(&mut self) {
            self.over_current = true;
            self.powered = false;
            self.changes |= OVER_CURRENT_CHANGE;
            self.update();
        }

        fn wait(&mut self, ms: u64) {
            assert!(ms > 0);
            self.now += ms;
            // The current ends with the power.
            if self.over_current && !self.powered {
                self.over_current = false;
                self.changes |= OVER_CURRENT_CHANGE;
            }
            if !self.stuck && self.reset_ends.is_some_and(|end| end <= self.now) {
                self.reset_ends = None;
                self.changes |= RESET_CHANGE;
                self.update();
                self.enabled = self.connected && !self.deaf;
                if self.enabled && !self.super_speed {
                    // As the hub of QEMU has it.
                    self.changes |= ENABLE_CHANGE;
                }
            }
        }

        fn status(&self) -> HubPort {
            let mut status = 0;
            let mut set = |on: bool, bit: u16| status |= if on { bit } else { 0 };
            set(self.connected, CONNECTED);
            set(self.enabled, ENABLED);
            set(self.over_current, OVER_CURRENT);
            set(self.reset_ends.is_some(), RESETTING);
            set(self.powered, if self.super_speed { SUPER_SPEED_POWERED } else { POWERED });
            set(self.link_dead, LINK_INACTIVE << 5);
            HubPort {
                super_speed: self.super_speed,
                hub_over_current: self.hub_over_current,
                status,
                changes: self.changes | self.insists,
            }
        }

        fn send(&mut self, setup: Setup) {
            assert_eq!((setup.request_type, setup.index, setup.length), (0x23, 7, 0));
            match (setup.request, setup.value) {
                (REQUEST_SET_FEATURE, PORT_POWER) => {
                    self.powered = true;
                    self.update();
                }
                (REQUEST_CLEAR_FEATURE, PORT_POWER) => {
                    self.powered = false;
                    self.update();
                }
                (REQUEST_CLEAR_FEATURE, PORT_ENABLE) => {
                    assert!(!self.super_speed && self.enabled);
                    self.enabled = false;
                }
                (REQUEST_SET_FEATURE, PORT_RESET) => {
                    assert!(self.powered);
                    self.resets += 1;
                    self.enabled = false;
                    self.reset_ends = Some(self.now + 50);
                }
                (REQUEST_SET_FEATURE, WARM_PORT_RESET) => {
                    assert!(self.super_speed && self.powered);
                    self.warm_resets += 1;
                    self.link_dead = false;
                    self.reset_ends = Some(self.now + 120);
                }
                (REQUEST_CLEAR_FEATURE, feature) => {
                    let changes: &[Change] = if self.super_speed { &SUPER_SPEED_CHANGES } else { &CHANGES };
                    let change = changes.iter().find(|change| change.feature == feature).expect("no such feature");
                    assert!(self.status().changes & change.bit != 0, "nothing to acknowledge");
                    self.changes &= !change.bit;
                }
                _ => panic!("the hub does not know {setup:?}"),
            }
        }
    }

    /// Looks after the port until there is nothing left to do, and returns what
    /// was not a matter between it and the hub alone. `hand` can do something at
    /// each step.
    fn visit(
        machine: &mut PortMachine,
        hub: &mut Hub,
        mut hand: impl FnMut(&mut Hub, &mut PortMachine),
    ) -> Vec<HubStep> {
        let mut told = Vec::new();
        for _ in 0..2_000 {
            match machine.next(hub.status(), hub.now) {
                HubStep::Send(setup) => hub.send(setup),
                HubStep::Wait(ms) => hub.wait(ms),
                HubStep::Nothing => return told,
                step => {
                    if let HubStep::Attach(_) = step {
                        assert!(hub.connected && hub.enabled && hub.reset_ends.is_none(), "{hub:?}");
                    }
                    told.push(step);
                }
            }
            hand(hub, machine);
        }
        panic!("a visit without an end: {machine:?}, {hub:?}, {told:?}");
    }

    fn quiet_visit(machine: &mut PortMachine, hub: &mut Hub) -> Vec<HubStep> {
        visit(machine, hub, |_, _| ())
    }

    #[test]
    fn a_device_comes_and_goes() {
        for (super_speed, speed) in [(false, Speed::Full), (true, Speed::Super)] {
            let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(super_speed));
            // The port gets its power, and time for it.
            assert_eq!(quiet_visit(&mut machine, &mut hub), []);
            assert!(hub.powered && hub.now == POWER_GOOD_MS && hub.changes == 0);

            hub.plug(true);
            let plugged = hub.now;
            assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Attach(speed)]);
            assert!(hub.now - plugged >= DEBOUNCE_MS + 50 + RESET_RECOVERY_MS);
            assert_eq!((hub.resets, hub.changes), (1, 0));
            // It stays as long as nothing happens.
            hub.wait(1000);
            assert_eq!(quiet_visit(&mut machine, &mut hub), []);

            hub.plug(false);
            assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Detach]);
            assert_eq!(hub.changes, 0);
            assert_eq!(quiet_visit(&mut machine, &mut hub), []);
        }
    }

    #[test]
    fn a_device_that_is_there_when_the_hub_starts() {
        let (mut machine, mut hub) = (PortMachine::new(7, 400), Hub::new(false));
        hub.plugged = true;
        assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Attach(Speed::Full)]);
        assert!(hub.now >= 400 + DEBOUNCE_MS);
    }

    #[test]
    fn one_device_in_place_of_another() {
        let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
        hub.plugged = true;
        quiet_visit(&mut machine, &mut hub);
        // Out and in again before anybody has looked.
        hub.plug(false);
        hub.plug(true);
        assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Detach, HubStep::Attach(Speed::Full)]);
        // The hub has switched the port off because of an error on the wire.
        hub.enabled = false;
        hub.changes |= ENABLE_CHANGE;
        assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Detach, HubStep::Attach(Speed::Full)]);
    }

    #[test]
    fn a_plug_that_bounces() {
        let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
        quiet_visit(&mut machine, &mut hub);
        hub.plug(true);
        let mut bounces = 5;
        let mut last = 0;
        let told = visit(&mut machine, &mut hub, |hub, _| {
            if bounces > 0 && hub.changes == 0 {
                hub.plug(false);
                hub.plug(true);
                bounces -= 1;
                last = hub.now;
            }
        });
        assert_eq!(told, [HubStep::Attach(Speed::Full)]);
        assert_eq!((bounces, hub.resets), (0, 1));
        assert!(hub.now >= last + DEBOUNCE_MS);

        // One that never holds still is tried in the end.
        let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
        hub.plugged = true;
        let told = visit(&mut machine, &mut hub, |hub, machine| {
            if matches!(machine.state, State::Settling { .. }) && hub.changes == 0 {
                hub.plug(false);
                hub.plug(true);
            }
        });
        assert_eq!(told, [HubStep::Attach(Speed::Full)]);
        assert!(hub.now >= POWER_GOOD_MS + DEBOUNCE_LIMIT_MS);
    }

    #[test]
    fn a_hub_that_says_the_same_again_and_again() {
        for insists in [CONNECTION_CHANGE, ENABLE_CHANGE, RESET_CHANGE, OVER_CURRENT_CHANGE, 0x1F] {
            // The device is used, and what was said once does not count again.
            let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
            (hub.plugged, hub.insists) = (true, insists);
            assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Attach(Speed::Full)]);
            for _ in 0..5 {
                hub.wait(256);
                assert_eq!(quiet_visit(&mut machine, &mut hub), []);
            }
            // Whether something is there it does say.
            hub.plug(false);
            assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Detach]);
            hub.plug(true);
            assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Attach(Speed::Full)]);
            // One that cannot be set up is left alone.
            hub.plug(false);
            quiet_visit(&mut machine, &mut hub);
            hub.plug(true);
            let told = visit(&mut machine, &mut hub, |_, machine| {
                if machine.state == State::InUse {
                    machine.set_up_failed();
                }
            });
            let attach = HubStep::Attach(Speed::Full);
            assert_eq!(told, [attach, attach, HubStep::GiveUp(PortFault::Device)]);
            assert_eq!(quiet_visit(&mut machine, &mut hub), []);
        }
    }

    #[test]
    fn devices_that_cannot_be_set_up_and_take_turns() {
        // There is another one whenever somebody looks, and none can be used. The
        // visit ends all the same, and the next one is to begin at once.
        let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
        hub.plugged = true;
        let mut told = Vec::new();
        for _ in 0..3 {
            told.push(visit(&mut machine, &mut hub, |hub, machine| match machine.state {
                State::InUse => machine.set_up_failed(),
                State::LeftAlone { .. } if hub.changes == 0 => {
                    hub.plug(false);
                    hub.plug(true);
                }
                _ => {}
            }));
            assert_eq!(machine.wants_a_look_at(), Some(0));
        }
        let attach = HubStep::Attach(Speed::Full);
        let given_up = [attach, attach, HubStep::GiveUp(PortFault::Device)];
        assert_eq!(told[0], given_up);
        for told in &told[1..] {
            assert_eq!(told[..], [&[HubStep::Detach][..], &given_up].concat());
        }
        // It holds still now.
        assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Detach, attach]);
        assert_eq!(machine.wants_a_look_at(), None);
    }

    #[test]
    fn a_plug_that_is_pulled_at_any_moment() {
        for super_speed in [false, true] {
            for moment in 0..40 {
                let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(super_speed));
                hub.plugged = true;
                let mut steps = 0;
                let told = visit(&mut machine, &mut hub, |hub, _| {
                    if steps == moment {
                        hub.plug(false);
                    }
                    steps += 1;
                });
                hub.plug(false);
                let after = quiet_visit(&mut machine, &mut hub);
                let told = [told, after].concat();
                assert!(told.is_empty() || matches!(told[..], [HubStep::Attach(_), HubStep::Detach]), "{told:?}");
                // And the port takes the next one.
                hub.plug(true);
                assert!(matches!(quiet_visit(&mut machine, &mut hub)[..], [HubStep::Attach(_)]));
            }
        }
    }

    #[test]
    fn a_port_that_does_not_answer() {
        for (fault, stuck, deaf) in [(PortFault::Reset, true, false), (PortFault::NotEnabled, false, true)] {
            let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
            (hub.plugged, hub.stuck, hub.deaf) = (true, stuck, deaf);
            assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::GiveUp(fault)]);
            assert_eq!(hub.resets, MAX_RESETS as u32);
            assert_eq!(quiet_visit(&mut machine, &mut hub), []);
            // Left alone until it is unplugged; the next one is tried anew.
            (hub.stuck, hub.deaf, hub.reset_ends) = (false, false, None);
            hub.plug(false);
            assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Detach]);
            hub.plug(true);
            assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Attach(Speed::Full)]);
        }
    }

    #[test]
    fn a_device_that_cannot_be_set_up_is_tried_twice() {
        let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
        hub.plugged = true;
        let attach = HubStep::Attach(Speed::Full);
        let refuse = |_: &mut Hub, machine: &mut PortMachine| {
            if machine.state == State::InUse {
                machine.set_up_failed();
            }
        };
        assert_eq!(visit(&mut machine, &mut hub, refuse), [attach, attach, HubStep::GiveUp(PortFault::Device)]);
        assert_eq!(hub.resets, 2);

        // If it is gone by then, there is nothing to say.
        let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
        hub.plugged = true;
        let told = visit(&mut machine, &mut hub, |hub, machine| {
            if machine.state == State::InUse {
                machine.set_up_failed();
                hub.plug(false);
            }
        });
        assert_eq!(told, [attach]);

        // And if there is another one each time, that comes to an end as well.
        let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
        hub.plugged = true;
        let told = visit(&mut machine, &mut hub, |hub, machine| {
            if machine.state == State::InUse {
                machine.set_up_failed();
                hub.plug(false);
                hub.plug(true);
            }
        });
        assert_eq!(told, [attach, attach, HubStep::GiveUp(PortFault::Device)]);
    }

    #[test]
    fn a_device_that_is_left_alone_answers_to_no_address() {
        // One for which there is no use.
        for super_speed in [false, true] {
            let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(super_speed));
            hub.plugged = true;
            quiet_visit(&mut machine, &mut hub);
            machine.leave_alone();
            assert_eq!(quiet_visit(&mut machine, &mut hub), []);
            // Only a USB 2 hub sends everything to everybody.
            assert_eq!((hub.connected, hub.enabled), (true, super_speed));
            hub.plug(false);
            assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Detach]);
            hub.plug(true);
            assert!(matches!(quiet_visit(&mut machine, &mut hub)[..], [HubStep::Attach(_)]));
        }

        // One that could not be set up, also if the reset ends when nobody waits
        // for it any more.
        for stuck in [false, true] {
            let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
            (hub.plugged, hub.stuck) = (true, stuck);
            let told = visit(&mut machine, &mut hub, |_, machine| {
                if machine.state == State::InUse {
                    machine.set_up_failed();
                }
            });
            assert!(matches!(told[..], [.., HubStep::GiveUp(_)]), "{told:?}");
            hub.stuck = false;
            hub.wait(1);
            assert_eq!(hub.enabled, stuck);
            assert_eq!(quiet_visit(&mut machine, &mut hub), []);
            assert!(hub.connected && !hub.enabled);
        }

        // A hub that does not do it is not told again and again.
        let mut machine = PortMachine::new(7, 0);
        machine.leave_alone();
        let port = HubPort::parse([0x03, 0x01, 0, 0], false);
        assert!(matches!(machine.next(port, 0), HubStep::Send(_)));
        assert_eq!(machine.next(port, 0), HubStep::Nothing);
        assert_eq!(machine.next(port, 1_000), HubStep::Nothing);
    }

    #[test]
    fn a_request_that_gets_lost_is_sent_again() {
        /// What follows if the first request that is wanted does not arrive.
        fn sent_again(machine: &mut PortMachine, port: HubPort) {
            let mut now = 0;
            let mut next = |machine: &mut PortMachine| loop {
                match machine.next(port, now) {
                    HubStep::Wait(ms) => now += ms,
                    HubStep::SwitchedOff { .. } => {}
                    step => return step,
                }
            };
            let wanted = next(machine);
            assert!(matches!(wanted, HubStep::Send(_)));
            machine.request_lost();
            assert_eq!(next(machine), wanted);
            assert_eq!(next(machine), HubStep::Nothing);
        }
        // The power for a port, the end of it because of too much current, and
        // that a device that is left alone is to get nothing any more.
        sent_again(&mut PortMachine::new(7, 0), HubPort::parse([0, 0, 0, 0], false));
        let mut machine = PortMachine::new(7, 0);
        machine.wants_power = false;
        sent_again(&mut machine, HubPort::parse([0x09, 0x01, 0, 0], false));
        machine.leave_alone();
        sent_again(&mut machine, HubPort::parse([0x03, 0x01, 0, 0], false));
    }

    #[test]
    fn too_much_current() {
        let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
        hub.plugged = true;
        quiet_visit(&mut machine, &mut hub);
        hub.overload();
        let told = quiet_visit(&mut machine, &mut hub);
        assert_eq!(told, [HubStep::Detach, HubStep::SwitchedOff { for_good: false }]);
        // That the current is gone changes nothing before the time is over.
        let at = machine.wants_a_look_at().unwrap();
        assert_eq!(at, hub.now + OVER_CURRENT_PAUSE_MS);
        hub.wait(1000);
        assert_eq!(quiet_visit(&mut machine, &mut hub), []);
        assert!(!hub.powered && !hub.over_current && hub.changes == 0);
        hub.now = at;
        assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Attach(Speed::Full)]);
        assert_eq!(machine.wants_a_look_at(), None);

        // The second time it stays off.
        hub.overload();
        let told = quiet_visit(&mut machine, &mut hub);
        assert_eq!(told, [HubStep::Detach, HubStep::SwitchedOff { for_good: true }]);
        assert_eq!(machine.wants_a_look_at(), None);
        hub.wait(60_000);
        assert_eq!(quiet_visit(&mut machine, &mut hub), []);
        assert!(!hub.powered);
    }

    #[test]
    fn a_hub_that_leaves_the_port_on_is_told_to_switch_it_off() {
        let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(true));
        quiet_visit(&mut machine, &mut hub);
        hub.over_current = true;
        hub.changes |= OVER_CURRENT_CHANGE;
        assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::SwitchedOff { for_good: false }]);
        assert!(!hub.powered);
    }

    #[test]
    fn too_much_current_behind_the_whole_hub() {
        let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
        hub.plug(true);
        quiet_visit(&mut machine, &mut hub);
        hub.powered = false;
        hub.hub_over_current = true;
        hub.update();
        machine.power_changed();
        let told = quiet_visit(&mut machine, &mut hub);
        assert_eq!(told, [HubStep::Detach, HubStep::SwitchedOff { for_good: false }]);
        // As long as it lasts nothing is tried, and it counts once.
        for _ in 0..5 {
            hub.wait(OVER_CURRENT_PAUSE_MS);
            assert_eq!(quiet_visit(&mut machine, &mut hub), []);
            assert!(!hub.powered);
        }
        hub.hub_over_current = false;
        machine.power_changed();
        assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Attach(Speed::Full)]);
    }

    #[test]
    fn a_hub_whose_supply_went_and_came_back() {
        let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
        hub.plugged = true;
        quiet_visit(&mut machine, &mut hub);
        hub.powered = false;
        hub.update();
        machine.power_changed();
        // The port is switched on again as soon as the device was let go of.
        assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Detach, HubStep::Attach(Speed::Full)]);
        assert!(hub.powered);
    }

    #[test]
    fn too_much_current_after_the_supply_came_back() {
        // The supply came back so fast that the device never noticed.
        let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(false));
        hub.plugged = true;
        quiet_visit(&mut machine, &mut hub);
        machine.power_changed();
        assert_eq!(quiet_visit(&mut machine, &mut hub), []);
        // The port gets its rest all the same, though the current is gone by the
        // time somebody asks.
        hub.overload();
        hub.over_current = false;
        let told = quiet_visit(&mut machine, &mut hub);
        assert_eq!(told, [HubStep::Detach, HubStep::SwitchedOff { for_good: false }]);
        assert!(!hub.powered);
    }

    #[test]
    fn a_dead_link_needs_a_warm_reset() {
        let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(true));
        hub.plugged = true;
        quiet_visit(&mut machine, &mut hub);
        hub.link_dead = true;
        hub.update();
        hub.changes |= 1 << 6;
        assert_eq!(quiet_visit(&mut machine, &mut hub), [HubStep::Detach, HubStep::Attach(Speed::Super)]);
        assert_eq!((hub.resets, hub.warm_resets), (1, 1));
        assert_eq!(hub.changes, 0);
    }

    /// Goes through these ports as often as the hub wants it. Each request about
    /// one of the `bad` ones fails. Returns how many requests that were, how many
    /// rounds, and whether the hub was given up.
    fn rounds(
        patience: &mut Patience,
        reported: PortSet,
        bad: impl Fn(u8) -> bool,
        timed_out: bool,
        hub_answers: bool,
    ) -> (usize, usize, bool) {
        let mut requests = 0;
        for round in 1..=1_000 {
            let mut due = patience.begin_round();
            due.extend(reported);
            let before = requests;
            // Once more about the ones that failed, after the others.
            while !due.is_empty() {
                for port in due.iter() {
                    if patience.is_left_out(port) {
                        due.remove(port);
                        continue;
                    }
                    requests += 1;
                    if !bad(port) {
                        patience.answered(port);
                        due.remove(port);
                        continue;
                    }
                    match patience.failed(port, timed_out, || hub_answers) {
                        AfterFailure::AskAgain => {}
                        AfterFailure::NextRound | AfterFailure::LeaveOut => due.remove(port),
                        AfterFailure::GiveUpHub => return (requests, round, true),
                    }
                }
            }
            if requests == before {
                return (requests, round, false);
            }
        }
        (requests, 1_000, false)
    }

    #[test]
    fn a_hub_that_refuses_to_say_how_its_ports_are() {
        // Every port is asked about twice in three rounds, and then no more: it is
        // a refusal each time, which costs nothing.
        let mut patience = Patience::new();
        assert_eq!(rounds(&mut patience, PortSet::all(255), |_| true, false, true), (255 * 6, 4, false));
        assert!((1..=255).all(|port| patience.is_left_out(port)));

        // The good ports are asked about as before, whatever the others do.
        let mut patience = Patience::new();
        let (requests, _, given_up) = rounds(&mut patience, PortSet::all(20), |port| port > 4, false, true);
        assert_eq!((requests, given_up), (1_000 * 4 + 16 * 6, false));
        assert!((1..=20).all(|port| patience.is_left_out(port) == (port > 4)));
    }

    #[test]
    fn a_hub_that_does_not_answer() {
        // It is asked about itself after the third request.
        assert_eq!(rounds(&mut Patience::new(), PortSet::all(4), |_| true, true, false), (3, 1, true));
        assert_eq!(rounds(&mut Patience::new(), PortSet::all(1), |_| true, false, false), (3, 2, true));
        // It answers about itself and takes its time with all of its ports, or
        // with only one of them.
        assert_eq!(rounds(&mut Patience::new(), PortSet::all(255), |_| true, true, true), (8, 1, true));
        let mut patience = Patience::new();
        assert_eq!(rounds(&mut patience, PortSet::from_report(&[0b1000]), |_| true, true, true), (6, 4, false));
        assert!(patience.is_left_out(3) && !patience.is_left_out(2));
    }

    #[test]
    fn a_request_that_fails_now_and_then() {
        let mut patience = Patience::new();
        for _ in 0..1_000 {
            patience.begin_round();
            assert_eq!(patience.failed(5, false, || panic!("nobody has to ask")), AfterFailure::AskAgain);
            patience.answered(5);
            assert!(!patience.is_left_out(5));
        }
        // What was left for the next round is looked at once.
        assert_eq!(patience.failed(5, false, || true), AfterFailure::NextRound);
        patience.postpone(PortSet::from_report(&[0b100]));
        assert_eq!(patience.begin_round().iter().collect::<Vec<_>>(), [2, 5]);
        assert!(patience.begin_round().is_empty());
    }

    #[test]
    fn whatever_happens_the_port_is_as_it_should_be_in_the_end() {
        // Numbers that look like chance and are the same every time.
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut chance = move |outcomes: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) % outcomes
        };
        for round in 0..3_000 {
            let (mut machine, mut hub) = (PortMachine::new(7, 0), Hub::new(round % 2 == 0));
            // What whoever sets devices up knows of the port.
            let mut taken = false;
            for _ in 0..12 {
                let told = visit(&mut machine, &mut hub, |hub, machine| {
                    match chance(24) {
                        0 => hub.plug(!hub.plugged),
                        1 => hub.stuck = false,
                        2 if round % 5 == 0 => hub.stuck = true,
                        3 if round % 7 == 0 => hub.deaf = !hub.deaf,
                        4 if hub.super_speed && hub.plugged && chance(4) == 0 => {
                            hub.link_dead = true;
                            hub.update();
                        }
                        5 if hub.powered && chance(6) == 0 => hub.overload(),
                        6 if hub.super_speed => hub.changes |= [RESET_CHANGE, 0][chance(2) as usize],
                        6 => hub.changes |= [ENABLE_CHANGE, RESET_CHANGE, 0][chance(3) as usize],
                        _ => {}
                    }
                    if machine.state == State::InUse && machine.resets > 0 {
                        // Only right after it was handed over.
                        match chance(12) {
                            0 | 1 => machine.set_up_failed(),
                            2 => machine.leave_alone(),
                            _ => {}
                        }
                    }
                });
                for step in told {
                    match step {
                        // A second one without a word in between: the first
                        // could not be set up.
                        HubStep::Attach(_) => taken = true,
                        HubStep::GiveUp(_) => taken = true,
                        HubStep::Detach => {
                            assert!(taken, "nothing was there");
                            taken = false;
                        }
                        HubStep::SwitchedOff { .. } => {}
                        HubStep::Send(_) | HubStep::Wait(_) | HubStep::Nothing => unreachable!(),
                    }
                }
                hub.wait(1 + chance(300));
            }
            // The hand rests, and the hub reports until it has nothing left.
            (hub.stuck, hub.deaf) = (false, false);
            for _ in 0..4 {
                quiet_visit(&mut machine, &mut hub);
                hub.wait(OVER_CURRENT_PAUSE_MS);
            }
            assert_eq!(hub.changes, 0, "{machine:?}, {hub:?}");
            match machine.state {
                State::InUse => assert!(hub.connected && hub.enabled, "{hub:?}"),
                State::LeftAlone { .. } => {
                    assert!(hub.plugged && hub.powered && (!hub.enabled || hub.super_speed), "{hub:?}");
                }
                State::Empty => assert!(!hub.plugged && hub.powered, "{machine:?}, {hub:?}"),
                State::Off { until: None, .. } => assert!(!hub.powered),
                _ => panic!("{machine:?}, {hub:?}"),
            }
        }
    }

    #[test]
    fn a_hub_that_says_anything_at_all_is_left_alone_in_the_end() {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut chance = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) as u32
        };
        for round in 0..20_000 {
            let mut machine = PortMachine::new(7, 0);
            let mut now = 0;
            // It says the same all the time, or something else each time.
            let always = chance().to_le_bytes();
            for _ in 0..3 {
                let began = now;
                let mut steps = 0;
                loop {
                    let answer = if round % 2 == 0 { always } else { chance().to_le_bytes() };
                    match machine.next(HubPort::parse(answer, round % 4 < 2), now) {
                        HubStep::Wait(ms) => now += ms,
                        HubStep::Nothing => break,
                        // The device cannot be set up, there is no use for it, or
                        // it is put to use, which ends the visit.
                        HubStep::Attach(_) => match chance() % 3 {
                            0 => machine.set_up_failed(),
                            1 => machine.leave_alone(),
                            _ => break,
                        },
                        _ => {}
                    }
                    steps += 1;
                    assert!(steps < 2_000, "{always:?} {machine:?}");
                }
                assert!(now - began <= 10_000, "a visit of {} ms", now - began);
                now += 1_000;
            }
        }
    }
}
