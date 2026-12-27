//! USB keyboards, mice, tablets, touch screens, touchpads, and the keys for the
//! volume and the like.
//!
//! Such a device has an interrupt endpoint that delivers a report whenever
//! something changed. The controller driver passes each report on to
//! [`on_report`], which turns it into the same events the PS/2 driver produces
//! and puts them into the input queue. That happens while the controllers are
//! looked at, usually because one has interrupted.
//!
//! What the reports mean the device says itself, in its report descriptor, and
//! `duffos-hid` reads it. A keyboard is used with the boot protocol all the same,
//! whose reports are the same for all, if it has that: nothing is to be gained
//! from its own. A mouse is not, for the boot protocol knows neither the wheel nor
//! the buttons at the side. It is what is left for a mouse whose own reports
//! cannot be used. A device that refuses to be told which of the two it is to send is
//! used with its own, which it begins with. If the first ones are others than it has
//! described, it is not used ([`Promise`]).
//!
//! A touchpad plays a mouse as well, for systems that know nothing of touchpads. It
//! is told to say where the fingers are instead, and what that means is found out by
//! [`crate::touchpad`]. If it does not take that, it stays the mouse.
//!
//! What cannot be done there is left to the USB task ([`Interface::service`]):
//! the lights of the lock keys are set with a request of their own, and an
//! endpoint whose transfer failed has to be put back into use.
//!
//! A USB keyboard does not repeat a key that is held down; the driver does
//! that. Each keyboard keeps its own lock keys, as each has its own lights.
//!
//! What is connected by Bluetooth sends the same reports, and is looked after in [`paired`].
//! What hangs on another bus and describes its reports in the same way is used by the same
//! means, see [`elsewhere`].

pub mod elsewhere;
pub mod paired;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_hid::{
    ContactMap, Control, ControlReader, Descriptor, DescriptorError, Features, FieldKind, KeyMap, KeyReader, LightReport, Motion, PointerChange,
    PointerMap, PointerReader, Promise, Role, TouchReader,
};
use duffos_kcore::hid::{self as layout, BootKeyboard, KeyChange, Typematic};
use duffos_kcore::keyboard::Keyboard;
use duffos_kcore::keyboard::layout::in_use;
use duffos_kcore::mouse::{Buttons, MousePacket, PointerPacket};
use duffos_kcore::usb::configuration::Group;
use duffos_kcore::usb::{self, TransferType};
use duffos_kcore::xhci::completion;

use crate::input::{self, Event};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::room;
use crate::sync::SpinLock;
use crate::time;
use crate::touchpad::Pad;

use super::class::{Claim, ClassDriver, DeviceInfo, Function, Stage, StartError};
use super::topology::{self, Place};
use super::xhci::limited::{self, Limit};
use super::xhci::{self, DeviceId, EndpointSpec, UsbError};

/// How often in a row the reports of a device may fail before the driver
/// gives the device up.
const MAX_FAILURES: u8 = 3;
/// How long a keyboard may take to be told its lights over an endpoint of its own.
const LIGHTS_MS: u64 = 500;

/// The driver for all of them.
pub struct Driver;

impl ClassDriver for Driver {
    fn claim(&self, device: &DeviceInfo, group: &Group) -> Option<Claim> {
        let number = group.only_interface()?;
        let interface = device.interface(number)?;
        // By what the interface says it is. A device can put a single one into
        // a group, and say something else about that.
        let kind = interface.header.code.kind();
        if !matches!(kind, usb::Kind::Keyboard | usb::Kind::Mouse | usb::Kind::Input) {
            return None;
        }
        let endpoint = interface.find_endpoint(TransferType::Interrupt, true)?;
        // One packet holds a whole report of the boot protocol. How long the
        // others are is known when the device is started.
        let packet = endpoint.packet_size() as usize;
        let endpoint = EndpointSpec::new(device.speed, number, &endpoint)?.with_reports(packet);
        let lights = interface.find_endpoint(TransferType::Interrupt, false);
        let lights = lights.and_then(|endpoint| EndpointSpec::new(device.speed, number, &endpoint));
        Some(Claim {
            interfaces: vec![number],
            endpoints: [Some(endpoint), lights].into_iter().flatten().collect(),
            function: Box::new(Interface {
                kind,
                number,
                endpoint: endpoint.index(),
                packet: packet.max(1),
                light_pipe: lights.map(|endpoint| endpoint.index()),
                parts: Vec::new(),
                unsaid: Vec::new(),
                lights: None,
            }),
        })
    }
}

/// Something an interface can be used as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Keyboard,
    Mouse,
    Tablet,
    TouchScreen,
    Touchpad,
    /// Keys for the volume, the music and the like.
    MediaKeys,
}

impl Part {
    /// The order in which the log speaks of them.
    const ALL: [Part; 6] = [Part::Keyboard, Part::Mouse, Part::Tablet, Part::TouchScreen, Part::Touchpad, Part::MediaKeys];

    fn name(self) -> &'static str {
        match self {
            Part::Keyboard => "keyboard",
            Part::Mouse => "mouse",
            Part::Tablet => "tablet",
            Part::TouchScreen => "touch screen",
            Part::Touchpad => "touchpad",
            Part::MediaKeys => "media key",
        }
    }

    /// The driver for it, as the log calls it. A touchpad is driven the same way on every bus.
    fn driver(self) -> &'static str {
        match self {
            Part::Keyboard => "USB keyboard driver",
            Part::Mouse => "USB mouse driver",
            Part::Tablet => "USB tablet driver",
            Part::TouchScreen => "USB touch screen driver",
            Part::Touchpad => "touchpad driver",
            Part::MediaKeys => "USB media key driver",
        }
    }

    fn moves_the_pointer(self) -> bool {
        matches!(self, Part::Mouse | Part::Tablet | Part::TouchScreen | Part::Touchpad)
    }
}

/// An interface of a device that somebody works the computer with.
struct Interface {
    /// What it says it is: a keyboard or a mouse with the boot protocol, or
    /// [`usb::Kind::Input`].
    kind: usb::Kind,
    /// The number of the interface, which requests to it carry.
    number: u8,
    /// The interrupt endpoint, as the controller driver names it, and the size
    /// of its packets.
    endpoint: u8,
    packet: usize,
    /// The endpoint for what it is told, if it has one: a keyboard its lights.
    light_pipe: Option<u8>,
    /// What it is used as, once it was started.
    parts: Vec<Part>,
    /// The same with what the log says about each, as long as it is not certain that it sends the
    /// reports that it describes ([`Promise`]).
    unsaid: Vec<(Part, String)>,
    /// For a keyboard that describes its reports: where the lights are in what
    /// is sent to it.
    lights: Option<KeyMap>,
}

/// How a keyboard says which keys are down.
enum Keys {
    /// In the boot protocol.
    Boot(BootKeyboard),
    /// In reports that it has described.
    Described(KeyReader),
}

impl Keys {
    fn report(&mut self, report: &[u8], out: &mut dyn FnMut(KeyChange)) {
        match self {
            Keys::Boot(keys) => keys.report(report).as_slice().iter().for_each(|&change| out(change)),
            Keys::Described(keys) => keys.report(report, &mut |change| out(as_in_the_boot_protocol(change))),
        }
    }

    fn release_all(&mut self, out: &mut dyn FnMut(KeyChange)) {
        match self {
            Keys::Boot(keys) => keys.release_all().as_slice().iter().for_each(|&change| out(change)),
            Keys::Described(keys) => keys.release_all(&mut |change| out(as_in_the_boot_protocol(change))),
        }
    }
}

/// Both name the keys by the same numbers.
fn as_in_the_boot_protocol(change: duffos_hid::KeyChange) -> KeyChange {
    KeyChange {
        usage: change.usage,
        pressed: change.pressed,
    }
}

/// What is kept about a keyboard.
struct KeyboardState {
    /// The keys that are down, from the last report.
    keys: Keys,
    /// Modifier and lock keys, and the layout.
    layout: Keyboard,
    typematic: Typematic,
    /// The lights the keyboard was last told to show; `None` before the
    /// first time.
    lights: Option<u8>,
    /// Set when the keyboard has no lights: it does not say that it has, or it
    /// refused to be told.
    no_lights: bool,
}

impl KeyboardState {
    /// A keyboard with no key down. The USB task sets its lights when it comes
    /// by.
    fn new(keys: Keys, has_lights: bool) -> Self {
        Self {
            keys,
            layout: Keyboard::new(),
            typematic: Typematic::new(),
            lights: None,
            no_lights: !has_lights,
        }
    }

    fn report(&mut self, report: &[u8]) {
        let now = time::uptime_ms();
        let Self { keys, layout, typematic, .. } = self;
        keys.report(report, &mut |change| {
            typematic.change(change, now);
            let events = layout.key_by_usage(change.usage, change.pressed);
            input::set_lights(layout.leds());
            events.map(Event::Key).for_each(input::push);
            input::push_special(layout);
        });
    }

    fn release_all(&mut self) {
        self.typematic.stop();
        let Self { keys, layout, .. } = self;
        keys.release_all(&mut |change| {
            layout.key_by_usage(change.usage, change.pressed).map(Event::Key).for_each(input::push);
        });
    }

    /// Presses the key again that is held down, if it is time for that.
    fn repeat(&mut self, now: u64) {
        if let Some(usage) = self.typematic.due(now) {
            self.layout.key_by_usage(usage, true).map(Event::Key).for_each(input::push);
            input::push_special(&mut self.layout);
        }
    }

    /// The lights the keyboard has to be told to show, if they have changed.
    fn lights_to_show(&self) -> Option<u8> {
        let wanted = self.layout.leds();
        (!self.no_lights && self.lights != Some(wanted)).then_some(wanted)
    }
}

/// The keys of a device that are there for the whole computer.
struct MediaKeys {
    keys: ControlReader,
    /// The one that is held down and asks for something again and again.
    held: Option<Control>,
    /// When it does so. It is the only one, so any number stands for it.
    typematic: Typematic,
}

impl MediaKeys {
    const HELD: KeyChange = KeyChange { usage: 1, pressed: true };

    fn new(keys: ControlReader) -> Self {
        Self { keys, held: None, typematic: Typematic::new() }
    }

    fn report(&mut self, report: &[u8]) {
        self.keys.report(report, &mut |control| input::push(Event::Control(control)));
        let held = self.keys.held();
        if core::mem::replace(&mut self.held, held) != held {
            match held {
                Some(_) => self.typematic.change(Self::HELD, time::uptime_ms()),
                None => self.typematic.stop(),
            }
        }
    }

    /// The same for the key that is held down.
    fn repeat(&mut self, now: u64) {
        if self.typematic.due(now).is_some() {
            self.held.map(Event::Control).into_iter().for_each(input::push);
        }
    }
}

/// Something that moves the pointer.
enum Pointing {
    /// A mouse in the boot protocol, and its buttons that are down.
    Boot(Buttons),
    /// A mouse or a tablet that has described its reports.
    Described(PointerReader),
    Touch(Box<TouchReader>),
}

impl Pointing {
    /// The event that a report makes, if it says anything new.
    fn report(&mut self, report: &[u8]) -> Option<Event> {
        match self {
            Pointing::Boot(held) => {
                let packet = layout::parse_boot_mouse(report)?;
                let moved = packet.dx != 0 || packet.dy != 0 || packet.wheel != 0;
                let before = core::mem::replace(held, packet.buttons);
                (moved || packet.buttons != before).then_some(Event::Mouse(packet))
            }
            Pointing::Described(reader) => reader.report(report).map(event_of),
            Pointing::Touch(reader) => reader.report(report).map(event_of),
        }
    }

    /// The event that lets go of the buttons, if one is down.
    fn release_all(&mut self) -> Option<Event> {
        match self {
            Pointing::Boot(held) => {
                let before = core::mem::take(held);
                (before != Buttons::NONE).then(|| Event::Mouse(MousePacket::default()))
            }
            Pointing::Described(reader) => reader.release_all().map(event_of),
            Pointing::Touch(reader) => reader.release_all().map(event_of),
        }
    }
}

fn event_of(change: PointerChange) -> Event {
    let (wheel, buttons) = (change.wheel, Buttons::from_bits(change.buttons));
    match change.motion {
        Motion::Relative { dx, dy } => Event::Mouse(MousePacket { dx, dy, wheel, buttons }),
        Motion::Absolute { x, y } => Event::Pointer(PointerPacket { x, y, wheel, buttons }),
    }
}

/// What is kept about an interface that is in use. One that has described its
/// reports can be several things at once, as the receiver of a wireless keyboard
/// and mouse is.
struct Device {
    id: DeviceId,
    interface: u8,
    endpoint: u8,
    parts: Vec<Part>,
    keyboard: Option<KeyboardState>,
    pointing: Vec<Pointing>,
    touchpad: Option<Pad>,
    media_keys: Option<MediaKeys>,
    /// If it is not certain that it sends the reports that it describes.
    promise: Option<Promise>,
    /// It has just shown whether it does, and the USB task has to say so.
    has_shown: Option<bool>,
    /// Failed reports since the last good one.
    failures: u8,
}

impl Device {
    /// Lets go of everything that is held down, so that nothing stays
    /// pressed when the device is no longer heard from.
    fn release_all(&mut self) {
        if let Some(keyboard) = self.keyboard.as_mut() {
            keyboard.release_all();
        }
        self.pointing.iter_mut().filter_map(Pointing::release_all).for_each(input::push);
        self.touchpad.iter_mut().for_each(Pad::release_all);
        if let Some(keys) = self.media_keys.as_mut() {
            keys.typematic.stop();
        }
    }
}

/// The interfaces that are in use. Whoever holds the lock does not ask the
/// controllers for anything: the reports come in with their lock held.
static DEVICES: SpinLock<Vec<Device>> = SpinLock::new("usb-input", Vec::new());

/// Takes a report of an interrupt endpoint and turns it into input events.
/// Returns whether the USB task has to do something about the device.
fn on_report(id: DeviceId, endpoint: u8, report: &[u8]) -> bool {
    let mut devices = DEVICES.lock();
    let Some(device) = devices.iter_mut().find(|device| device.id == id && device.endpoint == endpoint) else {
        return false;
    };
    device.failures = 0;
    if device.has_shown == Some(false) {
        // What it still sends before the USB task forgets it.
        return false;
    }
    let shown = device.promise.as_mut().map(|promise| promise.look(report));
    if let Some(shown) = shown {
        device.has_shown = shown;
        if shown.is_some() {
            device.promise = None;
        }
        if shown != Some(true) {
            return shown.is_some();
        }
    }
    // Everything that the interface is looks at the report: which part of the
    // device it comes from stands in it.
    device.pointing.iter_mut().filter_map(|pointing| pointing.report(report)).for_each(input::push);
    device.touchpad.iter_mut().for_each(|pad| pad.report(report));
    if let Some(keys) = device.media_keys.as_mut() {
        keys.report(report);
    }
    let Some(keyboard) = device.keyboard.as_mut() else {
        return shown.is_some();
    };
    keyboard.report(report);
    // A lock key was pressed: the lights have to follow.
    keyboard.lights_to_show().is_some() || shown.is_some()
}

/// Presses the keys again that are held down long enough to repeat, and lets go of
/// what was clicked by touching a pad. Called by the system tick.
pub fn repeat_keys() {
    let now = time::uptime_ms();
    for device in DEVICES.lock().iter_mut() {
        device.touchpad.iter_mut().for_each(|pad| pad.tick(now));
        if let Some(keyboard) = device.keyboard.as_mut() {
            keyboard.repeat(now);
        }
        if let Some(keys) = device.media_keys.as_mut() {
            keys.repeat(now);
        }
    }
    paired::repeat_keys();
}

/// Whether something is due soon for which [`repeat_keys`] has to be called with every tick.
pub fn wants_the_tick() -> bool {
    let has_something = |device: &Device| {
        device.touchpad.as_ref().is_some_and(Pad::waits)
            || device.keyboard.as_ref().is_some_and(|keyboard| keyboard.typematic.is_held())
            || device.media_keys.as_ref().is_some_and(|keys| keys.typematic.is_held())
    };
    DEVICES.lock().iter().any(has_something) || paired::wants_the_tick()
}

/// How many keyboards are in use, and how many devices that move the pointer.
pub fn count() -> (usize, usize) {
    let devices = DEVICES.lock();
    let keyboards = devices.iter().filter(|device| device.parts.contains(&Part::Keyboard)).count();
    (keyboards, devices.iter().filter(|device| device.parts.iter().any(|part| part.moves_the_pointer())).count())
}

/// Stops using every one of these devices. Returns the drivers for them, and how
/// many each had.
pub fn stop_all() -> Vec<(&'static str, usize)> {
    let devices: Vec<Device> = {
        let mut devices = DEVICES.lock();
        devices.iter_mut().for_each(Device::release_all);
        core::mem::take(&mut *devices)
    };
    for device in &devices {
        xhci::stop_listening(device.id, device.endpoint);
    }
    // One that has not shown yet that it can be used was not said to have been started.
    let is_known = |device: &&Device| device.promise.is_none() && device.has_shown.is_none();
    let count = |part| devices.iter().filter(is_known).filter(|device| device.parts.contains(&part)).count();
    Part::ALL.into_iter().map(|part| (part.driver(), count(part))).filter(|&(_, count)| count > 0).collect()
}

/// Why the reports that an interface describes are not used.
enum Trouble {
    /// It does not say that it describes them.
    NotDescribed,
    /// It did not hand its descriptor over, or did not switch to its reports.
    Request(UsbError),
    Damaged(DescriptorError),
    /// Nothing in them is known.
    Unknown,
    /// It is a touchpad that did not take that it is to be one, and does not play a mouse either.
    Touchpad(UsbError),
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Trouble::NotDescribed => f.write_str("it has no report descriptor"),
            Trouble::Request(error) => write!(f, "{error}"),
            Trouble::Damaged(error) => write!(f, "its report descriptor is damaged ({error})"),
            Trouble::Unknown => f.write_str("it is an input device of an unknown kind"),
            Trouble::Touchpad(error) => write!(f, "it is a touchpad that cannot be told to say where the fingers are: {error}"),
        }
    }
}

impl From<Trouble> for StartError {
    fn from(trouble: Trouble) -> Self {
        match trouble {
            Trouble::Unknown | Trouble::Touchpad(_) => StartError::NotUsed(format!("{trouble}")),
            Trouble::Damaged(_) => StartError::Unusable(format!("{trouble}")),
            Trouble::NotDescribed => StartError::Failed(format!("{trouble}")),
            Trouble::Request(error) => StartError::Failed(format!("its report descriptor cannot be read: {error}")),
        }
    }
}

/// It did not switch to the boot protocol.
struct BootTrouble(UsbError);

impl From<BootTrouble> for StartError {
    fn from(BootTrouble(error): BootTrouble) -> Self {
        StartError::Failed(format!("it did not switch to the boot protocol: {error}"))
    }
}

/// The way to the feature reports of an interface.
struct Requests {
    id: DeviceId,
    interface: u8,
}

impl Features for Requests {
    type Error = UsbError;

    // A report is never longer than a control transfer can be: the descriptor would have been
    // damaged.
    fn get(&mut self, number: u8, report: &mut [u8]) -> Result<usize, UsbError> {
        xhci::control(self.id, layout::get_feature(self.interface, number, report.len() as u16), &[], report)
    }

    fn set(&mut self, number: u8, report: &[u8]) -> Result<(), UsbError> {
        xhci::control(self.id, layout::set_feature(self.interface, number, report.len() as u16), report, &mut []).map(|_| ())
    }
}

/// What a device with this role is used as, and what the log says about that. `None` for a touchpad,
/// which has to say more about itself first.
fn part_of(role: &Role) -> Option<(Part, String)> {
    Some(match role {
        Role::Keyboard(map) => {
            let how_many = match map.most_keys() {
                None => String::from("any number of keys"),
                Some(1) => String::from("one key at a time"),
                Some(most) => format!("up to {most} keys at once"),
            };
            (Part::Keyboard, format!("report protocol, {how_many}, {} layout", in_use().name))
        }
        Role::Mouse(map) => (Part::Mouse, abilities(map)),
        Role::Tablet(map) => (Part::Tablet, format!("{}, absolute", abilities(map))),
        Role::TouchScreen(_) => (Part::TouchScreen, String::from("report protocol, absolute")),
        Role::Controls(_) => (Part::MediaKeys, String::from("report protocol")),
        Role::Touchpad(_) => return None,
    })
}

/// The part of the log line about a mouse or a tablet that says what it has.
fn abilities(map: &PointerMap) -> String {
    let buttons = match map.buttons() {
        0 => String::new(),
        1 => String::from(", 1 button"),
        buttons => format!(", {buttons} buttons"),
    };
    format!("report protocol{buttons}{}", if map.has_wheel() { ", wheel" } else { "" })
}

impl Function for Interface {
    fn description(&self) -> &'static str {
        match (self.kind, self.parts.as_slice()) {
            (_, [Part::Touchpad]) => "touchpad",
            (usb::Kind::Keyboard, _) => "keyboard",
            (usb::Kind::Mouse, _) => "mouse",
            (_, [Part::MediaKeys]) => "media keys",
            (_, [part]) => part.name(),
            _ => "input device",
        }
    }

    fn stage(&self) -> Stage {
        Stage::Input
    }

    fn start(&mut self, device: &DeviceInfo) -> Result<(), StartError> {
        let id = device.id;
        // What it is used as, with what the log says about that.
        let (mut state, parts) = match self.kind {
            // One that refuses the boot protocol, although it has said that it knows it, stays with
            // the reports that it describes. Every device begins with those.
            usb::Kind::Keyboard => match self.start_boot(id, None) {
                Err(BootTrouble(UsbError::Stall)) => self.start_described(device)?,
                started => started?,
            },
            usb::Kind::Mouse => match self.start_described(device) {
                Ok(started) => started,
                Err(trouble) => self.start_boot(id, Some(trouble))?,
            },
            _ => self.start_described(device)?,
        };
        if state.keyboard.is_some() {
            // A keyboard is to report when a key changes, not all the time.
            // One that does not know the request does that anyway.
            let _ = xhci::control(id, layout::set_idle(self.number), &[], &mut []);
        }
        self.parts = parts.iter().map(|&(part, _)| part).collect();
        state.parts = self.parts.clone();
        let is_certain = state.promise.is_none();
        DEVICES.lock().push(state);
        if let Err(error) = xhci::listen(id, self.endpoint, on_report) {
            self.forget(id);
            return Err(StartError::Failed(format!("its reports cannot be asked for: {error}")));
        }
        self.unsaid = parts;
        if is_certain {
            self.say_started(device.place);
        } else {
            log_info!(
                "USB {} on port {} refuses to be told which reports to send; the first of them will show whether it can be used",
                self.name(),
                device.place
            );
        }
        Ok(())
    }

    /// Sets the lights of the lock keys, and puts the endpoint back into use if
    /// its last transfer failed.
    fn service(&mut self, device: &DeviceInfo) {
        let (id, place, kind) = (device.id, device.place, self.name());
        match self.with(id, |device| device.has_shown.take()).flatten() {
            None => {}
            Some(true) => self.say_started(place),
            Some(false) => {
                self.forget(id);
                xhci::stop_listening(id, self.endpoint);
                log_fail!("USB {kind} on port {place} — it does not send the reports that it describes, and refuses the request for others");
                return;
            }
        }
        let lights = self.with(id, |device| device.keyboard.as_ref().and_then(KeyboardState::lights_to_show));
        // Nothing is known of one that did not start or was given up.
        let Some(lights) = lights else {
            return;
        };
        if let Some(lights) = lights {
            let result = self.show_lights(id, layout::led_report(lights));
            // Whatever came of it, it is not tried again until the lock
            // keys change; a keyboard that refuses is not asked again.
            self.with(id, |device| {
                if let Some(keyboard) = device.keyboard.as_mut() {
                    keyboard.lights = Some(lights);
                    keyboard.no_lights = result == Err(UsbError::Stall);
                }
            });
            match result {
                Ok(_) | Err(UsbError::Removed | UsbError::Controller) => {}
                Err(UsbError::Stall) => {
                    log_info!("USB keyboard on port {place} has no lights for its lock keys (it refused to be told their state)");
                }
                // Unplugged before it answered, which says nothing about its lights; the device
                // is taken out of use by the port scan.
                Err(_) if !topology::is_still_there(place, device.hub) => {}
                Err(error) => log_warn!("USB keyboard on port {place} — the lights of its lock keys cannot be set: {error}"),
            }
        }

        let Ok(Some(code)) = xhci::report_failure(id, self.endpoint) else {
            return;
        };
        if !topology::is_still_there(place, device.hub) {
            // Unplugged; the device is taken out of use by the port scan.
            return;
        }
        let failures = self.with(id, |device| {
            device.failures += 1;
            device.failures
        });
        let reason = completion::name(code);
        let restored = if failures.is_some_and(|failures| failures <= MAX_FAILURES) {
            xhci::restore_endpoint(id, self.endpoint).and_then(|()| xhci::listen(id, self.endpoint, on_report))
        } else {
            Err(UsbError::Endpoint)
        };
        match restored {
            Ok(()) => log_warn!("USB {kind} on port {place} — a report failed ({reason}); asking for the next one"),
            Err(UsbError::Removed | UsbError::Controller) => {}
            Err(error) => {
                self.forget(id);
                log_warn!("USB {kind} on port {place} — its reports fail ({reason}) and it is not used any more: {error}");
            }
        }
    }

    fn removed(&mut self, device: &DeviceInfo) {
        self.forget(device.id);
    }
}

/// An interface that is ready to be listened to, and what it is used as, with
/// what the log says about each part.
type Started = (Device, Vec<(Part, String)>);

impl Interface {
    /// What is kept about the interface, with nothing in it yet.
    fn device(&self, id: DeviceId) -> Device {
        Device {
            id,
            interface: self.number,
            endpoint: self.endpoint,
            parts: Vec::new(),
            keyboard: None,
            pointing: Vec::new(),
            touchpad: None,
            media_keys: None,
            promise: None,
            has_shown: None,
            failures: 0,
        }
    }

    /// Says in the log what it is used as.
    fn say_started(&mut self, place: Place) {
        for (part, how) in core::mem::take(&mut self.unsaid) {
            log_ok!("Started {} for the device on port {place} ({how})", part.driver());
        }
    }

    /// Switches the interface to the boot protocol. A mouse gets here if its own
    /// reports are of no use, for the reason in `trouble`.
    fn start_boot(&self, id: DeviceId, trouble: Option<Trouble>) -> Result<Started, BootTrouble> {
        xhci::control(id, layout::set_boot_protocol(self.number), &[], &mut []).map_err(BootTrouble)?;
        let mut device = self.device(id);
        let part = match trouble {
            None => {
                device.keyboard = Some(KeyboardState::new(Keys::Boot(BootKeyboard::new()), true));
                (Part::Keyboard, format!("boot protocol, {} layout", in_use().name))
            }
            Some(trouble) => {
                device.pointing.push(Pointing::Boot(Buttons::NONE));
                (Part::Mouse, format!("boot protocol; its own reports are not used: {trouble}"))
            }
        };
        Ok((device, vec![part]))
    }

    /// Reads what the interface says about its reports, and finds out what it can
    /// be used as.
    fn start_described(&mut self, info: &DeviceInfo) -> Result<Started, Trouble> {
        let id = info.id;
        let bytes = info.interface(self.number).and_then(|interface| layout::report_descriptor_bytes(&interface));
        let bytes = bytes.filter(|&bytes| bytes > 0).ok_or(Trouble::NotDescribed)?;
        let mut descriptor = room::zeros(bytes as usize).map_err(|_| Trouble::Request(UsbError::OutOfMemory))?;
        let read = xhci::control(id, layout::get_report_descriptor(self.number, bytes), &[], &mut descriptor).map_err(Trouble::Request)?;
        descriptor.truncate(read);
        let descriptor = duffos_hid::parse(&descriptor).map_err(Trouble::Damaged)?;

        let mut device = self.device(id);
        let mut parts = Vec::new();
        let mut pad = None;
        for role in duffos_hid::roles(&descriptor) {
            parts.extend(part_of(&role));
            match role {
                Role::Keyboard(map) => {
                    self.lights = map.has_lights().then(|| map.clone());
                    device.keyboard = Some(KeyboardState::new(Keys::Described(KeyReader::new(map)), self.lights.is_some()));
                }
                Role::Mouse(map) | Role::Tablet(map) => device.pointing.push(Pointing::Described(PointerReader::new(map))),
                Role::TouchScreen(map) => {
                    // One that does not take it is listened to all the same.
                    let _ = duffos_hid::set_up_screen(&descriptor, &map, &mut Requests { id, interface: self.number });
                    device.pointing.push(Pointing::Touch(Box::new(TouchReader::new(map))));
                }
                Role::Controls(map) => device.media_keys = Some(MediaKeys::new(ControlReader::new(map))),
                Role::Touchpad(map) => pad = Some(map),
            }
        }
        // What says that it is a mouse has to move the pointer.
        let is_what_it_says = self.kind != usb::Kind::Mouse || !device.pointing.is_empty();
        if pad.is_none() && (parts.is_empty() || !is_what_it_says) {
            return Err(Trouble::Unknown);
        }
        // Only what has the boot protocol knows the request. A device begins with its own reports, so
        // one that refuses it has nothing to switch.
        let has_refused = match self.kind {
            usb::Kind::Mouse => match xhci::control(id, layout::set_report_protocol(self.number), &[], &mut []) {
                Ok(_) => false,
                Err(UsbError::Stall) => true,
                Err(error) => return Err(Trouble::Request(error)),
            },
            // It is here because it did not take the request for the boot protocol.
            usb::Kind::Keyboard => true,
            _ => false,
        };
        if has_refused {
            device.promise = Promise::new(&descriptor);
        }
        if let Some(map) = pad {
            self.start_touchpad(info, &descriptor, map, &mut device, &mut parts)?;
        }
        // Whole packets: a device that sends a little more than it has said is
        // read all the same.
        let longest = descriptor.longest(FieldKind::Input).next_multiple_of(self.packet);
        xhci::expect_reports(id, self.endpoint, longest).map_err(Trouble::Request)?;
        Ok((device, parts))
    }

    /// Tells a touchpad to say where the fingers are. If it does not take that, it stays what else
    /// it is; an error means that there is nothing else.
    fn start_touchpad(
        &self,
        info: &DeviceInfo,
        descriptor: &Descriptor,
        map: ContactMap,
        device: &mut Device,
        parts: &mut Vec<(Part, String)>,
    ) -> Result<(), Trouble> {
        let mut requests = Requests { id: info.id, interface: self.number };
        match duffos_hid::set_up(descriptor, &map, &mut requests) {
            Ok(facts) => {
                // Its mouse is listened to all the same: some pads have a stick beside them that
                // is one.
                parts.retain(|&(part, _)| part != Part::Mouse);
                parts.push((Part::Touchpad, facts.abilities(&map)));
                device.touchpad = Some(Pad::new(map, &facts));
                Ok(())
            }
            Err(error @ (UsbError::Removed | UsbError::Controller)) => Err(Trouble::Request(error)),
            Err(error) if parts.is_empty() || device.pointing.is_empty() && self.kind == usb::Kind::Mouse => Err(Trouble::Touchpad(error)),
            Err(error) => {
                let what = if device.pointing.is_empty() { "is not used" } else { "stays a mouse" };
                log_info!("USB touchpad on port {} {what}: it cannot be told to say where the fingers are ({error})", info.place);
                Ok(())
            }
        }
    }

    /// Sends a keyboard the state of its lights: over the endpoint that it has for such reports, or with a
    /// request if it has none, or if it does not take them there.
    fn show_lights(&mut self, id: DeviceId, lights: u8) -> Result<usize, UsbError> {
        let report = match &self.lights {
            Some(map) => map.light_report(lights),
            None => Some(LightReport { number: 0, bytes: vec![lights] }),
        };
        let Some(LightReport { number, bytes }) = report else {
            return Ok(0);
        };
        if let Some(pipe) = self.light_pipe {
            if let Ok(sent) = limited::send(id, pipe, &bytes, &Limit::of_ms(LIGHTS_MS)) {
                return Ok(sent);
            }
            self.light_pipe = None;
        }
        // A report is shorter than a control transfer can be.
        xhci::control(id, layout::set_leds(self.number, number, bytes.len() as u16), &bytes, &mut [])
    }

    /// Runs `f` on what is kept about the interface, if it is in use.
    fn with<R>(&self, id: DeviceId, f: impl FnOnce(&mut Device) -> R) -> Option<R> {
        let mut devices = DEVICES.lock();
        devices.iter_mut().find(|device| device.id == id && device.interface == self.number).map(f)
    }

    /// Lets go of what is held down, and keeps nothing about the interface. Both
    /// in one go: a report that came in between would press a key that nobody
    /// lets go of any more.
    fn forget(&self, id: DeviceId) {
        DEVICES.lock().retain_mut(|device| {
            let forgotten = device.id == id && device.interface == self.number;
            if forgotten {
                device.release_all();
            }
            !forgotten
        });
    }
}
